/*
 * Host harness for the C `bilisa/2` second body (bil_bilisa.c). No QEMU, no Rust at run time.
 *
 *   make -C softcpu/qemu test-bilisa
 *
 * Part 1: C-only unit checks (init validation, hand-assembled programs, TC-14 residue).
 * Part 2: lockstep vs the Rust oracle — see lockstep_*() (fixtures under tests/bilisa/).
 */
#include "bil_bilisa.h"
#include "sha256.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int g_fail;
static int g_checks;
/* When set, lockstep cases run under tariff 2 but are compared on architectural results only
 * (exit / fault / cycles / end state): BKART2 binds tariff_id, so artifact digests differ. */
static int g_skip_artifact;

#define CHECK(cond, ...)                                                       \
    do {                                                                       \
        g_checks++;                                                            \
        if (!(cond)) {                                                         \
            fprintf(stderr, "FAIL %s:%d: ", __FILE__, __LINE__);               \
            fprintf(stderr, __VA_ARGS__);                                      \
            fprintf(stderr, "\n");                                             \
            g_fail++;                                                          \
        }                                                                      \
    } while (0)

static void put_words(uint8_t *dst, const uint32_t *w, unsigned n)
{
    unsigned i;
    for (i = 0; i < n; i++) {
        dst[i * 4 + 0] = (uint8_t)w[i];
        dst[i * 4 + 1] = (uint8_t)(w[i] >> 8);
        dst[i * 4 + 2] = (uint8_t)(w[i] >> 16);
        dst[i * 4 + 3] = (uint8_t)(w[i] >> 24);
    }
}

#define EBREAK 0x00100073u
#define ECALL 0x00000073u
#define ADDI(rd, rs1, imm) ((((uint32_t)(imm)&0xfffu) << 20) | ((rs1) << 15) | ((rd) << 7) | 0x13u)
#define BIL_OUT(rs1) ((2u << 25) | ((rs1) << 15) | 0x7bu)
#define BIL_WEAKEN(cap) ((1u << 25) | ((uint32_t)(cap) << 20) | 0x7bu)
#define SW(rs2, rs1, imm)                                                      \
    (((((uint32_t)(imm) >> 5) & 0x7fu) << 25) | ((rs2) << 20) | ((rs1) << 15) | (2u << 12) | \
     (((uint32_t)(imm)&0x1fu) << 7) | 0x23u)

static int run_prog(const uint32_t *w, unsigned n, uint8_t caps, BilBudget b, BilIsaVm *vm,
                    BilIsaResult *res)
{
    uint8_t code[256];
    int rc;
    put_words(code, w, n);
    rc = bil_bilisa_init(vm, code, n * 4u, 0, b, caps);
    if (rc != 0) {
        return rc;
    }
    bil_bilisa_run(vm, res);
    return 0;
}

static void test_init_validation(void)
{
    BilIsaVm vm;
    uint8_t code[8] = { 0 };
    BilBudget ok = { 8, 8, 1 };
    BilBudget zero_pages = { 8, 8, 0 };
    BilBudget huge = { 8, 8, 257 }; /* > 256 pages = MAX_LINEAR_BYTES */

    CHECK(bil_bilisa_init(&vm, code, 8, 0, zero_pages, BIL_CAP_COMPUTE) == (int)BILISA_FAULT_MEM_OOB,
          "zero pages");
    CHECK(bil_bilisa_init(&vm, code, 8, 0, huge, BIL_CAP_COMPUTE) == (int)BILISA_FAULT_MEM_OOB,
          "huge arena");
    CHECK(bil_bilisa_init(&vm, code, 8, 8, ok, BIL_CAP_COMPUTE) == (int)BILISA_FAULT_PC_OOB,
          "entry == code_len");
    CHECK(bil_bilisa_init(&vm, code, 8, 2, ok, BIL_CAP_COMPUTE) == (int)BILISA_FAULT_PC_OOB,
          "misaligned entry");
    CHECK(bil_bilisa_init(&vm, code, 8, 0, ok, 9) == -1, "bad cap");
    CHECK(bil_bilisa_init(&vm, code, 8, 0, ok, BIL_CAP_COMPUTE) == 0, "valid init");
    bil_bilisa_free(&vm);
}

