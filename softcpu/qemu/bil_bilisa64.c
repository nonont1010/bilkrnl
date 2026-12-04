/*
 * DRAFT `bilisa64/draft` C body — C port of bilkrnl-core::bilisa::bilisa64::BilVm64 (RV64IM).
 * See bil_bilisa64.h. Every branch mirrors a line of bilisa64.rs `BilVm64::step`; keep them in
 * lockstep (test_bil_bilisa64.c replays the Rust oracle's corpus).
 */
#include "bil_bilisa64.h"
#include "sha256.h"

#include <stdlib.h>
#include <string.h>

#define OP_LUI 0x37u
#define OP_AUIPC 0x17u
#define OP_JAL 0x6fu
#define OP_JALR 0x67u
#define OP_BRANCH 0x63u
#define OP_LOAD 0x03u
#define OP_STORE 0x23u
#define OP_OP_IMM 0x13u
#define OP_OP_IMM_32 0x1bu
#define OP_OP 0x33u
#define OP_OP_32 0x3bu
#define OP_MISC_MEM 0x0fu
#define OP_SYSTEM 0x73u
#define OP_CUSTOM3 0x7bu

#define F7_WEAKEN 0x01u
#define F7_OUT 0x02u
#define F7_OUT_BUF 0x03u

/* ---- RV64M (funct7 = 1), mirrors bilisa64.rs mext64 / mext32: no traps; x/0 => all ones
 * quotient and dividend remainder; MIN / -1 => MIN quotient, 0 remainder. ---- */

static uint64_t mext64(uint32_t f3, uint64_t a, uint64_t b)
{
    int64_t sa = (int64_t)a, sb = (int64_t)b;
    switch (f3) {
    case 0: return a * b;
    case 1: return (uint64_t)(((__int128)sa * (__int128)sb) >> 64);
    case 2: return (uint64_t)(((__int128)sa * (__int128)(unsigned __int128)b) >> 64);
    case 3: return (uint64_t)(((unsigned __int128)a * (unsigned __int128)b) >> 64);
    case 4:
        if (b == 0) return UINT64_MAX;
        if (a == (1ull << 63) && sb == -1) return a;
        return (uint64_t)(sa / sb);
    case 5: return b == 0 ? UINT64_MAX : a / b;
    case 6:
        if (b == 0) return a;
        if (a == (1ull << 63) && sb == -1) return 0;
        return (uint64_t)(sa % sb);
    default: return b == 0 ? a : a % b;
    }
}

static uint64_t mext32(uint32_t f3, uint32_t a, uint32_t b)
{
    int32_t sa = (int32_t)a, sb = (int32_t)b;
    uint32_t v;
    switch (f3) {
    case 0: v = a * b; break;
    case 4:
        v = b == 0 ? UINT32_MAX : (a == 0x80000000u && sb == -1) ? a : (uint32_t)(sa / sb);
        break;
    case 5: v = b == 0 ? UINT32_MAX : a / b; break;
    case 6:
        v = b == 0 ? a : (a == 0x80000000u && sb == -1) ? 0 : (uint32_t)(sa % sb);
        break;
    default: v = b == 0 ? a : a % b; break;
    }
    return (uint64_t)(int64_t)(int32_t)v;
}

/* ---- immediates (sign-extended to i64, as in Rust sx12 / imm_*) ---- */

static int64_t sx12(uint32_t insn)
{
    return (int64_t)((int32_t)insn >> 20);
}

static int64_t imm_s(uint32_t insn)
{
    return (int64_t)((int32_t)(insn & 0xfe000000u) >> 20) | (int64_t)((insn >> 7) & 0x1fu);
}

static int64_t imm_b(uint32_t insn)
{
    return (int64_t)((int32_t)(insn & 0x80000000u) >> 19) | ((int64_t)((insn >> 7) & 1u) << 11) |
           ((int64_t)((insn >> 25) & 0x3fu) << 5) | ((int64_t)((insn >> 8) & 0xfu) << 1);
}

static int64_t imm_j(uint32_t insn)
{
    return (int64_t)((int32_t)(insn & 0x80000000u) >> 11) | (int64_t)(insn & 0x000ff000u) |
           ((int64_t)((insn >> 20) & 1u) << 11) | ((int64_t)((insn >> 21) & 0x3ffu) << 1);
}

static uint64_t sext32(uint32_t v)
{
    return (uint64_t)(int64_t)(int32_t)v;
}

/* Arithmetic right shift on a signed 64-bit value (defined behaviour independent of the host). */
static uint64_t sra64(uint64_t a, unsigned sh)
{
    uint64_t r = a >> sh;
    if ((a >> 63) != 0 && sh != 0) {
        r |= ~(uint64_t)0 << (64u - sh);
    }
    return r;
}

