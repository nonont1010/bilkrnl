/* Host harness: BilISA C oracle vs qemu-system-riscv32 (-machine none, RAM@0).
 *
 * Modes:
 *   - Prologue (default): RV32I prefix; JAL spin at first custom/SYSTEM.
 *   - Sealed (--sealed): full v2_*_pass; custom-3 → NOP for QEMU; BilISA runs real custom-3;
 *     compare x1..x31 + PC at EBREAK.
 *
 * Fixture page preserved for DATA@0x100. Not in verify --quick.
 */
#define _POSIX_C_SOURCE 200809L
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <ctype.h>
#include <unistd.h>
#include <limits.h>

#include "../bil_bilisa.h"

#define MAX_CODE 4096u
#define MAX_LOG (2u * 1024u * 1024u)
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

static int bil_run(const uint8_t *code, uint32_t code_len, BilBudget b, uint8_t caps, uint32_t x[32],
                   uint32_t *pc_out)
{
    BilIsaVm vm;
    BilIsaResult res;
    memset(&vm, 0, sizeof(vm));
    if (bil_bilisa_init(&vm, code, code_len, 0, b, caps) != 0) {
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
    uint32_t pc;
    int have;
} qemu_regset;

static int parse_u32_hex(const char *s, uint32_t *v)
{
    char *end = NULL;
    unsigned long x = strtoul(s, &end, 16);
    if (end == s) {
        return -1;
    }
    *v = (uint32_t)x;
    return 0;
}

/* First -d cpu dump whose pc equals expect_pc (spin / halt site). */
static int parse_qemu_halt_regs(const char *log, uint32_t expect_pc, qemu_regset *out)
{
    const char *p = log;
    memset(out, 0, sizeof(*out));
    char pc_want[32];
    snprintf(pc_want, sizeof(pc_want), "%08x", expect_pc);

    while (p != NULL && *p != '\0') {
        const char *pc_line = strstr(p, "\n pc");
        if (pc_line == NULL) {
            break;
        }
        const char *hex = strstr(pc_line, "pc");
        if (hex == NULL) {
            break;
        }
        hex += 2;
        while (*hex == ' ' || *hex == '\t') {
            hex++;
        }
        uint32_t pc = 0;
        if (parse_u32_hex(hex, &pc) != 0 || pc != expect_pc) {
            p = pc_line + 1;
            continue;
        }
        /* Walk backward to block start (----) and forward for xN/ dumps. */
        const char *block = pc_line;
        while (block > log && !(block[-1] == '-' && block[0] == '-')) {
            /* find preceding "----------------" roughly: search back for "\nIN:" or start */
            block--;
        }
        const char *in = pc_line;
        while (in > log && strncmp(in, "IN:", 3) != 0) {
            in--;
        }
        if (strncmp(in, "IN:", 3) != 0) {
            in = pc_line;
        }
        const char *end = strstr(pc_line, "\n----------------");
        if (end == NULL) {
            end = pc_line + strlen(pc_line);
        }
        for (int i = 1; i < 32; i++) {
            char key[32];
            snprintf(key, sizeof(key), "x%d/", i);
            const char *xpos = strstr(in, key);
            if (xpos == NULL || xpos >= end) {
                continue;
            }
            while (xpos < end && *xpos != ' ' && *xpos != '\t' && *xpos != '\n') {
                xpos++;
            }
            while (xpos < end && (*xpos == ' ' || *xpos == '\t')) {
                xpos++;
            }
            uint32_t val = 0;
            if (xpos < end && parse_u32_hex(xpos, &val) == 0) {
                out->x[i] = val;
            }
        }
        out->x[0] = 0;
        out->pc = pc;
        out->have = 1;
        (void)pc_want;
        return 0;
    }
    return -1;
}

static int write_bin(const char *path, const uint8_t *img, uint32_t n)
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

static int load_raw(const char *fixture, uint8_t *raw, size_t cap, uint32_t *code_len_out, size_t *nread_out)
{
    FILE *f = fopen(fixture, "rb");
    size_t nread;
    uint32_t code_len;
    if (f == NULL) {
        perror(fixture);
        return -1;
    }
    nread = fread(raw, 1, cap, f);
    fclose(f);
    if (nread < 4 || nread > cap) {
        fprintf(stderr, "fixture size %zu out of range\n", nread);
        return -1;
    }
    code_len = (uint32_t)nread;
    while (code_len > 0 && raw[code_len - 1] == 0) {
        code_len--;
    }
    *code_len_out = code_len;
    if (nread_out) {
        *nread_out = nread;
    }
    return 0;
}

static int probe_fixture(const char *fixture, int sealed)
{
    uint8_t raw[MAX_CODE];
    uint32_t code_len = 0;
    const char *tag;
    if (load_raw(fixture, raw, sizeof(raw), &code_len, NULL) != 0) {
        return 3;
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
        printf("PROBE_OK %s sealed full (halt@0x%x, %d custom-3, QEMU RAM@0 NOP-shim)\n", tag, halt, c3);
        return 0;
    }
    {
        uint32_t prefix = rv32i_prefix_len(raw, code_len);
        if (prefix == 0) {
            fprintf(stderr, "no RV32I prefix in %s\n", fixture);
            return 3;
        }
        if (prefix_exec_escapes(raw, (uint32_t)(code_len < MAX_CODE ? code_len : MAX_CODE), prefix, 4096)) {
            fprintf(stderr, "prefix taken-path escapes past first custom/SYSTEM: %s\n", fixture);
            return 3;
        }
        printf("PROBE_OK %s RV32I prefix %u bytes (QEMU RAM@0)\n", tag, prefix);
    }
    return 0;
}

static int run_qemu_compare(const char *qemu, const char *diff_dir, const char *fixture, const uint8_t *raw,
                            size_t nread, uint32_t halt_pc, const uint32_t x_bil[32], uint32_t pc_bil,
                            int shim_n, int sealed)
{
    char img_path[512];
    char log_path[512];
    char cmd[4096];
    uint8_t page[4096];
    FILE *f;
    char *log;
    size_t total;
    qemu_regset qr;
    const char *tag;
    int ok = 1;
    int i;

    snprintf(img_path, sizeof(img_path), "%s/payload.bin", diff_dir);
    snprintf(log_path, sizeof(log_path), "%s/qemu.log", diff_dir);
    memset(page, 0, sizeof(page));
    memcpy(page, raw, nread > sizeof(page) ? sizeof(page) : nread);
    if (sealed) {
        (void)shim_custom3_nops(page, halt_pc);
    }
    /* jal x0, 0 — spin so QEMU stays at halt PC without ebreak storm */
    page[halt_pc + 0] = 0x6f;
    page[halt_pc + 1] = 0x00;
    page[halt_pc + 2] = 0x00;
    page[halt_pc + 3] = 0x00;
    if (write_bin(img_path, page, sizeof(page)) != 0) {
        return 2;
    }

    unlink(log_path);
    snprintf(cmd, sizeof(cmd),
             "timeout 1 '%s' -monitor none -display none -serial none "
             "-object memory-backend-ram,id=ram,size=1M "
             "-machine none,memory-backend=ram -cpu rv32 "
             "-device loader,file='%s',addr=0x0,force-raw=on "
             "-d in_asm,cpu -D '%s' </dev/null >/dev/null 2>&1 || true",
             qemu, img_path, log_path);
    if (system(cmd) != 0) {
        /* timeout(1) exits non-zero; log may still be complete enough to parse */
    }

    f = fopen(log_path, "rb");
    if (f == NULL) {
        perror(log_path);
        return 2;
    }
    log = (char *)malloc(MAX_LOG);
    if (log == NULL) {
        fclose(f);
        return 2;
    }
    total = fread(log, 1, MAX_LOG - 1, f);
    fclose(f);
    log[total] = '\0';

    if (parse_qemu_halt_regs(log, halt_pc, &qr) != 0) {
        fprintf(stderr, "qemu log: no CPU dump at halt pc 0x%x\n", halt_pc);
        free(log);
        return 2;
    }
    free(log);

    tag = strrchr(fixture, '/');
    tag = tag ? tag + 1 : fixture;
    for (i = 1; i < 32; i++) {
        if (x_bil[i] != qr.x[i]) {
            fprintf(stderr, "%s: x%d oracle 0x%08x qemu 0x%08x\n", tag, i, x_bil[i], qr.x[i]);
            ok = 0;
        }
    }
    if (pc_bil != halt_pc || qr.pc != halt_pc) {
        fprintf(stderr, "%s: pc oracle 0x%x qemu 0x%x (want halt 0x%x)\n", tag, pc_bil, qr.pc, halt_pc);
        ok = 0;
    }
    if (!ok) {
        return 2;
    }
    if (sealed) {
        printf("OK %s sealed full halt@0x%x (%d custom-3 NOP-shim) [QEMU RAM@0]: bil vs qemu "
               "x[1..31]/pc match\n",
               tag, halt_pc, shim_n);
    } else {
        printf("OK %s RV32I prefix %u bytes [QEMU RAM@0]: bil vs qemu x[1..31]/pc match\n", tag, halt_pc);
    }
    return 0;
}

int main(int argc, char **argv)
{
    int sealed = 0;
    int argi = 1;
    const char *qemu;
    const char *diff_dir;
    const char *fixture;
    uint8_t caps;
    BilBudget budget;
    uint8_t raw[MAX_CODE];
    uint32_t code_len = 0;
    size_t nread = 0;
    uint8_t prog_bil[MAX_CODE];
    uint32_t bil_len;
    uint32_t x_bil[32];
    uint32_t pc_bil = 0;
    uint32_t halt;
    int shim_n = 0;

    if (argi < argc && strcmp(argv[argi], "--sealed") == 0) {
        sealed = 1;
        argi++;
    }
    if (argi + 1 < argc && strcmp(argv[argi], "--probe-only") == 0) {
        return probe_fixture(argv[argi + 1], sealed);
    }
    if (argc - argi < 7) {
        fprintf(stderr,
                "usage: %s [--sealed] --probe-only <fixture.bin>\n"
                "   or %s [--sealed] <qemu-system-riscv32> <qemu_diff_dir> <fixture.bin> <caps> "
                "<max_cycles> <max_out> <pages>\n",
                argv[0], argv[0]);
        return 2;
    }
    qemu = argv[argi];
    diff_dir = argv[argi + 1];
    fixture = argv[argi + 2];
    caps = (uint8_t)strtoul(argv[argi + 3], NULL, 10);
    memset(&budget, 0, sizeof(budget));
    budget.max_cycles = strtoull(argv[argi + 4], NULL, 10);
    budget.max_out_bytes = (uint32_t)strtoul(argv[argi + 5], NULL, 10);
    budget.max_mem_pages = (uint32_t)strtoul(argv[argi + 6], NULL, 10);

    if (load_raw(fixture, raw, sizeof(raw), &code_len, &nread) != 0) {
        return 2;
    }

    if (sealed) {
        halt = find_ebreak_pc(raw, code_len);
        if (halt == UINT32_MAX) {
            fprintf(stderr, "sealed: no EBREAK in code window: %s\n", fixture);
            return 3;
        }
        shim_n = count_custom3(raw, halt);
        if (shim_n < 1) {
            fprintf(stderr, "sealed: no custom-3 before EBREAK: %s\n", fixture);
            return 3;
        }
        memset(prog_bil, 0, sizeof(prog_bil));
        memcpy(prog_bil, raw, code_len);
        bil_len = code_len;
        if (bil_run(prog_bil, bil_len, budget, caps, x_bil, &pc_bil) != 0) {
            fprintf(stderr, "bil_bilisa oracle failed\n");
            return 2;
        }
        if (pc_bil != halt) {
            fprintf(stderr, "sealed: oracle pc 0x%x != EBREAK 0x%x\n", pc_bil, halt);
            return 2;
        }
        return run_qemu_compare(qemu, diff_dir, fixture, raw, nread, halt, x_bil, pc_bil, shim_n, 1);
    }

    {
        uint32_t prefix = rv32i_prefix_len(raw, code_len);
        if (prefix == 0 || prefix + 4u > MAX_CODE) {
            fprintf(stderr, "no RV32I prefix in %s\n", fixture);
            return 3;
        }
        if (prefix_exec_escapes(raw, (uint32_t)(code_len < MAX_CODE ? code_len : MAX_CODE), prefix,
                                budget.max_cycles ? budget.max_cycles : 4096)) {
            fprintf(stderr, "prefix taken-path escapes past first custom/SYSTEM (unsupported): %s\n",
                    fixture);
            return 3;
        }

        memset(prog_bil, 0, sizeof(prog_bil));
        memcpy(prog_bil, raw, code_len);
        bil_len = code_len < prefix + 4u ? prefix + 4u : code_len;
        prog_bil[prefix + 0] = 0x73;
        prog_bil[prefix + 1] = 0x00;
        prog_bil[prefix + 2] = 0x10;
        prog_bil[prefix + 3] = 0x00;

        if (bil_run(prog_bil, bil_len, budget, caps, x_bil, &pc_bil) != 0) {
            fprintf(stderr, "bil_bilisa oracle failed\n");
            return 2;
        }
        return run_qemu_compare(qemu, diff_dir, fixture, raw, nread, prefix, x_bil, pc_bil, 0, 0);
    }
}
