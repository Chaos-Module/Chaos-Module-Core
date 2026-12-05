/* SPDX-License-Identifier: Apache-2.0 */
#ifndef CHAOS_MODULE_H
#define CHAOS_MODULE_H

#include <stdint.h>

#define CHAOS_MODULE_ABI 2u
#define CHAOS_MODULE_MAX_TEXT 192u
#define CHAOS_IDENTITY_MODEL 1u
#define CHAOS_IDENTITY_FIRMWARE 2u
#define CHAOS_DIRECTORY_PAGE_SIZE 8u
#define CHAOS_DIRECTORY_NAME_BYTES 97u
#define CHAOS_ENTRY_OTHER 0u
#define CHAOS_ENTRY_DIRECTORY 1u
#define CHAOS_ENTRY_FILE 2u

struct chaos_header {
    uint32_t size;
    uint32_t abi;
};

struct chaos_host {
    struct chaos_header header;
    int32_t (*read_identity)(void *context, uint32_t field, uint8_t *output, uint32_t capacity);
    int32_t (*publish_text)(void *context, const uint8_t *text, uint32_t length);
};

struct chaos_directory_entry {
    uint8_t kind;
    uint8_t name[CHAOS_DIRECTORY_NAME_BYTES];
};

/* Available when host->header.size covers this extension. The callback
 * lists /data and returns a row count or a negative status. */
struct chaos_directory_host {
    struct chaos_host base;
    int32_t (*read_data_directory)(void *context, uint32_t offset,
                                   struct chaos_directory_entry *rows, uint32_t capacity);
};

typedef int32_t (*chaos_render_page)(const void *versioned_ui, void *root);
typedef void (*chaos_close_page)(void);
/* Optional ABI 2 suffix. UI points to chaos-ui PluginUi ABI 1. */
struct chaos_ui_host {
    struct chaos_directory_host directory;
    int32_t (*register_page)(void *context, const uint8_t *title, uint32_t length,
                            chaos_render_page render, chaos_close_page close);
};

/* Optional ABI 2 suffix with a context-free /data reader. The callback may
 * be saved for the current module's mounted page on the UI owner only. */
struct chaos_page_directory_host {
    struct chaos_ui_host ui;
    int32_t (*read_page_directory)(uint32_t offset, struct chaos_directory_entry *rows,
                                   uint32_t capacity);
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
_Static_assert(sizeof(struct chaos_directory_host) == 20, "Chaos directory extension ABI");
_Static_assert(sizeof(struct chaos_ui_host) == 24, "Chaos page extension ABI");
_Static_assert(sizeof(struct chaos_page_directory_host) == 28, "Chaos page directory extension ABI");
_Static_assert(sizeof(struct chaos_directory_entry) == 98, "Chaos directory entry ABI");
_Static_assert(sizeof(struct chaos_module) == 48, "Chaos descriptor ABI");
#endif

#endif