static uint32_t sra32(uint32_t a, unsigned sh)
{
    uint32_t r = a >> sh;
    if ((a >> 31) != 0 && sh != 0) {
        r |= ~(uint32_t)0 << (32u - sh);
    }
    return r;
}

/* ---- budget (Rust: BudgetAccount) ---- */

static int charge_cycle(BilVm64 *vm)
{
    uint64_t next = vm->account.cycles + 1u;
    if (next == 0) {
        next = UINT64_MAX; /* saturating_add */
    }
    vm->account.cycles = next;
    return next > vm->budget.max_cycles ? -1 : 0;
}

/* charge_out: saturating add; account unchanged on overflow. Returns -1 on overflow. */
static int charge_out(BilVm64 *vm, uint32_t n)
{
    uint64_t sum = (uint64_t)vm->account.out_bytes + n;
    uint32_t next = sum > UINT32_MAX ? UINT32_MAX : (uint32_t)sum;
    if (next > vm->budget.max_out_bytes) {
        return -1;
    }
    vm->account.out_bytes = next;
    return 0;
}

static int out_reserve(BilVm64 *vm, uint32_t extra)
{
    uint64_t need = (uint64_t)vm->out_len + extra;
    uint64_t ncap;
    uint8_t *n;
    if (need <= vm->out_cap) {
        return 0;
    }
    ncap = vm->out_cap ? vm->out_cap : 16u;
    while (ncap < need) {
        ncap *= 2u;
    }
    n = (uint8_t *)realloc(vm->out, (size_t)ncap);
    if (n == NULL) {
        return -1;
    }
    vm->out = n;
    vm->out_cap = (uint32_t)ncap;
    return 0;
}

/* note_addr: page index truncates to u16 (Rust `as u16`), +1 saturating. -1 => over pages. */
static int note_addr(BilVm64 *vm, uint32_t addr)
{
    uint16_t page = (uint16_t)(addr / BIL_PAGE_SIZE);
    uint16_t touched = page == UINT16_MAX ? UINT16_MAX : (uint16_t)(page + 1u);
    if (touched > vm->budget.max_mem_pages) {
        return -1;
    }
    if (touched > vm->account.mem_high_water_pages) {
        vm->account.mem_high_water_pages = touched;
    }
    return 0;
}

/* Rust mem_range: n >= 1. Returns -1 => MemOob, else 0. */
static int mem_range(BilVm64 *vm, uint64_t addr, uint32_t n)
{
    uint64_t last = addr + (n - 1u);
    if (last < addr) {
        return -1; /* checked_add overflow */
    }
    if (last > UINT32_MAX) {
        return -1;
    }
    if (note_addr(vm, (uint32_t)addr) != 0 || note_addr(vm, (uint32_t)last) != 0) {
        return -1;
    }
    if ((uint64_t)addr + n > vm->mem_bytes) {
        return -1;
    }
    return 0;
}

static int load_n(BilVm64 *vm, uint64_t addr, uint32_t n, uint64_t *val)
{
    uint64_t v = 0;
    uint32_t i;
    if (mem_range(vm, addr, n) != 0) {
        return -1;
    }
    for (i = 0; i < n; i++) {
        v |= (uint64_t)vm->mem[addr + i] << (8u * i);
    }
    *val = v;
    return 0;
}

static int store_n(BilVm64 *vm, uint64_t addr, uint32_t n, uint64_t val)
{
    uint32_t i;
    if (mem_range(vm, addr, n) != 0) {
        return -1;
    }
    for (i = 0; i < n; i++) {
        vm->mem[addr + i] = (uint8_t)(val >> (8u * i));
    }
    return 0;
}

static uint64_t reg_read(const BilVm64 *vm, uint32_t r)
{
    return r == 0 ? 0 : vm->x[r];
}

static void reg_write(BilVm64 *vm, uint32_t r, uint64_t val)
{
    if (r != 0) {
        vm->x[r] = val;
    }
}

/* ---- init / free ---- */

int bil_bilisa64_init(BilVm64 *vm, const uint8_t *code, uint32_t code_len, uint64_t entry,
                      BilBudget budget, uint8_t caps)
{
    return bil_bilisa64_init_tariff(vm, code, code_len, entry, budget, caps, BILISA64_TARIFF_FLAT1);
}

