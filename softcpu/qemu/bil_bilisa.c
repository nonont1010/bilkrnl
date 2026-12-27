/*
 * BilISA `bilisa/2` second body — C port of bilkrnl-core::bilisa (V2 path). See bil_bilisa.h
 * for scope. Every branch below mirrors a line of bilisa/mod.rs `step_inner` / xl_ctrl.rs; keep
 * them in lockstep (the differential harness test_bil_bilisa.c enforces it).
 */
#include "bil_bilisa.h"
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
#define OP_OP 0x33u
#define OP_MISC_MEM 0x0fu
#define OP_SYSTEM 0x73u
#define OP_CUSTOM0 0x0bu
#define OP_CUSTOM2 0x5bu
#define OP_CUSTOM3 0x7bu

#define F7_WEAKEN 1u
#define F7_OUT 2u
#define F7_OUT_BUF 3u

/* ---- immediates (sign-extended to u32, as in Rust imm_*) ---- */

static uint32_t imm_i(uint32_t insn)
{
    uint32_t raw = (insn >> 20) & 0xfffu;
    return (raw & 0x800u) ? (raw | 0xfffff000u) : raw;
}

static uint32_t imm_s(uint32_t insn)
{
    uint32_t raw = (((insn >> 25) & 0x7fu) << 5) | ((insn >> 7) & 0x1fu);
    return (raw & 0x800u) ? (raw | 0xfffff000u) : raw;
}

static uint32_t imm_b(uint32_t insn)
{
    uint32_t raw = (((insn >> 31) & 1u) << 12) | (((insn >> 25) & 0x3fu) << 5) |
                   (((insn >> 8) & 0xfu) << 1) | (((insn >> 7) & 1u) << 11);
    return (raw & 0x1000u) ? (raw | 0xffffe000u) : raw;
}

static uint32_t imm_j(uint32_t insn)
{
    uint32_t raw = (((insn >> 31) & 1u) << 20) | (((insn >> 21) & 0x3ffu) << 1) |
                   (((insn >> 20) & 1u) << 11) | (((insn >> 12) & 0xffu) << 12);
    return (raw & 0x100000u) ? (raw | 0xfff00000u) : raw;
}

/* ---- budget (Rust: BudgetAccount) ---- */

/* charge_cycle: saturating; on exceed the incremented count is kept. Returns -1 on exceed. */
static int charge_cycle(BilIsaVm *vm)
{
    uint64_t next = vm->account.cycles + 1u;
    if (next == 0) {
        next = UINT64_MAX; /* saturating_add */
    }
    vm->account.cycles = next;
    return next > vm->budget.max_cycles ? -1 : 0;
}

/* charge_cycles(n): saturating; on exceed the incremented total is kept. -1 on exceed. */
static int charge_cycles(BilIsaVm *vm, uint64_t n)
{
    uint64_t next = vm->account.cycles + n;
    if (next < n) {
        next = UINT64_MAX; /* saturating_add */
    }
    vm->account.cycles = next;
    return next > vm->budget.max_cycles ? -1 : 0;
}

/* charge_out: saturating add; account unchanged on overflow. Returns -1 on overflow. */
static int charge_out(BilIsaVm *vm, uint32_t n)
{
    uint64_t sum = (uint64_t)vm->account.out_bytes + n;
    uint32_t next = sum > UINT32_MAX ? UINT32_MAX : (uint32_t)sum;
    if (next > vm->budget.max_out_bytes) {
        return -1;
    }
    vm->account.out_bytes = next;
    return 0;
}

/* note_addr: page index truncates to u16 (as Rust `as u16`), +1 saturating. -1 if over pages. */
static int note_addr(BilIsaVm *vm, uint32_t addr)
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

/* Bounds + budget check for an n-byte (n >= 1) access. Returns -1 => MemOob. */
static int mem_range(BilIsaVm *vm, uint32_t addr, uint32_t n)
{
    uint32_t last = addr + (n - 1u);
    if (last < addr) {
        return -1; /* checked_add overflow */
    }
    if (note_addr(vm, addr) != 0 || note_addr(vm, last) != 0) {
        return -1;
    }
    if ((uint64_t)addr + n > vm->mem_bytes) {
        return -1;
    }
    return 0;
}

static int load_n(BilIsaVm *vm, uint32_t addr, uint32_t n, uint32_t *val)
{
    uint32_t v = 0;
    uint32_t i;
    if (mem_range(vm, addr, n) != 0) {
        return -1;
    }
    for (i = 0; i < n; i++) {
        v |= (uint32_t)vm->mem[addr + i] << (8u * i);
    }
    *val = v;
    return 0;
}

static int store_n(BilIsaVm *vm, uint32_t addr, uint32_t n, uint32_t val)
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

static uint32_t reg_read(const BilIsaVm *vm, uint32_t r)
{
    return r == 0 ? 0 : vm->x[r];
}

static void reg_write(BilIsaVm *vm, uint32_t r, uint32_t val)
{
    if (r != 0) {
        vm->x[r] = val;
    }
}

static int out_reserve(BilIsaVm *vm, uint32_t extra)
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

/* ---- init / free ---- */

int bil_bilisa_init(BilIsaVm *vm, const uint8_t *code, uint32_t code_len, uint32_t entry,
                    BilBudget budget, uint8_t caps)
{
    return bil_bilisa_init_tariff(vm, code, code_len, entry, budget, caps, BILISA_TARIFF_FLAT1);
}

