.intel_syntax noprefix
.global _start
.macro wait_ns ns
    xor eax,eax
    int 0x80
    lea rdi,[rcx+\ns]
    mov eax,1
    int 0x80
    test rax,rax
    jne bad
.endm
.macro request handle
    mov rdi,\handle
    mov esi,0x7fff1000
    mov r10d,0x7fff2000
    mov [rsi],r9
    mov qword ptr [r10],-1
    mov edx,8
    mov r8d,2000000000
    mov eax,16
    int 0x80
.endm
.macro report status,validation
    mov edi,\status
    mov esi,\validation
    xor edx,edx
    mov eax,4
    int 0x80
    test rax,rax
    jne bad
.endm
_start:
    mov eax,36
    int 0x80
    test rax,rax
    jne bad
    mov r15,rcx
    mov r14,rcx
    mov r9d,1
send:
    request r14
    cmp r9,11
    je died
    or rax,r11
    jne bad
    cmp rcx,8
    jne bad
    cmp [r10],r9
    jne bad
    report 0,1
    cmp r9,12
    je recovered
    cmp r9,10
    jne next
    wait_ns 330000000
next:
    inc r9
    jmp send
died:
    cmp eax,8
    jne bad
    or rcx,r11
    jne bad
    cmp qword ptr [r10],-1
    jne bad
    report 8,0
    mov r13d,501
lookup:
    mov eax,36
    int 0x80
    test rax,rax
    jne bad
    test rcx,rcx
    jne bound
    wait_ns 1000000
    dec r13
    jne lookup
    jmp bad
bound:
    cmp r15,rcx
    je bad
    mov r14,rcx
    jmp next
recovered:
    wait_ns 330000000
    mov r9d,90
    request r15
    cmp eax,5
    jne bad
    cmp qword ptr [r10],-1
    jne bad
    report 5,0
    mov eax,19
    mov rdi,r15
    int 0x80
    cmp eax,5
    jne bad
    xor edi,edi
    mov eax,2
    int 0x80
bad:
    ud2
