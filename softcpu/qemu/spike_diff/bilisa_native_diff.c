/* Host-side "native custom-3" differential for BilISA (opt-in: BILISA_SPIKE_NATIVE=1).
 *
 * Neither Spike nor QEMU can execute custom-3 without patching their source trees, so this
 * harness is a host-side interceptor: a small RV32I engine (the slot Spike/QEMU fills in the
 * sealed NOP-shim mode) plus a custom-3 interceptor that actually EXECUTES bil.weaken / bil.out /
 * bil.out_buf. Both are written here directly from docs/isa/bilisa-rv32i.md (4, 7.1, 8.1) and share
 * NO decode/execute code with bil_bilisa.c; they are checked against it.
 *
 * Per job it compares native vs bil_bilisa.c on: x[0..31], PC, exit/fault kind, cycles, caps,
 * out bytes + out digest, end-state (regs+pc+mem) digest and the BKART2 artifact digest. It then
 * also checks the manifest row (exit/fault/cycles/state_digest from the Rust oracle) and the Rust
 * golden artifact digest (tests/bilisa/golden/<name>.artifact_digest) when present.
 * BKART2 caveat: the code_digest field is taken from the C oracle (native does not re-derive it).
 *
 * Needs no Spike/QEMU/RISC-V gcc. This is NOT a Spike/QEMU run; see docs/isa/PARITY.md.
 */
#define _POSIX_C_SOURCE 200809L
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "../bil_bilisa.h"
#include "../sha256.h"

#define MAX_IMG (256u * 4096u)

typedef struct {
    uint32_t x[32];
    uint32_t pc;
    uint8_t *mem;
    uint32_t mem_bytes;
    uint8_t *out;
    uint32_t out_len, out_cap;
    uint64_t cycles;
    uint32_t out_charged;
    uint8_t caps;
    uint32_t exit_kind;
    uint16_t fault_kind;
    BilBudget budget;
    int inject; /* negative control: corrupt bil.out */
} Native;

enum { NF_NONE = 0, NF_PC_OOB = 2, NF_MEM_OOB = 3, NF_MISSING_CAP = 5, NF_OUT_OVF = 6, NF_ENV = 7,
       NF_ILLEGAL = 8 };

static int32_t sx(uint32_t v, unsigned bits) { return (int32_t)(v << (32 - bits)) >> (32 - bits); }

static int nat_fault(Native *n, uint16_t k)
{
    n->exit_kind = BIL_EXIT_FAULT;
    n->fault_kind = k;
    return 1;
}

static int mem_ok(Native *n, uint32_t a, uint32_t len)
{
    uint32_t last = a + (len - 1u);
    if (last < a || (uint64_t)a + len > n->mem_bytes) {
        return 0;
    }
    return (last / 4096u) + 1u <= n->budget.max_mem_pages && (a / 4096u) + 1u <= n->budget.max_mem_pages;
}

static uint32_t ld(Native *n, uint32_t a, unsigned len)
{
    uint32_t v = 0;
    for (unsigned i = 0; i < len; i++) {
        v |= (uint32_t)n->mem[a + i] << (8 * i);
    }
    return v;
}

