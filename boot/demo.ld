ENTRY(_start)

SECTIONS {
    . = 0x100000000000;

    .text : { *(.text) }
    .rodata : { *(.rodata) }

    /DISCARD/ : { *(.comment) *(.note .note.*) *(.eh_frame) }
}