static void test_addi42_halt(void)
{
    BilIsaVm vm;
    BilIsaResult res;
    const uint32_t prog[] = { ADDI(1, 0, 42), EBREAK };
    BilBudget b = { 64, 8, 1 };

    CHECK(run_prog(prog, 2, BIL_CAP_COMPUTE, b, &vm, &res) == 0, "init");
    CHECK(res.exit_kind == BIL_EXIT_HALT, "exit %u", res.exit_kind);
    CHECK(res.cycles == 2, "cycles %llu", (unsigned long long)res.cycles);
    CHECK(vm.x[1] == 42, "x1 = %u", vm.x[1]);
    CHECK(res.out_len == 0, "out_len");
    bil_bilisa_result_free(&res);
    bil_bilisa_free(&vm);
}

static void test_ecall_is_envcall_x0_hardwired(void)
{
    BilIsaVm vm;
    BilIsaResult res;
    const uint32_t prog[] = { ADDI(0, 0, 5), ADDI(1, 0, 9), ECALL };
    BilBudget b = { 64, 8, 1 };

    CHECK(run_prog(prog, 3, BIL_CAP_COMPUTE, b, &vm, &res) == 0, "init");
    CHECK(res.exit_kind == BIL_EXIT_FAULT && res.fault_kind == BILISA_FAULT_ENV_CALL,
          "ecall exit=%u fault=%u", res.exit_kind, res.fault_kind);
    CHECK(vm.x[0] == 0, "x0 stays zero");
    CHECK(vm.x[1] == 9, "x1");
    bil_bilisa_result_free(&res);
    bil_bilisa_free(&vm);
}

static void test_illegal_reports_word(void)
{
    BilIsaVm vm;
    BilIsaResult res;
    const uint32_t xl = (0x7fu << 25) | 0x0bu; /* custom-0, undefined funct7 => IllegalInsn */
    const uint32_t prog[] = { xl, EBREAK };
    BilBudget b = { 64, 8, 1 };

    CHECK(run_prog(prog, 2, BIL_CAP_COMPUTE, b, &vm, &res) == 0, "init");
    CHECK(res.exit_kind == BIL_EXIT_FAULT && res.fault_kind == BILISA_FAULT_ILLEGAL_INSN &&
              res.fault_payload == xl,
          "illegal payload %08x", res.fault_payload);
    bil_bilisa_result_free(&res);
    bil_bilisa_free(&vm);
}

/* TC-14 (C): a program dirtying mem / out / x / pc / caps / account; zeroize clears all. */
static void test_zeroize_manifest(void)
{
    BilIsaVm vm;
    BilIsaResult res;
    const uint32_t prog[] = { ADDI(5, 0, 0x77), BIL_OUT(5), SW(5, 0, 0x200), ADDI(31, 0, -1),
                              BIL_WEAKEN(BIL_CAP_COMPUTE), EBREAK };
    BilBudget b = { 64, 8, 1 };

    CHECK(run_prog(prog, 6, BIL_CAP_IO_OUT_BOUNDED, b, &vm, &res) == 0, "init");
    CHECK(res.exit_kind == BIL_EXIT_HALT, "exit");
    CHECK(res.out_len == 1 && res.out[0] == 0x77, "out");
    CHECK(res.caps_at_exit == BIL_CAP_COMPUTE, "caps_at_exit");
    CHECK(vm.mem[0x200] == 0x77 && vm.x[31] == 0xffffffffu && vm.out_len == 1 && vm.pc != 0 &&
              vm.caps == BIL_CAP_COMPUTE && vm.account.cycles != 0 && vm.account.out_bytes == 1,
          "control: every manifest row dirty before dispose");
    CHECK(!bil_bilisa_residue_clear(&vm), "probe sees residue before dispose");
    bil_bilisa_zeroize(&vm);
    CHECK(bil_bilisa_residue_clear(&vm), "probe clear after dispose");
    CHECK(vm.mem[0x200] == 0 && vm.mem[0] == 0 && vm.x[5] == 0 && vm.x[31] == 0 && vm.pc == 0 &&
              vm.caps == BIL_CAP_NONE && vm.out_len == 0 && vm.account.cycles == 0 &&
              vm.account.out_bytes == 0 && vm.account.mem_high_water_pages == 0,
          "each manifest row zero");
    /* result digest stays valid after dispose: it owns a copy of out */
    CHECK(res.out[0] == 0x77, "result out survives dispose");
    bil_bilisa_result_free(&res);
    bil_bilisa_free(&vm);
}