int bil_bilisa64_init_tariff(BilVm64 *vm, const uint8_t *code, uint32_t code_len, uint64_t entry,
                             BilBudget budget, uint8_t caps, uint16_t tariff)
{
    uint64_t mem_bytes = (uint64_t)budget.max_mem_pages * BIL_PAGE_SIZE;

    memset(vm, 0, sizeof(*vm));
    if (mem_bytes == 0 || mem_bytes > BIL_MAX_LINEAR_BYTES) {
        return (int)BILISA64_FAULT_MEM_OOB;
    }
    if ((entry >= code_len && code_len != 0) || (entry & 3u) != 0) {
        return (int)BILISA64_FAULT_PC_OOB;
    }
    if (code_len > mem_bytes) {
        return (int)BILISA64_FAULT_MEM_OOB;
    }
    if (!bil_cap_ok(caps)) {
        return -1;
    }
    if (tariff != BILISA64_TARIFF_FLAT1 && tariff != BILISA64_TARIFF_XL_PULSE) {
        return -1;
    }
    vm->mem = (uint8_t *)calloc(1, (size_t)mem_bytes);
    if (vm->mem == NULL) {
        return -1;
    }
    if (code_len > 0 && code != NULL) {
        memcpy(vm->mem, code, code_len);
    }
    bil_sha256(code ? code : (const uint8_t *)"", code_len, vm->code_digest);
    vm->mem_bytes = (uint32_t)mem_bytes;
    vm->code_len = code_len;
    vm->pc = entry;
    vm->caps = caps;
    vm->budget = budget;
    vm->tariff = tariff;
    return 0;
}

void bil_bilisa64_free(BilVm64 *vm)
{
    if (vm == NULL) {
        return;
    }
    free(vm->mem);
    free(vm->out);
    memset(vm, 0, sizeof(*vm));
}


/* ---- XL (custom-0 XL_GFX, custom-2 XL_SYS int8 tile). Rust: bilisa/xl_gfx.rs,
 * bilisa/xl_sys/tile.rs via xl_host::XlHost for BilVm64. Descriptors are u32 arena offsets; a
 * register operand is the full 64-bit value (untruncated); 32-bit results are sign-extended. ---- */

#define OP_CUSTOM0 0x0bu
#define OP_CUSTOM2 0x5bu
#define GFX_DOT4 0x01u
#define GFX_MADD4 0x02u
#define GFX_PACK_RGBA8 0x05u
#define SYS_CFG_TILE 0x41u
#define SYS_LOAD_ROW_A 0x42u
#define SYS_LOAD_COL_B 0x43u
#define SYS_PULSE_MAC 0x44u
#define SYS_STORE_SLICE_C 0x46u
#define F32_CANON_NAN 0x7fc00000u

/* XL op outcome: 0 ok, XL_ILLEGAL (IllegalInsn(word)), XL_OOB (MemOob), XL_BUDGET (surcharge
 * overran max_cycles: BudgetExceeded, pc unchanged). */
#define XL_ILLEGAL 1
#define XL_OOB 2
#define XL_BUDGET 3

static float f32_of(uint32_t bits)
{
    float v;
    memcpy(&v, &bits, sizeof(v));
    return v;
}

static uint32_t f32_canon(float v)
{
    uint32_t bits;
    if (v != v) {
        return F32_CANON_NAN;
    }
    memcpy(&bits, &v, sizeof(bits));
    return bits;
}

/* Rounded f32 product; volatile forbids FMA contraction (Rust never fuses a * b + c). */
static float f32_mul_r(float a, float b)
{
    volatile float p = a * b;
    return p;
}

static int xl_ld32(BilVm64 *vm, uint64_t addr, uint32_t *v)
{
    uint64_t t;
    if (load_n(vm, addr, 4, &t) != 0) {
        return -1;
    }
    *v = (uint32_t)t;
    return 0;
}

/* Four words at d+0..d+12; d is the full 64-bit register. */
static int xl_words(BilVm64 *vm, uint64_t d, uint32_t w[4])
{
    unsigned i;
    for (i = 0; i < 4; i++) {
        uint64_t a = d + 4u * i;
        if (a < d || xl_ld32(vm, a, &w[i]) != 0) {
            return -1;
        }
    }
    return 0;
}

/* base + i * stride, checked in u32. */
static int xl_elem(uint32_t base, uint32_t i, uint32_t stride, uint32_t *out)
{
    uint64_t off = (uint64_t)i * stride, a;
    if (off > UINT32_MAX) {
        return -1;
    }
    a = (uint64_t)base + off;
    if (a > UINT32_MAX) {
        return -1;
    }
    *out = (uint32_t)a;
    return 0;
}

typedef struct {
    uint32_t base, stride;
} Gfx64Desc;

static int gfx_desc(BilVm64 *vm, uint64_t addr, Gfx64Desc *d)
{
    uint32_t w[4];
    if (xl_words(vm, addr, w) != 0 || w[1] < 4u || w[3] != 4u) {
        return -1;
    }
    d->base = w[0];
    d->stride = w[2] == 0 ? 4u : w[2];
    return 0;
}

static int gfx_lane(BilVm64 *vm, const Gfx64Desc *d, uint32_t lane, float *v)
{
    uint32_t a, bits;
    if (xl_elem(d->base, lane, d->stride, &a) != 0 || xl_ld32(vm, a, &bits) != 0) {
        return -1;
    }
    *v = f32_of(bits);
    return 0;
}

