BITS 64

section .text
global _start
_start:
    mov edi, 1
    lea rsi, [rel msg]
    mov edx, msg_len
    syscall
    mov edi, 4
    mov esi, 55
    syscall
.hang:
    jmp .hang

section .rodata
msg: db "hello: launched from /bin by ring3", 10
msg_len equ $ - msg
