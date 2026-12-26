.intel_syntax noprefix
.global _start
.macro manage op, arg
    mov rdi, \arg
    mov eax, \op
    int 0x80
    test rax,rax
    jne bad
.endm
_start:
    mov eax,16                # A launch handle gives no call authority.
    mov edi,1
    int 0x80
    cmp eax,4
    jne bad
    manage 32, 1              # Start Heartbeat.
    manage 32, 2              # Start Echo, wait for ready.
    cmp rcx,1
    jne bad
    mov r12,rcx
    manage 34, r12            # Publish the ready generation.
    manage 32, 3              # Start Probe, wait for lookup.
    manage 37, r12            # Bind and wait for death.
    cmp rcx,r12
    jne bad
    manage 35, r12            # Reap before spending the one restart.
    manage 32, 2
    cmp rcx,2
    jne bad
    mov r12,rcx
    manage 34, r12
    manage 37, r12
bad:
    ud2
