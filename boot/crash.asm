BITS 64

section .text
global _start
_start:
    mov edi, 1
    lea rsi, [rel msg]
    mov edx, msg_len
    syscall
.fill:
    push rax
    jmp .fill

section .rodata
msg: db "crash: overflowing stack on purpose", 10
msg_len equ $ - msg
