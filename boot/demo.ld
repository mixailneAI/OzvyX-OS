ENTRY(_start)

SECTIONS {
    .text : { *(.text) }

    . = ALIGN(0x1000);

    .rodata : { *(.rodata) }

    /DISCARD/ : { *(.comment) *(.note .note.*) *(.eh_frame) *(.dynsym) *(.dynstr) *(.hash) *(.gnu.hash) }
}
