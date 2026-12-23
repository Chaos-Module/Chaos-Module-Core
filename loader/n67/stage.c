/* SPDX-License-Identifier: Apache-2.0
 * Experimental exact-AP loader stages. ROPI, no writable globals, no libc.
 * Stage 0 executes only within a Lua-owned, temporarily executable span.
 * Stage 1 is a small kernel-heap temporary; its input and Core use user heap.
 */
#include "bundle.h"

typedef void *(*alloc_fn)(uint32_t);
typedef void *(*align_fn)(uint32_t, uint32_t);
typedef void (*free_fn)(void *);
typedef int (*open_fn)(const char *, int, ...);
typedef int (*read_fn)(int, void *, uint32_t);
typedef int (*close_fn)(int);
typedef uint32_t (*region_fn)(void);
typedef int (*protect_fn)(uint32_t, uint32_t, uint32_t, uint32_t, uint32_t);
typedef void (*release_fn)(uint32_t);
typedef void (*cache_fn)(uint32_t);

#define KMALLOC ((alloc_fn)0x0C0F11F5u)
#define KFREE ((free_fn)0x0C0F07A5u)
#define MEMALIGN ((align_fn)0x0C0F0E7Du)
#define UFREE ((free_fn)0x0C0F0791u)
#define OPEN ((open_fn)0x0C37E30Du)
#define READ ((read_fn)0x0C37F459u)
#define CLOSE ((close_fn)0x0C37DBA5u)
#define MPU_ALLOC ((region_fn)0x0C51DAE9u)
#define MPU_CONFIG ((protect_fn)0x0C51D971u)
#define MPU_RELEASE ((release_fn)0x0C51DB41u)
#define CACHE_ALL ((cache_fn)0x0C52C8E1u)

/* Written by Lua, fixed within its held staging span, never fixed RAM. */
struct request {
    uint32_t magic, stage_size, stage_adler, bundle_size, bundle_adler;
    int32_t result;
    uint32_t resident, resident_size, resident_region;
};

static void barrier(void) { __asm__ volatile("dsb sy\n\tisb sy" ::: "memory"); }
static uint32_t checksum(const uint8_t *p, uint32_t n) {
    uint32_t a = 1, b = 0;
    /* Branch reduction avoids slow per-byte division in the NSH stage. */
    for (uint32_t i = 0; i < n; ++i) {
        a += p[i];
        if (a >= 65521) a -= 65521;
        b += a;
        if (b >= 65521) b -= 65521;
    }
    return b << 16 | a;
}
static int identity(void) {
    const char version[] = "3.1.190";
    for (uint32_t i = 0; i < sizeof(version); ++i)
        if (((const volatile char *)0x0C080810u)[i] != version[i]) return -10;
    return 0;
}
static void sync_code(void) {
    /* Exact stock helper; full-cache command, never guessed MMIO sequences.
     * Its execution coherency contract remains a device experiment gate. */
    CACHE_ALL(0); CACHE_ALL(1); barrier();
}
static void disable_region(uint32_t region) {
    uint32_t saved;
    __asm__ volatile("mrs %0, primask\n\tcpsid i" : "=r"(saved) :: "memory");
    *(volatile uint32_t *)0xE000ED98u = region;
    *(volatile uint32_t *)0xE000EDA0u = 0;
    barrier(); MPU_RELEASE(region);
    __asm__ volatile("msr primask, %0" :: "r"(saved) : "memory");
}
static int file_into(const char *path, uint8_t *output, uint32_t length, uint32_t expected) {
    int fd = OPEN(path, 1, 0);
    if (fd < 0) return -20;
    uint32_t done = 0;
    int result = 0;
    while (done < length) {
        int got = READ(fd, output + done, length - done);
        if (got <= 0 || (uint32_t)got > length - done) { result = -21; break; }
        done += (uint32_t)got;
    }
    uint8_t extra;
    if (!result && READ(fd, &extra, 1) != 0) result = -22;
    if (CLOSE(fd) < 0 && !result) result = -23;
    if (!result && checksum(output, length) != expected) result = -24;
    return result;
}

