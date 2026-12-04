/* SPDX-License-Identifier: Apache-2.0 */
SECTIONS {
  . = 0;
  .text : { KEEP(*(.entry)) *(.text*) *(.rodata*) }
  /DISCARD/ : { *(.ARM.exidx*) *(.ARM.extab*) *(.comment*) *(.ARM.attributes*) }
}
