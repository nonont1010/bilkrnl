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
    const uint32_t xl = (0x7fu << 25) | 0x0bu; /* custom-0: not ported => IllegalInsn */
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

/*LOCKSTEP_BEGIN*/
static void run_lockstep(const char *dir)
{
    (void)dir;
}
/*LOCKSTEP_END*/

int main(int argc, char **argv)
{
    const char *dir = argc > 1 ? argv[1] : "../../tests/bilisa";

    test_init_validation();
    test_addi42_halt();
    test_ecall_is_envcall_x0_hardwired();
    test_illegal_reports_word();
    test_zeroize_manifest();
    test_bkart2_layout();
    run_lockstep(dir);

    if (g_fail) {
        fprintf(stderr, "\n%d of %d bilisa/2 C check(s) failed\n", g_fail, g_checks);
        return 1;
    }
    printf("all %d bilisa/2 C checks passed\n", g_checks);
    return 0;
}
