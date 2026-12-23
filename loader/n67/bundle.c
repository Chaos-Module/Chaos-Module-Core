/* SPDX-License-Identifier: Apache-2.0
 * Independent bounded flat-image relocator, experimental n67 transport v1.
 */
#include "bundle.h"

enum entry_kind { BOOTSTRAP, LEGACY_MODULE, CUBE_MODULE };

static uint32_t word(const uint8_t *p) {
    return (uint32_t)p[0] | (uint32_t)p[1] << 8 |
           (uint32_t)p[2] << 16 | (uint32_t)p[3] << 24;
}
static void put_word(uint8_t *p, uint32_t n) {
    p[0] = n; p[1] = n >> 8; p[2] = n >> 16; p[3] = n >> 24;
}
static uint32_t adler(const uint8_t *p, uint32_t size) {
    uint32_t a = 1, b = 0;
    for (uint32_t i = 0; i < size; ++i) {
        /* Avoid per-byte UDIV: this target otherwise spends minutes here. */
        a += p[i];
        if (a >= 65521) a -= 65521;
        b += a;
        if (b >= 65521) b -= 65521;
    }
    return b << 16 | a;
}

static int materialize(const uint8_t *bundle, uint32_t bundle_size,
                          uint8_t *output, uint32_t capacity, uint32_t base,
                          uint32_t *entry, enum entry_kind kind) {
    const uint8_t identity[40] = {
        'C','H','N','6','7','B','0','1',
        0x3e,0x26,0x4b,0xc2,0x67,0x43,0x1e,0xc7,0x18,0x43,0xcc,0x7c,0x2e,0x4a,0xcd,0x92,
        0x8b,0x92,0x80,0xea,0x39,0xee,0x1c,0xd8,0x88,0x63,0x6a,0xdc,0xeb,0xab,0xf8,0x2f
    };
    if (!bundle || !output || !entry || bundle_size < 80 || (base & 31)) return -1;
    /* Overlap would let output writes mutate the remaining validated plan. */
    uintptr_t in = (uintptr_t)bundle, out = (uintptr_t)output;
    if (out + capacity < out || in + bundle_size < in ||
        (out < in + bundle_size && in < out + capacity)) return -1;
    for (uint32_t i = 0; i < 40; ++i) if (bundle[i] != identity[i]) return -2;
    if (word(bundle + 40) != 1 || word(bundle + 44) != 80 ||
        word(bundle + 68) != bundle_size || word(bundle + 72) != (uint32_t)kind || word(bundle + 76)) return -2;
    uint32_t image_size = word(bundle + 48), count = word(bundle + 52), start = word(bundle + 56);
    uint32_t descriptor_size = kind == CUBE_MODULE ? 40u : 48u;
    if (!image_size || image_size > 2 * 1024 * 1024 || image_size > capacity ||
        image_size > UINT32_MAX - base ||
        (kind != BOOTSTRAP ? (image_size < descriptor_size || (start & 3) || start > image_size - descriptor_size)
                           : (!(start & 1) || (start & ~1u) >= image_size)) ||
        count > (bundle_size - 80) / 12 ||
        (uint64_t)80 + image_size + (uint64_t)count * 12 != bundle_size) return -3;
    const uint8_t *image = bundle + 80, *plan = image + image_size;
    if (adler(image, image_size) != word(bundle + 60) ||
        adler(plan, count * 12) != word(bundle + 64)) return -4;
    uint32_t previous_end = 0;
    /* Validate the entire plan before mutating destination. */
    for (uint32_t i = 0; i < count; ++i) {
        const uint8_t *p = plan + i * 12;
        uint32_t site = word(p), value = word(p + 4), kind = word(p + 8);
        if ((site & 1) || site < previous_end || image_size < 4 || site > image_size - 4 ||
            value > UINT32_MAX - base || (kind != 2 && kind != 47 && kind != 48)) return -5;
        if (kind != 2) {
            uint32_t insn = word(image + site);
            if ((insn & 0xFBF0) != (kind == 47 ? 0xF240 : 0xF2C0) || (insn & 0x80000000)) return -5;
        }
        previous_end = site + 4;
    }
    for (uint32_t i = 0; i < image_size; ++i) output[i] = image[i];
    for (uint32_t i = 0; i < count; ++i) {
        const uint8_t *p = plan + i * 12;
        uint32_t site = word(p), value = word(p + 4) + base, kind = word(p + 8);
        if (kind == 2) put_word(output + site, value);
        else {
            uint32_t instruction = word(output + site);
            if (kind == 48) value >>= 16;
            value &= 65535;
            instruction = (instruction & ~0x70FF040Fu) | ((value >> 12) & 15) |
                          (((value >> 11) & 1) << 10) | (((value >> 8) & 7) << 28) |
                          ((value & 255) << 16);
            put_word(output + site, instruction);
        }
    }
    *entry = base + start;
    return 0;
}

int chaos_n67_materialize(const uint8_t *bundle, uint32_t bundle_size,
                          uint8_t *output, uint32_t capacity, uint32_t base, uint32_t *entry) {
    return materialize(bundle, bundle_size, output, capacity, base, entry, BOOTSTRAP);
}

int chaos_n67_materialize_module(const uint8_t *bundle, uint32_t bundle_size,
                          uint8_t *output, uint32_t capacity, uint32_t base, uint32_t *entry) {
    return materialize(bundle, bundle_size, output, capacity, base, entry, LEGACY_MODULE);
}

int chaos_n67_materialize_cube(const uint8_t *bundle, uint32_t bundle_size,
                               uint8_t *output, uint32_t capacity, uint32_t base,
                               uint32_t *descriptor) {
    return materialize(bundle, bundle_size, output, capacity, base, descriptor, CUBE_MODULE);
}
