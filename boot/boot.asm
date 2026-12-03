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

    mov ax, 0x0003
    int 0x10

    mov dx, 0x3F8 + 3
    mov al, 0x80
    out dx, al
    mov dx, 0x3F8 + 0
    mov al, 0x01
    out dx, al
    mov dx, 0x3F8 + 1
    mov al, 0x00
    out dx, al
    mov dx, 0x3F8 + 3
    mov al, 0x03
    out dx, al
    mov dx, 0x3F8 + 1
    mov al, 0x00
    out dx, al

    mov ax, 0x1301
    mov bx, 0x000F
    mov cx, msg_len
    mov dx, 0x0000
    push ds
    pop es
    mov bp, msg
    int 0x10

    mov dx, 0x3F8
    mov si, msg_serial
.print_loop:
    lodsb
    test al, al
    jz .halt
    out dx, al
    jmp .print_loop

.halt:
    hlt
    jmp .halt

msg: db "OzvyX OS 0.0.1 - Bootloader initialized.", 13, 10, 0
msg_len equ $ - msg

msg_serial: db "OzvyX OS 0.0.1 - Bootloader initialized. [SERIAL]", 13, 10, 0

times 510-($-$$) db 0
dw 0xAA55
