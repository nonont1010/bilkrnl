/*
 * BilISA `bilisa/2` second body (3A M2): C port of bilkrnl-core::bilisa::{BilVm (V2 path),
 * xl_ctrl, digest}. Scope: RV32I base + custom-3 Crucible control (bil.weaken / bil.out /
 * bil.out_buf) + ECALL -> EnvCall + EBREAK -> Halt + BKART2 artifact digest.
 *
 * M3 adds the XL_SYS int8 tile (custom-2) under `tariff_id = 2` (docs/isa/xl-sys.md M3):
 * cfg_tile / load_row_a / load_col_b / pulse_mac / store_slice_c with the closed-form pulse
 * surcharges. Select it with bil_bilisa_init_tariff(..., BILISA_TARIFF_XL_PULSE).
 *
 * M3 leftover: XL_GFX (custom-0) gfx.dot4 / gfx.madd4 / gfx.pack_rgba8, tariff-independent (flat
 * 1 cycle), NaN results canonicalised to 0x7fc00000, no FP contraction. Other custom-0 encodings
 * decode as IllegalInsn(word). Lockstep: tests/bilisa/test_bilisa_xl_gfx_c.rs (v2g_* fixtures).
 *
 * NOT ported: XL_SYS (custom-2) under `tariff_id = 1` decodes as IllegalInsn(word) (the Rust
 * oracle runs the scalar stub there). Lockstep fixtures must not use that combination.
 * V1 `bilisa` (ECALL -> Halt, custom-3 illegal) is not ported: this body is V2 only.
 *
 * Shares BilBudget / BilAccount / BIL_CAP_* / BIL_EXIT_* / BIL_PAGE_SIZE with bil_isa.h but
 * does NOT touch the SoftISA body (bil_isa.c).
 */
#ifndef BIL_BILISA_H
#define BIL_BILISA_H

#include "bil_isa.h"

/* BKART2 fault_kind_u16 map (docs/isa/bilisa-rv32i.md section 8.1). */
#define BILISA_FAULT_NONE 0u
#define BILISA_FAULT_ILLEGAL_OPCODE 1u /* never surfaces under bilisa/2 (re-tagged) */
#define BILISA_FAULT_PC_OOB 2u
#define BILISA_FAULT_MEM_OOB 3u
#define BILISA_FAULT_HOST_ESCAPE 4u /* SoftISA only */
#define BILISA_FAULT_MISSING_CAP 5u
#define BILISA_FAULT_OUT_OVERFLOW 6u
#define BILISA_FAULT_ENV_CALL 7u
#define BILISA_FAULT_ILLEGAL_INSN 8u

#define BILISA_ID 2u
#define BILISA_VERSION_V2 2u
#define BILISA_TARIFF_FLAT1 1u
#define BILISA_TARIFF_XL_PULSE 2u /* M3: XL_SYS int8 tile + pulse surcharges */
/* DRAFT / UNSEALED: tile v2 + extra systolic encodings (sync/zero/halt_tile, atomic_add_c,
 * pulse_run); BKART2 tariff_id = 0xD002 (BILISA_TARIFF_ID_XL_DRAFT). Never sealed. */
#define BILISA_TARIFF_XL_DRAFT 3u
#define BILISA_TARIFF_ID_XL_DRAFT 0xD002u
#define BILISA_BKART2_HEADER_LEN 30u

typedef struct BilIsaVm {
    uint32_t x[32];
    uint32_t pc;
    uint8_t *mem;
    uint32_t mem_bytes;
    uint8_t *out;
    uint32_t out_len;
    uint32_t out_cap;
    BilAccount account;
    BilBudget budget;
    uint8_t caps;
    uint8_t code_digest[32];
    uint32_t code_len;
    /* Tariff / XL_SYS profile: configuration (survives dispose), not residue. */
    uint8_t tariff; /* BILISA_TARIFF_* */
    /* XL_SYS tile state (tariff 2): zeroize manifest row 7. Mirror of Rust XlSysState. */
    uint8_t t_cfg;
    uint16_t t_m, t_n, t_k, t_rows, t_cols, t_kctr;
    /* DRAFT (tariff 3) only: halt latch + sync generation; always 0 otherwise. */
    uint8_t t_halted;
    uint32_t t_sync_gen;
    int8_t *t_a;   /* t_m * t_k */
    int8_t *t_b;   /* t_n * t_k */
    int32_t *t_acc; /* t_m * t_n */
    uint32_t t_a_len, t_b_len, t_acc_len;
} BilIsaVm;

