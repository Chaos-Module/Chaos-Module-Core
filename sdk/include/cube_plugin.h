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
#define CUBE_ROW_HEADING 256u
#define CUBE_ROW_PANEL 512u
/* INFO|GAP: action is 0..=64 pixels of vertical space, never a click ID. */
#define CUBE_ROW_GAP 1024u
/* Optional 88-byte UI. Override trailing gap on ordinary cards, 1..15px. */
#define CUBE_ROW_AFTER(px) ((uint32_t)(px) << 12)
#define CUBE_FILE_VIEW_PAGE_BYTES 256u
#define CUBE_FILE_LIMIT (1024u * 1024u)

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
    /* Optional 52-byte host tail. Read only after checking size >= sizeof.
     * UI owner only; setters require this owner's current UI event.
     * Nit is the firmware target scale (1..1200), not a panel measurement.
     * Setting nit preserves auto mode. Auto-off preserves the current target.
     * Negative status = invalid, unavailable, or wrong event/task context.
     */
    int32_t (*get_brightness)(uint32_t owner);
    int32_t (*set_brightness)(uint32_t owner, uint32_t nit);
    int32_t (*get_auto_brightness)(uint32_t owner);
    int32_t (*set_auto_brightness)(uint32_t owner, uint32_t enabled);
    /* Optional 56-byte tail. UI owner only, strictly read-only. Returns the
     * positive configured timeout in milliseconds, excluding temporary
     * keep-awake/session overrides, or a negative status if unavailable. */
    int32_t (*get_screen_timeout_ms)(uint32_t owner);
    /* Optional 76-byte input-service tail. All calls run on the UI owner.
     * register_input_provider is activation-only, exclusive, page < count.
     * request_input is event-only, copies <=512 UTF-8 bytes (no NUL).
     * read_input is render/event-only; returns byte length, state below.
     * Provider may read/edit a live session; caller reads its own result.
     * Reading a finished result consumes it. Buffers are never retained.
     * edit_input: Unicode scalar insertion; 0x110000 = UTF-8 backspace.
     * finish_input: 1 accepts, 0 cancels. Provider event only.
     */
    int32_t (*register_input_provider)(uint32_t owner, uint32_t page);
    int32_t (*request_input)(uint32_t owner, const uint8_t *initial, uint32_t length);
    int32_t (*read_input)(uint32_t owner, uint8_t *output, uint32_t capacity, uint32_t *state);
    int32_t (*edit_input)(uint32_t owner, uint32_t scalar);
    int32_t (*finish_input)(uint32_t owner, uint32_t accept);
    /* Optional 80-byte tail: nonzero generation of the current input session,
     * scoped to caller/provider render or event. Changes on every request,
     * including a new session after header-back cancellation. Zero unavailable. */
    uint32_t (*input_session)(uint32_t owner);
    /* Optional 92-byte tail. Numeric sessions accept ASCII digits only.
     * completion_action 0 = read in render, otherwise deliver this module's
     * own event after restoring its route, on accept AND cancel. Read state
     * before applying; the normal event-owner guards apply to system setters.
     * input_kind: 0 text, 1 numeric, 2 command (English default), 3 dialog,
     * UINT32_MAX unavailable/outside scope.
     * Timeout accepts positive signed-32 milliseconds, uses native persistence.
     */
    int32_t (*request_numeric)(uint32_t owner, const uint8_t *initial, uint32_t length, uint32_t completion_action);
    uint32_t (*input_kind)(uint32_t owner);
    int32_t (*set_screen_timeout_ms)(uint32_t owner, uint32_t milliseconds);
} cube_host_v1;
/* Optional system-calendar extension. Unchanged 92-byte host prefix.
 * Get is render/event only. Setters are current-owner event only.
 * Date changes MM/DD in the current local year; time changes HH:MM.
 * Setters preserve the other current fields, including keyboard elapsed time.
 */
