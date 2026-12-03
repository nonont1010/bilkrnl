/* Host harness: BilISA C oracle vs Spike log-commits.
 *
 * Modes:
 *   - Prologue (default): RV32I prefix up to first custom/SYSTEM; EBREAK or JAL spin.
 *   - Sealed (--sealed): full v2_*_pass image; custom-3 → NOP shim for Spike (successful
 *     bil.weaken / bil.out / bil.out_buf are architectural NOPs on x[]/mem); BilISA runs the
 *     real custom-3 image. Compare regs + PC at EBREAK.
 *
 * Two memory maps (prologue):
 *   - High (default): RAM @ 0x8000 for register-only prefixes (stock Spike + DM / EBREAK).
 *   - Low: RAM @ 0 with --no-dm --disable-dtb for prefixes that load guest DATA below 0x8000
 *     (debug-module occupies [0,0x1000) otherwise). Spike ELF ends in a JAL spin; --instructions
 *     caps the run. BilISA still sees EBREAK→Halt on the same architectural state.
 * Sealed mode always uses RAM@0 (DATA@0x100).
 */
#define _POSIX_C_SOURCE 200809L
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <ctype.h>
#include <limits.h>

#include "../bil_bilisa.h"

#ifndef BILISA_SPIKE_RAM_BASE
#define BILISA_SPIKE_RAM_BASE 0x8000u
#endif

#define MAX_CODE 4096u
#define MAX_LOG (512u * 1024u)
#define LOW_RAM_SIZE 0x10000u
#define OP_CUSTOM3 0x7bu
#define EBREAK_WORD 0x00100073u
#define NOP_WORD 0x00000013u
#define SEALED_CODE_LIMIT 0x100u

static int is_rv32i_opcode(uint8_t op)
{
    switch (op) {
    case 0x03:
    case 0x13:
    case 0x17:
    case 0x23:
    case 0x33:
    case 0x37:
    case 0x63:
    case 0x67:
    case 0x6f:
        return 1;
    default:
        return 0;
    }
}

/* Custom-0..3 and anything else stop the extractable RV32I prefix. */
static uint32_t rv32i_prefix_len(const uint8_t *code, uint32_t n)
{
    uint32_t off = 0;
    while (off + 4u <= n) {
        uint32_t w;
        memcpy(&w, code + off, 4);
        uint8_t op = (uint8_t)(w & 0x7fu);
        if (op == 0x73) {
            break;
        }
        if (!is_rv32i_opcode(op)) {
            break;
        }
        off += 4u;
    }
    return off;
}

static int32_t i_imm(uint32_t w)
{
    int32_t imm = (int32_t)(w >> 20);
    if ((imm & 0x800) != 0) {
        imm |= (int32_t)0xfffff000;
    }
    return imm;
}

static int32_t b_imm(uint32_t w)
{
    int32_t imm = (int32_t)(((w >> 31) & 1u) << 12 | ((w >> 25) & 0x3fu) << 5 | ((w >> 8) & 0xfu) << 1 |
                            ((w >> 7) & 1u) << 11);
    if ((imm & 0x1000) != 0) {
        imm |= (int32_t)0xffffe000;
    }
    return imm;
}

static int32_t j_imm(uint32_t w)
{
    int32_t imm = (int32_t)(((w >> 31) & 1u) << 20 | ((w >> 12) & 0xffu) << 12 | ((w >> 20) & 1u) << 11 |
                            ((w >> 21) & 0x3ffu) << 1);
    if ((imm & 0x100000) != 0) {
        imm |= (int32_t)0xfff00000;
    }
    return imm;
}

