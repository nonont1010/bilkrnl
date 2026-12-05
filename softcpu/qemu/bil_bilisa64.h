/*
 * **DRAFT / UNSEALED** `bilisa64/draft` C body — sibling of bil_bilisa.c (which is `bilisa/2`,
 * RV32). C port of bilkrnl-core::bilisa::bilisa64::BilVm64 (RV64IM).
 *
 * Nothing here is frozen: encodings, fault mapping and the BKART64D framing may change without a
 * version bump. It never aliases a sealed artifact: distinct path tag ("bilisa64/draft"), distinct
 * magic ("BKART64D"), isa_id = 3, isa_version = 0 (draft), xlen = 64. Sealed `bilisa`/`bilisa/2`,
 * SoftISA and all v2_* goldens are untouched; this file does not include bil_bilisa.h.
 *
 * Scope (mirror of the Rust draft): RV64I base, `*W` ops, LWU/LD/SD, 6-bit shamt, plus the
 * `bilisa/2` custom-3 Crucible control ops (bil.weaken / bil.out / bil.out_buf; same encodings,
 * strict decode and charge order as bil_bilisa.c, widened to 64-bit registers: out_buf
 * len > UINT32_MAX -> OutOverflow with nothing charged, 64-bit ptr bounds-checked untruncated).
 * custom-1 stays IllegalInsn(word) (unallocated), RV64M live (no traps), RV64A (LR/SC/AMO, .W/.D,
 * misaligned -> MemOob) and RV64C (IALIGN 16, no F/D parcels; illegal parcel payload = parcel). XL: custom-0
 * XL_GFX (dot4 / madd4 / pack_rgba8) under every tariff; custom-2 XL_SYS int8 tile v2 only under
 * tariff_id = 2, plus the DRAFT systolic ops (sync/zero/halt_tile, atomic_add_c, pulse_run) under
 * tariff_id = 0xD002 (IllegalInsn under the flat tariff). XLEN rules: register operands are untruncated
 * 64-bit addresses (>= 2^32 -> MemOob), 32-bit results are sign-extended. ECALL -> EnvCall,
 * EBREAK -> Halt. Tariff 1: 1 cycle / retire; tariff 2 adds the sealed tile pulse surcharges.
 *
 * Lockstep: tests/bilisa/test_bilisa64_c_fixtures.rs (Rust oracle) writes tests/bilisa64/fixtures/;
 * `make -C softcpu/qemu test-bilisa64` replays them here.
 */
#ifndef BIL_BILISA64_H
#define BIL_BILISA64_H

#include "bil_isa.h"

/* Same fault_kind_u16 numbering as BKART2 (digest.rs fault_kind_code). */
#define BILISA64_FAULT_NONE 0u
#define BILISA64_FAULT_PC_OOB 2u
#define BILISA64_FAULT_MEM_OOB 3u
#define BILISA64_FAULT_MISSING_CAP 5u
#define BILISA64_FAULT_OUT_OVERFLOW 6u
#define BILISA64_FAULT_ENV_CALL 7u
#define BILISA64_FAULT_ILLEGAL_INSN 8u

#define BILISA64_ID 3u
#define BILISA64_VERSION_DRAFT 0u
#define BILISA64_XLEN 64u
#define BILISA64_TARIFF_FLAT1 1u
#define BILISA64_TARIFF_XL_PULSE 2u /* XL_SYS int8 tile v2 + pulse surcharges */
#define BILISA64_TARIFF_XL_DRAFT 0xD002u /* DRAFT: tile v2 + sync/zero/halt/atomic_add_c/pulse_run */

/* XL_SYS int8 tile v2 limits (Rust xl_sys::tile, docs/isa/xl-sys.md M3). */
#define BILISA64_TILE_M_MAX 16u
#define BILISA64_TILE_N_MAX 16u
#define BILISA64_TILE_K_MAX 64u
#define BKART64D_HEADER_LEN 33u

