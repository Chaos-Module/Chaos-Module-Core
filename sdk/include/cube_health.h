/* SPDX-License-Identifier: Apache-2.0 */
#ifndef CHAOS_CUBE_HEALTH
#define CHAOS_CUBE_HEALTH
#include "cube_theme.h"

/* Local views only. YYYYMMDD is the device's current local date. GET returns
 * a step count or the primary session's duration in seconds (0 if absent).
 * SET requires the corresponding GET result as 'before' and a foreground
 * event. The UI must show the pending change and request confirmation.
 * SET_SLEEP takes whole hours [1,12] and deep sleep percent [0,100].
 * A successful SET returns the read-back value in the same units as GET.
 * SET_SLEEP returning -115 means storage was verified but the system
 * refresh notification failed. Do not retry a committed edit automatically. */
enum {
    CUBE_HEALTH_GET_STEPS = 1, CUBE_HEALTH_GET_SLEEP,
    CUBE_HEALTH_SET_STEPS, CUBE_HEALTH_SET_SLEEP
};
typedef struct {
    cube_theme_host base;
    int32_t (*health)(uint32_t owner, uint32_t op, uint32_t date, uint32_t before,
                      uint32_t value, uint32_t deep_percent);
} cube_health_host;
#if defined(__arm__)
_Static_assert(sizeof(cube_health_host) == 240, "health ABI");
#endif
static inline const cube_health_host *cube_health(const cube_host_v1 *h) {
    const cube_health_host *t = (const void *)h;
    return h && h->abi == 1 && h->size >= sizeof(*t) && t->health ? t : NULL;
}

/* Optional versioned tail, available on verified targets. The record must
 * reside in the active Cube's static storage, not on the stack. Calls copy
 * it synchronously. READ returns an edit snapshot for the local calendar
 * date. WRITE requires a foreground confirmation and that same revision.
 * Successful calls return 0. -115 leaves a committed snapshot in the record.
 * Times are minutes from local midnight; end is today, start may be yesterday.
 * SLEEP_READ returns -34 when an existing session ends after the device
 * clock. SLEEP_WRITE also refuses future end times. -116 indicates a changed
 * snapshot, date or time zone. Neither error commits an edit.
 * A read-only UINT32_MAX measurement means that the native format has no
 * such field. Omit that editor and its bit. Unsupported writes return -95.
 * A measurement of zero clears that summary. Unchanged fields are preserved. */
typedef struct {
    uint32_t version, date, revision, changed;
    uint32_t seconds, from_minute, to_minute, deep_percent, rem_percent;
    uint32_t pulse_bpm, oxygen_percent, breaths_per_min, hrv_ms;
    uint32_t kcal, intensity_min, stand_hours;
} cube_health_record_v1;
enum {
    CUBE_SLEEP_READ = 1, CUBE_SLEEP_WRITE, CUBE_ACTIVITY_READ, CUBE_ACTIVITY_WRITE
};
enum {
    CUBE_SLEEP_RANGE = 1, CUBE_SLEEP_STAGES = 2, CUBE_SLEEP_PULSE = 4,
    CUBE_SLEEP_OXYGEN = 8, CUBE_SLEEP_BREATH = 16, CUBE_SLEEP_HRV = 32,
    CUBE_ACTIVITY_KCAL = 64, CUBE_ACTIVITY_INTENSITY = 128, CUBE_ACTIVITY_STAND = 256
};
typedef struct {
    cube_health_host base;
    int32_t (*record)(uint32_t owner, uint32_t op, cube_health_record_v1 *edit, uint32_t size);
} cube_health_records_host;
_Static_assert(sizeof(cube_health_record_v1) == 64, "health record ABI");
#if defined(__arm__)
_Static_assert(sizeof(cube_health_records_host) == 244, "health records host ABI");
#endif
static inline const cube_health_records_host *cube_health_records(const cube_host_v1 *h) {
    const cube_health_records_host *t = (const void *)h;
    return cube_health(h) && h->size >= sizeof(*t) && t->record ? t : NULL;
}
#endif
