/*
 * XL interceptor for the bilisa64/draft reference differential (Spike / QEMU).
 *
 * Spike and QEMU have no XL. This freestanding RV64 program runs on the reference, behind the
 * trap shim: when the guest executes a custom-0 (XL_GFX) or custom-2 (XL_SYS tile) word, the
 * reference traps illegal-instruction and xl_entry.S calls xl_main() with the guest registers.
 * The op is carried out here, on the reference machine, against the reference's own memory:
 *   - the f32 arithmetic of gfx.dot4 / gfx.madd4 / gfx.pack_rgba8 is the reference FPU's
 *     (fmul.s / fadd.s / fcvt.wu.s, round-to-nearest-even; built with -ffp-contract=off so a
 *     product and a sum are never fused), not a host float;
 *   - every guest byte read or written goes through the reference's loads and stores.
 * The XL semantics themselves (descriptor checks, tile state, preconditions, fault order) are a
 * third, from-the-spec implementation (docs/isa/xl-gfx.md, docs/isa/xl-sys.md incl. the 0xD002
 * DRAFT profile, docs/isa/PARITY.md "XL on RV64"); no reference defines them.
 *
 * Cycle surcharges are not modelled (BudgetExceeded cases are skipped by the harness).
 *
 * Returns 0 = retired, 1 = IllegalInsn(word), 2 = MemOob. Guest registers are x[0..32]
 * (x[0] reads 0); a 32-bit result is sign-extended into rd (RV64 rule).
 */
#include <stdint.h>

typedef uint64_t u64;
typedef uint32_t u32;
typedef int32_t i32;

#define RETIRED 0
#define ILLEGAL 1
#define OOB 2

#define TARIFF_FLAT 1u
#define TARIFF_TILE 2u
#define TARIFF_DRAFT 0xD002u

#define M_MAX 16u
#define N_MAX 16u
#define K_MAX 64u

/* Patched by the harness before every run (offset exported as XL_BLOB_CFG_OFF). */
struct xl_cfg {
    u64 arena;  /* guest arena bytes: [0, arena) */
    u64 tariff; /* 1, 2 or 0xD002 */
    u64 stop;   /* shim stop address (xl_entry.S) */
};
__attribute__((section(".cfg"), used)) volatile struct xl_cfg xl_cfg = { ~0ull, ~0ull, ~0ull };

/* ---- guest memory: [0, arena), byte by byte through the reference ---- */

static int span_ok(u64 a, u64 n)
{
    u64 end = a + n;
    return end >= a && end <= xl_cfg.arena;
}

static volatile uint8_t *gp8(u64 a)
{
    return (volatile uint8_t *)(uintptr_t)a;
}

static int rd8(u64 a, u32 *v)
{
    if (!span_ok(a, 1)) return -1;
    *v = gp8(a)[0];
    return 0;
}

static int rd32(u64 a, u32 *v)
{
    if (!span_ok(a, 4)) return -1;
    volatile uint8_t *p = gp8(a);
    *v = (u32)p[0] | (u32)p[1] << 8 | (u32)p[2] << 16 | (u32)p[3] << 24;
    return 0;
}

static int wr32(u64 a, u32 v)
{
    if (!span_ok(a, 4)) return -1;
    volatile uint8_t *p = gp8(a);
    p[0] = (uint8_t)v;
    p[1] = (uint8_t)(v >> 8);
    p[2] = (uint8_t)(v >> 16);
    p[3] = (uint8_t)(v >> 24);
    return 0;
}

/* Descriptor {base, len, stride, width}: four words at d, d+4, d+8, d+12 (d untruncated). */
static int desc4(u64 d, u32 w[4])
{
    for (u32 i = 0; i < 4; i++) {
        u64 a = d + 4u * i;
        if (a < d || rd32(a, &w[i]) != 0) return -1;
    }
    return 0;
}

/* Element i at base + i * stride; the address must stay a u32 arena offset. */
static int elem(u32 base, u32 i, u32 stride, u64 *a)
{
    u64 off = (u64)i * stride;
    if (off > 0xffffffffull || (u64)base + off > 0xffffffffull) return -1;
    *a = (u64)base + off;
    return 0;
}

static u64 reg(const u64 *x, u32 r)
{
    return r ? x[r] : 0;
}

static void set32(u64 *x, u32 rd, u32 v)
{
    if (rd) x[rd] = (u64)(int64_t)(i32)v;
}