/* Concrete RV32I walk on the fixture image: 1 if taken path leaves [0, prefix_len]. */
static int prefix_exec_escapes(const uint8_t *img, uint32_t img_len, uint32_t prefix_len, uint64_t max_steps)
{
    uint32_t x[32];
    memset(x, 0, sizeof(x));
    uint32_t pc = 0;
    uint64_t steps = 0;
    if (max_steps == 0) {
        max_steps = 1024;
    }
    while (steps++ < max_steps) {
        if (pc == prefix_len) {
            return 0; /* would hit inserted halt */
        }
        if (pc > prefix_len || pc + 4u > img_len) {
            return 1;
        }
        uint32_t w;
        memcpy(&w, img + pc, 4);
        uint8_t op = (uint8_t)(w & 0x7fu);
        uint8_t rd = (uint8_t)((w >> 7) & 0x1fu);
        uint8_t f3 = (uint8_t)((w >> 12) & 7u);
        uint8_t rs1 = (uint8_t)((w >> 15) & 0x1fu);
        uint8_t rs2 = (uint8_t)((w >> 20) & 0x1fu);
        uint32_t next = pc + 4u;
        x[0] = 0;

        if (op == 0x37) { /* LUI */
            if (rd) {
                x[rd] = w & 0xfffff000u;
            }
        } else if (op == 0x17) { /* AUIPC */
            if (rd) {
                x[rd] = pc + (w & 0xfffff000u);
            }
        } else if (op == 0x13) {
            int32_t imm = i_imm(w);
            uint32_t a = x[rs1];
            uint32_t r = 0;
            switch (f3) {
            case 0:
                r = a + (uint32_t)imm;
                break;
            case 2:
                r = ((int32_t)a < imm) ? 1u : 0u;
                break;
            case 3:
                r = (a < (uint32_t)imm) ? 1u : 0u;
                break;
            case 4:
                r = a ^ (uint32_t)imm;
                break;
            case 6:
                r = a | (uint32_t)imm;
                break;
            case 7:
                r = a & (uint32_t)imm;
                break;
            case 1:
                r = a << (imm & 31);
                break;
            case 5:
                if ((w & 0x40000000u) != 0) {
                    r = (uint32_t)((int32_t)a >> (imm & 31));
                } else {
                    r = a >> (imm & 31);
                }
                break;
            default:
                return 1;
            }
            if (rd) {
                x[rd] = r;
            }
        } else if (op == 0x33) {
            uint32_t a = x[rs1], b = x[rs2], r = 0;
            int funct7 = (int)((w >> 25) & 0x7fu);
            switch (f3) {
            case 0:
                r = funct7 == 0x20 ? a - b : a + b;
                break;
            case 1:
                r = a << (b & 31);
                break;
            case 2:
                r = ((int32_t)a < (int32_t)b) ? 1u : 0u;
                break;
            case 3:
                r = (a < b) ? 1u : 0u;
                break;
            case 4:
                r = a ^ b;
                break;
            case 5:
                r = funct7 == 0x20 ? (uint32_t)((int32_t)a >> (b & 31)) : (a >> (b & 31));
                break;
            case 6:
                r = a | b;
                break;
            case 7:
                r = a & b;
                break;
            default:
                return 1;
            }
            if (rd) {
                x[rd] = r;
            }
        } else if (op == 0x03) {
            uint32_t addr = x[rs1] + (uint32_t)i_imm(w);
            if (addr >= img_len) {
                return 1;
            }
            uint32_t r = 0;
            if (f3 == 0) { /* lb */
                int8_t v = (int8_t)img[addr];
                r = (uint32_t)(int32_t)v;
            } else if (f3 == 1) { /* lh */
                if (addr + 1 >= img_len) {
                    return 1;
                }
                int16_t v;
                memcpy(&v, img + addr, 2);
                r = (uint32_t)(int32_t)v;
            } else if (f3 == 2) { /* lw */
                if (addr + 3 >= img_len) {
                    return 1;
                }
                memcpy(&r, img + addr, 4);
            } else if (f3 == 4) { /* lbu */
                r = img[addr];
            } else if (f3 == 5) { /* lhu */
                if (addr + 1 >= img_len) {
                    return 1;
                }
                uint16_t v;
                memcpy(&v, img + addr, 2);
                r = v;
            } else {
                return 1;
            }
            if (rd) {
                x[rd] = r;
            }
        } else if (op == 0x23) {
            /* stores: update local image copy not needed for escape check; ignore */
            ;
        } else if (op == 0x63) {
            int32_t imm = b_imm(w);
            uint32_t a = x[rs1], b = x[rs2];
            int take = 0;
            switch (f3) {
            case 0:
                take = a == b;
                break;
            case 1:
                take = a != b;
                break;
            case 4:
                take = (int32_t)a < (int32_t)b;
                break;
            case 5:
                take = (int32_t)a >= (int32_t)b;
                break;
            case 6:
                take = a < b;
                break;
            case 7:
                take = a >= b;
                break;
            default:
                return 1;
            }
            if (take) {
                next = (uint32_t)((int32_t)pc + imm);
            }
        } else if (op == 0x6f) {
            if (rd) {
                x[rd] = pc + 4u;
            }
            next = (uint32_t)((int32_t)pc + j_imm(w));
        } else if (op == 0x67) {
            return 1; /* jalr */
        } else {
            return 1;
        }
        x[0] = 0;
        pc = next;
    }
    return 1; /* step budget */
}

