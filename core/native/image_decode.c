/* SPDX-License-Identifier: Apache-2.0
 * Fixed-format memory-only decoder. No filesystem, firmware or global heap
 * references enter stb. The UI owner serializes calls and owns the allocator.
 */
#include <stddef.h>
#include <stdint.h>

typedef void *(*allocate_fn)(uint32_t);
typedef void (*release_fn)(void *);
static allocate_fn allocate;
static release_fn release;
static size_t used;
static int allocation_failed;
enum { MEMORY_LIMIT = 2 * 1024 * 1024, MAX_PIXELS = 512 * 512 };
typedef union {
  size_t size;
  uint64_t alignment;
} Allocation;

static void *image_alloc(size_t length) {
  if (!allocate || !length || length > MEMORY_LIMIT - used ||
      length > UINT32_MAX - sizeof(Allocation)) {
    allocation_failed = 1;
    return NULL;
  }
  Allocation *p = allocate((uint32_t)(length + sizeof(*p)));
  if (!p) {
    allocation_failed = 1;
    return NULL;
  }
  p->size = length;
  used += length;
  return p + 1;
}
static void image_free(void *pointer) {
  if (!pointer)
    return;
  Allocation *p = (Allocation *)pointer - 1;
  used -= p->size;
  release(p);
}
static void *image_resize(void *pointer, size_t old_length, size_t length) {
  (void)old_length;
  if (!pointer)
    return image_alloc(length);
  Allocation *old = (Allocation *)pointer - 1;
  void *next = image_alloc(length);
  if (!next)
    return NULL;
  uint8_t *out = next, *in = pointer;
  for (size_t i = 0; i < (old->size < length ? old->size : length); ++i)
    out[i] = in[i];
  image_free(pointer);
  return next;
}

#define STBI_NO_STDIO
#define STBI_NO_THREAD_LOCALS
#define STBI_NO_SIMD
#define STBI_NO_HDR
#define STBI_NO_LINEAR
#define STBI_NO_FAILURE_STRINGS
#define STBI_ONLY_PNG
#define STBI_ONLY_JPEG
#define STBI_ONLY_BMP
#define STBI_MAX_DIMENSIONS 1024
#define STBI_ASSERT(x) ((void)0)
#define STBI_MALLOC(n) image_alloc(n)
#define STBI_REALLOC_SIZED(p, old, n) image_resize(p, old, n)
#define STBI_FREE(p) image_free(p)
#define STB_IMAGE_IMPLEMENTATION
#include "../../third_party/stb/stb_image.h"

/* Returns a BGRA8888 buffer fitted to 284x440 without upscaling. */
static void *decode_image(const uint8_t *data, uint32_t length, uint32_t *width,
                          uint32_t *height, allocate_fn alloc,
                          release_fn free_buffer) {
  int w, h, components;
  /* The caller still limits normal files to 256 KiB. Full P67 stills use
     uncompressed scanlines and need up to 512 KiB including chunk framing. */
  if (!data || !length || length > 512 * 1024 || !width || !height || !alloc ||
      !free_buffer)
    return NULL;
  allocate = alloc;
  release = free_buffer;
  used = 0;
  if (!stbi_info_from_memory(data, (int)length, &w, &h, &components) ||
      w <= 0 || h <= 0 || w > 1024 || h > 1024 ||
      (uint32_t)w * (uint32_t)h > MAX_PIXELS)
    return NULL;
  uint8_t *pixels =
      stbi_load_from_memory(data, (int)length, &w, &h, &components, 4);
  if (!pixels)
    return NULL;
  uint32_t dw = (uint32_t)w, dh = (uint32_t)h;
  if (dw > 284) {
    dh = dh * 284 / dw;
    dw = 284;
  }
  if (dh > 440) {
    dw = dw * 440 / dh;
    dh = 440;
  }
  if (!dw)
    dw = 1;
  if (!dh)
    dh = 1;
  uint8_t *output = alloc(dw * dh * 4);
  if (!output)
    allocation_failed = 1;
  if (output) {
    for (uint32_t y = 0; y < dh; ++y)
      for (uint32_t x = 0; x < dw; ++x) {
        const uint8_t *src =
            pixels +
            ((y * (uint32_t)h / dh) * (uint32_t)w + x * (uint32_t)w / dw) * 4;
        uint8_t *dst = output + (y * dw + x) * 4;
        dst[0] = src[2];
        dst[1] = src[1];
        dst[2] = src[0];
        dst[3] = src[3];
      }
    *width = dw;
    *height = dh;
  }
  image_free(pixels);
  return output;
}

void *chaos_decode_image(const uint8_t *data, uint32_t length, uint32_t *width,
                         uint32_t *height, allocate_fn alloc,
                         release_fn free_buffer, int32_t *error) {
  static unsigned char busy;
  if (!error)
    return NULL;
  *error = -22;
  if (__atomic_test_and_set(&busy, __ATOMIC_ACQUIRE)) {
    *error = -16;
    return NULL;
  }
  allocation_failed = 0;
  void *result = decode_image(data, length, width, height, alloc, free_buffer);
  *error = result ? 0 : allocation_failed ? -12 : -22;
  __atomic_clear(&busy, __ATOMIC_RELEASE);
  return result;
}
