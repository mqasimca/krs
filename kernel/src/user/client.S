.intel_syntax noprefix
.global _start
_start:
    mov r15, rdi
    mov eax, 3
    int 0x80
    cmp eax, 4
    jne bad
    mov eax, 17
    int 0x80
    cmp eax, 4
    jne bad

    // Validate both halves of a rejected cross-page destination.
    mov qword ptr [0x3ffff8], 0x13579
    mov ecx,64
1:  mov al, [0x3fffe0+rcx-1]
    mov [0x7fff3000+rcx-1], al
    dec ecx
    jne 1b
    mov rsi, 0x7fff0fe0
    mov r10, 0x3fffe0
    mov r8, 1000000000
    mov edx, 64
    mov eax, 16
    int 0x80
    cmp eax, 3
    jne bad
    mov ecx,64
1:  mov al, [0x3fffe0+rcx-1]
    cmp al,[0x7fff3000+rcx-1]
    jne bad
    dec ecx
    jne 1b
    // Even an empty request requires all 64 reply bytes to be writable.
    xor edx, edx
    mov eax, 16
    int 0x80
    cmp eax, 3
    jne bad
    mov r10, 0x7fff1fe0
    mov edx, 65
    mov eax, 16
    int 0x80
    cmp eax, 2
    jne bad
    xor edx, edx
    xor r8d, r8d
    mov eax, 16
    int 0x80
    cmp eax, 7
    jne bad
    or rcx, r11
    jne bad
    xor eax, eax
    int 0x80
    lea r8, [rcx+1000000000]
    mov eax, 16
    int 0x80
    or rax, rcx
    or rax, r11
    jne bad
    mov edx, 64
1:  mov byte ptr [rsi+rdx-1], dl
    dec edx
    jne 1b
    mov edx, 64
    mov eax, 16
    int 0x80
    or rax, r11
    jne bad
    cmp rcx, 64
    jne bad
2:  cmp byte ptr [r10+rcx-1], cl
    jne bad
    dec ecx
    jne 2b
    cmp rdi, r15
    jne bad
    mov eax, 19
    int 0x80
    test rax,rax
    jne bad
    mov eax,16
    int 0x80
    cmp eax,5
    jne bad
    mov rax,[0x7ffef000]
bad:
    ud2