/* Walk the RV32I prefix with a lui/addi-only reg model; reject loads below spike_base. */
static int prefix_has_abs_load(const uint8_t *code, uint32_t prefix_len, uint32_t spike_base)
{
    uint32_t reg[32];
    uint8_t known[32];
    memset(reg, 0, sizeof(reg));
    memset(known, 0, sizeof(known));
    known[0] = 1;

    uint32_t off = 0;
    while (off + 4u <= prefix_len) {
        uint32_t w;
        memcpy(&w, code + off, 4);
        uint8_t op = (uint8_t)(w & 0x7fu);
        uint8_t rd = (uint8_t)((w >> 7) & 0x1fu);
        uint8_t rs1 = (uint8_t)((w >> 15) & 0x1fu);

        if (op == 0x37) { /* lui */
            reg[rd] = w & 0xfffff000u;
            known[rd] = 1;
        } else if (op == 0x13 && ((w >> 12) & 7u) == 0) { /* addi */
            uint32_t base = known[rs1] ? reg[rs1] : 0;
            if (rs1 != 0 && !known[rs1]) {
                known[rd] = 0;
            } else {
                reg[rd] = base + (uint32_t)i_imm(w);
                known[rd] = 1;
            }
        } else if (op == 0x03) {
            uint32_t base = (rs1 == 0 || known[rs1]) ? (rs1 == 0 ? 0u : reg[rs1]) : 0xffffffffu;
            uint32_t eff = base + (uint32_t)i_imm(w);
            if (rs1 != 0 && !known[rs1]) {
                /* Unknown base may point at guest RAM below spike_base (e.g. DATA@0x100). */
                return 1;
            }
            if (eff < spike_base) {
                return 1;
            }
        }
        off += 4u;
    }
    return 0;
}

static int bil_run(const uint8_t *code, uint32_t code_len, uint32_t entry, BilBudget b, uint8_t caps,
                   uint32_t x[32], uint32_t *pc_out)
{
    BilIsaVm vm;
    BilIsaResult res;
    memset(&vm, 0, sizeof(vm));
    if (bil_bilisa_init(&vm, code, code_len, entry, b, caps) != 0) {
        return -1;
    }
    bil_bilisa_run(&vm, &res);
    for (int i = 0; i < 32; i++) {
        x[i] = vm.x[i];
    }
    *pc_out = vm.pc;
    bil_bilisa_result_free(&res);
    bil_bilisa_zeroize(&vm);
    bil_bilisa_free(&vm);
    return 0;
}

typedef struct {
    uint32_t x[32];
    int have_x[32];
    uint32_t last_pc;
    int have_pc;
} spike_regset;

static void spike_regset_init(spike_regset *s)
{
    memset(s, 0, sizeof(*s));
}

static int parse_u32_hex(const char *s, uint32_t *v)
{
    char *end = NULL;
    unsigned long x = strtoul(s, &end, 16);
    if (end == s || (end != NULL && *end != '\0' && !isspace((unsigned char)*end))) {
        if (end != NULL && *end == '\0') {
            ;
        } else if (end != NULL && isspace((unsigned char)*end)) {
            ;
        } else {
            return -1;
        }
    }
    *v = (uint32_t)x;
    return 0;
}

