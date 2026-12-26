.section .text
.global user_pf, user_gate, user_timer, user_fatal, user_restore
.global user_nm, user_gp
.global kernel_guard, emergency
kernel_guard:
    push 14
    jmp terminal_entry
emergency:
    push 0
    push 129
terminal_entry:
    cld
    mov rdi, rsp
    mov rsi, cr2
    sub rsp, 8
    call {terminal}
    ud2
user_nm:
    push 0
    push 7
    jmp save
user_gp:
    push 13
    jmp save
user_pf:
    push 14
    jmp save
user_gate:
    push 0
    push 128
    jmp save
user_timer:
    push 0
    push 32
save:
    test byte ptr [rsp + 24], 3
    jz user_fatal
    cld
    push r15
    push r14
    push r13
    push r12
    push r11
    push r10
    push r9
    push r8
    push rbp
    push rdi
    push rsi
    push rdx
    push rcx
    push rbx
    push rax
    mov rdi, rsp
    call {dispatch}
    mov rsp, rax
    // Same-task returns rely on the explicit INVLPG for permission changes.
    mov rcx, cr3
    cmp rcx, rdx
    je user_restore
    mov cr3, rdx
user_restore:
    mov ax, 0x1b
    mov ds, ax
    mov es, ax
    pop rax
    pop rbx
    pop rcx
    pop rdx
    pop rsi
    pop rdi
    pop rbp
    pop r8
    pop r9
    pop r10
    pop r11
    pop r12
    pop r13
    pop r14
    pop r15
    add rsp, 16
    iretq
user_fatal:
    cli
    // One best-effort COM1 byte even if the current stack is unusable.
    mov dx, 0x3f8
    mov al, 33
    out dx, al
    mov dx, 0xf4
    mov eax, 0x12
    out dx, eax
1:
    hlt
    jmp 1b
