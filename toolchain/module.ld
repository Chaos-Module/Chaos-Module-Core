/*
 * Linker script for Chaos native modules (p67-3.101.043).
 *
 * NuttX modlib expects a compact relocatable object: a handful of allocated
 * sections, not one section per Rust function. Merging here keeps the module
 * layout stable and drops the per-function section sprawl that `ld -r` leaves
 * behind on a `-C relocation-model=static` build.
 *
 * Output stays ET_REL: this script only regroups sections, it does not place
 * anything at a fixed address.
 */

SECTIONS
{
  .text : {
    /* The p67 loader's returned handle identifies the read-only allocation.
       Verified business images start that allocation with their descriptor. */
    KEEP(*(.rodata.chaos_module_descriptor))
    *(.text)
    *(.text.*)
  }

  .rodata : {
    *(.rodata)
    *(.rodata.*)
    *(.data.rel.ro)
    *(.data.rel.ro.*)
  }

  .data : {
    *(.data)
    *(.data.*)
  }

  .init_array : {
    KEEP(*(SORT_BY_INIT_PRIORITY(.init_array.*)))
    KEEP(*(.init_array))
  }

  .bss : {
    *(.bss)
    *(.bss.*)
    *(COMMON)
  }

  /DISCARD/ : {
    *(.ARM.exidx*)
    *(.ARM.extab*)
    *(.comment)
    *(.ARM.attributes)
    *(.debug_*)
    *(.rel.debug_*)
    *(.eh_frame)
    *(.llvmbc)
    *(.llvmcmd)
    *(.note.GNU-stack)
  }
}