static void parse_log_commits(const char *log, uint32_t ram_base, uint32_t ram_end, spike_regset *regs)
{
    const char *p = log;
    while (p != NULL && *p != '\0') {
        const char *line = p;
        p = strchr(p, '\n');
        if (p != NULL) {
            p++;
        }
        if (strncmp(line, "core", 4) != 0) {
            continue;
        }
        const char *pc_mark = strstr(line, " 0x");
        if (pc_mark == NULL) {
            continue;
        }
        pc_mark += 3;
        uint32_t pc = 0;
        if (parse_u32_hex(pc_mark, &pc) != 0) {
            continue;
        }
        if (pc < ram_base || pc >= ram_end) {
            continue;
        }
        regs->last_pc = pc;
        regs->have_pc = 1;
        const char *xpos = strstr(line, ") x");
        while (xpos != NULL) {
            xpos += 3;
            int reg = (int)strtoul(xpos, (char **)&xpos, 10);
            if (reg < 0 || reg > 31) {
                break;
            }
            while (xpos != NULL && *xpos != '\0' && (*xpos == ' ')) {
                xpos++;
            }
            if (xpos == NULL || *xpos == '\0') {
                break;
            }
            uint32_t val = 0;
            if (parse_u32_hex(xpos, &val) == 0) {
                regs->x[reg] = val;
                regs->have_x[reg] = 1;
            }
            xpos = strstr(xpos, " x");
        }
    }
}

static int write_payload_bin(const char *path, const uint8_t *img, uint32_t n)
{
    FILE *f = fopen(path, "wb");
    if (f == NULL) {
        return -1;
    }
    if (fwrite(img, 1, n, f) != n) {
        fclose(f);
        return -1;
    }
    fclose(f);
    return 0;
}

static int compare_reg_pc(const uint32_t bx[32], uint32_t b_pc, uint32_t b_entry, const spike_regset *spike,
                          uint32_t spike_base, const char *name)
{
    int ok = 1;
    for (int i = 0; i < 32; i++) {
        if (!spike->have_x[i]) {
            continue;
        }
        if (bx[i] != spike->x[i]) {
            fprintf(stderr, "%s: x%d oracle 0x%08x spike 0x%08x\n", name, i, bx[i], spike->x[i]);
            ok = 0;
        }
    }
    if (spike->have_pc) {
        uint32_t b_rel = b_pc - b_entry;
        uint32_t s_rel = spike->last_pc - spike_base;
        int pc_ok = (b_rel == s_rel) || (b_rel == s_rel + 4u);
        if (!pc_ok) {
            fprintf(stderr, "%s: pc oracle rel 0x%x spike rel 0x%x (oracle pc 0x%x spike pc 0x%x)\n", name,
                    b_rel, s_rel, b_pc, spike->last_pc);
            ok = 0;
        }
    } else {
        fprintf(stderr, "%s: spike log had no commits in RAM window\n", name);
        ok = 0;
    }
    return ok ? 0 : -1;
}

static int load_fixture(const char *fixture, uint8_t *raw, uint32_t *code_len_out)
{
    FILE *f = fopen(fixture, "rb");
    if (f == NULL) {
        perror(fixture);
        return -1;
    }
    size_t nread = fread(raw, 1, MAX_CODE, f);
    fclose(f);
    if (nread < 4 || nread > MAX_CODE) {
        fprintf(stderr, "fixture size %zu out of range\n", nread);
        return -1;
    }
    uint32_t code_len = (uint32_t)nread;
    while (code_len > 0 && raw[code_len - 1] == 0) {
        code_len--;
    }
    *code_len_out = code_len;
    return 0;
}

static uint32_t find_ebreak_pc(const uint8_t *img, uint32_t n)
{
    uint32_t lim = n < SEALED_CODE_LIMIT ? n : SEALED_CODE_LIMIT;
    uint32_t off;
    for (off = 0; off + 4u <= lim; off += 4u) {
        uint32_t w;
        memcpy(&w, img + off, 4);
        if (w == EBREAK_WORD) {
            return off;
        }
    }
    return UINT32_MAX;
}