static void test_bkart2_layout(void)
{
    /* sample from digest.rs stable_prefix_and_field_widths: Halt, out "hi", cycles 0x0102..08 */
    BilIsaResult r;
    uint8_t d[32];
    uint8_t out[2] = { 'h', 'i' };

    memset(&r, 0, sizeof(r));
    r.exit_kind = BIL_EXIT_HALT;
    r.cycles = 0x0102030405060708ull;
    r.out = out;
    r.out_len = 2;
    memset(r.code_digest, 0xc0, 32);
    bil_sha256(out, 2, r.out_digest);
    CHECK(bil_bilisa_artifact_len(&r) == 96, "BKART2 len = 94 + out_len");
    bil_bilisa_artifact_digest(&r, d);
    {
        /* distinct fault codes give distinct digests */
        uint8_t d2[32];
        r.exit_kind = BIL_EXIT_FAULT;
        r.fault_kind = BILISA_FAULT_ENV_CALL;
        bil_bilisa_artifact_digest(&r, d2);
        CHECK(memcmp(d, d2, 32) != 0, "fault changes digest");
        r.fault_kind = BILISA_FAULT_MISSING_CAP;
        {
            uint8_t d3[32];
            bil_bilisa_artifact_digest(&r, d3);
            CHECK(memcmp(d2, d3, 32) != 0, "fault kinds distinct");
        }
    }
}

/* ---- M3: XL_SYS int8 tile (tariff_id = 2), C-only checks ---------------------------------- */

#define XL_OP(f7, rs1) ((((uint32_t)(f7)) << 25) | ((uint32_t)(rs1) << 15) | 0x5bu)
#define LUI(rd, imm20) ((((uint32_t)(imm20)) << 12) | ((rd) << 7) | 0x37u)
#define SB(rs2, rs1, imm)                                                      \
    (((((uint32_t)(imm) >> 5) & 0x7fu) << 25) | ((rs2) << 20) | ((rs1) << 15) | (0u << 12) | \
     (((uint32_t)(imm)&0x1fu) << 7) | 0x23u)

/* 1x1x1 tile: cfg@0x80, row desc@0x90, col desc@0xa0, C desc@0xb0, A@0xc0, B@0xc1, C@0xc4. */
static void xl_tile_image(uint8_t *mem, int8_t a, int8_t b)
{
    uint32_t cfg[4] = { 1u | (1u << 16), 1u | (32u << 16), 1u, 0u };
    uint32_t row[4] = { 0xc0u, 1u, 0u, 1u };
    uint32_t col[4] = { 0xc1u, 1u, 0u, 1u };
    uint32_t cd[4] = { 0xc4u, 1u, 0u, 4u };
    put_words(mem + 0x80, cfg, 4);
    put_words(mem + 0x90, row, 4);
    put_words(mem + 0xa0, col, 4);
    put_words(mem + 0xb0, cd, 4);
    mem[0xc0] = (uint8_t)a;
    mem[0xc1] = (uint8_t)b;
}

static int xl_run(const uint32_t *w, unsigned n, int8_t a, int8_t b, uint8_t tariff, BilBudget bud,
                  BilIsaVm *vm, BilIsaResult *res)
{
    uint8_t code[0x100];
    int rc;
    memset(code, 0, sizeof(code));
    put_words(code, w, n);
    xl_tile_image(code, a, b);
    rc = bil_bilisa_init_tariff(vm, code, sizeof(code), 0, bud, BIL_CAP_IO_OUT_BOUNDED, tariff);
    if (rc != 0) {
        return rc;
    }
    bil_bilisa_run(vm, res);
    return 0;
}