static int exec_gfx(BilVm64 *vm, uint32_t insn)
{
    uint32_t rd = (insn >> 7) & 0x1fu, rs1 = (insn >> 15) & 0x1fu, rs2 = (insn >> 20) & 0x1fu;
    Gfx64Desc a, b, d;
    uint32_t lane;
    if (((insn >> 12) & 7u) != 0) {
        return XL_ILLEGAL;
    }
    switch (insn >> 25) {
    case GFX_DOT4: {
        float sum = 0.0f, x, y;
        if (gfx_desc(vm, reg_read(vm, rs1), &a) != 0 || gfx_desc(vm, reg_read(vm, rs2), &b) != 0) {
            return XL_OOB;
        }
        for (lane = 0; lane < 4; lane++) {
            if (gfx_lane(vm, &a, lane, &x) != 0 || gfx_lane(vm, &b, lane, &y) != 0) {
                return XL_OOB;
            }
            sum += f32_mul_r(x, y);
        }
        reg_write(vm, rd, sext32(f32_canon(sum)));
        return 0;
    }
    case GFX_MADD4: {
        uint64_t dest = reg_read(vm, rd); /* read before the sources, loaded after them */
        uint32_t at[4], cbits;
        float r[4], x, y;
        if (gfx_desc(vm, reg_read(vm, rs1), &a) != 0 || gfx_desc(vm, reg_read(vm, rs2), &b) != 0 ||
            gfx_desc(vm, dest, &d) != 0) {
            return XL_OOB;
        }
        for (lane = 0; lane < 4; lane++) {
            if (xl_elem(d.base, lane, d.stride, &at[lane]) != 0 || xl_ld32(vm, at[lane], &cbits) != 0 ||
                gfx_lane(vm, &a, lane, &x) != 0 || gfx_lane(vm, &b, lane, &y) != 0) {
                return XL_OOB;
            }
            r[lane] = f32_mul_r(x, y) + f32_of(cbits);
        }
        for (lane = 0; lane < 4; lane++) {
            if (store_n(vm, at[lane], 4, f32_canon(r[lane])) != 0) {
                return XL_OOB;
            }
        }
        return 0;
    }
    case GFX_PACK_RGBA8: {
        uint32_t packed = 0, byte;
        float v;
        if (gfx_desc(vm, reg_read(vm, rs1), &a) != 0) {
            return XL_OOB;
        }
        for (lane = 0; lane < 4; lane++) {
            if (gfx_lane(vm, &a, lane, &v) != 0) {
                return XL_OOB;
            }
            if (v != v) {
                byte = 0; /* Rust: NaN.clamp() is NaN, NaN as u32 == 0 */
            } else {
                v = v < 0.0f ? 0.0f : v > 1.0f ? 1.0f : v;
                byte = (uint32_t)(v * 255.0f + 0.5f);
            }
            packed |= byte << (8u * lane);
        }
        reg_write(vm, rd, sext32(packed));
        return 0;
    }
    default:
        return XL_ILLEGAL;
    }
}

static uint64_t ceil_div(uint64_t a, uint64_t b)
{
    return (a + b - 1u) / b;
}

/* Rust BudgetAccount::charge_cycles: saturating add, always recorded; over max => BudgetExceeded. */
static int xl_surcharge(BilVm64 *vm, uint64_t extra)
{
    uint64_t next;
    if (extra == 0) {
        return 0;
    }
    next = vm->account.cycles + extra;
    if (next < extra) {
        next = UINT64_MAX;
    }
    vm->account.cycles = next;
    return next > vm->budget.max_cycles ? XL_BUDGET : 0;
}

/* Order per op: preconditions -> surcharge -> descriptor read / validation -> element access ->
 * commit (Rust tile.rs). */
