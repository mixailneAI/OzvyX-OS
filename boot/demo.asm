BITS 64

section .text
global _start
_start:
    mov edi, 1
    lea rsi, [rel msg]
    mov edx, msg_len
    syscall

    mov edi, 7
    mov esi, 4096
    syscall
    cmp rax, -1
    je .fail

    mov rsi, rax
    mov qword [rsi], 0x12345678
    mov rdx, [rsi]
    cmp rdx, 0x12345678
    jne .fail

    mov edi, 1
    lea rsi, [rel okmsg]
    mov edx, ok_len
    syscall
    jmp .done

.fail:
    mov edi, 1
    lea rsi, [rel failmsg]
    mov edx, fail_len
    syscall

.done:
    mov edi, 4
    mov esi, 77
    syscall
.hang:
    jmp .hang

section .rodata
msg: db "elf: real binary running in ring3", 10
msg_len equ $ - msg
okmsg: db "elf: mmap read/write ok", 10
ok_len equ $ - okmsg
failmsg: db "elf: mmap FAILED", 10
fail_len equ $ - failmsg