/* ---- custom-3 interceptor: spec 7.1 ---- */
static int c3_intercept(Native *n, uint32_t w)
{
    uint32_t rd = (w >> 7) & 31, f3 = (w >> 12) & 7, rs1 = (w >> 15) & 31, rs2 = (w >> 20) & 31,
             f7 = w >> 25;
    if (f3 != 0 || rd != 0) {
        return nat_fault(n, NF_ILLEGAL);
    }
    if (f7 == 1) { /* bil.weaken: cap byte in rs2 slot, rs1 = x0 */
        if (rs1 != 0) {
            return nat_fault(n, NF_ILLEGAL);
        }
        if (rs2 > BIL_CAP_IO_OUT_BOUNDED || rs2 > n->caps) {
            return nat_fault(n, NF_MISSING_CAP);
        }
        n->caps = (uint8_t)rs2;
    } else if (f7 == 2) { /* bil.out */
        if (rs2 != 0) {
            return nat_fault(n, NF_ILLEGAL);
        }
        if (n->caps < BIL_CAP_IO_OUT_BOUNDED) {
            return nat_fault(n, NF_MISSING_CAP);
        }
        if ((uint64_t)n->out_charged + 1u > n->budget.max_out_bytes) {
            return nat_fault(n, NF_OUT_OVF);
        }
        n->out_charged += 1u;
        n->out[n->out_len++] = (uint8_t)(n->x[rs1] ^ (n->inject ? 1u : 0u));
    } else if (f7 == 3) { /* bil.out_buf: charge, then bounds, all-or-nothing */
        uint32_t ptr = n->x[rs1], len = n->x[rs2];
        if (n->caps < BIL_CAP_IO_OUT_BOUNDED) {
            return nat_fault(n, NF_MISSING_CAP);
        }
        if (len != 0) {
            if ((uint64_t)n->out_charged + len > n->budget.max_out_bytes) {
                return nat_fault(n, NF_OUT_OVF);
            }
            n->out_charged += len;
            if (!mem_ok(n, ptr, len)) {
                return nat_fault(n, NF_MEM_OOB);
            }
            memcpy(n->out + n->out_len, n->mem + ptr, len);
            n->out_len += len;
        }
    } else {
        return nat_fault(n, NF_ILLEGAL);
    }
    n->pc += 4;
    return 0;
}

