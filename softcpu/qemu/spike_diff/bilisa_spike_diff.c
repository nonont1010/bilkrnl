/* Host harness: BilISA C oracle vs Spike log-commits on an RV32I prologue slice. */
#define _POSIX_C_SOURCE 200809L
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <ctype.h>

#include "../bil_bilisa.h"

#ifndef BILISA_SPIKE_RAM_BASE
#define BILISA_SPIKE_RAM_BASE 0x8000u
#endif

#define MAX_CODE 4096u
#define MAX_LOG (512u * 1024u)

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

/* Returns 0 if an RV32I prefix is extractable for Spike@0x8000; 2 if not. */
static int probe_fixture(const char *fixture)
{
    uint8_t raw[MAX_CODE];
    FILE *f = fopen(fixture, "rb");
    if (f == NULL) {
        perror(fixture);
        return 2;
    }
    size_t nread = fread(raw, 1, sizeof(raw), f);
    fclose(f);
    if (nread < 4 || nread > MAX_CODE) {
        fprintf(stderr, "fixture size %zu out of range\n", nread);
        return 2;
    }
    uint32_t code_len = (uint32_t)nread;
    while (code_len > 0 && raw[code_len - 1] == 0) {
        code_len--;
    }
    uint32_t prefix = rv32i_prefix_len(raw, code_len);
    if (prefix == 0 || prefix > code_len) {
        fprintf(stderr, "no RV32I prefix in %s\n", fixture);
        return 2;
    }
    if (prefix_has_abs_load(raw, prefix, BILISA_SPIKE_RAM_BASE)) {
        fprintf(stderr, "prefix needs RAM below 0x%x: %s\n", BILISA_SPIKE_RAM_BASE, fixture);
        return 2;
    }
    const char *tag = strrchr(fixture, '/');
    tag = tag ? tag + 1 : fixture;
    printf("PROBE_OK %s RV32I prefix %u bytes\n", tag, prefix);
    return 0;
}

int main(int argc, char **argv)
{
    if (argc >= 3 && strcmp(argv[1], "--probe-only") == 0) {
        return probe_fixture(argv[2]);
    }
    if (argc < 9) {
        fprintf(stderr,
                "usage: %s --probe-only <fixture.bin>\n"
                "   or %s <spike> <riscv-gcc> <spike_diff_dir> <fixture.bin> <caps> <max_cycles> "
                "<max_out> <pages>\n",
                argv[0], argv[0]);
        return 2;
    }
    const char *spike = argv[1];
    const char *gcc = argv[2];
    const char *diff_dir = argv[3];
    const char *fixture = argv[4];
    uint8_t caps = (uint8_t)strtoul(argv[5], NULL, 10);
    BilBudget budget;
    memset(&budget, 0, sizeof(budget));
    budget.max_cycles = strtoull(argv[6], NULL, 10);
    budget.max_out_bytes = (uint32_t)strtoul(argv[7], NULL, 10);
    budget.max_mem_pages = (uint32_t)strtoul(argv[8], NULL, 10);

    uint8_t raw[MAX_CODE];
    FILE *f = fopen(fixture, "rb");
    if (f == NULL) {
        perror(fixture);
        return 2;
    }
    size_t nread = fread(raw, 1, sizeof(raw), f);
    fclose(f);
    if (nread < 4 || nread > MAX_CODE) {
        fprintf(stderr, "fixture size %zu out of range\n", nread);
        return 2;
    }
  uint32_t code_len = (uint32_t)nread;
    while (code_len > 0 && raw[code_len - 1] == 0) {
        code_len--;
    }

    uint32_t prefix = rv32i_prefix_len(raw, code_len);
    if (prefix == 0 || prefix > code_len) {
        fprintf(stderr, "no RV32I prefix in %s\n", fixture);
        return 2;
    }
    if (prefix_has_abs_load(raw, prefix, BILISA_SPIKE_RAM_BASE)) {
        fprintf(stderr, "prefix needs RAM below 0x%x (not supported on stock Spike yet): %s\n",
                BILISA_SPIKE_RAM_BASE, fixture);
        return 2;
    }

    uint8_t prog[MAX_CODE + 4u];
    memcpy(prog, raw, prefix);
    prog[prefix + 0] = 0x73;
    prog[prefix + 1] = 0x00;
    prog[prefix + 2] = 0x10;
    prog[prefix + 3] = 0x00;
    uint32_t prog_len = prefix + 4u;

    uint32_t x_bil[32];
    uint32_t pc_bil = 0;
    if (bil_run(prog, prog_len, 0, budget, caps, x_bil, &pc_bil) != 0) {
        fprintf(stderr, "bil_bilisa oracle failed\n");
        return 2;
    }

    char payload_path[512];
    char elf_path[512];
    snprintf(payload_path, sizeof(payload_path), "%s/payload.bin", diff_dir);
    snprintf(elf_path, sizeof(elf_path), "%s/payload.elf", diff_dir);
    if (write_payload_bin(payload_path, prog, prog_len) != 0) {
        return 2;
    }

    char cmd[4096];
    snprintf(cmd, sizeof(cmd),
             "cd '%s' && '%s' -march=rv32im -mabi=ilp32 -nostdlib -nostartfiles -T link_spike.ld embed_code.S "
             "-o payload.elf",
             diff_dir, gcc);
    if (system(cmd) != 0) {
        fprintf(stderr, "riscv gcc failed (embed ELF)\n");
        return 2;
    }

    snprintf(cmd, sizeof(cmd),
             "timeout 5 '%s' --log-commits --isa=RV32I -m0x%lx:0x10000 --pc=0x%lx '%s' 2>&1", spike,
             (unsigned long)BILISA_SPIKE_RAM_BASE, (unsigned long)BILISA_SPIKE_RAM_BASE, elf_path);
    FILE *sp = popen(cmd, "r");
    if (sp == NULL) {
        perror("popen");
        return 2;
    }
    char *log = (char *)malloc(MAX_LOG);
    if (log == NULL) {
        pclose(sp);
        return 2;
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

    spike_regset sr;
    spike_regset_init(&sr);
    parse_log_commits(log, BILISA_SPIKE_RAM_BASE, BILISA_SPIKE_RAM_BASE + 0x10000u, &sr);
    free(log);

    if (status != 0 && !sr.have_pc) {
        fprintf(stderr, "spike exited %d without commits (see above)\n", status);
        return 2;
    }

    const char *tag = strrchr(fixture, '/');
    tag = tag ? tag + 1 : fixture;
    if (compare_reg_pc(x_bil, pc_bil, 0, &sr, BILISA_SPIKE_RAM_BASE, tag) != 0) {
        return 2;
    }

    printf("OK %s RV32I prefix %u bytes: bil vs spike x[0..31]/pc rel match\n", tag, prefix);
    return 0;
}