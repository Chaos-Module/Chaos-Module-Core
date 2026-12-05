/* SPDX-License-Identifier: Apache-2.0 */
#ifndef CHAOS_N67_BUNDLE_H
#define CHAOS_N67_BUNDLE_H
#include <stdint.h>
#include <stddef.h>

/* No allocation or firmware calls. Caller owns both buffers and maps code only
 * after success. Runtime base is explicit so this exact engine is host-testable.
 * It never invokes constructors or entry points on behalf of the caller. */
int chaos_n67_materialize(const uint8_t *bundle, uint32_t bundle_size,
                          uint8_t *output, uint32_t capacity, uint32_t base,
                          uint32_t *entry);
int chaos_n67_materialize_module(const uint8_t *bundle, uint32_t bundle_size,
                          uint8_t *output, uint32_t capacity, uint32_t base,
                          uint32_t *descriptor);
int chaos_n67_materialize_cube(const uint8_t *bundle, uint32_t bundle_size,
                              uint8_t *output, uint32_t capacity, uint32_t base,
                              uint32_t *descriptor);
#endif
