/* SPDX-License-Identifier: Apache-2.0 */
/* Independent C declarations of the Cube-compatible ABI implemented by Chaos.
 * Layout facts: core/src/{cube_abi,cube_runtime,cube_pages}.rs. No host code.
 */
#ifndef CHAOS_CUBE_PLUGIN_H
#define CHAOS_CUBE_PLUGIN_H
#include <stddef.h>
#include <stdint.h>
#define CUBE_ABI_V1 1u
#define CUBE_DESCRIPTOR_MAGIC 0x31414243u
#define CUBE_PLUGIN_DIRECTORY (1u << 31)
#define CUBE_PLUGIN_FILE_ACTIONS (1u << 29)
#define CUBE_DIRECTORY_PAGE_ROWS 9u
#define CUBE_DIRECTORY_NAME_BYTES 97u
#define CUBE_DATA_RELATIVE_PATH_BYTES 249u
#define CUBE_FILE_PREVIEW_BYTES 2049u
#define CUBE_DIRECTORY_FOLDER 1u
#define CUBE_DIRECTORY_FILE 2u
#define CUBE_ROW_INFO 1u
#define CUBE_ROW_LINK 2u
#define CUBE_ROW_SWITCH 4u
#define CUBE_ROW_CHECKED 8u
#define CUBE_ROW_RADIO 16u
#define CUBE_ROW_TEXT 32u
#define CUBE_ROW_WRAP 64u
#define CUBE_ROW_MARQUEE 128u
#define CUBE_KEYS_LOWER 0u
#define CUBE_KEYS_UPPER 1u
#define CUBE_KEYS_SYMBOLS 2u
#define CUBE_KEY_SHIFT 128u
#define CUBE_KEY_MODE 129u
#define CUBE_KEY_BACKSPACE 130u
#define CUBE_KEY_CLEAR 131u
#define CUBE_KEY_SUBMIT 132u

typedef struct {
    uint32_t size, abi, owner;
    int32_t (*open_page)(uint32_t owner, uint32_t page);
    void (*redraw)(uint32_t owner);
    /* Chaos tail after the resource sampler. Read only when size reaches the
     * field; every earlier offset keeps the original Cube meaning.
     * register_* are opaque 32-bit slots here because C modules that only
     * toggle a system switch never call the sampler. */
    uint32_t register_resource_sampler;
    uint32_t register_home_cards;
    /* 1 = palm rejection disabled (关闭遮盖熄屏), 0 = firmware default.
     * Negative = unavailable on this target or wrong calling task. */
    int32_t (*get_touch_palm)(uint32_t owner);
    int32_t (*set_touch_palm)(uint32_t owner, uint32_t value);
} cube_host_v1;
typedef struct {
    uint32_t size, abi, owner, parent;
    uint32_t (*row)(uint32_t parent, const char *title, const char *value,
                    uint32_t action, uint32_t flags);
} cube_ui_v1;
typedef struct { uint8_t kind, name[CUBE_DIRECTORY_NAME_BYTES]; } cube_directory_entry_v1;
typedef struct {
    cube_ui_v1 ui;
    int32_t (*read_directory)(uint32_t owner, const uint8_t *path, uint32_t length,
                             uint32_t offset, cube_directory_entry_v1 *rows, uint32_t capacity);
} cube_directory_ui_v1;
typedef struct {
    cube_directory_ui_v1 directory;
    int32_t (*read_preview)(uint32_t owner, const uint8_t *path, uint32_t length,
                           uint8_t *output, uint32_t capacity);
} cube_file_ui_v1;
/* Opt in with both DIRECTORY and FILE_ACTIONS. Check ui.size before use.
 * These functions are available during render for the active page owner.
 * remove_entry copies the path and queues work; it is not a success receipt.
 * remove_result returns 1 while pending, 0 on success, or a negative status.
 * Consuming the result releases the single file-operation slot. */
typedef struct {
    cube_file_ui_v1 files;
    int32_t (*can_remove)(uint32_t owner, const uint8_t *path, uint32_t length, uint32_t kind);
    int32_t (*remove_entry)(uint32_t owner, const uint8_t *path, uint32_t length, uint32_t kind);
    int32_t (*remove_result)(uint32_t owner);
} cube_file_actions_ui_v1;
/* Appends directory creation to the same file-operation slot. The parent for
 * can_create_in may be empty (/data). create_directory takes the complete
 * /data-relative path including the new name. Poll actions.remove_result. */
typedef struct {
    cube_file_actions_ui_v1 actions;
    int32_t (*can_create_in)(uint32_t owner, const uint8_t *parent, uint32_t length);
    int32_t (*create_directory)(uint32_t owner, const uint8_t *path, uint32_t length);
} cube_create_directory_ui_v1;
/* Draws the shared keyboard inside the current page. The module owns the
 * draft and receives action_base + ASCII byte or CUBE_KEY_* in event(). */
typedef struct {
    cube_create_directory_ui_v1 directory;
    int32_t (*keyboard)(uint32_t owner, uint32_t parent, uint32_t layout,
                        uint32_t action_base, uint32_t submit_enabled);
} cube_name_input_ui_v1;
typedef struct {
    uint32_t size, magic, abi;
    const char *id;
    uint32_t page_count;
    int32_t (*activate)(const cube_host_v1 *host);
    int32_t (*deactivate)(void);
    const char *(*title)(uint32_t page);
    int32_t (*render)(uint32_t page, const cube_ui_v1 *ui);
    int32_t (*event)(uint32_t page, uint32_t action);
} cube_plugin_v1;
extern const cube_plugin_v1 cube_plugin;
#if defined(__arm__)
_Static_assert(sizeof(cube_ui_v1)==20,"Cube UI ABI");
_Static_assert(sizeof(cube_directory_ui_v1)==24,"Cube directory ABI");
_Static_assert(sizeof(cube_file_ui_v1)==28,"Cube preview ABI");
_Static_assert(sizeof(cube_host_v1)==36,"Cube host ABI");
_Static_assert(sizeof(cube_file_actions_ui_v1)==40,"Chaos file actions ABI");
_Static_assert(sizeof(cube_create_directory_ui_v1)==48,"Chaos create directory ABI");
_Static_assert(sizeof(cube_name_input_ui_v1)==52,"Chaos name input ABI");
_Static_assert(sizeof(cube_directory_entry_v1)==98,"Cube directory record ABI");
_Static_assert(sizeof(cube_plugin_v1)==40,"Cube descriptor ABI");
#endif
#endif
