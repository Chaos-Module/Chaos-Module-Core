/* SPDX-License-Identifier: Apache-2.0 */
/* NuttX registration adapter for the public CBR1 descriptor transport. */

#include <stdint.h>

extern const uint8_t cube_plugin;

#ifdef CHAOS_ELF_ENTRY
int chaos_cube_entry(void *module_info)
#else
void chaos_cube_register(void)
#endif
{
    typedef int (*open_fn)(const char *, int, ...);
    typedef int32_t (*write_fn)(int, const void *, uint32_t);
    typedef int (*close_fn)(int);

    open_fn open_device = (open_fn)(uintptr_t)CHAOS_OPEN;
    write_fn write_device = (write_fn)(uintptr_t)CHAOS_WRITE;
    close_fn close_device = (close_fn)(uintptr_t)CHAOS_CLOSE;
#ifdef CHAOS_ELF_ENTRY
    if (!module_info) {
        return -22;
    }
#endif
    int fd = open_device("/dev/cube", CHAOS_O_WRONLY);
    if (fd < 0) {
#ifdef CHAOS_ELF_ENTRY
        return -19;
#else
        return;
#endif
    }

    struct {
        uint8_t signature[4];
        uintptr_t descriptor;
        uint32_t reserved[2];
    } request = {{'C', 'B', 'R', '1'}, (uintptr_t)&cube_plugin, {0, 0}};
    _Static_assert(sizeof(request) == 16, "CBR1 registration frame");
    int n = write_device(fd, &request, sizeof(request));
    close_device(fd);
#ifdef CHAOS_ELF_ENTRY
    /* Only a complete write publishes the address. Never release the module
       after that point, even if closing the file descriptor failed. */
    return n == sizeof(request) ? 0 : -5;
#else
    (void)n;
#endif
}

#ifndef CHAOS_ELF_ENTRY
__attribute__((used, section(".init_array")))
void (*chaos_cube_entry)(void) = chaos_cube_register;
#endif
