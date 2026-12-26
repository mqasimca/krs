.intel_syntax noprefix
.global _start
_start:
    mov eax,32                 # Probe cannot launch a child.
    mov edi,2
    int 0x80
    cmp eax,4
    jne bad
    mov eax,36
    int 0x80
    test rax,rax
    jne bad
    mov r15,rcx
    mov rdi,r15
    mov esi,0x7fff1000
    mov r10d,0x7fff2000
    mov qword ptr [rsi],11
    mov qword ptr [r10],-1
    mov edx,8
    mov r8d,2000000000
    mov eax,16
    int 0x80
    cmp eax,8
    jne bad
    or rcx,r11
    jne bad
    cmp qword ptr [r10],-1
    jne bad
    mov eax,16
    int 0x80
    cmp eax,5
    jne bad
    mov eax,36
    int 0x80
    test rax,rax
    jne bad
    cmp rcx,r15
    je bad
    mov r14,rcx
    mov rdi,r15
    mov eax,16
    int 0x80
    cmp eax,5
    jne bad
    cmp qword ptr [r10],-1
    jne bad
    mov rdi,r14
    mov qword ptr [rsi],12
    mov eax,16
    int 0x80
    or rax,r11
    jne bad
    cmp rcx,8
    jne bad
    cmp qword ptr [r10],12
    jne bad
    mov eax,19
    int 0x80
    test rax,rax
    jne bad
    mov rax,[0x7ffef000]
bad:
    ud2