static int exec_tile(BilVm64 *vm, uint32_t insn)
{
    uint32_t rs1 = (insn >> 15) & 0x1fu, w[4], i, stride, count, a;
    uint64_t v;
    if (((insn >> 12) & 7u) != 0) {
        return XL_ILLEGAL;
    }
    switch (insn >> 25) {
    case SYS_CFG_TILE: {
        uint32_t m, n, k;
        if (xl_words(vm, reg_read(vm, rs1), w) != 0) {
            return XL_OOB;
        }
        m = w[0] & 0xffffu;
        n = w[0] >> 16;
        k = w[1] & 0xffffu;
        if (m < 1 || m > BILISA64_TILE_M_MAX || n < 1 || n > BILISA64_TILE_N_MAX || k < 1 ||
            k > BILISA64_TILE_K_MAX || (w[1] >> 16) != 32u || w[2] != 1u || w[3] != 0u) {
            return XL_ILLEGAL;
        }
        memset(vm->t_a, 0, sizeof(vm->t_a));
        memset(vm->t_b, 0, sizeof(vm->t_b));
        memset(vm->t_acc, 0, sizeof(vm->t_acc));
        vm->t_m = (uint16_t)m;
        vm->t_n = (uint16_t)n;
        vm->t_k = (uint16_t)k;
        vm->t_rows = vm->t_cols = vm->t_kctr = 0;
        vm->t_cfg = 1;
        return 0;
    }
    case SYS_LOAD_ROW_A:
    case SYS_LOAD_COL_B: {
        int row = (insn >> 25) == SYS_LOAD_ROW_A;
        int8_t tmp[BILISA64_TILE_K_MAX];
        uint32_t k = vm->t_k;
        if (!vm->t_cfg || (row ? vm->t_rows >= vm->t_m : vm->t_cols >= vm->t_n)) {
            return XL_ILLEGAL;
        }
        if (xl_surcharge(vm, ceil_div(k, 4)) != 0) {
            return XL_BUDGET;
        }
        if (xl_words(vm, reg_read(vm, rs1), w) != 0 || w[1] != k || w[3] != 1u) {
            return XL_OOB;
        }
        stride = w[2] == 0 ? 1u : w[2];
        for (i = 0; i < k; i++) {
            if (xl_elem(w[0], i, stride, &a) != 0 || load_n(vm, a, 1, &v) != 0) {
                return XL_OOB;
            }
            tmp[i] = (int8_t)(uint8_t)v;
        }
        if (row) {
            memcpy(vm->t_a + (size_t)vm->t_rows * k, tmp, k);
            vm->t_rows++;
        } else {
            memcpy(vm->t_b + (size_t)vm->t_cols * k, tmp, k);
            vm->t_cols++;
        }
        return 0;
    }
    case SYS_PULSE_MAC: {
        uint32_t mi, ni, k = vm->t_k, kk = vm->t_kctr;
        if (!vm->t_cfg || vm->t_rows != vm->t_m || vm->t_cols != vm->t_n || vm->t_kctr >= vm->t_k) {
            return XL_ILLEGAL;
        }
        if (xl_surcharge(vm, ceil_div((uint64_t)vm->t_m * vm->t_n, 16)) != 0) {
            return XL_BUDGET;
        }
        for (mi = 0; mi < vm->t_m; mi++) {
            for (ni = 0; ni < vm->t_n; ni++) {
                uint32_t *acc = (uint32_t *)&vm->t_acc[mi * vm->t_n + ni];
                *acc += (uint32_t)((int32_t)vm->t_a[mi * k + kk] * (int32_t)vm->t_b[ni * k + kk]);
            }
        }
        vm->t_kctr++;
        return 0;
    }
    case SYS_STORE_SLICE_C:
        if (!vm->t_cfg || vm->t_kctr != vm->t_k) {
            return XL_ILLEGAL;
        }
        count = (uint32_t)vm->t_m * vm->t_n;
        if (xl_surcharge(vm, ceil_div(count, 4)) != 0) {
            return XL_BUDGET;
        }
        if (xl_words(vm, reg_read(vm, rs1), w) != 0 || w[1] != count || w[3] != 4u) {
            return XL_OOB;
        }
        stride = w[2] == 0 ? 4u : w[2];
        for (i = 0; i < count; i++) {
            if (xl_elem(w[0], i, stride, &a) != 0 ||
                store_n(vm, a, 4, (uint32_t)vm->t_acc[i]) != 0) {
                return XL_OOB;
            }
        }
        return 0;
    default:
        return XL_ILLEGAL; /* drain_acc, 0xD002 draft ops, unallocated */
    }
}

/* ---- step ---- */

static int fault(BilVm64Result *res, uint16_t kind, uint32_t payload)
{
    res->exit_kind = BIL_EXIT_FAULT;
    res->fault_kind = kind;
    res->fault_payload = payload;
    return BIL_STEP_FAULT;
}

#define FAULT(kind) return fault(res, (kind), 0)
#define ILLEGAL() return fault(res, BILISA64_FAULT_ILLEGAL_INSN, insn)