static int count_custom3(const uint8_t *img, uint32_t halt_pc)
{
    int n = 0;
    uint32_t off;
    for (off = 0; off + 4u <= halt_pc; off += 4u) {
        uint32_t w;
        memcpy(&w, img + off, 4);
        if ((w & 0x7fu) == OP_CUSTOM3) {
            n++;
        }
    }
    return n;
}

/* Replace custom-3 words before halt with addi x0,x0,0 (arch-NOP for pass paths). */
static int shim_custom3_nops(uint8_t *img, uint32_t halt_pc)
{
    int n = 0;
    uint32_t off;
    for (off = 0; off + 4u <= halt_pc; off += 4u) {
        uint32_t w;
        memcpy(&w, img + off, 4);
        if ((w & 0x7fu) == OP_CUSTOM3) {
            uint32_t nop = NOP_WORD;
            memcpy(img + off, &nop, 4);
            n++;
        }
    }
    return n;
}

/* Returns 0 if an RV32I prefix is extractable (high or low map); 3 if not.
 * With sealed=1: requires EBREAK + ≥1 custom-3 before it. */
static int probe_fixture(const char *fixture, int sealed)
{
    uint8_t raw[MAX_CODE];
    uint32_t code_len = 0;
    const char *tag;
    if (load_fixture(fixture, raw, &code_len) != 0) {
        return 2;
    }
    tag = strrchr(fixture, '/');
    tag = tag ? tag + 1 : fixture;
    if (sealed) {
        uint32_t halt = find_ebreak_pc(raw, code_len);
        int c3;
        if (halt == UINT32_MAX) {
            fprintf(stderr, "no EBREAK in sealed code window: %s\n", fixture);
            return 3;
        }
        c3 = count_custom3(raw, halt);
        if (c3 < 1) {
            fprintf(stderr, "no custom-3 before EBREAK: %s\n", fixture);
            return 3;
        }
        printf("PROBE_OK %s sealed full (halt@0x%x, %d custom-3, Spike RAM@0 NOP-shim)\n", tag, halt, c3);
        return 0;
    }
    {
        uint32_t prefix = rv32i_prefix_len(raw, code_len);
        if (prefix == 0 || prefix > code_len) {
            fprintf(stderr, "no RV32I prefix in %s\n", fixture);
            return 3;
        }
        if (prefix_exec_escapes(raw, code_len < MAX_CODE ? code_len : MAX_CODE, prefix, 4096)) {
            fprintf(stderr, "prefix taken-path escapes past first custom/SYSTEM: %s\n", fixture);
            return 3;
        }
        if (prefix_has_abs_load(raw, prefix, BILISA_SPIKE_RAM_BASE)) {
            printf("PROBE_OK %s RV32I prefix %u bytes (Spike RAM@0 --no-dm)\n", tag, prefix);
        } else {
            printf("PROBE_OK %s RV32I prefix %u bytes (Spike RAM@0x%x)\n", tag, prefix, BILISA_SPIKE_RAM_BASE);
        }
    }
    return 0;
}

static int run_spike_capture(const char *cmd, uint32_t ram_base, uint32_t ram_end, spike_regset *sr)
{
    FILE *sp = popen(cmd, "r");
    if (sp == NULL) {
        perror("popen");
        return -1;
    }
    char *log = (char *)malloc(MAX_LOG);
    if (log == NULL) {
        pclose(sp);
        return -1;
    }
    size_t total = 0;
    while (total + 1 < MAX_LOG) {
        size_t nr = fread(log + total, 1, MAX_LOG - 1 - total, sp);
        if (nr == 0) {
            break;
        }
        total += nr;
    }
    log[total] = '\0';
    int status = pclose(sp);
    spike_regset_init(sr);
    parse_log_commits(log, ram_base, ram_end, sr);
    free(log);
    if (status != 0 && !sr->have_pc) {
        fprintf(stderr, "spike exited %d without commits (cmd failed)\n", status);
        return -1;
    }
    return 0;
}