/* ---- XL_GFX (custom-0) ---- */

static u32 fbits(float f)
{
    union { float f; u32 u; } c;
    c.f = f;
    return c.u;
}

static float bitsf(u32 u)
{
    union { float f; u32 u; } c;
    c.u = u;
    return c.f;
}

static u32 canon(float f)
{
    return f != f ? 0x7fc00000u : fbits(f);
}

typedef struct {
    u32 base, stride;
} gdesc;

/* len >= 4 lanes and width 4, else MemOob; stride 0 means packed (4). */
static int gfx_desc(u64 d, gdesc *g)
{
    u32 w[4];
    if (desc4(d, w) != 0 || w[1] < 4u || w[3] != 4u) return -1;
    g->base = w[0];
    g->stride = w[2] ? w[2] : 4u;
    return 0;
}

static int lane(const gdesc *g, u32 i, float *f)
{
    u64 a;
    u32 b;
    if (elem(g->base, i, g->stride, &a) != 0 || rd32(a, &b) != 0) return -1;
    *f = bitsf(b);
    return 0;
}

static int gfx(u64 *x, u32 w)
{
    u32 rd = (w >> 7) & 31u, rs1 = (w >> 15) & 31u, rs2 = (w >> 20) & 31u;
    gdesc a, b, c;
    float p, q;
    if (((w >> 12) & 7u) != 0) return ILLEGAL;
    switch (w >> 25) {
    case 0x01: { /* gfx.dot4 rd, rs1, rs2: sum of rounded lane products, from +0.0 */
        float sum = 0.0f;
        if (gfx_desc(reg(x, rs1), &a) || gfx_desc(reg(x, rs2), &b)) return OOB;
        for (u32 i = 0; i < 4; i++) {
            if (lane(&a, i, &p) || lane(&b, i, &q)) return OOB;
            float prod = p * q;
            sum = sum + prod;
        }
        set32(x, rd, canon(sum));
        return RETIRED;
    }
    case 0x02: { /* gfx.madd4 (rd = destination descriptor): C[i] = A[i]*B[i] + C[i]; no partial store */
        u64 at[4];
        u32 out[4], cb;
        u64 dd = reg(x, rd);
        if (gfx_desc(reg(x, rs1), &a) || gfx_desc(reg(x, rs2), &b) || gfx_desc(dd, &c)) return OOB;
        for (u32 i = 0; i < 4; i++) {
            if (elem(c.base, i, c.stride, &at[i]) || rd32(at[i], &cb) || lane(&a, i, &p) || lane(&b, i, &q))
                return OOB;
            float prod = p * q;
            out[i] = canon(prod + bitsf(cb));
        }
        for (u32 i = 0; i < 4; i++)
            if (wr32(at[i], out[i])) return OOB;
        return RETIRED;
    }
    case 0x05: { /* gfx.pack_rgba8 rd, rs1: byte i = trunc(clamp(v,0,1) * 255 + 0.5), NaN -> 0 */
        u32 packed = 0;
        if (gfx_desc(reg(x, rs1), &a)) return OOB;
        for (u32 i = 0; i < 4; i++) {
            u32 byte = 0;
            if (lane(&a, i, &p)) return OOB;
            if (p == p) {
                float v = p < 0.0f ? 0.0f : p > 1.0f ? 1.0f : p;
                float s = v * 255.0f;
                byte = (u32)(s + 0.5f);
            }
            packed |= byte << (8u * i);
        }
        set32(x, rd, packed);
        return RETIRED;
    }
    default:
        return ILLEGAL;
    }
}

/* ---- XL_SYS int8 tile v2 (custom-2), tariff 2; plus the 0xD002 DRAFT ops ---- */

static struct {
    u32 on, halted;
    u32 m, n, k, rows, cols, kc;
    int8_t a[M_MAX * K_MAX]; /* row r at r*k */
    int8_t b[N_MAX * K_MAX]; /* column c at c*k */
    u32 acc[M_MAX * N_MAX];  /* i32 two's complement, row-major */
} T;

static void zero(void *p, u64 n)
{
    volatile uint8_t *q = p;
    while (n--) *q++ = 0;
}

static void pulse_once(void)
{
    for (u32 i = 0; i < T.m; i++)
        for (u32 j = 0; j < T.n; j++)
            T.acc[i * T.n + j] += (u32)((i32)T.a[i * T.k + T.kc] * (i32)T.b[j * T.k + T.kc]);
    T.kc++;
}

