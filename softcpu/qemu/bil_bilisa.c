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
    uint64_t mem_bytes = (uint64_t)budget.max_mem_pages * BIL_PAGE_SIZE;

    memset(vm, 0, sizeof(*vm));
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
    return 0;
}

void bil_bilisa_free(BilIsaVm *vm)
{
    if (vm == NULL) {
        return;
    }
    free(vm->mem);
    free(vm->out);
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
    case OP_CUSTOM3:
        return exec_custom3(vm, res, insn, next_pc);
    default:
        /* custom-0 (XL_GFX) / custom-2 (XL_SYS) are not ported; custom-1 stays illegal. */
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
    put_le(hdr + 13, BILISA_TARIFF_FLAT1, 2);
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
