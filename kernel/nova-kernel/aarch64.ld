/* Disposizione in memoria del kernel per ARM64. Uguale a quella per x86-64, vedere x86_64.ld.

   Ogni segmento ha solo i permessi che gli servono: il codice non si scrive, i dati non si
   eseguono. Il loader può spostare l'intera immagine, perché il kernel è rilocabile. */

ENTRY(_start)

PHDRS
{
    text PT_LOAD FLAGS(5);
    rodata PT_LOAD FLAGS(4);
    data PT_LOAD FLAGS(6);
    stack PT_LOAD FLAGS(6);
    dynamic PT_DYNAMIC FLAGS(6);
}

SECTIONS
{
    /* Ultimi 2 GiB dello spazio virtuale, come richiede il protocollo Limine. */
    . = 0xffffffff80000000;
    __kernel_start = .;

    .text : {
        *(.text .text.*)

        /* Presente anche nelle tabelle dei programmi, perciò occupa pagine intere. */
        . = ALIGN(4K);
        __entry_start = .;
        *(.entry .entry.*)
        . = ALIGN(4K);
        __entry_end = .;
    } :text

    . = ALIGN(4K);
    __rodata_start = .;
    .rodata : { *(.rodata .rodata.*) } :rodata
    .rela.dyn : { *(.rela .rela.*) } :rodata
    .dynsym : { *(.dynsym) } :rodata
    .dynstr : { *(.dynstr) } :rodata
    .hash : { *(.hash) } :rodata
    .gnu.hash : { *(.gnu.hash) } :rodata

    . = ALIGN(4K);
    __data_start = .;
    .data : {
        /* Il loader cerca le richieste solo tra i due marcatori. */
        KEEP(*(.limine_requests.start))
        KEEP(*(.limine_requests))
        KEEP(*(.limine_requests.end))
        *(.data .data.*)
        *(.got .got.*)
    } :data
    .dynamic : { *(.dynamic) } :data :dynamic
    .bss : { *(.bss .bss.*) *(COMMON) } :data

    /* Pagina non mappata: se lo stack la raggiunge, il processore lo segnala. */
    . = ALIGN(4K);
    __data_end = .;
    . += 4K;
    __stack_start = .;
    .stack (NOLOAD) : { *(.kernel_stack) } :stack

    . = ALIGN(4K);
    __kernel_end = .;

    /DISCARD/ : { *(.eh_frame*) *(.note .note.*) *(.interp) *(.comment) }
}