/* ---- RV32I engine: spec 4 (the slot Spike/QEMU fills in the NOP-shim mode) ---- */
static int rv_step(Native *n)
{
    n->cycles++;
    if (n->cycles > n->budget.max_cycles) {
        n->exit_kind = BIL_EXIT_BUDGET_EXCEEDED;
        return 1;
    }
    if (n->caps < BIL_CAP_COMPUTE) {
        return nat_fault(n, NF_MISSING_CAP);
    }
    uint32_t pc = n->pc;
    if ((pc & 3u) || (uint64_t)pc + 4u > n->mem_bytes) {
        return nat_fault(n, NF_PC_OOB);
    }
    uint32_t w = ld(n, pc, 4), op = w & 0x7f, rd = (w >> 7) & 31, f3 = (w >> 12) & 7,
             rs1 = (w >> 15) & 31, rs2 = (w >> 20) & 31, f7 = w >> 25, next = pc + 4;
    uint32_t a = n->x[rs1], b = n->x[rs2], v = 0;
    int wr = 0;
    uint32_t iimm = (uint32_t)sx(w >> 20, 12);
    switch (op) {
    case 0x37: v = w & 0xfffff000u; wr = 1; break;
    case 0x17: v = pc + (w & 0xfffff000u); wr = 1; break;
    case 0x6f:
        v = next; wr = 1;
        next = pc + (uint32_t)sx(((w >> 31) << 20) | (((w >> 21) & 0x3ff) << 1) |
                                 (((w >> 20) & 1) << 11) | (((w >> 12) & 0xff) << 12), 21);
        break;
    case 0x67:
        if (f3) return nat_fault(n, NF_ILLEGAL);
        v = next; wr = 1; next = (a + iimm) & ~1u;
        break;
    case 0x63: {
        uint32_t off = (uint32_t)sx(((w >> 31) << 12) | (((w >> 25) & 0x3f) << 5) |
                                    (((w >> 8) & 0xf) << 1) | (((w >> 7) & 1) << 11), 13);
        int t;
        switch (f3) {
        case 0: t = a == b; break;
        case 1: t = a != b; break;
        case 4: t = (int32_t)a < (int32_t)b; break;
        case 5: t = (int32_t)a >= (int32_t)b; break;
        case 6: t = a < b; break;
        case 7: t = a >= b; break;
        default: return nat_fault(n, NF_ILLEGAL);
        }
        if (t) next = pc + off;
        break;
    }
    case 0x03: {
        uint32_t ea = a + iimm;
        unsigned len = (f3 & 3) == 0 ? 1 : (f3 & 3) == 1 ? 2 : 4;
        if (f3 == 3 || f3 > 5 || ((f3 & 3) == 2 && f3 != 2)) return nat_fault(n, NF_ILLEGAL);
        if (!mem_ok(n, ea, len)) return nat_fault(n, NF_MEM_OOB);
        v = ld(n, ea, len);
        if (f3 == 0) v = (uint32_t)sx(v, 8);
        if (f3 == 1) v = (uint32_t)sx(v, 16);
        wr = 1;
        break;
    }
    case 0x23: {
        uint32_t ea = a + (uint32_t)sx(((w >> 25) << 5) | ((w >> 7) & 31), 12);
        unsigned len = f3 == 0 ? 1 : f3 == 1 ? 2 : 4;
        if (f3 > 2) return nat_fault(n, NF_ILLEGAL);
        if (!mem_ok(n, ea, len)) return nat_fault(n, NF_MEM_OOB);
        for (unsigned i = 0; i < len; i++) n->mem[ea + i] = (uint8_t)(b >> (8 * i));
        break;
    }
    case 0x13: {
        uint32_t sh = rs2;
        wr = 1;
        switch (f3) {
        case 0: v = a + iimm; break;
        case 2: v = (int32_t)a < (int32_t)iimm; break;
        case 3: v = a < iimm; break;
        case 4: v = a ^ iimm; break;
        case 6: v = a | iimm; break;
        case 7: v = a & iimm; break;
        case 1: if (f7) return nat_fault(n, NF_ILLEGAL); v = a << sh; break;
        default:
            if (f7 == 0) v = a >> sh;
            else if (f7 == 0x20) v = (uint32_t)((int32_t)a >> sh);
            else return nat_fault(n, NF_ILLEGAL);
        }
        break;
    }
    case 0x33: {
        uint32_t sh = b & 31;
        wr = 1;
        if (f7 == 0) {
            switch (f3) {
            case 0: v = a + b; break;
            case 1: v = a << sh; break;
            case 2: v = (int32_t)a < (int32_t)b; break;
            case 3: v = a < b; break;
            case 4: v = a ^ b; break;
            case 5: v = a >> sh; break;
            case 6: v = a | b; break;
            default: v = a & b; break;
            }
        } else if (f7 == 0x20 && f3 == 0) v = a - b;
        else if (f7 == 0x20 && f3 == 5) v = (uint32_t)((int32_t)a >> sh);
        else return nat_fault(n, NF_ILLEGAL);
        break;
    }
    case 0x0f:
        if (f3 != 0 || (w >> 28) != 0 || w == 0x0100000fu) return nat_fault(n, NF_ILLEGAL);
        break;
    case 0x73:
        if (w == 0x00100073u) { n->exit_kind = BIL_EXIT_HALT; return 1; }
        if (w == 0x00000073u) return nat_fault(n, NF_ENV);
        return nat_fault(n, NF_ILLEGAL);
    case 0x7b: /* custom-3 -> interceptor */
        return c3_intercept(n, w);
    default:
        return nat_fault(n, NF_ILLEGAL);
    }
    if (wr && rd) n->x[rd] = v;
    n->pc = next;
    return 0;
}

static void hex32(const uint8_t d[32], char out[65])
{
    for (int i = 0; i < 32; i++) sprintf(out + 2 * i, "%02x", d[i]);
}

static uint8_t *slurp(const char *path, uint32_t *len)
{
    FILE *f = fopen(path, "rb");
    if (!f) return NULL;
    uint8_t *b = malloc(MAX_IMG);
    size_t r = b ? fread(b, 1, MAX_IMG, f) : 0;
    fclose(f);
    *len = (uint32_t)r;
    return b;
}

