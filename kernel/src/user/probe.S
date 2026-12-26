.intel_syntax noprefix
.global _start
_start:
.ifdef SPIN
loop_forever:
    inc r12
    jmp loop_forever
.else
    or rbx, r12
    or rbx, rcx
    or rbx, r11
    jne bad
    mov eax, 3
    int 0x80
    cmp rax, 4
    jne bad
.ifdef FOREIGN
    mov rax, [0x600000]
.else
.ifdef READONLY
    mov byte ptr [0x400000], 1
.else
    mov rax, 0xffffffff80000000
    mov rax, [rax]
.endif
.endif
bad:
    ud2
.endif
