/*
 * DRAFT `bilisa64/draft` reference differential: the C body (bil_bilisa64.c) and the Rust
 * golden (tests/bilisa64/fixtures/{manifest,corpus,xl}.txt, from BilVm64) vs an independent RV64
 * implementation — Spike (riscv-isa-sim) or qemu-system-riscv64. Not part of verify.sh --quick.
 *
 *   bilisa64_ref_diff spike <spike-bin> <fixtures-dir> <work-dir> [--only NAME] [--inject]
 *   bilisa64_ref_diff qemu  <qemu-bin>  <fixtures-dir> <work-dir> [--only NAME] [--inject]
 *   bilisa64_ref_diff probe -           <fixtures-dir> -           (classification only)
 *
 * The guest image is NOT modified (no NOP shim: a shimmed word would be visible to loads). A
 * boot/trap shim lives outside the guest arena at SHIM_BASE:
 *   boot:    mtvec = handler; t0 = 0; jalr x0, 0(x0)          (all GPRs zero at guest entry 0)
 *   boot also clears mstatus.FS, so a guest F instruction traps illegal exactly as in the draft.
 *   handler: t0 <-> mscratch; if mcause == 2 (illegal) and (mtval & 0x7f) == 0x7b (custom-3):
 *              mepc += 4; restore t0; mret      (successful bil.* only: no arch-state effect)
 *            if mcause == 2 and the opcode is custom-0 / custom-2 (XL): jump to the XL
 *              interceptor at XL_BASE (xl_intercept/, checked in as xl_intercept_blob.h). It
 *              carries out the op on the reference (its FPU for the f32 lanes, its loads and
 *              stores for every guest byte) and then either retires it (mepc += 4, mret), or
 *              leaves IllegalInsn as trapped, or reports MemOob as mcause 24 (custom use); the
 *              last two end at the shim stop.
 *            else: restore t0; spin               (EBREAK, ECALL, any fault: GPRs untouched)
 * Only custom-3 words the oracle RETIRED are skipped this way; a custom-3 that faults in the
 * draft (strict decode, MissingCap, OutOverflow, out_buf MemOob) is classified out first.
 *
 * At the spin the harness reads x1..x31, mepc, mcause, mtval and every byte of the guest arena,
 * then checks: regs equal the C oracle; mepc == oracle pc; mcause is the RISC-V trap the draft
 * exit maps to (Halt->3, EnvCall->11, IllegalInsn->2 with mtval == word, MemOob->5/7 load/store
 * access fault or 24 for an XL op, PcOob->1 fetch access fault); arena bytes equal; and
 *   SHA-256(x u64 LE x32 || mepc u64 LE || SHA-256(arena)) == fixture state_digest (Rust golden).
 *
 * Classes (per case, decided from the C oracle run, printed with a reason):
 *   PASS / FAIL       compared
 *   SKIP              no reference analogue (Crucible budget / caps / out channel, CSR access
 *                     which the harness itself needs Zicsr for, QEMU arena not exact for OOB)
 *   XFAIL             documented draft-vs-RISC-V deviation (docs/isa/PARITY.md); the case is
 *                     still run and must actually differ — an XPASS is a FAIL (stale table)
 * Exit: 0 all compared cases PASS and every XFAIL differed; 2 otherwise; 1 usage / internal.
 */
#define _POSIX_C_SOURCE 200809L
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "../bil_bilisa64.h"
#include "../sha256.h"
#include "xl_intercept_blob.h"

#define SHIM_BASE 0x7ffff000ull
#define SHIM_HANDLER (SHIM_BASE + 0x20u)
#define XL_BASE XL_BLOB_BASE /* XL interceptor region (xl_intercept/xl.ld), 64 KiB */
#define XL_SIZE 0x10000u
#define MAX_CODE 8192u
#define MAX_PAGES 16u

enum ref_kind { REF_SPIKE, REF_QEMU, REF_PROBE };
enum verdict { V_PASS, V_FAIL, V_SKIP, V_XFAIL, V_XPASS };

typedef struct {
    char name[96];
    uint8_t code[MAX_CODE];
    uint32_t code_len;
    uint8_t caps;
    uint16_t tariff; /* 1 (manifest / corpus), or xl.txt's tariff_id (1, 2, 0xD002) */
    uint64_t max_cycles;
    uint32_t max_out; /* 8 for manifest / corpus (their budget), xl.txt's column otherwise */
    uint32_t pages;
    unsigned exit_tag, fault;
    char state_hex[65];
} fixture_case;

typedef struct {
    uint64_t x[32];
    uint64_t mepc, mcause, mtval, pc;
    uint8_t mem[MAX_PAGES * 4096u];
} ref_state;

/* ---- boot/trap shim ------------------------------------------------------------------- */