static void test_xl_tile_c_only(void)
{
    BilIsaVm vm;
    BilIsaResult res;
    BilBudget b = { 64, 8, 1 };
    const uint32_t prog[] = {
        ADDI(1, 0, 0x80), XL_OP(0x41, 1), ADDI(2, 0, 0x90), XL_OP(0x42, 2), ADDI(2, 0, 0xa0),
        XL_OP(0x43, 2), XL_OP(0x44, 0), ADDI(2, 0, 0xb0), XL_OP(0x46, 2), EBREAK
    };
    const uint32_t drain[] = { XL_OP(0x45, 0), EBREAK };
    int32_t c;
    uint8_t d1[32], d2[32];

    /* (-128) * (-128) = 16384. */
    CHECK(xl_run(prog, 10, -128, -128, BILISA_TARIFF_XL_PULSE, b, &vm, &res) == 0, "init");
    CHECK(res.exit_kind == BIL_EXIT_HALT, "xl exit %u fault %u", res.exit_kind, res.fault_kind);
    c = (int32_t)((uint32_t)vm.mem[0xc4] | ((uint32_t)vm.mem[0xc5] << 8) |
                  ((uint32_t)vm.mem[0xc6] << 16) | ((uint32_t)vm.mem[0xc7] << 24));
    CHECK(c == 16384, "C[0][0] = %d", c);
    /* 10 retires + ceil(1/4) per ingest (x2) + ceil(1/16) pulse + ceil(1/4) store = 14. */
    CHECK(res.cycles == 14, "cycles %llu", (unsigned long long)res.cycles);
    CHECK(res.tariff_id == BILISA_TARIFF_XL_PULSE, "tariff_id");
    CHECK(!bil_bilisa_residue_clear(&vm), "tile state is residue before dispose");
    bil_bilisa_artifact_digest(&res, d1);
    bil_bilisa_zeroize(&vm);
    CHECK(bil_bilisa_residue_clear(&vm), "tile residue clear after dispose");
    CHECK(vm.t_cfg == 0 && vm.t_kctr == 0 && vm.t_acc != NULL && vm.t_acc[0] == 0,
          "tile rows zeroed in place");
    /* Same result bound to tariff 1 is a different artifact (tariff_id is in BKART2). */
    res.tariff_id = BILISA_TARIFF_FLAT1;
    bil_bilisa_artifact_digest(&res, d2);
    CHECK(memcmp(d1, d2, 32) != 0, "tariff_id changes the BKART2 digest");
    bil_bilisa_result_free(&res);
    bil_bilisa_free(&vm);

    /* Surcharge overrun: 13 cycles retires the whole tile but the store surcharge overruns. */
    CHECK(xl_run(prog, 10, 1, 1, BILISA_TARIFF_XL_PULSE, (BilBudget){ 13, 8, 1 }, &vm, &res) == 0,
          "init");
    CHECK(res.exit_kind == BIL_EXIT_BUDGET_EXCEEDED && res.cycles == 14,
          "budget exit %u cycles %llu", res.exit_kind, (unsigned long long)res.cycles);
    bil_bilisa_result_free(&res);
    bil_bilisa_free(&vm);

    /* drain_acc and the whole custom-2 space under tariff 1 are IllegalInsn(word). */
    CHECK(xl_run(drain, 2, 0, 0, BILISA_TARIFF_XL_PULSE, b, &vm, &res) == 0, "init");
    CHECK(res.exit_kind == BIL_EXIT_FAULT && res.fault_kind == BILISA_FAULT_ILLEGAL_INSN &&
              res.fault_payload == drain[0],
          "drain_acc illegal under tariff 2");
    bil_bilisa_result_free(&res);
    bil_bilisa_free(&vm);
    CHECK(xl_run(prog, 10, 0, 0, BILISA_TARIFF_FLAT1, b, &vm, &res) == 0, "init");
    CHECK(res.exit_kind == BIL_EXIT_FAULT && res.fault_kind == BILISA_FAULT_ILLEGAL_INSN,
          "custom-2 illegal under tariff 1 (not ported)");
    bil_bilisa_result_free(&res);
    bil_bilisa_free(&vm);

    /* DRAFT funct7s (sync/zero/halt_tile, atomic_add_c, pulse_run) stay illegal under sealed tariffs
     * 1 and 2; only tariff 3 (BKART2 id 0xD002) decodes them. */
    {
        static const uint8_t draft_f7[] = { 0x47, 0x48, 0x49, 0x4a, 0x4b };
        unsigned i, t;
        for (i = 0; i < sizeof(draft_f7); i++) {
            for (t = BILISA_TARIFF_FLAT1; t <= BILISA_TARIFF_XL_PULSE; t++) {
                const uint32_t one[] = { XL_OP(draft_f7[i], 0), EBREAK };
                CHECK(xl_run(one, 2, 0, 0, (uint8_t)t, b, &vm, &res) == 0, "init");
                CHECK(res.exit_kind == BIL_EXIT_FAULT && res.fault_kind == BILISA_FAULT_ILLEGAL_INSN &&
                          res.fault_payload == one[0],
                      "draft op %02x illegal under tariff %u", draft_f7[i], t);
                bil_bilisa_result_free(&res);
                bil_bilisa_free(&vm);
            }
        }
        {
            /* tariff 3: draft id is bound; an unconfigured sync_tile is still illegal. */
            const uint32_t one[] = { XL_OP(0x47, 0), EBREAK };
            CHECK(xl_run(one, 2, 0, 0, BILISA_TARIFF_XL_DRAFT, b, &vm, &res) == 0, "init");
            CHECK(res.exit_kind == BIL_EXIT_FAULT && res.fault_kind == BILISA_FAULT_ILLEGAL_INSN &&
                      res.tariff_id == BILISA_TARIFF_ID_XL_DRAFT,
                  "draft sync_tile before cfg is illegal; tariff_id 0xD002");
            bil_bilisa_result_free(&res);
            bil_bilisa_free(&vm);
        }
    }
    CHECK(bil_bilisa_init_tariff(&vm, (const uint8_t *)"\0\0\0\0", 4, 0, b, BIL_CAP_COMPUTE, 4) ==
              -1,
          "unknown tariff rejected");
}

