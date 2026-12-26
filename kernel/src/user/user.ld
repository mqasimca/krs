OUTPUT_FORMAT(elf64-x86-64)
ENTRY(_start)
PHDRS { text PT_LOAD FILEHDR PHDRS FLAGS(5); }
SECTIONS {
    . = 0x400000 + SIZEOF_HEADERS;
    .text : { *(.text*) } :text
    /DISCARD/ : { *(.note*) *(.comment*) }
}
