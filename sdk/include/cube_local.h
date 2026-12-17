/* SPDX-License-Identifier: Apache-2.0 */
#ifndef CHAOS_CUBE_LOCAL_H
#define CHAOS_CUBE_LOCAL_H
#include "cube_applications.h"

/* Optional service for the exact, independently approved local provider.
 * All buffers must be wholly within the calling Cube's writable allocation.
 * READ returns length or -2 when absent, on activation or a UI callback.
 * WRITE atomically replaces 1..12288 bytes in the current UI event.
 * WRITE_SCOPED journals the same local record with the stock visibility
 * selection returned by NOTICE_SCOPE. No filenames or JSON cross this ABI.
 * Register OBSERVE_SCOPE first. The caller must handle a rejected operation.
 * RANDOM supplies exactly 16 bytes. DERIVE consumes and wipes six ASCII
 * digits, using the installation key of an initialized record. TAG binds a
 * derived key to a random per-record nonce. Erase temporary keys after use.
 * TICKS writes a wrapping uint32 of elapsed UI timer milliseconds.
 * None of these operations authenticates a system/lock-screen credential. */
enum {
  CUBE_LOCAL_READ = 1, CUBE_LOCAL_WRITE, CUBE_LOCAL_RANDOM,
  CUBE_LOCAL_DERIVE, CUBE_LOCAL_TAG, CUBE_LOCAL_TICKS,
  CUBE_LOCAL_BIND, CUBE_LOCAL_WEAR_BEGIN, CUBE_LOCAL_WEAR_END,
  CUBE_LOCAL_FACES, CUBE_LOCAL_WRITE_SCOPED
};
/* BIND at activation or in an event. Only the exact registered provider
 * can receive the callbacks. Identities are NUL-terminated borrowed package
 * names or NULL for device notifications. The host owns the lifetime.
 * QUERY returns bit 0 to suppress an eligible launcher item. REQUEST returns
 * zero to continue, negative to decline, or a module page to challenge.
 * SCOPE is a pure query. Return 1 for a persistent stock-hidden user app,
 * 0 to withdraw this provider's selection. Any other result aborts the write.
 * It can run inside WRITE_SCOPED, including a PRESENTED callback. The listener
 * must not call into the host or change its record while answering.
 * RESTORE_STATUS follows scoped visibility reconciliation. A borrowed name
 * identifies the first requested but unverifiable installation, NULL clears
 * the warning. Return positive to redraw a changed view. No write permit.
 * PRESENTED means the selected app has a live engine in the foreground.
 * UNCONFIRMED does not prove the request failed. Only the two completion
 * callbacks may also replace the authenticated record.
 * FACE borrows an inactive user face ID instead of a package name. Only
 * a result of 1 suppresses its preview in the normal local picker.
 * ROUTE_FAILED cancels an undelivered request if navigation is busy or
 * no render was acknowledged. It never grants permission to launch.
 * SUSPEND is a read-only page lifecycle notice. Return positive to
 * request a fresh render before the tools surface becomes visible again.
 * WEAR_BEGIN and WEAR_END are event-only with NULL,0. Beginning requires a
 * fresh on-body observation. Rewear never restarts a stopped observation.
 * ALTERNATE_ENTRY requires OBSERVE_ABOUT. While bound, use the host's
 * About shortcut in place of its normal launcher and optional settings row.
 * BIND returns 1 when the other observations are active but the entry
 * preference could not be applied. Unbinding restores the normal entries. */
enum {
  CUBE_NOTICE_QUERY=1, CUBE_NOTICE_REQUEST, CUBE_NOTICE_OFF_BODY,
  CUBE_NOTICE_PRESENTED, CUBE_NOTICE_UNCONFIRMED, CUBE_NOTICE_ABOUT,
  CUBE_NOTICE_SUSPEND, CUBE_NOTICE_FACE, CUBE_NOTICE_ROUTE_FAILED,
  CUBE_NOTICE_SCOPE, CUBE_NOTICE_RESTORE_STATUS
};
enum { CUBE_OBSERVE_APPS=1, CUBE_OBSERVE_ABOUT=2, CUBE_OBSERVE_FACES=4,
       CUBE_OBSERVE_SCOPE=8, CUBE_ALTERNATE_ENTRY=16 };
/* FACES is a UI-only read. Returns count on success. Only installed,
 * inactive user faces are listed. ID is a stable NUL-terminated key. Name
 * may be empty. A failed read never returns a valid version or count. */
enum { CUBE_FACE_LIMIT = 64, CUBE_FACE_ID = 32 };
typedef struct { char id[CUBE_FACE_ID], name[64]; } cube_face_v1;
typedef struct {
    uint32_t version, count;
    cube_face_v1 entries[CUBE_FACE_LIMIT];
} cube_faces_v1;
_Static_assert(sizeof(cube_faces_v1)==6152, "face catalog ABI");
typedef int32_t (*cube_local_listener)(uint32_t event,const char *package);
typedef struct { cube_local_listener notify; uint32_t options; } cube_local_binding_v1;
typedef struct { uint8_t digits[6], key[32]; } cube_local_derive_v1;
typedef struct { uint8_t key[32], nonce[16], tag[32]; } cube_local_tag_v1;
typedef struct {
    cube_applications_host prefix;
    int32_t (*local)(uint32_t owner, uint32_t op, void *bytes, uint32_t size);
} cube_local_host;
#if defined(__arm__)
_Static_assert(sizeof(cube_local_host)==252,"local service ABI");
_Static_assert(sizeof(cube_local_derive_v1)==38 && sizeof(cube_local_tag_v1)==80,"local KDF ABI");
#endif
static inline const cube_local_host *cube_local(const cube_host_v1 *h) {
    const cube_local_host *api=(const void*)h;
    return h && h->abi==1 && h->size>=sizeof(*api) && api->local ? api : NULL;
}
#endif