/* custom-3 Crucible control (Rust BilVm64::exec_custom3). 0 = continue, else a step code. */
static int exec_custom3(BilVm64 *vm, BilVm64Result *res, uint32_t insn)
{
    uint32_t rd = (insn >> 7) & 0x1fu;
    uint32_t f3 = (insn >> 12) & 7u;
    uint32_t rs1 = (insn >> 15) & 0x1fu;
    uint32_t rs2 = (insn >> 20) & 0x1fu;

    if (f3 != 0 || rd != 0) {
        ILLEGAL();
    }
    switch (insn >> 25) {
    case F7_WEAKEN:
        if (rs1 != 0) {
            ILLEGAL();
        }
        /* Cap byte in the rs2 slot; unknown cap or strengthen => MissingCap. */
        if (!bil_cap_ok((uint8_t)rs2) || (uint8_t)rs2 > vm->caps) {
            FAULT(BILISA64_FAULT_MISSING_CAP);
        }
        vm->caps = (uint8_t)rs2;
        break;
    case F7_OUT:
        if (rs2 != 0) {
            ILLEGAL();
        }
        if (vm->caps < BIL_CAP_IO_OUT_BOUNDED) {
            FAULT(BILISA64_FAULT_MISSING_CAP);
        }
        if (charge_out(vm, 1) != 0 || out_reserve(vm, 1) != 0) {
            FAULT(BILISA64_FAULT_OUT_OVERFLOW);
        }
        vm->out[vm->out_len++] = (uint8_t)reg_read(vm, rs1);
        break;
    case F7_OUT_BUF: {
        uint64_t ptr, len;
        if (vm->caps < BIL_CAP_IO_OUT_BOUNDED) {
            FAULT(BILISA64_FAULT_MISSING_CAP);
        }
        ptr = reg_read(vm, rs1);
        len = reg_read(vm, rs2);
        if (len != 0) {
            /* 64-bit len no u32 budget can admit; then charge first (overflow wins over OOB),
             * bounds, copy: all-or-nothing. */
            if (len > UINT32_MAX || charge_out(vm, (uint32_t)len) != 0) {
                FAULT(BILISA64_FAULT_OUT_OVERFLOW);
            }
            if (mem_range(vm, ptr, (uint32_t)len) != 0) {
                FAULT(BILISA64_FAULT_MEM_OOB);
            }
            if (out_reserve(vm, (uint32_t)len) != 0) {
                FAULT(BILISA64_FAULT_OUT_OVERFLOW);
            }
            memcpy(vm->out + vm->out_len, vm->mem + ptr, (size_t)len);
            vm->out_len += (uint32_t)len;
        }
        break;
    }
    default:
        ILLEGAL();
    }
    return 0;
}