typedef struct { uint32_t year,month,day,hour,minute,second; } cube_datetime_v1;
typedef struct {
    cube_host_v1 host;
    int32_t (*get_datetime)(uint32_t owner, cube_datetime_v1 *output);
    int32_t (*set_date)(uint32_t owner,uint32_t month,uint32_t day);
    int32_t (*set_time)(uint32_t owner,uint32_t hour,uint32_t minute);
} cube_calendar_host_v1;
/* Optional display extension, preserving calendar host prefix. Rotation is
 * 0 normal, 1 180deg; other native rotations are reported unavailable.
 * Session-only override. Host restores prior native rotation on disable.
 */
typedef struct {
    cube_calendar_host_v1 calendar;
    int32_t (*get_screen_flip)(uint32_t owner);
    int32_t (*set_screen_flip)(uint32_t owner,uint32_t enabled);
} cube_display_host_v1;
/* Module-private configuration blob (<=512 bytes), atomically replaced.
 * read is allowed during activate/render/event; write is event-only.
 * Errors never silently truncate. Content/version belongs to the module.
 */
typedef struct {
    cube_display_host_v1 display;
    int32_t (*read_config)(uint32_t owner,uint8_t *out,uint32_t capacity);
    int32_t (*write_config)(uint32_t owner,const uint8_t *bytes,uint32_t length);
    /* 0 device name, 1 hardware model, 2 OS branding, 3 OS version.
     * UTF-8 <=63 bytes; zero length clears this owner's override. Only affects
     * native About presentation, never hardware identity/firmware gating.
     * activate/event only, restored on disable. Reopen native About to apply.
     */
    int32_t (*set_system_about)(uint32_t owner,uint32_t field,const uint8_t *text,uint32_t length);
    int32_t (*request_text)(uint32_t owner,const uint8_t *initial,uint32_t length,uint32_t completion_action);
} cube_settings_host_v1;
/* Optional async local-terminal host; 128-byte settings prefix unchanged.
 * One owner. All UI calls bounded; native IO/spawn/reap runs on Core worker.
 * close returns -16 while cooperative exit is pending; retry after exit.
 * P67 Ctrl-C uses PTY foreground signaling. N67 adapts its owned console
 * foreground callbacks to deliver SIGINT to that console's current child.
 */
typedef struct {
    cube_settings_host_v1 settings;
    int32_t (*terminal_start)(uint32_t owner);
    int32_t (*terminal_write)(uint32_t owner,const uint8_t *bytes,uint32_t length);
    int32_t (*terminal_read)(uint32_t owner,uint8_t *out,uint32_t capacity);
    int32_t (*terminal_close)(uint32_t owner);
} cube_terminal_host_v1;
/* Optional input-presentation tail. The result and completion rules are the
 * same as request_text/request_numeric. Percent is a visual suffix only;
 * the initial and accepted buffers contain digits, with no percent sign.
 */
typedef struct {
    cube_terminal_host_v1 terminal;
    int32_t (*request_styled_input)(uint32_t owner, const uint8_t *initial, uint32_t length,
                                   uint32_t completion_action, uint32_t style);
} cube_styled_input_host_v1;
#define CUBE_INPUT_STYLE_DIALOG 3u
#define CUBE_INPUT_STYLE_PERCENT 4u
/* Exclusive idle maintenance lease. Activation/event only, automatically
 * released on failed activation or successful deactivation. */
typedef struct {
    cube_styled_input_host_v1 input;
    int32_t (*idle_backoff)(uint32_t owner, uint32_t enabled);
} cube_maintenance_host_v1;
#if defined(__arm__)
_Static_assert(sizeof(cube_maintenance_host_v1)==152,"Cube maintenance ABI");
#endif
/* P67 only. Read during render/event (capacity >=64). First read starts a
 * worker, -11 means pending. Rename accepts <=31 UTF-8 bytes, zero restores
 * the pre-override name. Zero means queued. Completion redraws the owner;
 * read again for the actual name or error. Disable waits for restoration. */
