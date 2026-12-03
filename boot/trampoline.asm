BITS 32

section .multiboot
align 4
    dd 0x1BADB002
    dd 0
    dd -(0x1BADB002)

section .text
global _start
_start:
    cli
    mov esp, 0x00080000

    mov edi, 0x00090000
    xor eax, eax
    mov ecx, 3072
    rep stosd

    mov dword [0x00090000], 0x00091003
    mov dword [0x00091000], 0x00092003

    mov edi, 0x00092000
    mov eax, 0x00000083
    xor ecx, ecx
.map:
    mov [edi + ecx * 8], eax
    add eax, 0x00200000
    inc ecx
    cmp ecx, 512
    jne .map

    mov eax, 0x00090000
    mov cr3, eax

    mov eax, cr4
    or eax, 0x00000620
    mov cr4, eax

    mov ecx, 0xC0000080
    rdmsr
    or eax, 0x00000100
    wrmsr

    mov eax, cr0
    and eax, 0xFFFFFFFB
    or eax, 0x80000002
    mov cr0, eax

    lgdt [gdt_ptr]
    jmp 0x08:0x00200000

section .rodata
align 8
gdt:
    dq 0
    dq 0x00209A0000000000
    dq 0x0000920000000000
gdt_end:
gdt_ptr:
    dw gdt_end - gdt - 1
    dd gdt
