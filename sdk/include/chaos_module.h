/* SPDX-License-Identifier: Apache-2.0 */
#ifndef CHAOS_MODULE_H
#define CHAOS_MODULE_H

#include <stdint.h>

#define CHAOS_MODULE_ABI 2u
#define CHAOS_MODULE_MAX_TEXT 192u
#define CHAOS_IDENTITY_MODEL 1u
#define CHAOS_IDENTITY_FIRMWARE 2u

struct chaos_header {
    uint32_t size;
    uint32_t abi;
};

struct chaos_host {
    struct chaos_header header;
    int32_t (*read_identity)(void *context, uint32_t field, uint8_t *output, uint32_t capacity);
    int32_t (*publish_text)(void *context, const uint8_t *text, uint32_t length);
};

struct chaos_module {
    struct chaos_header header;
    uint8_t id[32];
    int32_t (*activate)(const struct chaos_host *host, void *context);
    int32_t (*deactivate)(void);
};

/* Host and context are borrowed through activate only. Deactivate returns 0
 * once release of package files is safe (also after partial activation). */
#define CHAOS_MODULE(ID, ACTIVATE, DEACTIVATE)                                      \
    __attribute__((used, section(".rodata.chaos_module_descriptor")))                \
    const struct chaos_module CHAOS_MODULE_DESCRIPTOR = {                          \
        {sizeof(struct chaos_module), CHAOS_MODULE_ABI}, ID, ACTIVATE, DEACTIVATE  \
    }

#if defined(__arm__)
_Static_assert(sizeof(struct chaos_host) == 16, "Chaos host ABI");
_Static_assert(sizeof(struct chaos_module) == 48, "Chaos descriptor ABI");
#endif

#endif
