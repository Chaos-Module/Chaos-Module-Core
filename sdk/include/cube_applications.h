/* SPDX-License-Identifier: Apache-2.0 */
#ifndef CHAOS_CUBE_APPLICATIONS
#define CHAOS_CUBE_APPLICATIONS
#include "cube_health.h"

#define CUBE_APP_LIMIT 64u
enum {
  CUBE_APP_LIST = 1, CUBE_APP_SIZE, CUBE_APP_OPEN,
  CUBE_APP_HIDE, CUBE_APP_SHOW, CUBE_APP_EXCLUDE, CUBE_APP_INCLUDE,
  CUBE_APP_DEEP, CUBE_APP_NORMAL, CUBE_APP_REAPPLY,
  CUBE_APP_CONFIRM, CUBE_APP_UNINSTALL, CUBE_APP_SYSTEM,
  CUBE_APP_ATTACH, CUBE_APP_DETACH
};
enum {
  CUBE_APP_HIDDEN = 1, CUBE_APP_EXCLUDED = 2, CUBE_APP_LOCKED = 4,
  CUBE_APP_NATIVE = 8, CUBE_APP_RESTART = 16
};
enum {
  CUBE_APP_READONLY=1, CUBE_APP_INCOMPLETE=2, CUBE_APP_CHANGED=4,
  CUBE_APP_REMOVING=8, CUBE_APP_REMOVAL_RESULT=16, CUBE_APP_CLEANUP_FAILED=32,
  CUBE_APP_TRUNCATED=64, CUBE_APP_DUPLICATE=128, CUBE_APP_OVERSIZE=256,
  CUBE_APP_INVALID_PREFS=512, CUBE_APP_INVALID_ACTIVE=1024,
  CUBE_APP_INVALID_HIDDEN=2048, CUBE_APP_INVALID_ROW=4096
};
enum { CUBE_APP_APPROVE_ACTION=30 };
typedef struct {
  char package[44], name[64], version[32];
  uint32_t flags, bytes;
} cube_application_v1;

/* Static, writable storage in the calling Cube. No retained pointers.
 * LIST returns a versioned catalog and an opaque revision. Select entries
 * by bit index in that revision. A changed catalog returns -116 and must
 * be read again. Mutating calls require a foreground event of this owner.
 * CONFIRM builds the host's uninstall screen. UNINSTALL only consumes a
 * matching single-use press. A positive result is the number of requests
 * accepted. See succeeded/failed for per-item outcomes and flags for
 * restart-required state. SIZE may report -11 while a scan is in progress.
 * LIST reports REMOVING while awaiting native readback. On REMOVAL_RESULT,
 * succeeded/failed refer to the ORIGINAL request's indices, never to the new
 * catalog. Only absences verified against both registries count as removed.
 * A READONLY view retains the first 64 unique records for inspection.
 * Reasons include TRUNCATED, DUPLICATE, OVERSIZE, INVALID_PREFS,
 * INVALID_ACTIVE, INVALID_HIDDEN and INVALID_ROW.
 * A bounded SIZE lookup is still permitted. Never edit a partial view.
 * SYSTEM takes an absolute offset for read-only native components.
 * A separately approved local provider may only LIST, SIZE, or OPEN an
 * eligible quick app. Its scan and lifecycle are independent of the manager. */
typedef struct {
  uint32_t version, count, deep, status, revision[8];
  uint32_t selected[2], succeeded[2], failed[2], offset, total;
  cube_application_v1 entries[CUBE_APP_LIMIT];
} cube_applications_v1;
typedef struct {
  cube_health_records_host prefix;
  int32_t (*applications)(uint32_t owner,uint32_t op,cube_applications_v1 *catalog,uint32_t bytes);
} cube_applications_host;
#if defined(__arm__)
_Static_assert(sizeof(cube_application_v1)==148,"application record ABI");
_Static_assert(sizeof(cube_applications_v1)==9552,"application catalog ABI");
_Static_assert(sizeof(cube_applications_host)==248,"applications host ABI");
#endif
static inline const cube_applications_host *cube_applications(const cube_host_v1 *h){
  const cube_applications_host *api=(const void*)h;
  return h && h->abi==1 && h->size>=sizeof(*api) && api->applications ? api:NULL;
}
#endif