static uint32_t enc_i(uint32_t op, uint32_t f3, uint32_t rd, uint32_t rs1, int32_t imm)
{
    return (((uint32_t)imm & 0xfffu) << 20) | (rs1 << 15) | (f3 << 12) | (rd << 7) | op;
}
static uint32_t csr(uint32_t f3, uint32_t rd, uint32_t rs1, uint32_t c)
{
    return (c << 20) | (rs1 << 15) | (f3 << 12) | (rd << 7) | 0x73u;
}
static uint32_t branch(uint32_t f3, uint32_t rs1, uint32_t rs2, int32_t off)
{
    uint32_t o = (uint32_t)off;
    return (((o >> 12) & 1u) << 31) | (((o >> 5) & 0x3fu) << 25) | (rs2 << 20) | (rs1 << 15) |
           (f3 << 12) | (((o >> 1) & 0xfu) << 8) | (((o >> 11) & 1u) << 7) | 0x63u;
}
#define bne(a, b, o) branch(1, (a), (b), (o))
#define beq(a, b, o) branch(0, (a), (b), (o))

#define T0 5u
#define CSR_MSCRATCH 0x340u
#define CSR_MEPC 0x341u
#define CSR_MCAUSE 0x342u
#define CSR_MTVAL 0x343u
#define CSR_MTVEC 0x305u
#define CSR_MSTATUS 0x300u

/* Returns the word count; *spin_off = byte offset of the final spin, *stop_off = of `stop`
 * (restore t0 from mscratch, then spin), where the XL interceptor also ends a non-retired op. */
static unsigned build_shim(uint32_t *w, uint32_t *spin_off, uint32_t *stop_off)
{
    unsigned n = 0, i, stop, skip;
    w[n++] = (uint32_t)(SHIM_BASE & 0xfffff000u) | (T0 << 7) | 0x37u; /* lui t0, SHIM_BASE */
    w[n++] = enc_i(0x13, 0, T0, T0, (int32_t)(SHIM_HANDLER - SHIM_BASE)); /* addi t0, t0, 0x20 */
    w[n++] = csr(1, 0, T0, CSR_MTVEC);                                     /* csrw mtvec, t0 */
    w[n++] = (6u << 12) | (T0 << 7) | 0x37u;                                /* lui t0, 0x6 */
    w[n++] = csr(3, 0, T0, CSR_MSTATUS);   /* csrc mstatus, t0: FS = off (guest F ops trap) */
    w[n++] = enc_i(0x13, 0, T0, 0, 0);                                      /* li t0, 0 */
    w[n++] = enc_i(0x67, 0, 0, 0, 0);                                       /* jalr x0, 0(x0) */
    while (n < 8) {
        w[n++] = 0x00000013u;
    }
    /* handler @ +0x20 */
    w[n++] = csr(1, T0, T0, CSR_MSCRATCH);     /* csrrw t0, mscratch, t0 */
    w[n++] = csr(2, T0, 0, CSR_MCAUSE);        /* csrr t0, mcause */
    w[n++] = enc_i(0x13, 0, T0, T0, -2);       /* addi t0, t0, -2 */
    i = n++;                                   /* bne t0, x0, stop */
    w[n++] = csr(2, T0, 0, CSR_MTVAL);         /* csrr t0, mtval */
    w[n++] = enc_i(0x13, 7, T0, T0, 0x7f);     /* andi t0, t0, 0x7f */
    w[n++] = enc_i(0x13, 0, T0, T0, -0x7b);    /* addi t0, t0, -0x7b */
    unsigned j = n++;                          /* beq t0, x0, skip   (custom-3) */
    w[n++] = enc_i(0x13, 0, T0, T0, 0x7b - 0x0b); /* t0 = opcode - 0x0b */
    unsigned xa = n++;                         /* beq t0, x0, xl     (custom-0) */
    w[n++] = enc_i(0x13, 0, T0, T0, 0x0b - 0x5b); /* t0 = opcode - 0x5b */
    unsigned xb = n++;                         /* bne t0, x0, stop   (else: not custom-2) */
    unsigned xl = n;                           /* xl: jump to the interceptor, t0 is scratch */
    w[n++] = (uint32_t)(XL_BASE & 0xfffff000u) | (T0 << 7) | 0x37u; /* lui t0, XL_BASE */
    w[n++] = enc_i(0x67, 0, 0, T0, 0);         /* jalr x0, 0(t0) */
    skip = n;
    w[n++] = csr(2, T0, 0, CSR_MEPC);          /* skip: csrr t0, mepc */
    w[n++] = enc_i(0x13, 0, T0, T0, 4);        /* addi t0, t0, 4 */
    w[n++] = csr(1, 0, T0, CSR_MEPC);          /* csrw mepc, t0 */
    w[n++] = csr(1, T0, T0, CSR_MSCRATCH);     /* csrrw t0, mscratch, t0 */
    w[n++] = 0x30200073u;                      /* mret */
    stop = n;
    *stop_off = n * 4u;
    w[n++] = csr(1, T0, T0, CSR_MSCRATCH);     /* stop: csrrw t0, mscratch, t0 */
    *spin_off = n * 4u;
    w[n++] = 0x0000006fu;                      /* spin: jal x0, 0 */
    w[i] = bne(T0, 0, (int32_t)((stop - i) * 4u));
    w[j] = beq(T0, 0, (int32_t)((skip - j) * 4u));
    w[xa] = beq(T0, 0, (int32_t)((xl - xa) * 4u));
    w[xb] = bne(T0, 0, (int32_t)((stop - xb) * 4u));
    return n;
}

/* ---- fixtures ------------------------------------------------------------------------- */

