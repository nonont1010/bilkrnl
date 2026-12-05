/*
 * XL interceptor entry (bilisa64/draft reference differential). The hand-built trap shim
 * (bilisa64_ref_diff.c build_shim) jumps here on an illegal-instruction trap whose opcode is
 * custom-0 (0x0b) or custom-2 (0x5b), with the guest t0 parked in mscratch and t0 free.
 *
 * Saves x1..x31 to xl_save, enables the FPU (mstatus.FS) only for the call, runs
 * xl_main(x, mtval) and then:
 *   0 retired  -> mepc += 4, restore every GPR, mret
 *   1 illegal  -> restore every GPR, go to the shim stop (mcause 2 / mtval = word stay as trapped)
 *   2 MemOob   -> mcause = 24 (custom-use cause, "XL MemOob"), restore, go to the shim stop
 * The shim stop address comes from xl_cfg.stop (written by the harness).
 */
    .section .text.entry, "ax"
    .globl _xl_entry
_xl_entry:
    la      t0, xl_save
    sd      zero, 0(t0)
    .irp r, 1,2,3,4,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31
    sd      x\r, (\r*8)(t0)
    .endr
    csrr    t1, mscratch            /* guest t0 */
    sd      t1, 40(t0)
    la      sp, __stack_top
    li      t1, 0x6000
    csrs    mstatus, t1             /* FS = dirty: the guest itself runs with FS = off */
    mv      a0, t0
    csrr    a1, mtval
    call    xl_main
    li      t1, 0x6000
    csrc    mstatus, t1
    beqz    a0, retire
    li      t1, 2
    bne     a0, t1, stop
    li      t1, 24
    csrw    mcause, t1
stop:
    la      t0, xl_save
    .irp r, 1,2,3,4,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31
    ld      x\r, (\r*8)(t0)
    .endr
    la      t0, xl_cfg
    ld      t0, 16(t0)              /* shim stop: restores t0 from mscratch, then spins */
    jr      t0
retire:
    csrr    t1, mepc
    addi    t1, t1, 4
    csrw    mepc, t1
    la      t0, xl_save
    ld      t1, 40(t0)              /* rd may be t0: the result goes back through mscratch */
    csrw    mscratch, t1
    .irp r, 1,2,3,4,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31
    ld      x\r, (\r*8)(t0)
    .endr
    csrrw   t0, mscratch, t0        /* guest t0 back */
    mret

    .bss
    .balign 8
    .globl xl_save
xl_save:
    .space 32 * 8
