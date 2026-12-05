/* XL interceptor region: 64 KiB at XL_BASE (bilisa64_ref_diff.c), outside the guest arena. */
OUTPUT_ARCH(riscv)
ENTRY(_xl_entry)
MEMORY { XL (rwx) : ORIGIN = 0x7ff00000, LENGTH = 0x10000 }
SECTIONS
{
    .text : { *(.text.entry) *(.text .text.*) } > XL
    .rodata : { *(.rodata .rodata.* .srodata .srodata.*) } > XL
    .data : { *(.cfg) *(.data .data.* .sdata .sdata.*) } > XL
    .bss (NOLOAD) : { *(.bss .bss.* .sbss .sbss.* COMMON) } > XL
    __bss_end = .;
    __stack_top = ORIGIN(XL) + LENGTH(XL);
    /DISCARD/ : { *(.comment) *(.riscv.attributes) *(.note*) *(.eh_frame*) }
}
