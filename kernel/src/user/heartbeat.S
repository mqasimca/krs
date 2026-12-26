.intel_syntax noprefix
.global _start
_start:
    xor eax, eax
    int 0x80
    or rax, r11
    jne bad
    mov r14, rcx
 .ifdef STACKS
    mov r15d, 50000000
1:  dec r15
    jne 1b
.endif
    push 0x12345678
    mov qword ptr [0x600000], 0x76543210
    mov r12d, 1
    mov ecx, 123
    mov r11d, 456
    mov ebx, 789
    mov eax, 3
    int 0x80
    cmp rbx, 789
    jne bad
    or rax, rcx
    or rax, r11
    jne bad
    xor eax, eax
    int 0x80
    or rax, r11
    jne bad
    cmp rcx, r14
    jbe bad
    cmp qword ptr [rsp], 0x12345678
    jne bad
    cmp qword ptr [0x600000], 0x76543210
    jne bad
    inc r12
    mov eax, 3
    int 0x80
bad:
    ud2
