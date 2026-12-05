#ifndef CHAOS_NATIVE_STDLIB_H
#define CHAOS_NATIVE_STDLIB_H
#include <stddef.h>
static inline int abs(int value) { return value < 0 ? -value : value; }
#endif
