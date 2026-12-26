.intel_syntax noprefix
.global _start
_start:
    mov r15,rdi
    mov esi,0x7fff1000
.ifdef RXTIME
    xor eax,eax
    int 0x80
    lea rdx,[rcx+50000000]
    mov eax,17
    int 0x80
    cmp eax,7
    jne bad
    or rcx,r11
    jne bad
    cmp qword ptr [rsi],0
    jne bad
.endif
receive:
    mov rdi,r15
    mov edx,2000000000
    mov eax,17
    int 0x80
    test rax,rax
    jne bad
    cmp rcx,8
    jne bad
    mov rdi,r11
    mov rdx,rcx
.ifdef DEATH
    mov rax,[0x7ffef000]
    ud2
.endif
.ifdef TIMEOUT
    cmp qword ptr [rsi],0
    jne reply
    // Keep the delivered right live until the timer interrupts Echo.
    mov ecx,150000000
1:  dec ecx
    jne 1b
    mov eax,18
    int 0x80
    cmp eax,5
    jne bad
    jmp receive
.endif
reply:
    mov eax,18
    int 0x80
    test rax,rax
    jne bad
    jmp receive
bad:
    ud2