typedef struct BilVm64 {
    uint64_t x[32];
    uint64_t pc;
    uint8_t *mem;
    uint32_t mem_bytes;
    BilAccount account;
    BilBudget budget;
    uint8_t caps;
    uint8_t code_digest[32];
    uint32_t code_len;
    uint8_t *out; /* custom-3 out channel; out_len <= budget.max_out_bytes */
    uint32_t out_len;
    uint32_t out_cap;
    uint16_t tariff; /* BILISA64_TARIFF_FLAT1, _XL_PULSE or _XL_DRAFT */
    /* XL_SYS int8 tile v2 (tariff 2 / 0xD002). t_a: M rows x K; t_b: N cols x K; t_acc: M x N. */
    uint8_t t_cfg;
    uint8_t t_halted;  /* 0xD002 sys.halt_tile latch; cleared by a successful cfg_tile */
    uint32_t t_sync;   /* 0xD002 sys.sync_tile generation (not observable; Rust sync_gen) */
    uint16_t t_m, t_n, t_k, t_rows, t_cols, t_kctr;
    int8_t t_a[BILISA64_TILE_M_MAX * BILISA64_TILE_K_MAX];
    int8_t t_b[BILISA64_TILE_N_MAX * BILISA64_TILE_K_MAX];
    int32_t t_acc[BILISA64_TILE_M_MAX * BILISA64_TILE_N_MAX];
    /* RV64A LR reservation (exact address; cleared by every SC; not in any digest). */
    uint8_t resv_valid;
    uint64_t resv_addr;
} BilVm64;

typedef struct BilVm64Result {
    uint32_t exit_kind;     /* BIL_EXIT_* */
    uint16_t fault_kind;    /* BILISA64_FAULT_* (0 unless exit_kind == BIL_EXIT_FAULT) */
    uint32_t fault_payload; /* IllegalInsn word; 0 otherwise (not bound by BKART64D) */
    uint64_t cycles;
    uint16_t mem_high_water;
    uint8_t caps_at_exit;
    uint8_t code_digest[32];
    uint8_t out_digest[32]; /* SHA-256 of out */
    const uint8_t *out;     /* borrowed from the VM (valid until bil_bilisa64_free); may be NULL */
    uint32_t out_len;
    uint16_t tariff_id;     /* bound by BKART64D; 0 is read as BILISA64_TARIFF_FLAT1 */
} BilVm64Result;

/*
 * Mirror of BilVm64::new. 0 on success; BILISA64_FAULT_{MEM_OOB,PC_OOB} for a bad image /
 * budget; -1 on allocation failure / bad caps. `entry` is 64-bit as in the Rust draft.
 */
int bil_bilisa64_init(BilVm64 *vm, const uint8_t *code, uint32_t code_len, uint64_t entry,
                      BilBudget budget, uint8_t caps);
/* Same, with an explicit tariff (BILISA64_TARIFF_FLAT1 / _XL_PULSE / _XL_DRAFT); -1 for any other
 * id. Rust twin: BilVm64::new / BilVm64::new_tariff2 / BilVm64::new_xl_draft. */
int bil_bilisa64_init_tariff(BilVm64 *vm, const uint8_t *code, uint32_t code_len, uint64_t entry,
                             BilBudget budget, uint8_t caps, uint16_t tariff);
void bil_bilisa64_free(BilVm64 *vm);

/* RV64C: the 32-bit equivalent of a 16-bit parcel; 0 for a reserved / F-D parcel or a parcel
 * with low bits 0b11. Rust twin: bilisa64::expand_c. */
uint32_t bil_bilisa64_expand_c(uint16_t parcel);

/* One retire. BIL_STEP_CONTINUE / BIL_STEP_EXIT / BIL_STEP_FAULT. pc unchanged on fault. */
int bil_bilisa64_step(BilVm64 *vm, BilVm64Result *res);
void bil_bilisa64_run(BilVm64 *vm, BilVm64Result *result);

/*
 * Architectural end-state digest (not part of BKART64D):
 *   SHA-256( x[0..32] as u64 LE x32 || pc u64 LE || SHA-256(mem) )
 * Rust twin: bilisa64::state_digest64.
 */
void bil_bilisa64_state_digest(const BilVm64 *vm, uint8_t out[32]);

/* Digest of the BKART64D bytes (33-byte header ++ out ++ code_digest ++ out_digest). */
void bil_bilisa64_artifact_digest(const BilVm64Result *result, uint8_t out[32]);

#endif /* BIL_BILISA64_H */