int bil_bilisa_init_tariff(BilIsaVm *vm, const uint8_t *code, uint32_t code_len, uint32_t entry,
                           BilBudget budget, uint8_t caps, uint8_t tariff)
{
    uint64_t mem_bytes = (uint64_t)budget.max_mem_pages * BIL_PAGE_SIZE;

    memset(vm, 0, sizeof(*vm));
    if (tariff != BILISA_TARIFF_FLAT1 && tariff != BILISA_TARIFF_XL_PULSE &&
        tariff != BILISA_TARIFF_XL_DRAFT) {
        return -1;
    }
    if (mem_bytes == 0 || mem_bytes > BIL_MAX_LINEAR_BYTES) {
        return (int)BILISA_FAULT_MEM_OOB;
    }
    if (code_len != 0 && entry >= code_len) {
        return (int)BILISA_FAULT_PC_OOB;
    }
    if (code_len > mem_bytes) {
        return (int)BILISA_FAULT_MEM_OOB;
    }
    if ((entry & 3u) != 0) {
        return (int)BILISA_FAULT_PC_OOB;
    }
    if (!bil_cap_ok(caps)) {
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

void bil_bilisa_free(BilIsaVm *vm)
{
    if (vm == NULL) {
        return;
    }
    free(vm->mem);
    free(vm->out);
    free(vm->t_a);
    free(vm->t_b);
    free(vm->t_acc);
    memset(vm, 0, sizeof(*vm));
}

/* ---- step ---- */

static int fault(BilIsaResult *res, uint16_t kind, uint32_t payload)
{
    res->exit_kind = BIL_EXIT_FAULT;
    res->fault_kind = kind;
    res->fault_payload = payload;
    return BIL_STEP_FAULT;
}

#define FAULT(kind) return fault(res, (kind), 0)
/* bilisa/2 re-tags every undefined encoding as IllegalInsn(full 32-bit word). */
#define ILLEGAL() return fault(res, BILISA_FAULT_ILLEGAL_INSN, insn)

static int exec_custom3(BilIsaVm *vm, BilIsaResult *res, uint32_t insn, uint32_t next_pc)
{
    uint32_t rd = (insn >> 7) & 0x1fu;
    uint32_t funct3 = (insn >> 12) & 0x7u;
    uint32_t rs1 = (insn >> 15) & 0x1fu;
    uint32_t rs2 = (insn >> 20) & 0x1fu;
    uint32_t funct7 = (insn >> 25) & 0x7fu;

    if (funct3 != 0 || rd != 0) {
        ILLEGAL();
    }
    switch (funct7) {
    case F7_WEAKEN:
        if (rs1 != 0) {
            ILLEGAL();
        }
        /* Cap byte in the rs2 slot; unknown cap or strengthen => MissingCap. */
        if (!bil_cap_ok((uint8_t)rs2) || (uint8_t)rs2 > vm->caps) {
            FAULT(BILISA_FAULT_MISSING_CAP);
        }
        vm->caps = (uint8_t)rs2;
        break;
    case F7_OUT:
        if (rs2 != 0) {
            ILLEGAL();
        }
        if (vm->caps < BIL_CAP_IO_OUT_BOUNDED) {
            FAULT(BILISA_FAULT_MISSING_CAP);
        }
        if (charge_out(vm, 1) != 0) {
            FAULT(BILISA_FAULT_OUT_OVERFLOW);
        }
        if (out_reserve(vm, 1) != 0) {
            FAULT(BILISA_FAULT_OUT_OVERFLOW);
        }
        vm->out[vm->out_len++] = (uint8_t)reg_read(vm, rs1);
        break;
    case F7_OUT_BUF: {
        uint32_t ptr, len;
        if (vm->caps < BIL_CAP_IO_OUT_BOUNDED) {
            FAULT(BILISA_FAULT_MISSING_CAP);
        }
        ptr = reg_read(vm, rs1);
        len = reg_read(vm, rs2);
        if (len != 0) {
            /* Charge first (overflow wins over OOB), then bounds, then copy: all-or-nothing. */
            if (charge_out(vm, len) != 0) {
                FAULT(BILISA_FAULT_OUT_OVERFLOW);
            }
            if (mem_range(vm, ptr, len) != 0) {
                FAULT(BILISA_FAULT_MEM_OOB);
            }
            if (out_reserve(vm, len) != 0) {
                FAULT(BILISA_FAULT_OUT_OVERFLOW);
            }
            memcpy(vm->out + vm->out_len, vm->mem + ptr, len);
            vm->out_len += len;
        }
        break;
    }
    default:
        ILLEGAL();
    }
    vm->pc = next_pc;
    return BIL_STEP_CONTINUE;
}

/* ---- XL_SYS int8 tile, tariff_id = 2 (Rust: bilisa/xl_sys/tile.rs; docs/isa/xl-sys.md M3) ---- */

#define XL_CFG_TILE 0x41u
#define XL_LOAD_ROW_A 0x42u
#define XL_LOAD_COL_B 0x43u
#define XL_PULSE_MAC 0x44u
#define XL_STORE_SLICE_C 0x46u
/* DRAFT / UNSEALED (tariff 3 only; Rust: bilisa/xl_sys/draft.rs). */
#define XL_SYNC_TILE 0x47u
#define XL_ZERO_TILE 0x48u
#define XL_HALT_TILE 0x49u
#define XL_ATOMIC_ADD_C 0x4au
#define XL_PULSE_RUN 0x4bu

#define XL_M_MAX 16u
#define XL_N_MAX 16u
#define XL_K_MAX 64u
#define XL_OPERAND_S8S8S32 1u
#define XL_INGEST_BEAT 4u
#define XL_PE_LANES 16u
#define XL_STORE_BEAT 4u

static uint64_t ceil_div_u64(uint64_t a, uint64_t b)
{
    return (a + b - 1u) / b;
}

/* Dispose of the tile buffers' contents (row 7): zero, then drop the allocation. */
static void tile_wipe_free(BilIsaVm *vm)
{
    if (vm->t_a != NULL) {
        memset(vm->t_a, 0, vm->t_a_len);
    }
    if (vm->t_b != NULL) {
        memset(vm->t_b, 0, vm->t_b_len);
    }
    if (vm->t_acc != NULL) {
        memset(vm->t_acc, 0, (size_t)vm->t_acc_len * sizeof(int32_t));
    }
    free(vm->t_a);
    free(vm->t_b);
    free(vm->t_acc);
    vm->t_a = NULL;
    vm->t_b = NULL;
    vm->t_acc = NULL;
    vm->t_a_len = vm->t_b_len = vm->t_acc_len = 0;
    vm->t_cfg = 0;
    vm->t_m = vm->t_n = vm->t_k = vm->t_rows = vm->t_cols = vm->t_kctr = 0;
    vm->t_halted = 0;
    vm->t_sync_gen = 0;
}

typedef struct XlDesc {
    uint32_t base, len_elems, stride_bytes, width_bytes;
} XlDesc;

/* Four LE word loads at d+0, d+4, d+8, d+12; -1 => MemOob. */
static int xl_read_words(BilIsaVm *vm, uint32_t d, uint32_t w[4])
{
    uint32_t i;
    for (i = 0; i < 4; i++) {
        uint32_t a = d + 4u * i;
        if (a < d) {
            return -1; /* checked_add overflow */
        }
        if (load_n(vm, a, 4, &w[i]) != 0) {
            return -1;
        }
    }
    return 0;
}

/* base + i*stride, checked in u32; -1 => MemOob. */
static int xl_elem_addr(uint32_t base, uint32_t i, uint32_t stride, uint32_t *addr)
{
    uint64_t off = (uint64_t)i * stride;
    uint64_t a;
    if (off > UINT32_MAX) {
        return -1;
    }
    a = (uint64_t)base + off;
    if (a > UINT32_MAX) {
        return -1;
    }
    *addr = (uint32_t)a;
    return 0;
}

/* One k slice of the MAC array (k = k_ctr), then k_ctr++. Rust: tile::mac_one. */
static void tile_mac_one(BilIsaVm *vm)
{
    uint32_t mi, ni, k = vm->t_k, kk = vm->t_kctr;
    for (mi = 0; mi < vm->t_m; mi++) {
        int32_t a = vm->t_a[mi * k + kk];
        for (ni = 0; ni < vm->t_n; ni++) {
            int32_t b = vm->t_b[ni * k + kk];
            uint32_t *acc = (uint32_t *)&vm->t_acc[mi * vm->t_n + ni];
            *acc += (uint32_t)(a * b); /* |a*b| <= 2^14: no overflow; wrapping add */
        }
    }
    vm->t_kctr++;
}

/* Handles custom-2 under tariff 2 (and the DRAFT tariff 3 superset). Mirrors tile::step /
 * draft::step; returns a BIL_STEP_* code. */
static int exec_xl_sys_tile(BilIsaVm *vm, BilIsaResult *res, uint32_t insn, uint32_t next_pc)
{
    uint32_t funct3 = (insn >> 12) & 0x7u;
    uint32_t rs1 = (insn >> 15) & 0x1fu;
    uint32_t funct7 = (insn >> 25) & 0x7fu;
    uint32_t w[4];
    uint64_t extra;
    int draft = vm->tariff == BILISA_TARIFF_XL_DRAFT;

    if (funct3 != 0) {
        ILLEGAL();
    }
    /* DRAFT: a halted tile only accepts a fresh cfg_tile (which clears the latch). */
    if (draft && vm->t_halted && funct7 != XL_CFG_TILE) {
        ILLEGAL();
    }
    switch (funct7) {
    case XL_CFG_TILE: {
        uint32_t m, n, k, accw;
        if (xl_read_words(vm, reg_read(vm, rs1), w) != 0) {
            FAULT(BILISA_FAULT_MEM_OOB);
        }
        m = w[0] & 0xffffu;
        n = w[0] >> 16;
        k = w[1] & 0xffffu;
        accw = w[1] >> 16;
        if (m < 1 || m > XL_M_MAX || n < 1 || n > XL_N_MAX || k < 1 || k > XL_K_MAX ||
            accw != 32u || w[2] != XL_OPERAND_S8S8S32 || w[3] != 0) {
            ILLEGAL();
        }
        /* cfg surcharge is 0. Fresh epoch. */
        tile_wipe_free(vm);
        vm->t_m = (uint16_t)m;
        vm->t_n = (uint16_t)n;
        vm->t_k = (uint16_t)k;
        vm->t_a_len = m * k;
        vm->t_b_len = n * k;
        vm->t_acc_len = m * n;
        vm->t_a = (int8_t *)calloc(vm->t_a_len, 1);
        vm->t_b = (int8_t *)calloc(vm->t_b_len, 1);
        vm->t_acc = (int32_t *)calloc(vm->t_acc_len, sizeof(int32_t));
        if (vm->t_a == NULL || vm->t_b == NULL || vm->t_acc == NULL) {
            tile_wipe_free(vm);
            FAULT(BILISA_FAULT_MEM_OOB);
        }
        vm->t_cfg = 1;
        break;
    }
    case XL_LOAD_ROW_A:
    case XL_LOAD_COL_B: {
        int is_row = funct7 == XL_LOAD_ROW_A;
        uint32_t k, stride, i;
        int8_t *stage;
        uint16_t *idx;
        XlDesc d;
        /* Ingest after the first pulse is a port-conflict fault (every slot is taken). */
        if (!vm->t_cfg || !(is_row ? vm->t_rows < vm->t_m : vm->t_cols < vm->t_n)) {
            ILLEGAL();
        }
        k = vm->t_k;
        extra = ceil_div_u64(k, XL_INGEST_BEAT);
        if (charge_cycles(vm, extra) != 0) {
            res->exit_kind = BIL_EXIT_BUDGET_EXCEEDED;
            return BIL_STEP_EXIT;
        }
        if (xl_read_words(vm, reg_read(vm, rs1), w) != 0) {
            FAULT(BILISA_FAULT_MEM_OOB);
        }
        d.base = w[0];
        d.len_elems = w[1];
        d.stride_bytes = w[2];
        d.width_bytes = w[3];
        if (d.len_elems != k || d.width_bytes != 1u) {
            FAULT(BILISA_FAULT_MEM_OOB);
        }
        stride = d.stride_bytes == 0 ? 1u : d.stride_bytes;
        stage = is_row ? vm->t_a : vm->t_b;
        idx = is_row ? &vm->t_rows : &vm->t_cols;
        /* The slot index only advances after all K elements are read. */
        for (i = 0; i < k; i++) {
            uint32_t a, v;
            if (xl_elem_addr(d.base, i, stride, &a) != 0 || load_n(vm, a, 1, &v) != 0) {
                FAULT(BILISA_FAULT_MEM_OOB);
            }
            stage[(size_t)*idx * k + i] = (int8_t)(uint8_t)v;
        }
        (*idx)++;
        break;
    }
    case XL_PULSE_MAC: {
        if (!vm->t_cfg || vm->t_rows != vm->t_m || vm->t_cols != vm->t_n ||
            vm->t_kctr >= vm->t_k) {
            ILLEGAL();
        }
        extra = ceil_div_u64((uint64_t)vm->t_m * vm->t_n, XL_PE_LANES);
        if (charge_cycles(vm, extra) != 0) {
            res->exit_kind = BIL_EXIT_BUDGET_EXCEEDED;
            return BIL_STEP_EXIT;
        }
        tile_mac_one(vm);
        break;
    }
    case XL_STORE_SLICE_C: {
        uint32_t count, stride, i;
        if (!vm->t_cfg || vm->t_kctr != vm->t_k) {
            ILLEGAL();
        }
        extra = ceil_div_u64((uint64_t)vm->t_m * vm->t_n, XL_STORE_BEAT);
        if (charge_cycles(vm, extra) != 0) {
            res->exit_kind = BIL_EXIT_BUDGET_EXCEEDED;
            return BIL_STEP_EXIT;
        }
        if (xl_read_words(vm, reg_read(vm, rs1), w) != 0) {
            FAULT(BILISA_FAULT_MEM_OOB);
        }
        count = (uint32_t)vm->t_m * vm->t_n;
        if (w[1] != count || w[3] != 4u) {
            FAULT(BILISA_FAULT_MEM_OOB);
        }
        stride = w[2] == 0 ? 4u : w[2];
        for (i = 0; i < count; i++) {
            uint32_t a;
            if (xl_elem_addr(w[0], i, stride, &a) != 0 ||
                store_n(vm, a, 4, (uint32_t)vm->t_acc[i]) != 0) {
                FAULT(BILISA_FAULT_MEM_OOB);
            }
        }
        break;
    }
    /* ---- DRAFT / UNSEALED ops (tariff 3 only; illegal under tariffs 1 and 2) ---- */
    case XL_SYNC_TILE:
        if (!draft || !vm->t_cfg) {
            ILLEGAL();
        }
        vm->t_sync_gen++;
        break;
    case XL_ZERO_TILE:
        if (!draft || !vm->t_cfg) {
            ILLEGAL();
        }
        memset(vm->t_acc, 0, (size_t)vm->t_acc_len * sizeof(int32_t));
        vm->t_kctr = 0;
        break;
    case XL_HALT_TILE:
        if (!draft || !vm->t_cfg) {
            ILLEGAL();
        }
        vm->t_halted = 1;
        break;
    case XL_ATOMIC_ADD_C: {
        uint32_t count, stride, i;
        if (!draft || !vm->t_cfg || vm->t_kctr != vm->t_k) {
            ILLEGAL();
        }
        extra = 2u * ceil_div_u64((uint64_t)vm->t_m * vm->t_n, XL_STORE_BEAT);
        if (charge_cycles(vm, extra) != 0) {
            res->exit_kind = BIL_EXIT_BUDGET_EXCEEDED;
            return BIL_STEP_EXIT;
        }
        if (xl_read_words(vm, reg_read(vm, rs1), w) != 0) {
            FAULT(BILISA_FAULT_MEM_OOB);
        }
        count = (uint32_t)vm->t_m * vm->t_n;
        if (w[1] != count || w[3] != 4u) {
            FAULT(BILISA_FAULT_MEM_OOB);
        }
        stride = w[2] == 0 ? 4u : w[2];
        for (i = 0; i < count; i++) {
            uint32_t a, old;
            if (xl_elem_addr(w[0], i, stride, &a) != 0 || load_n(vm, a, 4, &old) != 0 ||
                store_n(vm, a, 4, old + (uint32_t)vm->t_acc[i]) != 0) {
                FAULT(BILISA_FAULT_MEM_OOB);
            }
        }
        break;
    }
    case XL_PULSE_RUN: {
        uint32_t r, i;
        if (!draft || !vm->t_cfg || vm->t_rows != vm->t_m || vm->t_cols != vm->t_n ||
            vm->t_kctr >= vm->t_k) {
            ILLEGAL();
        }
        r = (uint32_t)vm->t_k - vm->t_kctr;
        extra = (uint64_t)r * (1u + ceil_div_u64((uint64_t)vm->t_m * vm->t_n, XL_PE_LANES)) - 1u;
        if (charge_cycles(vm, extra) != 0) {
            res->exit_kind = BIL_EXIT_BUDGET_EXCEEDED;
            return BIL_STEP_EXIT;
        }
        for (i = 0; i < r; i++) {
            tile_mac_one(vm);
        }
        break;
    }
    default:
        /* drain_acc and unknown funct7: illegal under every tile profile. */
        ILLEGAL();
    }
    vm->pc = next_pc;
    return BIL_STEP_CONTINUE;
}

/* ---- XL_GFX (custom-0), tariff-independent (Rust: bilisa/xl_gfx.rs) ----------------------- */

#define GFX_DOT4 0x01u
#define GFX_MADD4 0x02u
#define GFX_PACK_RGBA8 0x05u
/* RISC-V F canonical quiet NaN (IEEE-754 binary32 payload). */
#define F32_CANONICAL_NAN_BITS 0x7fc00000u

static float f32_from_bits(uint32_t bits)
{
    float v;
    memcpy(&v, &bits, sizeof(v));
    return v;
}

/* Every NaN (any sign / payload / quiet bit) collapses to 0x7fc00000; all else is bit-exact. */
static uint32_t f32_bits_canonical(float v)
{
    uint32_t bits;
    if (v != v) {
        return F32_CANONICAL_NAN_BITS;
    }
    memcpy(&bits, &v, sizeof(bits));
    return bits;
}

/* IEEE-754 binary32 multiply with the result rounded to f32 *before* any later add: a volatile
 * round-trip forbids FMA contraction (Rust never fuses `a * b + c`). */
static float f32_mul(float a, float b)
{
    volatile float p = a * b;
    return p;
}

typedef struct GfxDesc {
    uint32_t base, stride;
} GfxDesc;

/* load_descriptor: four word loads, then len_elems >= 4 && width_bytes == 4; -1 => MemOob. */
static int gfx_load_desc(BilIsaVm *vm, uint32_t addr, GfxDesc *d)
{
    uint32_t w[4];
    if (xl_read_words(vm, addr, w) != 0) {
        return -1;
    }
    if (w[1] < 4u || w[3] != 4u) {
        return -1;
    }
    d->base = w[0];
    d->stride = w[2] == 0 ? w[3] : w[2];
    return 0;
}

static int gfx_lane_addr(const GfxDesc *d, uint32_t lane, uint32_t *addr)
{
    return xl_elem_addr(d->base, lane, d->stride, addr);
}

static int gfx_load_lane(BilIsaVm *vm, const GfxDesc *d, uint32_t lane, float *out)
{
    uint32_t a, bits;
    if (gfx_lane_addr(d, lane, &a) != 0 || load_n(vm, a, 4, &bits) != 0) {
        return -1;
    }
    *out = f32_from_bits(bits);
    return 0;
}

/* gfx.dot4 rd, rs1, rs2: x[rd] = canon(sum_{i<4} A[i] * B[i]), summed in lane order from +0.0. */
static int gfx_dot4(BilIsaVm *vm, uint32_t rd, uint32_t rs1, uint32_t rs2)
{
    GfxDesc a, b;
    float sum = 0.0f;
    uint32_t lane;
    if (gfx_load_desc(vm, reg_read(vm, rs1), &a) != 0 ||
        gfx_load_desc(vm, reg_read(vm, rs2), &b) != 0) {
        return -1;
    }
    for (lane = 0; lane < 4; lane++) {
        float x, y;
        if (gfx_load_lane(vm, &a, lane, &x) != 0 || gfx_load_lane(vm, &b, lane, &y) != 0) {
            return -1;
        }
        sum += f32_mul(x, y);
    }
    reg_write(vm, rd, f32_bits_canonical(sum));
    return 0;
}

/* gfx.madd4 rd, rs1, rs2: D[i] = canon(A[i] * B[i] + D[i]); rd holds D's descriptor address.
 * All sixteen loads precede all four stores (overlapping lanes read the pre-op snapshot). */
static int gfx_madd4(BilIsaVm *vm, uint32_t rd, uint32_t rs1, uint32_t rs2)
{
    GfxDesc a, b, d;
    uint32_t dest_addr[4];
    float results[4];
    uint32_t lane;
    if (gfx_load_desc(vm, reg_read(vm, rs1), &a) != 0 ||
        gfx_load_desc(vm, reg_read(vm, rs2), &b) != 0 ||
        gfx_load_desc(vm, reg_read(vm, rd), &d) != 0) {
        return -1;
    }
    for (lane = 0; lane < 4; lane++) {
        uint32_t cbits;
        float x, y;
        if (gfx_lane_addr(&d, lane, &dest_addr[lane]) != 0 ||
            load_n(vm, dest_addr[lane], 4, &cbits) != 0 || gfx_load_lane(vm, &a, lane, &x) != 0 ||
            gfx_load_lane(vm, &b, lane, &y) != 0) {
            return -1;
        }
        results[lane] = f32_mul(x, y) + f32_from_bits(cbits);
    }
    for (lane = 0; lane < 4; lane++) {
        if (store_n(vm, dest_addr[lane], 4, f32_bits_canonical(results[lane])) != 0) {
            return -1;
        }
    }
    return 0;
}

/* gfx.pack_rgba8 rd, rs1: byte[i] = (uint32)(clamp(L[i], 0, 1) * 255 + 0.5), lane 0 = low byte.
 * NaN lanes saturate to 0 (Rust `NaN as u32`); rs2 is ignored. */
static int gfx_pack_rgba8(BilIsaVm *vm, uint32_t rd, uint32_t rs1)
{
    GfxDesc d;
    uint32_t packed = 0;
    uint32_t lane;
    if (gfx_load_desc(vm, reg_read(vm, rs1), &d) != 0) {
        return -1;
    }
    for (lane = 0; lane < 4; lane++) {
        float v;
        uint32_t byte;
        if (gfx_load_lane(vm, &d, lane, &v) != 0) {
            return -1;
        }
        if (v != v) {
            byte = 0;
        } else {
            if (v < 0.0f) {
                v = 0.0f;
            } else if (v > 1.0f) {
                v = 1.0f;
            }
            byte = (uint32_t)(v * 255.0f + 0.5f);
        }
        packed |= byte << (lane * 8u);
    }
    reg_write(vm, rd, packed);
    return 0;
}

/* Handles custom-0. Mirrors xl_gfx::execute; returns a BIL_STEP_* code. */
static int exec_xl_gfx(BilIsaVm *vm, BilIsaResult *res, uint32_t insn, uint32_t next_pc)
{
    uint32_t rd = (insn >> 7) & 0x1fu;
    uint32_t funct3 = (insn >> 12) & 0x7u;
    uint32_t rs1 = (insn >> 15) & 0x1fu;
    uint32_t rs2 = (insn >> 20) & 0x1fu;
    uint32_t funct7 = (insn >> 25) & 0x7fu;
    int rc;

    if (funct3 != 0) {
        ILLEGAL();
    }
    switch (funct7) {
    case GFX_DOT4:
        rc = gfx_dot4(vm, rd, rs1, rs2);
        break;
    case GFX_MADD4:
        rc = gfx_madd4(vm, rd, rs1, rs2);
        break;
    case GFX_PACK_RGBA8:
        rc = gfx_pack_rgba8(vm, rd, rs1);
        break;
    default:
        ILLEGAL();
    }
    if (rc != 0) {
        FAULT(BILISA_FAULT_MEM_OOB);
    }
    vm->pc = next_pc;
    return BIL_STEP_CONTINUE;
}

int bil_bilisa_step(BilIsaVm *vm, BilIsaResult *res)
{
    uint32_t pc, insn, opcode, rd, funct3, rs1, rs2, funct7, next_pc;

    res->exit_kind = BIL_EXIT_HALT;
    res->fault_kind = BILISA_FAULT_NONE;
    res->fault_payload = 0;

    if (charge_cycle(vm) != 0) {
        res->exit_kind = BIL_EXIT_BUDGET_EXCEEDED;
        return BIL_STEP_EXIT;
    }
    if (vm->caps < BIL_CAP_COMPUTE) {
        FAULT(BILISA_FAULT_MISSING_CAP);
    }

    pc = vm->pc;
    if ((pc & 3u) != 0 || (uint64_t)pc + 4u > vm->mem_bytes) {
        FAULT(BILISA_FAULT_PC_OOB);
    }
    insn = (uint32_t)vm->mem[pc] | ((uint32_t)vm->mem[pc + 1] << 8) |
           ((uint32_t)vm->mem[pc + 2] << 16) | ((uint32_t)vm->mem[pc + 3] << 24);

    opcode = insn & 0x7fu;
    rd = (insn >> 7) & 0x1fu;
    funct3 = (insn >> 12) & 0x7u;
    rs1 = (insn >> 15) & 0x1fu;
    rs2 = (insn >> 20) & 0x1fu;
    funct7 = (insn >> 25) & 0x7fu;
    next_pc = pc + 4u;

    switch (opcode) {
    case OP_LUI:
        reg_write(vm, rd, insn & 0xfffff000u);
        vm->pc = next_pc;
        return BIL_STEP_CONTINUE;
    case OP_AUIPC:
        reg_write(vm, rd, pc + (insn & 0xfffff000u));
        vm->pc = next_pc;
        return BIL_STEP_CONTINUE;
    case OP_JAL:
        reg_write(vm, rd, next_pc);
        vm->pc = pc + imm_j(insn);
        return BIL_STEP_CONTINUE;
    case OP_JALR: {
        uint32_t target;
        if (funct3 != 0) {
            ILLEGAL();
        }
        target = (reg_read(vm, rs1) + imm_i(insn)) & ~1u;
        reg_write(vm, rd, next_pc);
        vm->pc = target;
        return BIL_STEP_CONTINUE;
    }
    case OP_BRANCH: {
        uint32_t a = reg_read(vm, rs1);
        uint32_t b = reg_read(vm, rs2);
        int taken;
        switch (funct3) {
        case 0: taken = a == b; break;
        case 1: taken = a != b; break;
        case 4: taken = (int32_t)a < (int32_t)b; break;
        case 5: taken = (int32_t)a >= (int32_t)b; break;
        case 6: taken = a < b; break;
        case 7: taken = a >= b; break;
        default: ILLEGAL();
        }
        vm->pc = taken ? pc + imm_b(insn) : next_pc;
        return BIL_STEP_CONTINUE;
    }
    case OP_LOAD: {
        uint32_t addr = reg_read(vm, rs1) + imm_i(insn);
        uint32_t v;
        switch (funct3) {
        case 0: /* LB */
            if (load_n(vm, addr, 1, &v) != 0) FAULT(BILISA_FAULT_MEM_OOB);
            v = (uint32_t)(int32_t)(int8_t)(uint8_t)v;
            break;
        case 1: /* LH */
            if (load_n(vm, addr, 2, &v) != 0) FAULT(BILISA_FAULT_MEM_OOB);
            v = (uint32_t)(int32_t)(int16_t)(uint16_t)v;
            break;
        case 2: /* LW */
            if (load_n(vm, addr, 4, &v) != 0) FAULT(BILISA_FAULT_MEM_OOB);
            break;
        case 4: /* LBU */
            if (load_n(vm, addr, 1, &v) != 0) FAULT(BILISA_FAULT_MEM_OOB);
            break;
        case 5: /* LHU */
            if (load_n(vm, addr, 2, &v) != 0) FAULT(BILISA_FAULT_MEM_OOB);
            break;
        default:
            ILLEGAL();
        }
        reg_write(vm, rd, v);
        vm->pc = next_pc;
        return BIL_STEP_CONTINUE;
    }
    case OP_STORE: {
        uint32_t addr = reg_read(vm, rs1) + imm_s(insn);
        uint32_t val = reg_read(vm, rs2);
        switch (funct3) {
        case 0:
            if (store_n(vm, addr, 1, val) != 0) FAULT(BILISA_FAULT_MEM_OOB);
            break;
        case 1:
            if (store_n(vm, addr, 2, val) != 0) FAULT(BILISA_FAULT_MEM_OOB);
            break;
        case 2:
            if (store_n(vm, addr, 4, val) != 0) FAULT(BILISA_FAULT_MEM_OOB);
            break;
        default:
            ILLEGAL();
        }
        vm->pc = next_pc;
        return BIL_STEP_CONTINUE;
    }
    case OP_OP_IMM: {
        uint32_t a = reg_read(vm, rs1);
        uint32_t imm = imm_i(insn);
        uint32_t v;
        switch (funct3) {
        case 0: v = a + imm; break;
        case 2: v = (int32_t)a < (int32_t)imm; break;
        case 3: v = a < imm; break;
        case 4: v = a ^ imm; break;
        case 6: v = a | imm; break;
        case 7: v = a & imm; break;
        case 1:
            if (funct7 != 0x00) ILLEGAL();
            v = a << rs2;
            break;
        case 5:
            if (funct7 == 0x00) {
                v = a >> rs2;
            } else if (funct7 == 0x20) {
                v = (uint32_t)((int32_t)a >> rs2);
            } else {
                ILLEGAL();
            }
            break;
        default:
            ILLEGAL();
        }
        reg_write(vm, rd, v);
        vm->pc = next_pc;
        return BIL_STEP_CONTINUE;
    }
    case OP_OP: {
        uint32_t a = reg_read(vm, rs1);
        uint32_t b = reg_read(vm, rs2);
        uint32_t sh = b & 0x1fu;
        uint32_t v;
        if (funct7 == 0x00) {
            switch (funct3) {
            case 0: v = a + b; break;
            case 1: v = a << sh; break;
            case 2: v = (int32_t)a < (int32_t)b; break;
            case 3: v = a < b; break;
            case 4: v = a ^ b; break;
            case 5: v = a >> sh; break;
            case 6: v = a | b; break;
            case 7: v = a & b; break;
            default: ILLEGAL();
            }
        } else if (funct7 == 0x20 && funct3 == 0) {
            v = a - b;
        } else if (funct7 == 0x20 && funct3 == 5) {
            v = (uint32_t)((int32_t)a >> sh);
        } else {
            ILLEGAL();
        }
        reg_write(vm, rd, v);
        vm->pc = next_pc;
        return BIL_STEP_CONTINUE;
    }
    case OP_MISC_MEM:
        /* FENCE -> NOP. fence.i (funct3=1), fence.tso (fm=1000), pause are illegal. */
        if (funct3 != 0 || (insn >> 28) != 0 || insn == 0x0100000fu) {
            ILLEGAL();
        }
        vm->pc = next_pc;
        return BIL_STEP_CONTINUE;
    case OP_SYSTEM:
        if (funct3 != 0) {
            ILLEGAL();
        }
        if (insn == 0x00000073u) { /* ECALL: bilisa/2 typed fault */
            FAULT(BILISA_FAULT_ENV_CALL);
        }
        if (insn == 0x00100073u) { /* EBREAK: Halt */
            res->exit_kind = BIL_EXIT_HALT;
            return BIL_STEP_EXIT;
        }
        ILLEGAL();
    case OP_CUSTOM0:
        return exec_xl_gfx(vm, res, insn, next_pc);
    case OP_CUSTOM2:
        /* Only the tariff_id = 2 tile profile is ported; the flat-1 scalar stub is not. */
        if (vm->tariff == BILISA_TARIFF_XL_PULSE || vm->tariff == BILISA_TARIFF_XL_DRAFT) {
            return exec_xl_sys_tile(vm, res, insn, next_pc);
        }
        ILLEGAL();
    case OP_CUSTOM3:
        return exec_custom3(vm, res, insn, next_pc);
    default:
        /* custom-1 is unallocated and stays illegal. */
        ILLEGAL();
    }
}

/* ---- run / result ---- */

void bil_bilisa_result_free(BilIsaResult *result)
{
    if (result == NULL) {
        return;
    }
    free(result->out);
    memset(result, 0, sizeof(*result));
}

void bil_bilisa_run(BilIsaVm *vm, BilIsaResult *result)
{
    BilIsaResult r;
    memset(&r, 0, sizeof(r));
    for (;;) {
        int st = bil_bilisa_step(vm, &r);
        if (st != BIL_STEP_CONTINUE) {
            break;
        }
    }
    r.cycles = vm->account.cycles;
    r.mem_high_water = vm->account.mem_high_water_pages;
    r.caps_at_exit = vm->caps;
    r.tariff_id = vm->tariff == BILISA_TARIFF_XL_DRAFT ? BILISA_TARIFF_ID_XL_DRAFT : vm->tariff;
    memcpy(r.code_digest, vm->code_digest, 32);
    bil_sha256(vm->out ? vm->out : (const uint8_t *)"", vm->out_len, r.out_digest);
    r.out_len = vm->out_len;
    r.out = NULL;
    if (vm->out_len > 0) {
        r.out = (uint8_t *)malloc(vm->out_len);
        if (r.out != NULL) {
            memcpy(r.out, vm->out, vm->out_len);
        } else {
            r.out_len = 0;
        }
    }
    *result = r;
}

/* ---- dispose ---- */

void bil_bilisa_zeroize(BilIsaVm *vm)
{
    if (vm->mem != NULL && vm->mem_bytes > 0) {
        memset(vm->mem, 0, vm->mem_bytes);
    }
    if (vm->out != NULL && vm->out_cap > 0) {
        memset(vm->out, 0, vm->out_cap);
    }
    vm->out_len = 0;
    memset(vm->x, 0, sizeof(vm->x));
    vm->pc = 0;
    vm->caps = BIL_CAP_NONE;
    memset(&vm->account, 0, sizeof(vm->account));
    /* Row 7: XL_SYS tile staging/acc zeroed in place (so the probe can scan them). */
    if (vm->t_a != NULL) {
        memset(vm->t_a, 0, vm->t_a_len);
    }
    if (vm->t_b != NULL) {
        memset(vm->t_b, 0, vm->t_b_len);
    }
    if (vm->t_acc != NULL) {
        memset(vm->t_acc, 0, (size_t)vm->t_acc_len * sizeof(int32_t));
    }
    vm->t_cfg = 0;
    vm->t_m = vm->t_n = vm->t_k = vm->t_rows = vm->t_cols = vm->t_kctr = 0;
    vm->t_halted = 0;
    vm->t_sync_gen = 0;
}

int bil_bilisa_residue_clear(const BilIsaVm *vm)
{
    uint32_t i;
    for (i = 0; i < vm->mem_bytes; i++) {
        if (vm->mem[i] != 0) {
            return 0;
        }
    }
    for (i = 0; i < vm->out_cap; i++) {
        if (vm->out[i] != 0) {
            return 0;
        }
    }
    for (i = 0; i < 32; i++) {
        if (vm->x[i] != 0) {
            return 0;
        }
    }
    for (i = 0; i < vm->t_a_len; i++) {
        if (vm->t_a[i] != 0) {
            return 0;
        }
    }
    for (i = 0; i < vm->t_b_len; i++) {
        if (vm->t_b[i] != 0) {
            return 0;
        }
    }
    for (i = 0; i < vm->t_acc_len; i++) {
        if (vm->t_acc[i] != 0) {
            return 0;
        }
    }
    if (vm->t_cfg || vm->t_m || vm->t_n || vm->t_k || vm->t_rows || vm->t_cols || vm->t_kctr ||
        vm->t_halted || vm->t_sync_gen) {
        return 0;
    }
    return vm->out_len == 0 && vm->pc == 0 && vm->caps == BIL_CAP_NONE &&
           vm->account.cycles == 0 && vm->account.out_bytes == 0 &&
           vm->account.mem_high_water_pages == 0;
}

/* ---- BKART2 digest ---- */

static void put_le(uint8_t *dst, uint64_t v, unsigned n)
{
    unsigned i;
    for (i = 0; i < n; i++) {
        dst[i] = (uint8_t)(v >> (8u * i));
    }
}

void bil_bilisa_state_digest(const BilIsaVm *vm, uint8_t out[32])
{
    uint8_t regs[32 * 4 + 4];
    uint8_t mem_digest[32];
    BilSha256 ctx;
    unsigned i;

    for (i = 0; i < 32; i++) {
        put_le(regs + i * 4, vm->x[i], 4);
    }
    put_le(regs + 32 * 4, vm->pc, 4);
    bil_sha256(vm->mem, vm->mem_bytes, mem_digest);
    bil_sha256_init(&ctx);
    bil_sha256_update(&ctx, regs, sizeof(regs));
    bil_sha256_update(&ctx, mem_digest, 32);
    bil_sha256_final(&ctx, out);
}

uint32_t bil_bilisa_artifact_len(const BilIsaResult *result)
{
    return BILISA_BKART2_HEADER_LEN + 64u + result->out_len;
}

void bil_bilisa_artifact_digest(const BilIsaResult *result, uint8_t out[32])
{
    /* "BKART2\0" || isa_id u32 || isa_version u16 || tariff_id u16 || fault_kind u16
     * || exit_tag u8 || cycles u64 || out_len u32 || out || code_digest || out_digest */
    static const uint8_t magic[7] = { 'B', 'K', 'A', 'R', 'T', '2', 0 };
    uint8_t hdr[BILISA_BKART2_HEADER_LEN];
    BilSha256 ctx;

    memcpy(hdr, magic, 7);
    put_le(hdr + 7, BILISA_ID, 4);
    put_le(hdr + 11, BILISA_VERSION_V2, 2);
    put_le(hdr + 13, result->tariff_id ? result->tariff_id : BILISA_TARIFF_FLAT1, 2);
    put_le(hdr + 15, result->exit_kind == BIL_EXIT_FAULT ? result->fault_kind : 0u, 2);
    hdr[17] = (uint8_t)result->exit_kind;
    put_le(hdr + 18, result->cycles, 8);
    put_le(hdr + 26, result->out_len, 4);

    bil_sha256_init(&ctx);
    bil_sha256_update(&ctx, hdr, sizeof(hdr));
    if (result->out_len > 0 && result->out != NULL) {
        bil_sha256_update(&ctx, result->out, result->out_len);
    }
    bil_sha256_update(&ctx, result->code_digest, 32);
    bil_sha256_update(&ctx, result->out_digest, 32);
    bil_sha256_final(&ctx, out);
}

void bil_bilisa_artifact_digest_v3(const BilIsaResult *result, uint8_t out[32])
{
    /* "BKART3\0" || isa_id u32 || isa_version u16 || tariff_id u16 || fault_kind u16
     * || fault_detail u32 || exit_tag u8 || cycles u64 || out_len u32 || out
     * || code_digest || out_digest */
    static const uint8_t magic[7] = { 'B', 'K', 'A', 'R', 'T', '3', 0 };
    uint8_t hdr[34];
    BilSha256 ctx;
    int fault = result->exit_kind == BIL_EXIT_FAULT;

    memcpy(hdr, magic, 7);
    put_le(hdr + 7, BILISA_ID, 4);
    put_le(hdr + 11, 3, 2); /* ISA_VERSION_V3 */
    put_le(hdr + 13, result->tariff_id ? result->tariff_id : BILISA_TARIFF_FLAT1, 2);
    put_le(hdr + 15, fault ? result->fault_kind : 0u, 2);
    put_le(hdr + 17, fault ? result->fault_payload : 0u, 4);
    hdr[21] = (uint8_t)result->exit_kind;
    put_le(hdr + 22, result->cycles, 8);
    put_le(hdr + 30, result->out_len, 4);

    bil_sha256_init(&ctx);
    bil_sha256_update(&ctx, hdr, sizeof(hdr));
    if (result->out_len > 0 && result->out != NULL) {
        bil_sha256_update(&ctx, result->out, result->out_len);
    }
    bil_sha256_update(&ctx, result->code_digest, 32);
    bil_sha256_update(&ctx, result->out_digest, 32);
    bil_sha256_final(&ctx, out);
}