typedef struct {
    cube_maintenance_host_v1 base;
    int32_t (*local_name)(uint32_t owner,uint8_t *out,uint32_t capacity);
    int32_t (*rename_local)(uint32_t owner,const uint8_t *text,uint32_t length);
} cube_radio_host_v1;
#if defined(__arm__)
_Static_assert(sizeof(cube_radio_host_v1)==160,"Cube radio ABI");
#endif
#define CUBE_INPUT_BYTES 512u
#define CUBE_INPUT_EDITING 1u
#define CUBE_INPUT_ACCEPTED 2u
#define CUBE_INPUT_CANCELLED 3u
#define CUBE_INPUT_BACKSPACE 0x110000u
/* Bounded integer helpers for numeric-input callers. No whitespace, signs,
 * decimal points, silent truncation or overflow; leading zeroes are allowed. */
static inline int32_t cube_input_u32(const uint8_t *bytes, uint32_t length,
                                    uint32_t minimum, uint32_t maximum, uint32_t *output) {
    if (!bytes || !output || !length || minimum>maximum) return -22;
    uint32_t value=0;
    for (uint32_t i=0;i<length;i++) {
        if (bytes[i]<'0' || bytes[i]>'9') return -22;
        uint32_t digit=bytes[i]-'0';
        if (value>(UINT32_MAX-digit)/10) return -22;
        value=value*10+digit;
    }
    if (value<minimum || value>maximum) return -22;
    *output=value;return 0;
}
static inline uint32_t cube_format_u32(uint8_t output[11],uint32_t value) {
    uint8_t reverse[10];uint32_t count=0,length=0;
    do {reverse[count++]=(uint8_t)('0'+value%10);value/=10;} while(value);
    while(count) output[length++]=reverse[--count];
    output[length]=0;return length;
}
typedef struct {
    uint32_t size, abi, owner, parent;
    /* Chaos draws shared rows and owns their motion. Give each switch and
     * radio row a stable action ID across redraws. Set CHECKED from the
     * committed state. Chaos can carry the knob position across redraws. */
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
/* Optional Chaos tail; old Cube prefixes remain unchanged. Check ui.size.
 * All callbacks are scoped to the current native render invocation.
 * remove_file requires the host's one-shot on-screen confirmation first.
 */
typedef struct {
    cube_file_ui_v1 file;
    int32_t (*read_at)(uint32_t owner, const uint8_t *path, uint32_t length,
                       uint32_t offset, uint8_t *output, uint32_t capacity);
    int32_t (*show_image)(uint32_t owner, const uint8_t *path, uint32_t length);
    int32_t (*confirm_delete)(uint32_t owner, const uint8_t *path, uint32_t length, uint32_t action);
    int32_t (*remove_file)(uint32_t owner, const uint8_t *path, uint32_t length);
    /* mode 1 = back one module page; mode 2 = module root; mode 3 = leave module. Available to every page, without filesystem access. */
    int32_t (*navigate)(uint32_t owner, uint32_t mode);
} cube_file_tools_ui_v1;
/* Common optional UI tail after the unchanged 48-byte file-tools prefix.
 * Check ui.size >= sizeof(cube_page_layout_ui_v1). configure_page is valid
 * only at the beginning of this owner's render, before submitting rows.
 * title_x = -24..24 pixels relative to header center; top_gap = 0..64
 * extra pixels before the first row. This only composes shared components.
 */
typedef struct {
    cube_file_tools_ui_v1 file;
    int32_t (*configure_page)(uint32_t owner, int32_t title_x, uint32_t top_gap);
} cube_page_layout_ui_v1;
/* Optional shared keyboard renderer after the unchanged 52-byte UI prefix.
 * mode 0 lower, 1 upper, 2 symbols; emits Unicode scalar actions, plus
 * SHIFT=128, MODE=129, BACKSPACE=130, HIDE=133. Exactly one panel per render.
 * Keyboard is fixed to the bottom of the screen, independent of content scroll.
 */
typedef struct {
    cube_page_layout_ui_v1 layout;
    int32_t (*keyboard)(uint32_t owner, uint32_t mode);
} cube_keyboard_ui_v1;
/* Chinese candidate renderer: optional 60-byte UI tail. Fixed inline UTF-8
 * values are borrowed only for the synchronous render, copied into native UI.
 * Count<=12, each value nonempty and NUL terminated within 49 bytes.
 * Candidate actions 256..267; page owner controls spelling and candidate pages.
 */
#define CUBE_KEYBOARD_CANDIDATES 12u
#define CUBE_KEYBOARD_CANDIDATE_BYTES 49u
#define CUBE_KEYBOARD_CANDIDATE_ACTION 256u
typedef struct {
    uint32_t size, count;
    uint8_t words[CUBE_KEYBOARD_CANDIDATES][CUBE_KEYBOARD_CANDIDATE_BYTES];
} cube_candidates_v1;
typedef struct {
    cube_keyboard_ui_v1 keyboard;
    int32_t (*chinese_keyboard)(uint32_t owner, const cube_candidates_v1 *candidates);
} cube_chinese_ui_v1;
/* Optional 64-byte UI tail: compact editor preview (not a file viewer).
 * committed is NUL-terminated UTF-8 <=512 bytes; composing is NULL (English)
 * or NUL-terminated ASCII pinyin <=32 bytes. Synchronous render only.
 */
typedef struct {
    cube_chinese_ui_v1 chinese;
    int32_t (*input_preview)(uint32_t owner, const uint8_t *committed, const uint8_t *composing);
} cube_input_ui_v1;
/* Optional 72-byte controls UI, preserving the complete input UI prefix.
 * text_panel: borrowed UTF-8 <=1024 bytes, height 60..480, top_offset -6..64.
 * action_pair: <=63-byte NUL-terminated titles; row height74 and gap7.
 */
typedef struct {
    cube_input_ui_v1 input;
    int32_t (*text_panel)(uint32_t owner,const uint8_t *text,uint32_t length,uint32_t height,int32_t top_offset);
    int32_t (*action_pair)(uint32_t owner,const char *left,uint32_t left_action,const char *right,uint32_t right_action);
} cube_controls_ui_v1;
#define CUBE_KEYBOARD_LANGUAGE 134u
#define CUBE_KEYBOARD_ENTER 135u

/* Optional 76-byte UI tail after the existing 72-byte controls UI.
 * Identify the committed list within a native page
 * once per render. The token and offset describe content within this owner.
 * Reuse them for refresh and read failures. The host owns the scroll position. */
typedef struct {
    cube_controls_ui_v1 controls;
    int32_t (*identify_list)(uint32_t owner, uint32_t token_low,
                             uint32_t token_high, uint32_t offset);
} cube_list_ui_v1;

/* Optional 80-byte tail for a nested list inside a single native page.
 * Report depth on each render. back_action is an existing nonzero row action
 * for one level up, or zero to leave normal native back behavior in place.
 * The host uses depth for the direction of navigation within the collection.
 */
typedef struct {
    cube_list_ui_v1 list;
    int32_t (*list_navigation)(uint32_t owner, uint32_t depth, uint32_t back_action);
} cube_list_navigation_ui_v1;
/* Optional 84-byte UI tail. The provider supplies one ranked batch and
 * indicates which adjacent batches exist. The host owns presentation and the
 * expand/collapse action. Selection still uses 256..267 within this batch. */
#define CUBE_CANDIDATES_HAS_PREVIOUS 1u
#define CUBE_CANDIDATES_HAS_NEXT 2u
#define CUBE_KEYBOARD_PREVIOUS_BATCH 137u
#define CUBE_KEYBOARD_NEXT_BATCH 138u
typedef struct {
    cube_list_navigation_ui_v1 navigation;
    int32_t (*candidate_page)(uint32_t owner, const cube_candidates_v1 *candidates, uint32_t flags);
} cube_candidate_ui_v1;
/* The second label is NULL for a switch. For two choices, actions are
 * consecutive and selected=1 selects the second label. All strings borrowed. */
typedef struct {
    cube_candidate_ui_v1 candidates;
    int32_t (*preference)(uint32_t owner,const char *title,const char *detail,
                          const char *first,const char *second,uint32_t action,uint32_t selected);
} cube_preference_ui_v1;
/* Optional scrolling list. Call after identify_list and any fixed prefix,
 * immediately before the item rows. Pass zero for unavailable directions.
 * The host dispatches ordinary events near the edges, outside scroll callbacks.
 * Render overlapping windows of up to 24 ordinary rows. offset is the absolute
 * index of the first item. Keep overlapping item identities and order stable. */
typedef struct {
    cube_preference_ui_v1 preferences;
    int32_t (*list_window)(uint32_t owner, uint32_t before, uint32_t after);
} cube_scrolling_ui_v1;
#if defined(__arm__)
_Static_assert(offsetof(cube_scrolling_ui_v1,list_window)==88,"Cube scrolling tail");
_Static_assert(sizeof(cube_scrolling_ui_v1)==92,"Cube scrolling UI ABI");
_Static_assert(sizeof(cube_preference_ui_v1)==88,"Cube preference UI ABI");
#endif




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
_Static_assert(offsetof(cube_host_v1, get_brightness)==36,"Cube brightness tail offset");
_Static_assert(offsetof(cube_host_v1, get_screen_timeout_ms)==52,"Cube timeout tail offset");
_Static_assert(sizeof(cube_host_v1)==92,"Cube host ABI");
_Static_assert(sizeof(cube_calendar_host_v1)==104,"Cube calendar ABI");
_Static_assert(sizeof(cube_display_host_v1)==112,"Cube display ABI");
_Static_assert(sizeof(cube_settings_host_v1)==128,"Cube settings ABI");
_Static_assert(sizeof(cube_terminal_host_v1)==144,"Cube terminal ABI");
_Static_assert(offsetof(cube_terminal_host_v1,terminal_start)==128,"Cube terminal tail");
_Static_assert(sizeof(cube_controls_ui_v1)==72,"Cube controls ABI");
_Static_assert(offsetof(cube_host_v1,request_numeric)==80,"Cube numeric tail offset");
_Static_assert(offsetof(cube_styled_input_host_v1,request_styled_input)==144,"Cube input presentation tail offset");
_Static_assert(offsetof(cube_host_v1, register_input_provider)==56,"Cube input tail offset");
_Static_assert(sizeof(cube_keyboard_ui_v1)==56,"Cube keyboard UI ABI");
_Static_assert(sizeof(cube_chinese_ui_v1)==60,"Cube Chinese UI ABI");
_Static_assert(sizeof(cube_input_ui_v1)==64,"Cube input preview UI ABI");
_Static_assert(offsetof(cube_list_ui_v1, identify_list)==72,"Cube list identity tail offset");
_Static_assert(sizeof(cube_list_ui_v1)==76,"Cube list identity UI ABI");
_Static_assert(sizeof(cube_list_navigation_ui_v1)==80,"Cube nested list UI ABI");
_Static_assert(offsetof(cube_candidate_ui_v1,candidate_page)==80,"Cube candidate page tail offset");
_Static_assert(sizeof(cube_candidate_ui_v1)==84,"Cube candidate paging UI ABI");
_Static_assert(sizeof(cube_candidates_v1)==596,"Cube candidate data ABI");
_Static_assert(sizeof(cube_ui_v1)==20,"Cube UI ABI");
_Static_assert(sizeof(cube_directory_ui_v1)==24,"Cube directory ABI");
_Static_assert(sizeof(cube_file_ui_v1)==28,"Cube preview ABI");
_Static_assert(sizeof(cube_file_tools_ui_v1)==48,"Chaos file tools ABI");
_Static_assert(offsetof(cube_page_layout_ui_v1, configure_page)==48,"Cube page layout tail offset");
_Static_assert(sizeof(cube_page_layout_ui_v1)==52,"Cube page layout ABI");
_Static_assert(sizeof(cube_directory_entry_v1)==98,"Cube directory record ABI");
_Static_assert(sizeof(cube_plugin_v1)==40,"Cube descriptor ABI");
#endif
#endif
