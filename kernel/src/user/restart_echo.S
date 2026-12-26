.intel_syntax noprefix
.global _start
_start:
    mov r15,rdi
    mov rdi,rsi
    cmp qword ptr [0x7fff1000],0
    jne bad
    cmp qword ptr [rsp-8],0
    jne bad
    mov eax,33
    int 0x80
    test rax,rax
    jne bad
    mov eax,33
    int 0x80
    cmp eax,5
    jne bad
    mov rdi,r15
    mov esi,0x7fff1000
    mov edx,2000000000
    mov eax,17
    int 0x80
    test rax,rax
    jne bad
    cmp rcx,8
    jne bad
    cmp qword ptr [rsi],11
    jne check_second
    mov qword ptr [rsp-8],11
    jmp crash
check_second:
    cmp qword ptr [rsi],12
    jne bad
    mov rdi,r11
    mov rdx,rcx
    mov eax,18
    int 0x80
bad:
    ud2
// ELF header and one program header occupy 0x78 bytes.
.org 0x188
crash:
    ud2