static int run_sealed(const char *spike, const char *gcc, const char *diff_dir, const char *fixture,
                      uint8_t caps, BilBudget budget)
{
    uint8_t raw[MAX_CODE];
    uint32_t code_len = 0;
    uint32_t halt;
    int c3;
    uint8_t prog_bil[MAX_CODE];
    uint8_t prog_spike[MAX_CODE];
    uint32_t bil_len;
    uint32_t x_bil[32];
    uint32_t pc_bil = 0;
    char payload_path[512];
    char elf_path[512];
    char cmd[4096];
    unsigned long insn_cap;
    spike_regset sr;
    const char *tag;
    int shim_n;

    if (load_fixture(fixture, raw, &code_len) != 0) {
        return 2;
    }
    halt = find_ebreak_pc(raw, code_len);
    if (halt == UINT32_MAX) {
        fprintf(stderr, "sealed: no EBREAK in code window: %s\n", fixture);
        return 3;
    }
    c3 = count_custom3(raw, halt);
    if (c3 < 1) {
        fprintf(stderr, "sealed: no custom-3 before EBREAK: %s\n", fixture);
        return 3;
    }

    /* BilISA: full fixture including real custom-3 + EBREAK + DATA@0x100. */
    memset(prog_bil, 0, sizeof(prog_bil));
    memcpy(prog_bil, raw, code_len);
    bil_len = code_len;
    if (bil_run(prog_bil, bil_len, 0, budget, caps, x_bil, &pc_bil) != 0) {
        fprintf(stderr, "bil_bilisa oracle failed\n");
        return 2;
    }
    if (pc_bil != halt) {
        fprintf(stderr, "sealed: oracle pc 0x%x != EBREAK 0x%x (fault/early exit?)\n", pc_bil, halt);
        return 2;
    }

    /* Spike: NOP-shim custom-3; JAL spin at halt (no DM). */
    memset(prog_spike, 0, sizeof(prog_spike));
    memcpy(prog_spike, raw, code_len);
    shim_n = shim_custom3_nops(prog_spike, halt);
    prog_spike[halt + 0] = 0x6f;
    prog_spike[halt + 1] = 0x00;
    prog_spike[halt + 2] = 0x00;
    prog_spike[halt + 3] = 0x00;

    snprintf(payload_path, sizeof(payload_path), "%s/payload.bin", diff_dir);
    snprintf(elf_path, sizeof(elf_path), "%s/payload.elf", diff_dir);
    if (write_payload_bin(payload_path, prog_spike, code_len) != 0) {
        return 2;
    }
    snprintf(cmd, sizeof(cmd),
             "cd '%s' && '%s' -march=rv32im -mabi=ilp32 -nostdlib -nostartfiles -T link_low.ld "
             "embed_code.S -o payload.elf",
             diff_dir, gcc);
    if (system(cmd) != 0) {
        fprintf(stderr, "riscv gcc failed (sealed embed ELF @0)\n");
        return 2;
    }
    insn_cap = (unsigned long)budget.max_cycles;
    if (insn_cap < 32ul) {
        insn_cap = 32ul;
    }
    if (insn_cap > 100000ul) {
        insn_cap = 100000ul;
    }
    /* Budget enough NOPs + RV32I; spin burns remaining instructions. */
    insn_cap += (unsigned long)shim_n + 8ul;
    snprintf(cmd, sizeof(cmd),
             "timeout 8 '%s' --no-dm --disable-dtb --log-commits --isa=RV32I "
             "-m0x0:0x%lx --pc=0x0 --instructions=%lu '%s' 2>&1",
             spike, (unsigned long)LOW_RAM_SIZE, insn_cap, elf_path);
    if (run_spike_capture(cmd, 0, LOW_RAM_SIZE, &sr) != 0) {
        return 2;
    }

    tag = strrchr(fixture, '/');
    tag = tag ? tag + 1 : fixture;
    if (compare_reg_pc(x_bil, pc_bil, 0, &sr, 0, tag) != 0) {
        return 2;
    }
    printf("OK %s sealed full halt@0x%x (%d custom-3 NOP-shim) [RAM@0/--no-dm]: bil vs spike "
           "x[0..31]/pc rel match\n",
           tag, halt, shim_n);
    return 0;
}

