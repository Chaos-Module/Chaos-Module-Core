/* SPDX-License-Identifier: Apache-2.0 */
#ifndef CHAOS_CUBE_SCOPED_FILES_H
#define CHAOS_CUBE_SCOPED_FILES_H
#include "cube_log_mask.h"
/* Approved provider only. Paths are relative to /data and confined by target
 * policy. A request must live in writable Cube storage. NEXT returns 1/0
 * for entry/end. REMOVE checks kind and size again in an event. DEFER
 * schedules CUBE_FS_STEP after offset=16 or 10000 ms, cancelled on repaint or exit.
 * SESSION changes on page creation, back and suspension. */
enum { CUBE_FS_NEXT=1, CUBE_FS_REMOVE, CUBE_FS_DEFER, CUBE_FS_SESSION };
typedef struct {
    uint32_t offset, bytes;
    uint8_t path[250];
    cube_directory_entry_v1 entry;
} cube_fs_request;
typedef struct {
    cube_log_mask_host prefix;
    int32_t (*scoped_files)(uint32_t owner,uint32_t operation,cube_fs_request *request);
} cube_scoped_host;
_Static_assert(sizeof(cube_fs_request)==356,"scoped file ABI");
#if defined(__arm__)
_Static_assert(sizeof(cube_scoped_host)==260,"scoped service ABI");
#endif
#define CUBE_FS_STEP 65535u
#endif
