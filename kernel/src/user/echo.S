.intel_syntax noprefix
.global _start
_start:
    mov r15,rdi
    mov rsi,0x7fff0ff0
receive:
    mov rdi,r15
    mov rdx,1000000000
    mov eax,17
    int 0x80
    test rax,rax
    jne bad
    mov rdi,r11
    mov r12,rcx
    // A malformed reply cannot consume the live right.
    mov r10d, 1
    mov rdx, r12
    mov eax, 18
    int 0x80
    cmp eax, 4
    jne bad
    mov edx,65
    xor r10d,r10d
    mov eax,18
    int 0x80
    cmp eax,2
    jne bad
    mov rdx,r12
    mov eax,18
    int 0x80
    test rax,rax
    jne bad
    // On the next call, an old token must still be unusable.
    mov eax,18
    int 0x80
    cmp eax,5
    jne bad
    jmp receive
bad:
    ud2