#ifdef CHAOS_STAGE0
/* NSH BLX supplies unspecified registers. This ROPI shim constructs r0 from
 * its own PC. Mailbox begins at byte 8 and is never executable instructions. */
__asm__(".section .entry,\"ax\",%progbits\n.thumb\n.global chaos_n67_stage0\n"
        ".thumb_func\nchaos_n67_stage0:\nadr.w r0, 1f\nb.w chaos_n67_stage0_impl\n"
        ".balign 4\n1: .space 36\n.text\n");
int chaos_n67_stage0_impl(struct request *request) {
    /* NSH supplies no valid argument: assembly shim passes workspace mailbox. */
    int result = identity();
    if (result) return result;
    if (!request || request->magic != 0x314E4843 || !request->stage_size || request->stage_size > 16384 ||
        request->bundle_size < 80 || request->bundle_size > 4 * 1024 * 1024) return -11;
    uint8_t *allocation = KMALLOC(((request->stage_size + 31) & ~31u) + 31);
    if (!allocation) return -30;
    uint8_t *stage = (uint8_t *)(((uintptr_t)allocation + 31) & ~(uintptr_t)31);
    result = file_into("/data/chaos/n67-stage1.bin", stage, request->stage_size, request->stage_adler);
    uint32_t region = 0xff;
    if (!result) {
        region = MPU_ALLOC();
        if (region > 7) result = -31;
        else result = MPU_CONFIG(region, (uint32_t)(uintptr_t)stage,
                                 (request->stage_size + 31) & ~31u, 1, 1);
        if (!result) { sync_code(); result = ((int (*)(struct request *))((uintptr_t)stage | 1))(request); }
    }
    if (region < 8) disable_region(region);
    KFREE(allocation);
    request->result = result;
    return result;
}
#else
__attribute__((section(".entry"), used))
int chaos_n67_stage1(struct request *request) {
    int result = identity();
    if (result) return result;
    if (!request || request->magic != 0x314E4843 || request->bundle_size < 80 ||
        request->bundle_size > 4 * 1024 * 1024) return -11;
    /* Kmem exhaustion panics on this exact firmware. A complete Core bundle
     * can exceed its largest free block; keep only the small stage in Kmem.
     * This temporary is data, not executable, and needs no MPU mapping. */
    uint8_t *bundle = MEMALIGN(8, request->bundle_size);
    if (!bundle) return -30;
    result = file_into("/data/chaos/chaos_core.n67b", bundle, request->bundle_size, request->bundle_adler);
    uint8_t *resident = 0;
    uint32_t region = 0xff, size = 0, entry = 0;
    if (!result) {
        /* Header still receives complete structural verification in materialize. */
        size = (uint32_t)bundle[48] | (uint32_t)bundle[49] << 8 |
               (uint32_t)bundle[50] << 16 | (uint32_t)bundle[51] << 24;
        if (!size || size > 2 * 1024 * 1024) result = -32;
        else {
            resident = MEMALIGN(32, (size + 31) & ~31u);
            if (!resident) result = -33;
        }
    }
    if (!result) result = chaos_n67_materialize(bundle, request->bundle_size, resident,
                                                size, (uint32_t)(uintptr_t)resident, &entry);
    if (!result) {
        region = MPU_ALLOC();
        if (region > 7) result = -31;
        else result = MPU_CONFIG(region, (uint32_t)(uintptr_t)resident, (size + 31) & ~31u, 0, 1);
    }
    if (!result) { sync_code(); result = ((int (*)(void))(uintptr_t)entry)(); }
    UFREE(bundle);
    if (result) {
        if (region < 8) disable_region(region);
        if (resident) UFREE(resident);
    } else {
        /* Successful Core owns registered callbacks and cannot be unloaded. */
        request->resident = (uint32_t)(uintptr_t)resident;
        request->resident_size = size;
        request->resident_region = region;
    }
    return result;
}
#endif