/* ---- Part 2: lockstep vs the Rust oracle ---------------------------------------------- */

static int hexval(int c)
{
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

/* Decode exactly `n` bytes of hex; returns 0 on success. */
static int hex_decode(const char *hex, uint8_t *out, size_t n)
{
    size_t i;
    for (i = 0; i < n; i++) {
        int hi = hexval(hex[i * 2]);
        int lo = hi < 0 ? -1 : hexval(hex[i * 2 + 1]);
        if (hi < 0 || lo < 0) {
            return -1;
        }
        out[i] = (uint8_t)(hi << 4 | lo);
    }
    return 0;
}

static void to_hex(const uint8_t *b, size_t n, char *out)
{
    size_t i;
    for (i = 0; i < n; i++) {
        sprintf(out + i * 2, "%02x", b[i]);
    }
    out[n * 2] = 0;
}

static uint8_t *read_file(const char *path, size_t *len)
{
    FILE *f = fopen(path, "rb");
    uint8_t *buf;
    long n;
    if (f == NULL) {
        return NULL;
    }
    fseek(f, 0, SEEK_END);
    n = ftell(f);
    fseek(f, 0, SEEK_SET);
    buf = (uint8_t *)malloc(n > 0 ? (size_t)n : 1u);
    if (buf == NULL || fread(buf, 1, (size_t)n, f) != (size_t)n) {
        fclose(f);
        free(buf);
        return NULL;
    }
    fclose(f);
    *len = (size_t)n;
    return buf;
}

/* Read a golden file's 64 hex chars into `dst` (65 bytes). */
static int read_golden(const char *dir, const char *name, const char *field, char *dst)
{
    char path[512];
    FILE *f;
    snprintf(path, sizeof(path), "%s/golden/%s.%s", dir, name, field);
    f = fopen(path, "r");
    if (f == NULL) {
        return -1;
    }
    if (fscanf(f, "%64s", dst) != 1 || strlen(dst) != 64) {
        fclose(f);
        return -1;
    }
    fclose(f);
    return 0;
}

/*
 * Run `code` under (caps, budget) and compare against the oracle's expectations. Digest
 * strings may be NULL (skipped). Also asserts TC-14: dispose clears every manifest row.
 */
static void lockstep_case(const char *name, const uint8_t *code, uint32_t code_len, uint8_t caps,
                          uint8_t tariff, BilBudget budget, unsigned want_exit, unsigned want_fault,
                          uint64_t want_cycles, const char *want_code, const char *want_out,
                          const char *want_artifact, const char *want_state)
{
    BilIsaVm vm;
    BilIsaResult res;
    uint8_t art[32];
    char got[65];
    int rc = bil_bilisa_init_tariff(&vm, code, code_len, 0, budget, caps, tariff);

    if (rc != 0) {
        CHECK(0, "%s: init rc=%d", name, rc);
        return;
    }
    bil_bilisa_run(&vm, &res);
    CHECK(res.exit_kind == want_exit, "%s: exit %u want %u", name, res.exit_kind, want_exit);
    CHECK((res.exit_kind == BIL_EXIT_FAULT ? res.fault_kind : 0u) == want_fault,
          "%s: fault %u want %u", name, res.fault_kind, want_fault);
    CHECK(res.cycles == want_cycles, "%s: cycles %llu want %llu", name,
          (unsigned long long)res.cycles, (unsigned long long)want_cycles);
    if (want_code != NULL) {
        to_hex(res.code_digest, 32, got);
        CHECK(strcmp(got, want_code) == 0, "%s: code_digest\n  got  %s\n  want %s", name, got,
              want_code);
    }
    if (want_out != NULL) {
        to_hex(res.out_digest, 32, got);
        CHECK(strcmp(got, want_out) == 0, "%s: out_digest\n  got  %s\n  want %s", name, got,
              want_out);
    }
    if (!g_skip_artifact) {
        bil_bilisa_artifact_digest(&res, art);
        to_hex(art, 32, got);
        CHECK(strcmp(got, want_artifact) == 0, "%s: artifact_digest\n  got  %s\n  want %s", name,
              got, want_artifact);
    }

    /* Full architectural end state (x0..x31, pc, memory) before dispose. */
    bil_bilisa_state_digest(&vm, art);
    to_hex(art, 32, got);
    CHECK(strcmp(got, want_state) == 0, "%s: state_digest\n  got  %s\n  want %s", name, got,
          want_state);

    bil_bilisa_zeroize(&vm);
    CHECK(bil_bilisa_residue_clear(&vm), "%s: residue after dispose", name);
    bil_bilisa_result_free(&res);
    bil_bilisa_free(&vm);
}

/* Named cases: tests/bilisa/fixtures/manifest.txt + <name>.bin + golden/<name>.*_digest. */
static void lockstep_named(const char *dir, const char *manifest, uint8_t tariff,
                           int *pass_workloads, int *total)
{
    char path[512], line[256], name[128];
    FILE *f;

    snprintf(path, sizeof(path), "%s/fixtures/%s", dir, manifest);
    f = fopen(path, "r");
    if (f == NULL) {
        CHECK(0, "cannot open %s", path);
        return;
    }
    while (fgets(line, sizeof(line), f) != NULL) {
        unsigned caps, max_out, pages, exit_tag, fault;
        unsigned long long max_cycles, cycles;
        char g_code[65], g_out[65], g_art[65], state[65];
        size_t code_len = 0;
        uint8_t *code;
        BilBudget b;
        size_t nlen;

        if (line[0] == '#' || line[0] == '\n') {
            continue;
        }
        if (sscanf(line, "%127s %u %llu %u %u %u %u %llu %64s", name, &caps, &max_cycles,
                   &max_out, &pages, &exit_tag, &fault, &cycles, state) != 9) {
            CHECK(0, "bad manifest line: %s", line);
            continue;
        }
        snprintf(path, sizeof(path), "%s/fixtures/%s.bin", dir, name);
        code = read_file(path, &code_len);
        if (code == NULL || read_golden(dir, name, "code_digest", g_code) != 0 ||
            read_golden(dir, name, "out_digest", g_out) != 0 ||
            read_golden(dir, name, "artifact_digest", g_art) != 0) {
            CHECK(0, "%s: missing image or golden", name);
            free(code);
            continue;
        }
        b.max_cycles = max_cycles;
        b.max_out_bytes = max_out;
        b.max_mem_pages = (uint16_t)pages;
        printf("lockstep %s\n", name);
        lockstep_case(name, code, (uint32_t)code_len, (uint8_t)caps, tariff, b, exit_tag, fault,
                      cycles, g_code, g_out, g_art, state);
        free(code);
        (*total)++;
        nlen = strlen(name);
        if (nlen > 5 && strcmp(name + nlen - 5, "_pass") == 0) {
            (*pass_workloads)++;
        }
    }
    fclose(f);
}

/* Random corpus: caps max_cycles max_out pages exit fault cycles artifact state code_hex */
static void lockstep_corpus(const char *dir, const char *file, uint8_t tariff, int *total)
{
    char path[512];
    static char line[32768];
    FILE *f;
    int idx = 0;

    snprintf(path, sizeof(path), "%s/fixtures/%s", dir, file);
    f = fopen(path, "r");
    if (f == NULL) {
        CHECK(0, "cannot open %s", path);
        return;
    }
    while (fgets(line, sizeof(line), f) != NULL) {
        unsigned caps, max_out, pages, exit_tag, fault;
        unsigned long long max_cycles, cycles;
        char art[65], state[65];
        static char hexbuf[16384];
        char name[32];
        static uint8_t code[8192];
        BilBudget b;
        size_t n;

        if (line[0] == '#' || line[0] == '\n') {
            continue;
        }
        if (sscanf(line, "%u %llu %u %u %u %u %llu %64s %64s %16383s", &caps, &max_cycles,
                   &max_out, &pages, &exit_tag, &fault, &cycles, art, state, hexbuf) != 10) {
            CHECK(0, "bad corpus line %d", idx);
            continue;
        }
        n = strlen(hexbuf) / 2;
        snprintf(name, sizeof(name), "corpus_%03d", idx);
        if (n > sizeof(code) || hex_decode(hexbuf, code, n) != 0) {
            CHECK(0, "%s: bad code hex", name);
            idx++;
            continue;
        }
        b.max_cycles = max_cycles;
        b.max_out_bytes = max_out;
        b.max_mem_pages = (uint16_t)pages;
        lockstep_case(name, code, (uint32_t)n, (uint8_t)caps, tariff, b, exit_tag, fault, cycles,
                      NULL, NULL, art, state);
        idx++;
        (*total)++;
    }
    fclose(f);
}

static void run_lockstep(const char *dir)
{
    int pass_workloads = 0, named = 0, corpus = 0;

    lockstep_named(dir, "manifest.txt", BILISA_TARIFF_FLAT1, &pass_workloads, &named);
    lockstep_corpus(dir, "corpus.txt", BILISA_TARIFF_FLAT1, &corpus);
    printf("lockstep: %d named cases (%d pass workloads), %d corpus cases\n", named,
           pass_workloads, corpus);
    CHECK(pass_workloads >= 7, "need the seven bilisa2_* pass workloads, got %d", pass_workloads);
    CHECK(named >= 20, "need all 20 v2_* golden cases, got %d", named);
    CHECK(corpus >= 200, "corpus too small: %d", corpus);

    /* Multi-page budget (M2 gap): separate manifest + same golden layout as named cases. */
    {
        int mp_pass = 0, mp_named = 0;
        lockstep_named(dir, "manifest_multipage.txt", BILISA_TARIFF_FLAT1, &mp_pass, &mp_named);
        printf("lockstep multipage: %d cases\n", mp_named);
        CHECK(mp_named >= 2, "need multipage ok/oob fixtures, got %d", mp_named);
    }
}

/* M3: tariff_id = 2 (XL pulse) tensor jobs + edge/mutation corpus. */
static void run_lockstep_xl(const char *dir)
{
    int pass_workloads = 0, named = 0, corpus = 0;

    lockstep_named(dir, "manifest_xl.txt", BILISA_TARIFF_XL_PULSE, &pass_workloads, &named);
    lockstep_corpus(dir, "corpus_xl.txt", BILISA_TARIFF_XL_PULSE, &corpus);
    printf("lockstep xl (tariff 2): %d named cases (%d pass tensor jobs), %d corpus cases\n",
           named, pass_workloads, corpus);
    CHECK(pass_workloads >= 2, "need both tensor pass jobs, got %d", pass_workloads);
    CHECK(named >= 4, "need all 4 v2t2_* golden cases, got %d", named);
    CHECK(corpus >= 300, "xl corpus too small: %d", corpus);
}

/*
 * XL_GFX (custom-0: gfx.dot4 / gfx.madd4 / gfx.pack_rgba8) under tariff_id = 1. Fixtures are
 * generated by tests/bilisa/test_bilisa_xl_gfx_c.rs from the Rust oracle (NaN canon 0x7fc00000).
 * custom-0 is tariff-independent, so the same cases are replayed under tariff 2 and must give
 * the identical exit / cycles / end state.
 */
static void run_lockstep_gfx(const char *dir)
{
    int pass_workloads = 0, named = 0, corpus = 0, named2 = 0, corpus2 = 0;

    lockstep_named(dir, "manifest_gfx.txt", BILISA_TARIFF_FLAT1, &pass_workloads, &named);
    lockstep_corpus(dir, "corpus_gfx.txt", BILISA_TARIFF_FLAT1, &corpus);
    g_skip_artifact = 1;
    lockstep_named(dir, "manifest_gfx.txt", BILISA_TARIFF_XL_PULSE, &pass_workloads, &named2);
    lockstep_corpus(dir, "corpus_gfx.txt", BILISA_TARIFF_XL_PULSE, &corpus2);
    g_skip_artifact = 0;
    printf("lockstep xl_gfx: %d named cases, %d corpus cases (x2 tariffs)\n", named, corpus);
    CHECK(named >= 30, "need all v2g_* golden cases, got %d", named);
    CHECK(corpus >= 300, "gfx corpus too small: %d", corpus);
    CHECK(named2 == named && corpus2 == corpus, "tariff 2 replay covers the same cases");
}

/*
 * DRAFT / UNSEALED XL_SYS draft encodings (tariff 3 = BKART2 tariff_id 0xD002): sync/zero/halt_tile,
 * atomic_add_c, pulse_run on top of tile v2. Fixtures: tests/bilisa/test_bilisa_xl_draft_c.rs
 * (Rust oracle `xl_sys/draft.rs`). Draft digests may change without notice.
 */
static void run_lockstep_xl_draft(const char *dir)
{
    int corpus = 0;

    lockstep_corpus(dir, "corpus_xl_draft.txt", BILISA_TARIFF_XL_DRAFT, &corpus);
    printf("lockstep xl DRAFT (tariff 0xD002): %d corpus cases\n", corpus);
    CHECK(corpus >= 300, "xl draft corpus too small: %d", corpus);
}

/* Same inputs and expected value as tests/parity/test_digest_versions.rs. */
static void check_artifact_v3_vector(void)
{
    static uint8_t out[] = { 'h', 'i' };
    BilIsaResult r;
    uint8_t d[32];
    char got[65];

    memset(&r, 0, sizeof(r));
    r.exit_kind = BIL_EXIT_FAULT;
    r.fault_kind = BILISA_FAULT_ILLEGAL_INSN;
    r.fault_payload = 0xdeadbeefu;
    r.cycles = 0x0102030405060708ull;
    r.tariff_id = BILISA_TARIFF_FLAT1;
    r.out = out;
    r.out_len = 2;
    memset(r.code_digest, 0xc0, 32);
    bil_sha256(out, 2, r.out_digest);
    bil_bilisa_artifact_digest_v3(&r, d);
    to_hex(d, 32, got);
    CHECK(strcmp(got, "786c55c459ffd85790f9e74d22a34609946a800c87d5ced9da2b5f00d7688663") == 0,
          "BKART3 vector: got %s", got);
}

/* bilisa2_dotpack on the C body: same image, output, cycles and BKART2 digest as Rust. */
static void check_dotpack_job(const char *dir)
{
    static const uint8_t want[8] = { 0x00, 0x00, 0x00, 0x3f, 0x80, 0x80, 0x80, 0x80 };
    char path[512], got[65];
    size_t len = 0;
    uint8_t *code, d[32];
    BilBudget b = { 128, 8, 1 };
    BilIsaVm vm;
    BilIsaResult r;

    snprintf(path, sizeof(path), "%s/fixtures/v2d_dotpack.bin", dir);
    code = read_file(path, &len);
    if (code == NULL || bil_bilisa_init(&vm, code, (uint32_t)len, 0, b,
                                        BIL_CAP_IO_OUT_BOUNDED) != 0) {
        CHECK(0, "v2d_dotpack: cannot load");
        free(code);
        return;
    }
    bil_bilisa_run(&vm, &r);
    CHECK(r.exit_kind == BIL_EXIT_HALT && r.cycles == 21, "v2d_dotpack: exit %u cycles %llu",
          r.exit_kind, (unsigned long long)r.cycles);
    CHECK(r.out_len == 8 && memcmp(r.out, want, 8) == 0, "v2d_dotpack: out");
    bil_bilisa_artifact_digest(&r, d);
    to_hex(d, 32, got);
    CHECK(strcmp(got, "1a4ef6cbad8a25adbc4a39c3c1d369175dc64dca27984cb5d567074095b7b8f1") == 0, "v2d_dotpack: artifact_digest %s", got);
    bil_bilisa_result_free(&r);
    bil_bilisa_free(&vm);
    free(code);
}

int main(int argc, char **argv)
{
    check_artifact_v3_vector();
    const char *dir = argc > 1 ? argv[1] : "../../tests/bilisa";

    test_init_validation();
    test_addi42_halt();
    test_ecall_is_envcall_x0_hardwired();
    test_illegal_reports_word();
    test_zeroize_manifest();
    test_bkart2_layout();
    test_xl_tile_c_only();
    check_dotpack_job(dir);
    run_lockstep(dir);
    run_lockstep_xl(dir);
    run_lockstep_gfx(dir);
    run_lockstep_xl_draft(dir);

    if (g_fail) {
        fprintf(stderr, "\n%d of %d bilisa/2 C check(s) failed\n", g_fail, g_checks);
        return 1;
    }
    printf("all %d bilisa/2 C checks passed\n", g_checks);
    return 0;
}