int bil_bilisa64_step(BilVm64 *vm, BilVm64Result *res)
{
    uint64_t pc, next, npc, a, b, v = 0, addr;
    int64_t imm;
    uint32_t insn, rd, rs1, rs2, f3, f7;

    if (charge_cycle(vm) != 0) {
        res->exit_kind = BIL_EXIT_BUDGET_EXCEEDED;
        return BIL_STEP_EXIT;
    }
    if (vm->caps < BIL_CAP_COMPUTE) {
        FAULT(BILISA64_FAULT_MISSING_CAP);
    }
    pc = vm->pc;
    /* fetch: 4-byte aligned, inside the arena */
    if ((pc & 3u) != 0 || pc > (uint64_t)vm->mem_bytes - 4u || vm->mem_bytes < 4u) {
        FAULT(BILISA64_FAULT_PC_OOB);
    }
    insn = (uint32_t)vm->mem[pc] | ((uint32_t)vm->mem[pc + 1] << 8) |
           ((uint32_t)vm->mem[pc + 2] << 16) | ((uint32_t)vm->mem[pc + 3] << 24);
    rd = (insn >> 7) & 0x1fu;
    f3 = (insn >> 12) & 7u;
    rs1 = (insn >> 15) & 0x1fu;
    rs2 = (insn >> 20) & 0x1fu;
    f7 = insn >> 25;
    next = pc + 4u;
    a = reg_read(vm, rs1);
    b = reg_read(vm, rs2);
    imm = sx12(insn);
    npc = next;

    switch (insn & 0x7fu) {
    case OP_LUI:
        reg_write(vm, rd, sext32(insn & 0xfffff000u));
        break;
    case OP_AUIPC:
        reg_write(vm, rd, pc + sext32(insn & 0xfffff000u));
        break;
    case OP_JAL:
        reg_write(vm, rd, next);
        npc = pc + (uint64_t)imm_j(insn);
        break;
    case OP_JALR:
        if (f3 != 0) {
            ILLEGAL();
        }
        npc = (a + (uint64_t)imm) & ~(uint64_t)1;
        reg_write(vm, rd, next);
        break;
    case OP_BRANCH: {
        int t = 0;
        switch (f3) {
        case 0: t = a == b; break;
        case 1: t = a != b; break;
        case 4: t = (int64_t)a < (int64_t)b; break;
        case 5: t = (int64_t)a >= (int64_t)b; break;
        case 6: t = a < b; break;
        case 7: t = a >= b; break;
        default: ILLEGAL();
        }
        if (t) {
            npc = pc + (uint64_t)imm_b(insn);
        }
        break;
    }
    case OP_LOAD:
        addr = a + (uint64_t)imm;
        switch (f3) {
        case 0:
            if (load_n(vm, addr, 1, &v) != 0) FAULT(BILISA64_FAULT_MEM_OOB);
            v = (uint64_t)(int64_t)(int8_t)(uint8_t)v;
            break;
        case 1:
            if (load_n(vm, addr, 2, &v) != 0) FAULT(BILISA64_FAULT_MEM_OOB);
            v = (uint64_t)(int64_t)(int16_t)(uint16_t)v;
            break;
        case 2:
            if (load_n(vm, addr, 4, &v) != 0) FAULT(BILISA64_FAULT_MEM_OOB);
            v = sext32((uint32_t)v);
            break;
        case 3:
            if (load_n(vm, addr, 8, &v) != 0) FAULT(BILISA64_FAULT_MEM_OOB);
            break;
        case 4:
            if (load_n(vm, addr, 1, &v) != 0) FAULT(BILISA64_FAULT_MEM_OOB);
            break;
        case 5:
            if (load_n(vm, addr, 2, &v) != 0) FAULT(BILISA64_FAULT_MEM_OOB);
            break;
        case 6:
            if (load_n(vm, addr, 4, &v) != 0) FAULT(BILISA64_FAULT_MEM_OOB);
            break;
        default:
            ILLEGAL();
        }
        reg_write(vm, rd, v);
        break;
    case OP_STORE:
        if (f3 > 3) {
            ILLEGAL();
        }
        addr = a + (uint64_t)imm_s(insn);
        if (store_n(vm, addr, 1u << f3, b) != 0) {
            FAULT(BILISA64_FAULT_MEM_OOB);
        }
        break;
    case OP_OP_IMM: {
        unsigned sh = (insn >> 20) & 0x3fu; /* 6-bit shamt (RV32: 5-bit) */
        uint32_t hi = insn >> 26;
        switch (f3) {
        case 0: v = a + (uint64_t)imm; break;
        case 2: v = (int64_t)a < imm; break;
        case 3: v = a < (uint64_t)imm; break;
        case 4: v = a ^ (uint64_t)imm; break;
        case 6: v = a | (uint64_t)imm; break;
        case 7: v = a & (uint64_t)imm; break;
        case 1:
            if (hi != 0) ILLEGAL();
            v = a << sh;
            break;
        case 5:
            if (hi == 0) {
                v = a >> sh;
            } else if (hi == 0x10) {
                v = sra64(a, sh);
            } else {
                ILLEGAL();
            }
            break;
        }
        reg_write(vm, rd, v);
        break;
    }
    case OP_OP_IMM_32: {
        unsigned sh = (insn >> 20) & 0x1fu;
        uint32_t a32 = (uint32_t)a;
        switch (f3) {
        case 0: v = sext32(a32 + (uint32_t)imm); break;
        case 1:
            if (f7 != 0) ILLEGAL();
            v = sext32(a32 << sh);
            break;
        case 5:
            if (f7 == 0) {
                v = sext32(a32 >> sh);
            } else if (f7 == 0x20) {
                v = sext32(sra32(a32, sh));
            } else {
                ILLEGAL();
            }
            break;
        default:
            ILLEGAL();
        }
        reg_write(vm, rd, v);
        break;
    }
    case OP_OP: {
        unsigned sh = (unsigned)(b & 0x3fu);
        if (f7 == 0) {
            switch (f3) {
            case 0: v = a + b; break;
            case 1: v = a << sh; break;
            case 2: v = (int64_t)a < (int64_t)b; break;
            case 3: v = a < b; break;
            case 4: v = a ^ b; break;
            case 5: v = a >> sh; break;
            case 6: v = a | b; break;
            default: v = a & b; break;
            }
        } else if (f7 == 0x20 && f3 == 0) {
            v = a - b;
        } else if (f7 == 0x20 && f3 == 5) {
            v = sra64(a, sh);
        } else if (f7 == 1) {
            v = mext64(f3, a, b);
        } else {
            ILLEGAL();
        }
        reg_write(vm, rd, v);
        break;
    }
    case OP_OP_32: {
        uint32_t a32 = (uint32_t)a, b32 = (uint32_t)b;
        unsigned sh = b32 & 0x1fu;
        if (f7 == 0 && f3 == 0) {
            v = sext32(a32 + b32);
        } else if (f7 == 0x20 && f3 == 0) {
            v = sext32(a32 - b32);
        } else if (f7 == 0 && f3 == 1) {
            v = sext32(a32 << sh);
        } else if (f7 == 0 && f3 == 5) {
            v = sext32(a32 >> sh);
        } else if (f7 == 0x20 && f3 == 5) {
            v = sext32(sra32(a32, sh));
        } else if (f7 == 1 && (f3 == 0 || f3 >= 4)) {
            v = mext32(f3, a32, b32);
        } else {
            ILLEGAL();
        }
        reg_write(vm, rd, v);
        break;
    }
    case OP_MISC_MEM:
        if (f3 != 0 || (insn >> 28) != 0 || insn == 0x0100000fu) {
            ILLEGAL();
        }
        break;
    case OP_SYSTEM:
        if (f3 != 0) {
            ILLEGAL();
        }
        if (insn == 0x00000073u) {
            FAULT(BILISA64_FAULT_ENV_CALL);
        }
        if (insn == 0x00100073u) {
            res->exit_kind = BIL_EXIT_HALT;
            return BIL_STEP_EXIT; /* EBREAK does not advance pc */
        }
        ILLEGAL();
        break;
    case OP_CUSTOM3: {
        int rc = exec_custom3(vm, res, insn);
        if (rc != 0) {
            return rc;
        }
        break;
    }
    case OP_CUSTOM0:
    case OP_CUSTOM2: {
        int rc;
        if ((insn & 0x7fu) == OP_CUSTOM2 && vm->tariff != BILISA64_TARIFF_XL_PULSE) {
            ILLEGAL();
        }
        rc = (insn & 0x7fu) == OP_CUSTOM0 ? exec_gfx(vm, insn) : exec_tile(vm, insn);
        if (rc == XL_ILLEGAL) {
            ILLEGAL();
        }
        if (rc == XL_OOB) {
            FAULT(BILISA64_FAULT_MEM_OOB);
        }
        if (rc == XL_BUDGET) {
            res->exit_kind = BIL_EXIT_BUDGET_EXCEEDED;
            return BIL_STEP_EXIT;
        }
        break;
    }
    default:
        /* custom-1 (unallocated) and everything undefined: IllegalInsn(word). */
        ILLEGAL();
    }
    vm->pc = npc;
    return BIL_STEP_CONTINUE;
}

