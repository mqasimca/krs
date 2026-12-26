OUTPUT_FORMAT(elf64-x86-64)
ENTRY(_start)

PHDRS
{
    text PT_LOAD FLAGS(5);
    rodata PT_LOAD FLAGS(4);
    data PT_LOAD FLAGS(6);
}

SECTIONS
{
    . = 0xffffffff80000000;
    .text : { KEEP(*(.text._start)) *(.text .text.*) } :text

    . = ALIGN(4096);
    PROVIDE(__ro_start = .);
    .rodata : { *(.rodata .rodata.*) } :rodata

    /* Limine updates the revision and response slots in place. */
    . = ALIGN(4096);
    PROVIDE(__rw_start = .);
    .limine_requests : { KEEP(*(.limine_requests)) } :data
    .data : { *(.data .data.*) *(.got .got.*) } :data
    .bss (NOLOAD) : { *(.bss .bss.*) *(COMMON) } :data

    PROVIDE(__kernel_end = .);
    /DISCARD/ : { *(.eh_frame*) *(.note.gnu.build-id) }
}
ASSERT(SIZEOF(.limine_requests) > 0, "Missing Limine requests")
