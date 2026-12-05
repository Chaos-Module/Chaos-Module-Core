/* SPDX-License-Identifier: Apache-2.0 */
/* P67 registration adapter for the public CBR1 descriptor transport. */

#include <stdint.h>

extern const uint8_t cube_plugin;

void chaos_cube_register(void)
{
    typedef int (*open_fn)(const char *, int, ...);
    typedef int32_t (*write_fn)(int, const void *, uint32_t);
    typedef int (*close_fn)(int);

    open_fn open_device = (open_fn)(uintptr_t)CHAOS_OPEN;
    write_fn write_device = (write_fn)(uintptr_t)CHAOS_WRITE;
    close_fn close_device = (close_fn)(uintptr_t)CHAOS_CLOSE;
    int fd = open_device("/dev/cube", CHAOS_O_WRONLY);
    if (fd < 0) {
        return;
    }

    struct {
        uint8_t signature[4];
        uintptr_t descriptor;
        uint32_t reserved[2];
    } request = {{'C', 'B', 'R', '1'}, (uintptr_t)&cube_plugin, {0, 0}};
    _Static_assert(sizeof(request) == 16, "CBR1 registration frame");
    write_device(fd, &request, sizeof(request));
    close_device(fd);
}

__attribute__((used, section(".init_array")))
void (*chaos_cube_entry)(void) = chaos_cube_register;