static int hexval(int c)
{
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

static int hex_decode(const char *hex, uint8_t *out, size_t n)
{
    for (size_t i = 0; i < n; i++) {
        int hi = hexval(hex[2 * i]), lo = hexval(hex[2 * i + 1]);
        if (hi < 0 || lo < 0) return -1;
        out[i] = (uint8_t)(hi << 4 | lo);
    }
    return 0;
}

static void to_hex(const uint8_t *b, size_t n, char *out)
{
    for (size_t i = 0; i < n; i++) sprintf(out + 2 * i, "%02x", b[i]);
}

/* Parses one corpus (named 0), manifest (1) or xl.txt (2) line. 1 = case, 0 = comment/blank,
 * -1 = bad. */
static int parse_line(const char *line, int named, unsigned idx, fixture_case *c)
{
    static char hexbuf[2 * MAX_CODE + 2];
    char art[65];
    unsigned caps, pages, tag, fault, hw, caps_exit, tariff = 1, max_out = 8;
    unsigned long long max_cycles, cycles;
    int got;
    size_t n;
    if (line[0] == '#' || line[0] == '\n' || line[0] == '\0') return 0;
    memset(c, 0, sizeof(*c));
    if (named == 2) {
        got = sscanf(line, "%95s %u %u %llu %u %u %u %u %llu %u %u %64s %64s %16385s", c->name, &tariff,
                     &caps, &max_cycles, &max_out, &pages, &tag, &fault, &cycles, &hw, &caps_exit, art,
                     c->state_hex, hexbuf);
        if (got != 14) return -1;
    } else if (named) {
        got = sscanf(line, "%95s %u %llu %u %u %u %llu %u %u %64s %64s %16385s", c->name, &caps,
                     &max_cycles, &pages, &tag, &fault, &cycles, &hw, &caps_exit, art, c->state_hex,
                     hexbuf);
        if (got != 12) return -1;
    } else {
        got = sscanf(line, "%u %llu %u %u %u %llu %u %u %64s %64s %16385s", &caps, &max_cycles, &pages,
                     &tag, &fault, &cycles, &hw, &caps_exit, art, c->state_hex, hexbuf);
        if (got != 11) return -1;
        snprintf(c->name, sizeof(c->name), "corpus#%u", idx);
    }
    n = strlen(hexbuf) / 2;
    if (n > MAX_CODE || pages == 0 || pages > MAX_PAGES || hex_decode(hexbuf, c->code, n) != 0)
        return -1;
    c->code_len = (uint32_t)n;
    c->caps = (uint8_t)caps;
    c->tariff = (uint16_t)tariff;
    c->max_out = max_out;
    c->max_cycles = max_cycles;
    c->pages = pages;
    c->exit_tag = tag;
    c->fault = fault;
    return 1;
}

/* ---- oracle + classification ---------------------------------------------------------- */

typedef struct {
    uint64_t x[32];
    uint64_t pc;
    uint32_t exit_kind;
    uint16_t fault_kind;
    uint32_t word;     /* insn at pc (0 if unfetchable) */
    uint8_t mem[MAX_PAGES * 4096u];
    uint32_t mem_bytes;
    uint8_t state[32];
    uint64_t want_cause; /* RISC-V mcause the draft exit maps to */
    uint64_t alt_cause;  /* also accepted (0 = none): misaligned atomic, access fault allowed */
    int qemu_sc;         /* SC whose QEMU result is value/width-defined (see classify) */
    int smc;             /* executed a word that differs from the loaded image */
} oracle_run;

/* RV64C fetch: the 16-bit parcel at pc, or the 32-bit word when its low bits are 0b11; 0 when
 * pc is odd or the (first) parcel is outside the arena; a word whose second parcel is outside
 * reads that half as 0. */
static uint32_t insn_at(const uint8_t *mem, uint32_t mem_bytes, uint64_t pc)
{
    uint32_t w;
    if ((pc & 1u) || mem_bytes < 2u || pc > mem_bytes - 2u) return 0;
    w = (uint32_t)mem[pc] | (uint32_t)mem[pc + 1] << 8;
    if ((w & 3u) == 3u && pc + 4u <= mem_bytes) w |= (uint32_t)mem[pc + 2] << 16 | (uint32_t)mem[pc + 3] << 24;
    return w;
}

static uint32_t insn_len(uint32_t w)
{
    return (w & 3u) == 3u ? 4u : 2u;
}

static int run_oracle(const fixture_case *c, oracle_run *o)
{
    BilVm64 vm;
    BilVm64Result r;
    BilBudget b = { c->max_cycles, c->max_out, (uint16_t)c->pages };
    memset(o, 0, sizeof(*o));
    if (bil_bilisa64_init_tariff(&vm, c->code, c->code_len, 0, b, c->caps, c->tariff) != 0) return -1;
    /* Same loop as bil_bilisa64_run, plus: did the guest execute an instruction that differs
     * from the loaded image (self-modifying code)? IALIGN = 16: 16- or 32-bit at any even pc. */
    memset(&r, 0, sizeof(r));
    uint32_t lr_w = 0;
    int resv_dirty = 0;
    for (;;) {
        uint32_t now = insn_at(vm.mem, vm.mem_bytes, vm.pc), orig = 0, n = insn_len(now);
        for (unsigned i = 0; i < n; i++)
            if (vm.pc + i < c->code_len) orig |= (uint32_t)c->code[vm.pc + i] << (8 * i);
        if (now != orig) o->smc = 1;
        uint32_t e = n == 4u ? now : bil_bilisa64_expand_c((uint16_t)now), eop = e & 0x7fu;
        if (eop == 0x2fu) {
            uint32_t f5 = e >> 27, ew = (e >> 12) & 7u;
            uint64_t ea = vm.x[(e >> 15) & 0x1fu];
            if (f5 == 0x02u) {
                lr_w = ew;
                resv_dirty = 0;
            } else if (f5 == 0x03u && vm.resv_valid && vm.resv_addr == ea &&
                       (ew != lr_w || resv_dirty || ea % (ew == 3u ? 8u : 4u)))
                o->qemu_sc = 1;
            else if (vm.resv_valid)
                resv_dirty = 1;
        } else if (eop == 0x23u && vm.resv_valid)
            resv_dirty = 1;
        if (bil_bilisa64_step(&vm, &r) != BIL_STEP_CONTINUE) break;
    }
    memcpy(o->x, vm.x, sizeof(o->x));
    o->pc = vm.pc;
    o->exit_kind = r.exit_kind;
    o->fault_kind = r.fault_kind;
    o->mem_bytes = vm.mem_bytes;
    memcpy(o->mem, vm.mem, vm.mem_bytes);
    o->word = insn_at(vm.mem, vm.mem_bytes, vm.pc);
    bil_bilisa64_state_digest(&vm, o->state);
    bil_bilisa64_free(&vm);
    return 0;
}

/* mcause the XL interceptor writes for an XL MemOob (24: designated for custom use). */
#define XL_MEMOOB_CAUSE 24u

/* NULL = compare; otherwise *v is SKIP or XFAIL and the string is the reason. */
static const char *classify(enum ref_kind k, oracle_run *o, enum verdict *v)
{
    /* a compressed parcel is classified by its 32-bit expansion (it cannot be custom/XL/CSR) */
    uint32_t w = insn_len(o->word) == 2u && bil_bilisa64_expand_c((uint16_t)o->word) ? bil_bilisa64_expand_c((uint16_t)o->word) : o->word;
    uint32_t op = w & 0x7fu, f3 = (w >> 12) & 7u;
    *v = V_SKIP;
    if (o->qemu_sc && k == REF_QEMU)
        return "SC with a held reservation after a store, at another width than its LR, or misaligned: "
               "QEMU's SC is a value compare-exchange against the LR data (the draft and Spike decide "
               "on the reserved address)";
    if (o->smc && k == REF_QEMU)
        return "self-modifying code: without FENCE.I RISC-V lets fetch miss prior stores (QEMU TB "
               "cache); the draft fetch is coherent — Spike checks it";
    if (o->exit_kind == BIL_EXIT_HALT) {
        o->want_cause = 3;
        return NULL;
    }
    if (o->exit_kind == BIL_EXIT_BUDGET_EXCEEDED)
        return "BudgetExceeded: Crucible cycle accounting has no RISC-V analogue";
    switch (o->fault_kind) {
    case BILISA64_FAULT_MISSING_CAP:
    case BILISA64_FAULT_OUT_OVERFLOW:
        return "Crucible caps/out-channel fault: no RISC-V analogue";
    case BILISA64_FAULT_ENV_CALL:
        o->want_cause = 11;
        return NULL;
    case BILISA64_FAULT_ILLEGAL_INSN:
        if (op == 0x7b) return "custom-3 strict-decode fault: Crucible op, reference has no custom-3";
        if (op == 0x73 && f3 != 0) return "CSR access: draft has no Zicsr, the harness shim needs it";
        if (op == 0x0f && f3 == 1 && k == REF_SPIKE)
            return "FENCE.I: draft has no Zifencei; Spike decodes it regardless of --isa (QEMU checks it)";
        if (op == 0x0f && f3 == 0) {
            *v = V_XFAIL;
            return "DEV-FENCE: draft rejects FENCE fm!=0 / PAUSE; RISC-V executes them";
        }
        o->want_cause = 2;
        return NULL;
    case BILISA64_FAULT_MEM_OOB:
        if (op == 0x7b) return "bil.out_buf MemOob: Crucible op";
        if (op == 0x0b || op == 0x5b) {
            /* reported by the XL interceptor (exact arena on both references) */
            o->want_cause = XL_MEMOOB_CAUSE;
            return NULL;
        }
        if (op == 0x2f) {
            /* RV64A: a misaligned LR/SC/AMO raises address-misaligned (LR 4, SC/AMO 6) or —
             * equally allowed by the A spec, and what Spike does — an access fault (5 / 7);
             * outside the arena it is an access fault. */
            uint64_t addr = o->x[(w >> 15) & 0x1fu], n = f3 == 3u ? 8u : 4u;
            int lr = (w >> 27) == 0x02u;
            if (addr % n) {
                o->want_cause = lr ? 4 : 6;
                o->alt_cause = lr ? 5 : 7;
                return NULL;
            }
            if (k == REF_QEMU) return "MemOob: QEMU -machine none RAM is not the exact guest arena";
            o->want_cause = lr ? 5 : 7;
            return NULL;
        }
        if (k == REF_QEMU) return "MemOob: QEMU -machine none RAM is not the exact guest arena";
        o->want_cause = op == 0x23 ? 7 : 5;
        return NULL;
    case BILISA64_FAULT_PC_OOB:
        if (k == REF_QEMU) return "PcOob: QEMU -machine none RAM is not the exact guest arena";
        o->want_cause = 1;
        return NULL;
    default:
        return "unclassified fault kind";
    }
}

/* ---- reference runners ---------------------------------------------------------------- */

static const char *ABI[32] = { "zero", "ra", "sp", "gp", "tp", "t0", "t1", "t2", "s0", "s1", "a0",
                               "a1",   "a2", "a3", "a4", "a5", "a6", "a7", "s2", "s3", "s4", "s5",
                               "s6",   "s7", "s8", "s9", "s10", "s11", "t3", "t4", "t5", "t6" };

static int write_file(const char *path, const void *p, size_t n)
{
    FILE *f = fopen(path, "wb");
    if (!f) return -1;
    if (fwrite(p, 1, n, f) != n) {
        fclose(f);
        return -1;
    }
    return fclose(f);
}

static void put64(uint8_t *p, uint64_t v)
{
    for (int i = 0; i < 8; i++) p[i] = (uint8_t)(v >> (8 * i));
}
static void put32(uint8_t *p, uint32_t v)
{
    for (int i = 0; i < 4; i++) p[i] = (uint8_t)(v >> (8 * i));
}
static void put16(uint8_t *p, uint16_t v)
{
    p[0] = (uint8_t)v;
    p[1] = (uint8_t)(v >> 8);
}

/* The XL interceptor image for this case: the checked-in blob with its xl_cfg patched. */
static void xl_image(const fixture_case *c, uint32_t stop_off, uint8_t *img)
{
    memcpy(img, XL_BLOB, sizeof(XL_BLOB));
    put64(img + XL_BLOB_CFG_OFF, (uint64_t)c->pages * 4096u);
    put64(img + XL_BLOB_CFG_OFF + 8, c->tariff);
    put64(img + XL_BLOB_CFG_OFF + 16, SHIM_BASE + stop_off);
}

/* Minimal ELF64 (RISC-V, EXEC): PT_LOAD guest @0 (memsz = arena), XL interceptor @XL_BASE
 * (memsz = XL_SIZE: .bss + stack zero-filled) and shim @SHIM_BASE, plus a null + .shstrtab
 * section header table (Spike's loader requires e_shstrndx < e_shnum). */
static int write_elf(const char *path, const fixture_case *c, const uint32_t *shim, unsigned shim_n,
                     const uint8_t *xl)
{
    static const char shstr[] = "\0.shstrtab";
    static uint8_t e[64 + 3 * 56 + MAX_CODE + sizeof(XL_BLOB) + 256 + 64 + 2 * 64];
    uint32_t off_code = 64 + 3 * 56, off_xl = off_code + ((c->code_len + 7u) & ~7u);
    uint32_t off_shim = off_xl + (((uint32_t)sizeof(XL_BLOB) + 7u) & ~7u);
    uint32_t off_str = off_shim + shim_n * 4u, off_sh = (off_str + (uint32_t)sizeof(shstr) + 7u) & ~7u;
    size_t total = off_sh + 2 * 64;
    const struct {
        uint32_t off;
        uint64_t addr, filesz, memsz;
    } seg[3] = {
        { off_code, 0, c->code_len, (uint64_t)c->pages * 4096u },
        { off_xl, XL_BASE, sizeof(XL_BLOB), XL_SIZE },
        { off_shim, SHIM_BASE, shim_n * 4u, 0x1000u },
    };
    memset(e, 0, sizeof(e));
    memcpy(e, "\x7f" "ELF", 4);
    e[4] = 2; /* 64-bit */
    e[5] = 1; /* LE */
    e[6] = 1;
    put16(e + 16, 2);    /* ET_EXEC */
    put16(e + 18, 243);  /* EM_RISCV */
    put32(e + 20, 1);
    put64(e + 24, SHIM_BASE);
    put64(e + 32, 64);   /* phoff */
    put64(e + 40, off_sh);
    put16(e + 52, 64);
    put16(e + 54, 56);
    put16(e + 56, 3);
    put16(e + 58, 64);   /* shentsize */
    put16(e + 60, 2);    /* shnum */
    put16(e + 62, 1);    /* shstrndx */
    for (int i = 0; i < 3; i++) {
        uint8_t *p = e + 64 + 56 * i;
        put32(p, 1);     /* PT_LOAD */
        put32(p + 4, 7); /* RWX */
        put64(p + 8, seg[i].off);
        put64(p + 16, seg[i].addr);
        put64(p + 24, seg[i].addr);
        put64(p + 32, seg[i].filesz);
        put64(p + 40, seg[i].memsz);
        put64(p + 48, 8);
    }
    memcpy(e + off_code, c->code, c->code_len);
    memcpy(e + off_xl, xl, sizeof(XL_BLOB));
    for (unsigned i = 0; i < shim_n; i++) put32(e + off_shim + 4 * i, shim[i]);
    memcpy(e + off_str, shstr, sizeof(shstr));
    {
        uint8_t *sh = e + off_sh + 64; /* section 1: .shstrtab (section 0 stays null) */
        put32(sh, 1);                  /* sh_name -> ".shstrtab" */
        put32(sh + 4, 3);              /* SHT_STRTAB */
        put64(sh + 24, off_str);
        put64(sh + 32, sizeof(shstr));
        put64(sh + 48, 1);
    }
    return write_file(path, e, total);
}

static int run_spike(const char *bin, const char *work, const fixture_case *c, ref_state *rs)
{
    uint32_t shim[64], spin, stop;
    unsigned shim_n = build_shim(shim, &spin, &stop);
    static uint8_t xl[sizeof(XL_BLOB)];
    char elf[512], cmds[512], out[512], cmd[2048];
    uint32_t arena = c->pages * 4096u;
    FILE *f;
    snprintf(elf, sizeof(elf), "%s/guest.elf", work);
    snprintf(cmds, sizeof(cmds), "%s/spike.cmds", work);
    snprintf(out, sizeof(out), "%s/spike.out", work);
    xl_image(c, stop, xl);
    if (write_elf(elf, c, shim, shim_n, xl) != 0) return -1;
    f = fopen(cmds, "w");
    if (!f) return -1;
    fprintf(f, "until pc 0 0x%llx\npc 0\nreg 0 mepc\nreg 0 mcause\nreg 0 mtval\n",
            (unsigned long long)(SHIM_BASE + spin));
    for (int i = 1; i < 32; i++) fprintf(f, "reg 0 %s\n", ABI[i]);
    for (uint32_t a = 0; a < arena; a += 8) fprintf(f, "mem 0 0x%x\n", a);
    fprintf(f, "q\n");
    fclose(f);
    /* rv64imac + F (XL interceptor only: the guest runs with mstatus.FS = off) + Zicsr (shim)
     * + Zicclsm (draft allows in-page misaligned data access). */
    snprintf(cmd, sizeof(cmd),
             "timeout 20 '%s' --isa=rv64imafc_zicsr_zicclsm --priv=m --no-dm --disable-dtb "
             "-m0x0:0x%x,0x%llx:0x%x,0x%llx:0x1000 -d --debug-cmd='%s' '%s' >'%s' 2>&1 </dev/null",
             bin, arena, (unsigned long long)XL_BASE, XL_SIZE, (unsigned long long)SHIM_BASE, cmds, elf,
             out);
    int rc = system(cmd);
    f = fopen(out, "r");
    if (!f) return -1;
    char line[256];
    unsigned k = 0, need = 4 + 31 + arena / 8;
    while (fgets(line, sizeof(line), f) && k < need) {
        if (strncmp(line, "0x", 2) != 0) continue;
        uint64_t v = strtoull(line, NULL, 16);
        if (k == 0) rs->pc = v;
        else if (k == 1) rs->mepc = v;
        else if (k == 2) rs->mcause = v;
        else if (k == 3) rs->mtval = v;
        else if (k < 35) rs->x[k - 3] = v;
        else put64(rs->mem + 8u * (k - 35), v);
        k++;
    }
    fclose(f);
    if (k != need) {
        fprintf(stderr, "  spike: %u/%u values (rc %d; never reached the shim spin?) see %s\n", k, need,
                rc, out);
        return -1;
    }
    rs->x[0] = 0;
    return rs->pc == SHIM_BASE + spin ? 0 : -1;
}

/* QEMU `info registers` value for token like " x5/t0 " or " mepc ". */
static int qemu_reg(const char *buf, const char *tok, uint64_t *v)
{
    const char *p = buf;
    size_t n = strlen(tok);
    while ((p = strstr(p, tok)) != NULL) {
        int at_word = p == buf || p[-1] == ' ' || p[-1] == '\n';
        if (at_word && (p[n] == ' ' || p[n] == '\t')) {
            char *end;
            *v = strtoull(p + n, &end, 16);
            if (end != p + n) return 0;
        }
        p += n;
    }
    return -1;
}

static int run_qemu(const char *bin, const char *work, const fixture_case *c, ref_state *rs)
{
    uint32_t shim[64], spin, stop;
    unsigned shim_n = build_shim(shim, &spin, &stop);
    uint8_t shim_b[256];
    static uint8_t xl[sizeof(XL_BLOB)];
    char gpath[512], spath[512], xpath[512], mpath[512], out[512], cmd[4096];
    uint32_t arena = c->pages * 4096u;
    static char buf[1 << 16];
    int tries;
    for (unsigned i = 0; i < shim_n; i++) put32(shim_b + 4 * i, shim[i]);
    snprintf(gpath, sizeof(gpath), "%s/guest.bin", work);
    snprintf(spath, sizeof(spath), "%s/shim.bin", work);
    snprintf(xpath, sizeof(xpath), "%s/xl.bin", work);
    snprintf(mpath, sizeof(mpath), "%s/arena.bin", work);
    snprintf(out, sizeof(out), "%s/qemu.out", work);
    xl_image(c, stop, xl);
    if (write_file(gpath, c->code, c->code_len) != 0 || write_file(spath, shim_b, shim_n * 4u) != 0 ||
        write_file(xpath, xl, sizeof(xl)) != 0)
        return -1;
    /* The guest spins at the shim; a longer settle time is retried before giving up. */
    for (tries = 0; tries < 3; tries++) {
        remove(mpath);
        snprintf(cmd, sizeof(cmd),
                 "(sleep %s; echo stop; echo 'info registers'; echo 'pmemsave 0 %u \"%s\"'; sleep 0.1; "
                 "echo quit) | timeout 20 '%s' -nodefaults -display none -serial none -monitor stdio "
                 "-object memory-backend-ram,id=ram,size=2G -machine none,memory-backend=ram "
                 "-cpu rv64i,m=true,a=true,c=true,f=true,zicsr=true,zifencei=false "
                 "-device loader,file='%s',addr=0x0,force-raw=on "
                 "-device loader,file='%s',addr=0x%llx,force-raw=on "
                 "-device loader,file='%s',addr=0x%llx,force-raw=on "
                 "-device loader,addr=0x%llx,cpu-num=0 >'%s' 2>&1",
                 tries == 0 ? "0.15" : tries == 1 ? "0.6" : "2", arena, mpath, bin, gpath, xpath,
                 (unsigned long long)XL_BASE, spath, (unsigned long long)SHIM_BASE,
                 (unsigned long long)SHIM_BASE, out);
        if (system(cmd) != 0) {
            /* timeout/quit status is irrelevant; the dump below decides */
        }
        FILE *f = fopen(out, "r");
        if (!f) return -1;
        size_t n = fread(buf, 1, sizeof(buf) - 1, f);
        fclose(f);
        buf[n] = '\0';
        int ok = qemu_reg(buf, "pc", &rs->pc) == 0 && qemu_reg(buf, "mepc", &rs->mepc) == 0 &&
                 qemu_reg(buf, "mcause", &rs->mcause) == 0 && qemu_reg(buf, "mtval", &rs->mtval) == 0;
        for (int i = 1; ok && i < 32; i++) {
            char tok[16];
            snprintf(tok, sizeof(tok), "x%d/%s", i, ABI[i]);
            ok = qemu_reg(buf, tok, &rs->x[i]) == 0;
        }
        f = ok ? fopen(mpath, "rb") : NULL;
        ok = f && fread(rs->mem, 1, arena, f) == arena;
        if (f) fclose(f);
        if (ok && rs->pc == SHIM_BASE + spin) {
            rs->x[0] = 0;
            return 0;
        }
    }
    fprintf(stderr, "  qemu: no settled state at the shim spin (see %s)\n", out);
    return -1;
}

/* ---- compare -------------------------------------------------------------------------- */

static int compare(const fixture_case *c, const oracle_run *o, const ref_state *rs, int quiet)
{
    int bad = 0;
    uint8_t regs[33 * 8], md[32], d[32];
    char hx[65];
    BilSha256 ctx;
#define MISMATCH(...)                                                                          \
    do {                                                                                       \
        bad++;                                                                                 \
        if (!quiet) {                                                                          \
            fprintf(stderr, "  %s: ", c->name);                                                \
            fprintf(stderr, __VA_ARGS__);                                                      \
            fprintf(stderr, "\n");                                                             \
        }                                                                                      \
    } while (0)
    for (int i = 1; i < 32; i++)
        if (o->x[i] != rs->x[i])
            MISMATCH("x%d oracle 0x%016llx ref 0x%016llx", i, (unsigned long long)o->x[i],
                     (unsigned long long)rs->x[i]);
    if (o->pc != rs->mepc)
        MISMATCH("pc oracle 0x%llx ref mepc 0x%llx", (unsigned long long)o->pc,
                 (unsigned long long)rs->mepc);
    if (rs->mcause != o->want_cause && !(o->alt_cause && rs->mcause == o->alt_cause))
        MISMATCH("mcause ref %llu, draft exit maps to %llu", (unsigned long long)rs->mcause,
                 (unsigned long long)o->want_cause);
    /* RISC-V reports the faulting instruction in mtval: the 32-bit word, or for a 16-bit
     * encoding its parcel — which is exactly what the draft fetched (o->word). */
    if (o->want_cause == 2) {
        uint64_t want = (o->word & 3u) == 3u ? o->word : (o->word & 0xffffu);
        if (rs->mtval != want)
            MISMATCH("mtval ref 0x%llx, want 0x%llx (illegal word 0x%08x)", (unsigned long long)rs->mtval,
                     (unsigned long long)want, o->word);
    }
    for (uint32_t a = 0; a < o->mem_bytes; a++)
        if (o->mem[a] != rs->mem[a]) {
            MISMATCH("mem[0x%x] oracle 0x%02x ref 0x%02x (first diff)", a, o->mem[a], rs->mem[a]);
            break;
        }
    /* Reference end state in the state_digest64 shape must equal the Rust golden. */
    for (int i = 0; i < 32; i++) put64(regs + 8 * i, rs->x[i]);
    put64(regs + 256, rs->mepc);
    bil_sha256(rs->mem, o->mem_bytes, md);
    bil_sha256_init(&ctx);
    bil_sha256_update(&ctx, regs, sizeof(regs));
    bil_sha256_update(&ctx, md, 32);
    bil_sha256_final(&ctx, d);
    to_hex(d, 32, hx);
    if (strcmp(hx, c->state_hex) != 0) MISMATCH("reference state digest %s != Rust golden %s", hx, c->state_hex);
    return bad;
}

int main(int argc, char **argv)
{
    enum ref_kind kind;
    const char *bin, *dir, *work, *only = NULL;
    int inject = 0, injected = 0;
    unsigned cnt[5] = { 0 };
    static fixture_case c;
    static oracle_run o;
    static ref_state rs;

    if (argc < 5) {
        fprintf(stderr, "usage: %s spike|qemu|probe <bin> <fixtures-dir> <work-dir> [--only NAME] [--inject]\n",
                argv[0]);
        return 1;
    }
    kind = strcmp(argv[1], "spike") == 0 ? REF_SPIKE : strcmp(argv[1], "qemu") == 0 ? REF_QEMU : REF_PROBE;
    if (kind == REF_PROBE && strcmp(argv[1], "probe") != 0) {
        fprintf(stderr, "unknown reference %s\n", argv[1]);
        return 1;
    }
    bin = argv[2];
    dir = argv[3];
    work = argv[4];
    for (int i = 5; i < argc; i++) {
        if (strcmp(argv[i], "--only") == 0 && i + 1 < argc) only = argv[++i];
        else if (strcmp(argv[i], "--inject") == 0) inject = 1;
        else {
            fprintf(stderr, "bad arg %s\n", argv[i]);
            return 1;
        }
    }

    static const char *files[3] = { "manifest.txt", "corpus.txt", "xl.txt" };
    for (int fi = 0; fi < 3; fi++) {
        char path[1024];
        static char line[2 * MAX_CODE + 512];
        unsigned idx = 0;
        snprintf(path, sizeof(path), "%s/%s", dir, files[fi]);
        FILE *f = fopen(path, "r");
        if (!f) {
            perror(path);
            return 1;
        }
        while (fgets(line, sizeof(line), f)) {
            int pr = parse_line(line, fi == 0 ? 1 : fi == 2 ? 2 : 0, idx, &c);
            if (pr == 0) continue;
            if (pr < 0) {
                fprintf(stderr, "%s: bad line %u\n", path, idx);
                return 1;
            }
            idx++;
            if (only && strcmp(only, c.name) != 0) continue;
            if (run_oracle(&c, &o) != 0) {
                fprintf(stderr, "%s: oracle init failed\n", c.name);
                return 1;
            }
            /* The C body must already agree with the Rust golden (test-bilisa64 checks this too). */
            char hx[65];
            to_hex(o.state, 32, hx);
            if (strcmp(hx, c.state_hex) != 0 || o.exit_kind != c.exit_tag) {
                printf("FAIL %s: C oracle disagrees with the Rust golden before any reference run\n", c.name);
                cnt[V_FAIL]++;
                continue;
            }
            enum verdict v;
            const char *why = classify(kind, &o, &v);
            if (why && v == V_SKIP) {
                printf("SKIP %s: %s\n", c.name, why);
                cnt[V_SKIP]++;
                continue;
            }
            if (kind == REF_PROBE) {
                printf("%s %s%s%s\n", why ? "XFAIL-ELIGIBLE" : "ELIGIBLE", c.name, why ? ": " : "",
                       why ? why : "");
                cnt[why ? V_XFAIL : V_PASS]++;
                continue;
            }
            if (why) o.want_cause = 2; /* run it anyway; it must differ */
            memset(&rs, 0, sizeof(rs));
            int rr = kind == REF_SPIKE ? run_spike(bin, work, &c, &rs) : run_qemu(bin, work, &c, &rs);
            if (inject && !why && !injected) {
                o.x[10] ^= 1u; /* negative control: one flipped oracle bit must be caught */
                injected = 1;
            }
            int bad = rr != 0 ? 1 : compare(&c, &o, &rs, why != NULL);
            if (why) {
                if (bad) {
                    printf("XFAIL %s: %s\n", c.name, why);
                    cnt[V_XFAIL]++;
                } else {
                    printf("XPASS %s: deviation no longer observed (%s) — update the table\n", c.name, why);
                    cnt[V_XPASS]++;
                }
            } else if (bad) {
                printf("FAIL %s\n", c.name);
                cnt[V_FAIL]++;
            } else {
                printf("PASS %s (%s)\n", c.name,
                       o.exit_kind == BIL_EXIT_HALT ? "halt" : o.want_cause == 11 ? "ecall"
                       : o.want_cause == 2 ? "illegal" : o.want_cause == 1 ? "fetch fault" : "access fault");
                cnt[V_PASS]++;
            }
        }
        fclose(f);
    }
    if (kind == REF_PROBE)
        printf("bilisa64 probe: %u eligible, %u xfail-eligible, %u skip\n", cnt[V_PASS], cnt[V_XFAIL],
               cnt[V_SKIP]);
    else
        printf("bilisa64 %s differential: %u pass, %u fail, %u xfail, %u xpass, %u skip\n",
           kind == REF_SPIKE ? "spike" : kind == REF_QEMU ? "qemu" : "probe", cnt[V_PASS], cnt[V_FAIL],
           cnt[V_XFAIL], cnt[V_XPASS], cnt[V_SKIP]);
    if (only && cnt[V_PASS] + cnt[V_FAIL] + cnt[V_XFAIL] + cnt[V_XPASS] + cnt[V_SKIP] == 0) {
        fprintf(stderr, "no case named %s\n", only);
        return 1;
    }
    if (kind == REF_PROBE) return 0;
    if (cnt[V_FAIL] || cnt[V_XPASS] || cnt[V_PASS] == 0) return 2;
    return 0;
}