typedef struct BilIsaResult {
    uint32_t exit_kind;     /* BIL_EXIT_* */
    uint16_t fault_kind;    /* BILISA_FAULT_* (0 unless exit_kind == BIL_EXIT_FAULT) */
    uint32_t fault_payload; /* IllegalInsn word; 0 otherwise (not bound by BKART2) */
    uint64_t cycles;
    uint16_t mem_high_water;
    uint8_t caps_at_exit;
    uint16_t tariff_id; /* tariff_id bound into BKART2 (BILISA_TARIFF_* or BILISA_TARIFF_ID_XL_DRAFT; 0 is read as flat-1) */
    uint8_t code_digest[32];
    uint8_t out_digest[32];
    uint8_t *out;
    uint32_t out_len;
} BilIsaResult;

/*
 * Mirror of BilVm::new_with_path validation. Returns 0 on success; otherwise a BILISA_FAULT_*
 * code (PC_OOB / MEM_OOB) for a bad image/budget, or -1 on allocation failure / bad caps.
 */
int bil_bilisa_init(BilIsaVm *vm, const uint8_t *code, uint32_t code_len, uint32_t entry,
                    BilBudget budget, uint8_t caps);
/* As bil_bilisa_init, selecting the tariff (FLAT1, XL_PULSE, or the DRAFT XL_DRAFT). */
int bil_bilisa_init_tariff(BilIsaVm *vm, const uint8_t *code, uint32_t code_len, uint32_t entry,
                           BilBudget budget, uint8_t caps, uint8_t tariff);
void bil_bilisa_free(BilIsaVm *vm);

/* One retire. Returns BIL_STEP_CONTINUE / BIL_STEP_EXIT / BIL_STEP_FAULT. */
int bil_bilisa_step(BilIsaVm *vm, BilIsaResult *res);

/* Run to Halt / BudgetExceeded / fault. `result` owns an `out` copy (bil_bilisa_result_free). */
void bil_bilisa_run(BilIsaVm *vm, BilIsaResult *result);
void bil_bilisa_result_free(BilIsaResult *result);

/* Dispose: clears every row of the zeroize manifest (bilisa-rv32i.md section 8.2). */
void bil_bilisa_zeroize(BilIsaVm *vm);
/* 1 iff every manifest row is in its post-dispose state (TC-14 probe). */
int bil_bilisa_residue_clear(const BilIsaVm *vm);

/*
 * Architectural end-state digest for differential testing (not part of BKART2):
 *   SHA-256( x[0..32] as u32 LE x32 || pc u32 LE || SHA-256(mem) )
 * Compare BEFORE dispose. Rust twin: tests/bilisa/test_bilisa_c_fixtures.rs `state_digest`.
 */
void bil_bilisa_state_digest(const BilIsaVm *vm, uint8_t out[32]);

/* BKART2 bytes length for `result` (BILISA_BKART2_HEADER_LEN + 64 + out_len). */
uint32_t bil_bilisa_artifact_len(const BilIsaResult *result);
/* SHA-256 over the BKART2 framing (digest::bilisa_artifact_digest_tariff). */
void bil_bilisa_artifact_digest(const BilIsaResult *result, uint8_t out[32]);
/* SHA-256 over the BKART3 framing (digest::bilisa_artifact_digest_v3): adds the fault payload. */
void bil_bilisa_artifact_digest_v3(const BilIsaResult *result, uint8_t out[32]);

#endif /* BIL_BILISA_H */
