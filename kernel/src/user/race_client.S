.intel_syntax noprefix
.global _start
_start:
    mov r15, rsi
    test r15, r15
    jne ready
    mov eax, 3
    int 0x80
    cmp eax, 4
    jne bad
.ifdef RXTIME
    // Do not enter the kernel while the receiver's deadline expires.
    mov ecx, 150000000
1:  dec ecx
    jne 1b
.endif
ready:
    mov rsi, 0x7fff1000
    mov r10, 0x7fff2000
    mov [rsi], r15
    mov qword ptr [r10], -1
    mov edx, 8
    mov r8, 2000000000
.ifdef TIMEOUT
    xor eax,eax
    int 0x80
    lea r8,[rcx+50000000]
.endif
    mov eax,16
    int 0x80
.ifdef QUEUE
    test r15,r15
    je check
    cmp eax,6
    jne bad
    cmp qword ptr [r10],-1
    jne bad
    mov eax,16
    int 0x80
.endif
.ifdef TIMEOUT
    cmp eax,7
    jne bad
    cmp qword ptr [r10],-1
    jne bad
    inc r15
    mov [rsi],r15
    mov r8,2000000000
    mov eax,16
    int 0x80
.endif
.ifdef DEATH
    cmp eax,8
    jne bad
    cmp qword ptr [r10],-1
    jne bad
    mov eax,19
    int 0x80
    cmp eax,5
    jne bad
.else
check:
    or rax,r11
    jne bad
    cmp rcx,8
    jne bad
    cmp [r10],r15
    jne bad
    mov eax,19
    int 0x80
    test rax,rax
    jne bad
.endif
    test r15,r15
.ifdef QUEUE
    jne bad
.endif
.ifdef DEATH
    jne bad
.endif
    mov rax,[0x7ffef000]
bad:
    ud2
