.intel_syntax noprefix
.global _start
_start:
    mov qword ptr [0x600000],0x12345678
    push 0x56789
    xor r12,r12
again:
    cmp qword ptr [0x600000],0x12345678
    jne bad
    cmp qword ptr [rsp],0x56789
    jne bad
    inc r12
    mov eax,3
    int 0x80
.ifdef PROGRESS
    // APIC expiry sets r15. Only a new userspace syscall counts as a tick.
idle:
    pause
    test r15,r15
    je idle
    jmp again
.endif
    or rax,rcx
    or rax,r11
    je again
bad:
    ud2