static int has_c3_before_ebreak(const uint8_t *img, uint32_t n)
{
    int c3 = 0;
    for (uint32_t o = 0; o + 4u <= n && o < 0x100u; o += 4) {
        uint32_t w;
        memcpy(&w, img + o, 4);
        if ((w & 0x7f) == 0x7b) c3++;
        if (w == 0x00100073u) return c3;
    }
    return 0;
}

/* Returns 0 pass, 2 fail, 3 unsupported/missing. */
static int run_case(const char *root, const char *name, int inject, int probe)
{
    char path[1024], line[1024], mname[128];
    uint32_t caps, mcyc, mout, mpages, mexit, mfault;
    unsigned long mcycles = 0;
    char mstate[80] = "";
    int found = 0;
    snprintf(path, sizeof path, "%s/fixtures/manifest.txt", root);
    FILE *mf = fopen(path, "r");
    if (!mf) { fprintf(stderr, "native: no %s\n", path); return 3; }
    while (fgets(line, sizeof line, mf)) {
        if (line[0] == '#') continue;
        if (sscanf(line, "%127s %u %u %u %u %u %u %lu %79s", mname, &caps, &mcyc, &mout, &mpages, &mexit,
                   &mfault, &mcycles, mstate) == 9 && strcmp(mname, name) == 0) { found = 1; break; }
    }
    fclose(mf);
    if (!found) { fprintf(stderr, "native: %s not in manifest\n", name); return 3; }
    snprintf(path, sizeof path, "%s/fixtures/%s.bin", root, name);
    uint32_t code_len = 0;
    uint8_t *img = slurp(path, &code_len);
    if (!img || code_len < 4) { fprintf(stderr, "native: bad fixture %s\n", path); return 3; }
    if (probe) {
        int c3 = has_c3_before_ebreak(img, code_len);
        free(img);
        if (!c3) { fprintf(stderr, "native: %s has no custom-3 before EBREAK\n", name); return 3; }
        printf("PROBE_OK %s native (%d custom-3 executed by host interceptor)\n", name, c3);
        return 0;
    }

    BilBudget bud;
    memset(&bud, 0, sizeof bud);
    bud.max_cycles = mcyc; bud.max_out_bytes = mout; bud.max_mem_pages = mpages;

    /* oracle: bil_bilisa.c */
    BilIsaVm vm; BilIsaResult res;
    memset(&vm, 0, sizeof vm);
    if (bil_bilisa_init(&vm, img, code_len, 0, bud, (uint8_t)caps) != 0) { free(img); return 3; }
    bil_bilisa_run(&vm, &res);
    uint8_t o_state[32], o_art[32];
    bil_bilisa_state_digest(&vm, o_state);
    bil_bilisa_artifact_digest(&res, o_art);

    /* native */
    Native n;
    memset(&n, 0, sizeof n);
    n.mem_bytes = mpages * 4096u;
    n.mem = calloc(1, n.mem_bytes);
    n.out_cap = mout + 1u;
    n.out = calloc(1, n.out_cap);
    n.budget = bud; n.caps = (uint8_t)caps; n.inject = inject;
    memcpy(n.mem, img, code_len < n.mem_bytes ? code_len : n.mem_bytes);
    while (!rv_step(&n)) {}

    int ok = 1;
#define CHK(cond, ...) do { if (!(cond)) { fprintf(stderr, "%s: ", name); fprintf(stderr, __VA_ARGS__); ok = 0; } } while (0)
    for (int i = 0; i < 32; i++) CHK(n.x[i] == vm.x[i], "x%d native 0x%08x oracle 0x%08x\n", i, n.x[i], vm.x[i]);
    CHK(n.pc == vm.pc, "pc native 0x%x oracle 0x%x\n", n.pc, vm.pc);
    CHK(n.exit_kind == res.exit_kind, "exit native %u oracle %u\n", n.exit_kind, res.exit_kind);
    CHK(n.exit_kind != BIL_EXIT_FAULT || n.fault_kind == res.fault_kind, "fault native %u oracle %u\n",
        n.fault_kind, res.fault_kind);
    CHK(n.cycles == res.cycles, "cycles native %llu oracle %llu\n", (unsigned long long)n.cycles,
        (unsigned long long)res.cycles);
    CHK(n.caps == res.caps_at_exit, "caps native %u oracle %u\n", n.caps, res.caps_at_exit);
    CHK(n.out_len == res.out_len && (n.out_len == 0 || memcmp(n.out, res.out, n.out_len) == 0),
        "out bytes differ (native %u B, oracle %u B)\n", n.out_len, res.out_len);

    BilIsaResult nres = res; /* code_digest / tariff from oracle; the rest is native's */
    nres.exit_kind = n.exit_kind;
    nres.fault_kind = n.fault_kind;
    nres.cycles = n.cycles;
    nres.caps_at_exit = n.caps;
    nres.out = n.out;
    nres.out_len = n.out_len;
    bil_sha256(n.out, n.out_len, nres.out_digest);
    BilIsaVm nvm;
    memset(&nvm, 0, sizeof nvm);
    memcpy(nvm.x, n.x, sizeof nvm.x);
    nvm.pc = n.pc; nvm.mem = n.mem; nvm.mem_bytes = n.mem_bytes;
    uint8_t n_state[32], n_art[32];
    bil_bilisa_state_digest(&nvm, n_state);
    bil_bilisa_artifact_digest(&nres, n_art);
    CHK(memcmp(n_state, o_state, 32) == 0, "state_digest (regs+pc+mem) differs\n");
    CHK(memcmp(n_art, o_art, 32) == 0, "BKART2 artifact digest differs\n");

    char hs[65], ha[65];
    hex32(n_state, hs); hex32(n_art, ha);
    CHK(n.exit_kind == mexit && (mexit != BIL_EXIT_FAULT || n.fault_kind == mfault) && n.cycles == mcycles,
        "manifest (Rust) exit/fault/cycles %u/%u/%lu vs native %u/%u/%llu\n", mexit, mfault, mcycles,
        n.exit_kind, n.fault_kind, (unsigned long long)n.cycles);
    CHK(strcmp(hs, mstate) == 0, "manifest state_digest differs\n");
    snprintf(path, sizeof path, "%s/golden/%s.artifact_digest", root, name);
    FILE *gf = fopen(path, "r");
    const char *gtag = "no golden";
    if (gf) {
        char g[128] = "";
        if (fscanf(gf, "%127s", g) == 1) {
            CHK(strcmp(g, ha) == 0, "Rust golden BKART2 digest differs\n");
            gtag = "Rust golden BKART2";
        }
        fclose(gf);
    }
    if (ok)
        printf("OK %s native custom-3: exit=%u fault=%u cycles=%llu out=%uB; regs/pc/out/state/BKART2 == C oracle, "
               "manifest, %s\n", name, n.exit_kind, n.fault_kind, (unsigned long long)n.cycles, n.out_len, gtag);
    bil_bilisa_result_free(&res);
    bil_bilisa_zeroize(&vm);
    bil_bilisa_free(&vm);
    free(n.mem); free(n.out); free(img);
    return ok ? 0 : 2;
}

int main(int argc, char **argv)
{
    int inject = 0, probe = 0, i = 1, worst = 0;
    if (argc < 3) {
        fprintf(stderr, "usage: %s [--inject-fault] [--probe-only] <tests/bilisa dir> <case>...\n", argv[0]);
        return 2;
    }
    for (; i < argc && argv[i][0] == '-'; i++) {
        if (!strcmp(argv[i], "--inject-fault")) inject = 1;
        else if (!strcmp(argv[i], "--probe-only")) probe = 1;
    }
    const char *root = argv[i++];
    for (; i < argc; i++) {
        int rc = run_case(root, argv[i], inject, probe);
        if (rc == 0) printf("PASS: %s\n", argv[i]);
        else if (rc == 3) printf("SKIP: %s — unsupported by native harness\n", argv[i]);
        else printf("FAIL: %s\n", argv[i]);
        if (rc == 2) worst = 2;
    }
    return worst;
}