int main(int argc, char **argv)
{
    int sealed = 0;
    int argi = 1;
    const char *spike;
    const char *gcc;
    const char *diff_dir;
    const char *fixture;
    uint8_t caps;
    BilBudget budget;

    if (argi < argc && strcmp(argv[argi], "--sealed") == 0) {
        sealed = 1;
        argi++;
    }
    if (argi + 1 < argc && strcmp(argv[argi], "--probe-only") == 0) {
        return probe_fixture(argv[argi + 1], sealed);
    }
    if (argc - argi < 8) {
        fprintf(stderr,
                "usage: %s [--sealed] --probe-only <fixture.bin>\n"
                "   or %s [--sealed] <spike> <riscv-gcc> <spike_diff_dir> <fixture.bin> <caps> "
                "<max_cycles> <max_out> <pages>\n",
                argv[0], argv[0]);
        return 2;
    }
    spike = argv[argi];
    gcc = argv[argi + 1];
    diff_dir = argv[argi + 2];
    fixture = argv[argi + 3];
    caps = (uint8_t)strtoul(argv[argi + 4], NULL, 10);
    memset(&budget, 0, sizeof(budget));
    budget.max_cycles = strtoull(argv[argi + 5], NULL, 10);
    budget.max_out_bytes = (uint32_t)strtoul(argv[argi + 6], NULL, 10);
    budget.max_mem_pages = (uint32_t)strtoul(argv[argi + 7], NULL, 10);

    if (sealed) {
        return run_sealed(spike, gcc, diff_dir, fixture, caps, budget);
    }

    {
        uint8_t raw[MAX_CODE];
        uint32_t code_len = 0;
        uint32_t prefix;
        int low_ram;
        uint8_t prog_bil[MAX_CODE];
        uint32_t bil_len;
        uint32_t x_bil[32];
        uint32_t pc_bil = 0;
        char payload_path[512];
        char elf_path[512];
        char cmd[4096];
        uint32_t spike_base;
        uint32_t spike_end;
        const char *map_tag;
        spike_regset sr;
        const char *tag;

        if (load_fixture(fixture, raw, &code_len) != 0) {
            return 2;
        }

        prefix = rv32i_prefix_len(raw, code_len);
        if (prefix == 0 || prefix > code_len) {
            fprintf(stderr, "no RV32I prefix in %s\n", fixture);
            return 3;
        }
        if (prefix_exec_escapes(raw, code_len < MAX_CODE ? code_len : MAX_CODE, prefix,
                                budget.max_cycles ? budget.max_cycles : 4096)) {
            fprintf(stderr, "prefix taken-path escapes past first custom/SYSTEM (unsupported): %s\n",
                    fixture);
            return 3;
        }
        low_ram = prefix_has_abs_load(raw, prefix, BILISA_SPIKE_RAM_BASE);

        /* BilISA image: preserve fixture bytes (DATA@0x100 etc.), EBREAK at prefix end. */
        if (low_ram) {
            memset(prog_bil, 0, sizeof(prog_bil));
            memcpy(prog_bil, raw, code_len);
            bil_len = code_len < prefix + 4u ? prefix + 4u : code_len;
            if (bil_len > MAX_CODE) {
                bil_len = MAX_CODE;
            }
            prog_bil[prefix + 0] = 0x73;
            prog_bil[prefix + 1] = 0x00;
            prog_bil[prefix + 2] = 0x10;
            prog_bil[prefix + 3] = 0x00;
        } else {
            memcpy(prog_bil, raw, prefix);
            prog_bil[prefix + 0] = 0x73;
            prog_bil[prefix + 1] = 0x00;
            prog_bil[prefix + 2] = 0x10;
            prog_bil[prefix + 3] = 0x00;
            bil_len = prefix + 4u;
        }

        if (bil_run(prog_bil, bil_len, 0, budget, caps, x_bil, &pc_bil) != 0) {
            fprintf(stderr, "bil_bilisa oracle failed\n");
            return 2;
        }

        snprintf(payload_path, sizeof(payload_path), "%s/payload.bin", diff_dir);
        snprintf(elf_path, sizeof(elf_path), "%s/payload.elf", diff_dir);

        if (low_ram) {
            uint8_t prog_spike[MAX_CODE];
            uint32_t spike_len;
            unsigned long insn_cap;
            memset(prog_spike, 0, sizeof(prog_spike));
            memcpy(prog_spike, raw, code_len);
            spike_len = code_len < prefix + 4u ? prefix + 4u : code_len;
            if (spike_len > MAX_CODE) {
                spike_len = MAX_CODE;
            }
            prog_spike[prefix + 0] = 0x6f;
            prog_spike[prefix + 1] = 0x00;
            prog_spike[prefix + 2] = 0x00;
            prog_spike[prefix + 3] = 0x00;
            if (write_payload_bin(payload_path, prog_spike, spike_len) != 0) {
                return 2;
            }
            snprintf(cmd, sizeof(cmd),
                     "cd '%s' && '%s' -march=rv32im -mabi=ilp32 -nostdlib -nostartfiles -T link_low.ld "
                     "embed_code.S -o payload.elf",
                     diff_dir, gcc);
            if (system(cmd) != 0) {
                fprintf(stderr, "riscv gcc failed (embed ELF @0)\n");
                return 2;
            }
            insn_cap = (unsigned long)budget.max_cycles;
            if (insn_cap < 32ul) {
                insn_cap = 32ul;
            }
            if (insn_cap > 100000ul) {
                insn_cap = 100000ul;
            }
            snprintf(cmd, sizeof(cmd),
                     "timeout 8 '%s' --no-dm --disable-dtb --log-commits --isa=RV32I "
                     "-m0x0:0x%lx --pc=0x0 --instructions=%lu '%s' 2>&1",
                     spike, (unsigned long)LOW_RAM_SIZE, insn_cap, elf_path);
            spike_base = 0;
            spike_end = LOW_RAM_SIZE;
            map_tag = "RAM@0/--no-dm";
        } else {
            uint8_t prog_spike[MAX_CODE + 4u];
            uint32_t spike_len;
            memcpy(prog_spike, raw, prefix);
            prog_spike[prefix + 0] = 0x73;
            prog_spike[prefix + 1] = 0x00;
            prog_spike[prefix + 2] = 0x10;
            prog_spike[prefix + 3] = 0x00;
            spike_len = prefix + 4u;
            if (write_payload_bin(payload_path, prog_spike, spike_len) != 0) {
                return 2;
            }
            snprintf(cmd, sizeof(cmd),
                     "cd '%s' && '%s' -march=rv32im -mabi=ilp32 -nostdlib -nostartfiles -T link_spike.ld "
                     "embed_code.S -o payload.elf",
                     diff_dir, gcc);
            if (system(cmd) != 0) {
                fprintf(stderr, "riscv gcc failed (embed ELF)\n");
                return 2;
            }
            snprintf(cmd, sizeof(cmd),
                     "timeout 5 '%s' --log-commits --isa=RV32I -m0x%lx:0x10000 --pc=0x%lx '%s' 2>&1", spike,
                     (unsigned long)BILISA_SPIKE_RAM_BASE, (unsigned long)BILISA_SPIKE_RAM_BASE, elf_path);
            spike_base = BILISA_SPIKE_RAM_BASE;
            spike_end = BILISA_SPIKE_RAM_BASE + 0x10000u;
            map_tag = "RAM@0x8000";
        }

        if (run_spike_capture(cmd, spike_base, spike_end, &sr) != 0) {
            return 2;
        }

        tag = strrchr(fixture, '/');
        tag = tag ? tag + 1 : fixture;
        if (compare_reg_pc(x_bil, pc_bil, 0, &sr, spike_base, tag) != 0) {
            return 2;
        }

        printf("OK %s RV32I prefix %u bytes [%s]: bil vs spike x[0..31]/pc rel match\n", tag, prefix,
               map_tag);
        return 0;
    }
}
