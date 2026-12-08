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
    mov r12, rax

    mov qword [r12], 0x12345678
    mov rdx, [r12]
    cmp rdx, 0x12345678
    jne .fail

    mov edi, 9
    mov rsi, r12
    mov edx, 4096
    xor r10d, r10d
    syscall
    cmp rax, -1
    je .fail

    mov rdx, [r12]
    cmp rdx, 0x12345678
    jne .fail

    mov edi, 1
    lea rsi, [rel okmsg]
    mov edx, ok_len
    syscall

    mov edi, 8
    mov rsi, r12
    mov edx, 4096
    syscall
    cmp rax, -1
    je .fail

    mov edi, 1
    lea rsi, [rel freemsg]
    mov edx, free_len
    syscall
    jmp .done

.fail:
    mov edi, 1
    lea rsi, [rel failmsg]
    mov edx, fail_len
    syscall

.done:
    mov edi, 12
    xor esi, esi
    lea rdx, [rel ipcmsg]
    mov r10d, ipc_len
    syscall

    mov edi, 4
    mov esi, 77
    syscall
.hang:
    jmp .hang

section .rodata
msg: db "elf: real binary running in ring3", 10
msg_len equ $ - msg
okmsg: db "elf: mmap + mprotect ro ok", 10
ok_len equ $ - okmsg
freemsg: db "elf: munmap returned pages", 10
free_len equ $ - freemsg
failmsg: db "elf: memory cycle FAILED", 10
fail_len equ $ - failmsg
ipcmsg: db "hello over ipc from ring3"
ipc_len equ $ - ipcmsg