static int tile(u64 *x, u32 w)
{
    u32 f7 = w >> 25, rs1 = (w >> 15) & 31u, d[4];
    int draft = xl_cfg.tariff == TARIFF_DRAFT;
    if (((w >> 12) & 7u) != 0) return ILLEGAL;
    if (draft && T.halted && f7 != 0x41) return ILLEGAL; /* halted: only a fresh cfg_tile */
    switch (f7) {
    case 0x41: { /* cfg_tile: {M | N<<16, K | 32<<16, kind 1 (s8 s8 -> s32), 0} */
        u32 m, n, k;
        if (desc4(reg(x, rs1), d)) return OOB;
        m = d[0] & 0xffffu;
        n = d[0] >> 16;
        k = d[1] & 0xffffu;
        if (!m || m > M_MAX || !n || n > N_MAX || !k || k > K_MAX || (d[1] >> 16) != 32u || d[2] != 1u ||
            d[3] != 0u)
            return ILLEGAL;
        zero(&T, sizeof(T));
        T.m = m;
        T.n = n;
        T.k = k;
        T.on = 1;
        return RETIRED;
    }
    case 0x42: /* load_row_a */
    case 0x43: { /* load_col_b: K int8 elements, desc len == K and width 1 */
        int row = f7 == 0x42;
        int8_t tmp[K_MAX];
        u64 a;
        u32 v, stride;
        if (!T.on || (row ? T.rows >= T.m : T.cols >= T.n)) return ILLEGAL;
        if (desc4(reg(x, rs1), d) || d[1] != T.k || d[3] != 1u) return OOB;
        stride = d[2] ? d[2] : 1u;
        for (u32 i = 0; i < T.k; i++) {
            if (elem(d[0], i, stride, &a) || rd8(a, &v)) return OOB;
            tmp[i] = (int8_t)v;
        }
        int8_t *dst = row ? T.a + T.rows++ * T.k : T.b + T.cols++ * T.k;
        for (u32 i = 0; i < T.k; i++) dst[i] = tmp[i];
        return RETIRED;
    }
    case 0x44: /* pulse_mac: one K slice */
    case 0x4b: /* DRAFT pulse_run: every remaining slice */
        if (f7 == 0x4b && !draft) return ILLEGAL;
        if (!T.on || T.rows != T.m || T.cols != T.n || T.kc >= T.k) return ILLEGAL;
        do {
            pulse_once();
        } while (f7 == 0x4b && T.kc < T.k);
        return RETIRED;
    case 0x46: /* store_slice_c */
    case 0x4a: { /* DRAFT atomic_add_c: C[i] += acc[i] */
        u32 cnt = T.m * T.n, stride, old;
        u64 a;
        if (f7 == 0x4a && !draft) return ILLEGAL;
        if (!T.on || T.kc != T.k) return ILLEGAL;
        if (desc4(reg(x, rs1), d) || d[1] != cnt || d[3] != 4u) return OOB;
        stride = d[2] ? d[2] : 4u;
        for (u32 i = 0; i < cnt; i++) { /* element by element: a fault leaves earlier ones written */
            if (elem(d[0], i, stride, &a)) return OOB;
            if (f7 == 0x4a) {
                if (rd32(a, &old) || wr32(a, old + T.acc[i])) return OOB;
            } else if (wr32(a, T.acc[i])) {
                return OOB;
            }
        }
        return RETIRED;
    }
    case 0x47: /* DRAFT sync_tile: single tile, a counted no-op */
    case 0x48: /* DRAFT zero_tile: acc and k counter reset; staging and dims kept */
    case 0x49: /* DRAFT halt_tile */
        if (!draft || !T.on) return ILLEGAL;
        if (f7 == 0x48) {
            zero(T.acc, sizeof(T.acc));
            T.kc = 0;
        } else if (f7 == 0x49) {
            T.halted = 1;
        }
        return RETIRED;
    default: /* drain_acc (0x45) and everything unallocated */
        return ILLEGAL;
    }
}

long xl_main(u64 *x, u64 mtval)
{
    u32 w = (u32)mtval;
    if ((w & 0x7fu) == 0x0bu) return gfx(x, w);
    if ((w & 0x7fu) == 0x5bu) return xl_cfg.tariff == TARIFF_FLAT ? ILLEGAL : tile(x, w);
    return ILLEGAL;
}
