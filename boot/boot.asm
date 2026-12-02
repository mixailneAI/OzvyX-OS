; OzvyX OS Bootloader Stage 1 (x86 Real Mode)
BITS 16
ORG 0x7C00

start:
    cli
    xor ax, ax
    mov ds, ax
    mov es, ax
    mov ss, ax
    mov sp, 0x7C00
    sti

    ; Clear screen
    mov ax, 0x0003
    int 0x10

    ; Print OS version via BIOS int 0x10
    mov ax, 0x1301
    mov bx, 0x000F
    mov cx, msg_len
    mov dx, 0x0000
    push ds
    pop es
    mov bp, msg
    int 0x10

.halt:
    hlt
    jmp .halt

msg: db "OzvyX OS 0.0.1 - Bootloader initialized.", 13, 10, 0
msg_len equ $ - msg

times 510-($-$$) db 0
dw 0xAA55
