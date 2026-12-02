OUTPUT_ARCH(riscv)
ENTRY(_start)
SECTIONS
{
  . = 0x8000;
  .text : { KEEP(*(.text)) }
}