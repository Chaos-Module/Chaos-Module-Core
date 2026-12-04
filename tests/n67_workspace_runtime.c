/* SPDX-License-Identifier: Apache-2.0
 * Read-only lifetime regression against an actual Lua 5.4.0 VM.
 * Build with the official Lua source directory and its liblua.a, e.g.:
 * cc -I "$LUA_SRC" tests/n67_workspace_runtime.c "$LUA_SRC/liblua.a" -lm -o /tmp/chaos-workspace-check
 * /tmp/chaos-workspace-check loader/n67/workspace.lua
 * Host pointers are normalized to the separately verified N67 ARM offsets.
 * Closure state, TValue type and TString length come from real VM objects.
 * No host or target memory is modified by the read bridge.
 */
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include "lua.h"
#include "lauxlib.h"
#include "lualib.h"
#include "lobject.h"
#include "lstate.h"

static UpVal *observed;
static unsigned reads;

static int identify(lua_State *L) {
    luaL_checktype(L, 1, LUA_TFUNCTION);
    assert(luaL_checkinteger(L, 2) == 1);
    observed = (UpVal *)lua_upvalueid(L, 1, 1);
    assert(observed && ttislngstring(observed->v));
    lua_pushliteral(L, "userdata: 0x3c002000");
    return 1;
}

static int read_word(lua_State *L) {
    uint32_t address = (uint32_t)luaL_checkinteger(L, 1);
    lua_gc(L, LUA_GCCOLLECT, 0); /* model allocation/GC between NSH reads */
    assert(observed && ttislngstring(observed->v));
    TString *string = tsvalue(observed->v);
    uint32_t result;
    switch (address) {
    case 0x3c002008: result = observed->v == &observed->u.value ? 0x3c002010 : 0x3c001000; break;
    case 0x3c002010: result = 0x3c003004; break;
    case 0x3c002014: result = 0xdeadbeef; break; /* upper Value word is not its tag */
    case 0x3c002018: result = 0xa5a50000 | rawtt(observed->v); break;
    case 0x3c003008: result = 0xa5a50000 | string->tt; break;
    case 0x3c003010: result = (uint32_t)tsslen(string); break;
    default: return luaL_error(L, "unexpected workspace read: %x", address);
    }
    ++reads;
    lua_pushinteger(L, result);
    return 1;
}

int main(int argc, char **argv) {
    assert(argc == 2 && strcmp(LUA_RELEASE, "Lua 5.4.0") == 0);
    lua_State *L = luaL_newstate();
    assert(L);
    luaL_openlibs(L);
    if (luaL_dofile(L, argv[1]) != LUA_OK) {
        fprintf(stderr, "%s\n", lua_tostring(L, -1));
        return 1;
    }
    lua_getfield(L, -1, "acquire");
    lua_pushcfunction(L, read_word);
    lua_pushcfunction(L, identify);
    assert(lua_pcall(L, 2, 2, 0) == LUA_OK);
    if (!lua_istable(L, -2)) {
        fprintf(stderr, "workspace rejected real Lua closure: %s\n", lua_tostring(L, -1));
        lua_close(L);
        return 1;
    }
    assert(reads == 5 && observed->v == &observed->u.value);
    lua_gc(L, LUA_GCCOLLECT, 0);
    lua_getfield(L, -2, "holder");
    assert(lua_pcall(L, 0, 1, 0) == LUA_OK);
    size_t length;
    const char *body = lua_tolstring(L, -1, &length);
    assert(body && length == 4160);
    for (size_t i = 0; i < length; ++i) assert(body[i] == 0);
    lua_close(L);
    puts("Lua 5.4.0: real closed capture, target tag offset, GC lifetime and owned span passed");
    return 0;
}
