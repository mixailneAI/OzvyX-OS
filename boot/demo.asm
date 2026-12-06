BITS 64

section .text
global _start
_start:
    mov edi, 1
    lea rsi, [rel msg]
    mov edx, msg_len
    syscall
    mov edi, 4
    mov esi, 77
    syscall
.hang:
    jmp .hang

section .rodata
msg: db "elf: real binary running in ring3", 10
msg_len equ $ - msg
