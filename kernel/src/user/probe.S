.intel_syntax noprefix
.global _start
_start:
.ifdef SPIN
loop_forever:
    inc r12
    jmp loop_forever
.else
    or rbx, rax
    or rbx, rdx
    or rbx, rsi
    or rbx, rdi
    or rbx, rbp
    or rbx, r8
    or rbx, r9
    or rbx, r10
    or rbx, r13
    or rbx, r14
    or rbx, r15
    or rbx, r12
    or rbx, rcx
    or rbx, r11
    jne bad
.ifdef DOWNGRADE
    mov byte ptr [0x800000], 42
.endif
    mov eax, 3
    int 0x80
    cmp rax, 4
    jne bad
.ifdef UNKNOWN
    mov rax, -1
    mov ecx, 123
    mov r11d, 456
    mov edi, 789
    mov esi, 111
    mov edx, 222
    mov r10d, 321
    mov r8d, 333
    mov r9d, 444
    int 0x80
    cmp rax, 1
    jne bad
    or rcx, r11
    jne bad
    cmp rdi, 789
    jne bad
    cmp rsi, 111
    jne bad
    cmp rdx, 222
    jne bad
    cmp r8, 333
    jne bad
    cmp r9, 444
    jne bad
    cmp r10, 321
    jne bad
.endif
.ifdef DOWNGRADE
    cmp byte ptr [0x800000], 42
    jne bad
.endif
    jmp stimulus
bad:
    ud2

// The single segment starts with 120 bytes of ELF headers.
.org 0x188
stimulus:
.ifdef GUARD
    mov rax, [0x7ffef000]
.endif
.ifdef STACKS
1:  inc r12
    jmp 1b
.endif
.ifdef VECTOR
    pxor xmm0, xmm0
.endif
.ifdef PORT
    in al, 0x80
.endif
.ifdef FOREIGN
    mov rax, [0x600000]
.endif
.ifdef READONLY
    mov byte ptr [0x400000], 1
.endif
.ifdef DOWNGRADE
    mov byte ptr [0x800000], 43
.endif
.ifdef RETURN
    mov esp, 0x7ffef000
    xor eax, eax
    int 0x80
    ud2
.endif
.ifdef CLOCK
    xor eax, eax
    mov r11d, 99
    int 0x80
    or rax, r11
    jne bad
    mov r13, rcx
    xor eax, eax
    mov r11d, 88
    int 0x80
    or rax, r11
    jne bad
    cmp rcx, r13
    jbe bad
    jmp kernel_read
.endif
.ifdef KERNEL
    jmp kernel_read
.endif
.ifdef UNKNOWN
    jmp kernel_read
.endif
    ud2
kernel_read:
    mov rax, 0xffffffff80000000
    mov rax, [rax]
    ud2
.endif