/* ---- run / digests ---- */

void bil_bilisa64_run(BilVm64 *vm, BilVm64Result *result)
{
    BilVm64Result r;
    memset(&r, 0, sizeof(r));
    while (bil_bilisa64_step(vm, &r) == BIL_STEP_CONTINUE) {
    }
    r.cycles = vm->account.cycles;
    r.mem_high_water = vm->account.mem_high_water_pages;
    r.caps_at_exit = vm->caps;
    memcpy(r.code_digest, vm->code_digest, 32);
    r.out = vm->out;
    r.out_len = vm->out_len;
    r.tariff_id = vm->tariff;
    bil_sha256(vm->out ? vm->out : (const uint8_t *)"", vm->out_len, r.out_digest);
    *result = r;
}

static void put_le(uint8_t *dst, uint64_t v, unsigned n)
{
    unsigned i;
    for (i = 0; i < n; i++) {
        dst[i] = (uint8_t)(v >> (8u * i));
    }
}

void bil_bilisa64_state_digest(const BilVm64 *vm, uint8_t out[32])
{
    uint8_t regs[32 * 8 + 8];
    uint8_t mem_digest[32];
    BilSha256 ctx;
    unsigned i;

    for (i = 0; i < 32; i++) {
        put_le(regs + i * 8, vm->x[i], 8);
    }
    put_le(regs + 32 * 8, vm->pc, 8);
    bil_sha256(vm->mem, vm->mem_bytes, mem_digest);
    bil_sha256_init(&ctx);
    bil_sha256_update(&ctx, regs, sizeof(regs));
    bil_sha256_update(&ctx, mem_digest, 32);
    bil_sha256_final(&ctx, out);
}

void bil_bilisa64_artifact_digest(const BilVm64Result *result, uint8_t out[32])
{
    /* "BKART64D" || isa_id u32 || isa_version u16 || xlen u16 || tariff_id u16 || fault_kind u16
     * || exit_tag u8 || cycles u64 || out_len u32 || out || code_digest || out_digest */
    static const uint8_t magic[8] = { 'B', 'K', 'A', 'R', 'T', '6', '4', 'D' };
    uint8_t hdr[BKART64D_HEADER_LEN];
    BilSha256 ctx;

    memcpy(hdr, magic, 8);
    put_le(hdr + 8, BILISA64_ID, 4);
    put_le(hdr + 12, BILISA64_VERSION_DRAFT, 2);
    put_le(hdr + 14, BILISA64_XLEN, 2);
    put_le(hdr + 16, result->tariff_id ? result->tariff_id : BILISA64_TARIFF_FLAT1, 2);
    put_le(hdr + 18, result->exit_kind == BIL_EXIT_FAULT ? result->fault_kind : 0u, 2);
    hdr[20] = (uint8_t)result->exit_kind;
    put_le(hdr + 21, result->cycles, 8);
    put_le(hdr + 29, result->out_len, 4);

    bil_sha256_init(&ctx);
    bil_sha256_update(&ctx, hdr, sizeof(hdr));
    if (result->out_len > 0 && result->out != NULL) {
        bil_sha256_update(&ctx, result->out, result->out_len);
    }
    bil_sha256_update(&ctx, result->code_digest, 32);
    bil_sha256_update(&ctx, result->out_digest, 32);
    bil_sha256_final(&ctx, out);
}
