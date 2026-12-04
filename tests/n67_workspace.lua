-- SPDX-License-Identifier: Apache-2.0
local workspace = dofile("loader/n67/workspace.lua")
local upvalue, object = 0x3c002000, 0x3c003004
local memory = {
    [upvalue + 8] = upvalue + 16,
    [upvalue + 16] = object,
    [upvalue + 20] = 0x54,
    [object + 4] = 0x14,
    [object + 12] = 4160,
}
local function token(holder, index)
    assert(index == 1 and #holder() == 4160)
    return "userdata: 0x3c002000"
end
local reads = 0
local function read(address)
    reads = reads + 1
    assert(address >= 0x3c000000 and address < 0x3e000000)
    return assert(memory[address])
end
local owned = assert(workspace.acquire(read, token))
assert(owned.base == 0x3c003020 and owned.size == 4096)
collectgarbage("collect")
assert(#owned.holder() == 4160)
for _, address in ipairs({upvalue + 8, upvalue + 20, object + 4, object + 12}) do
    local original = memory[address]
    memory[address] = 0
    assert(workspace.acquire(read, token) == nil)
    memory[address] = original
end
local before = reads
assert(workspace.acquire(read, function() return "userdata: 0x20080000" end) == nil)
assert(reads == before)
assert(workspace.acquire(function() error("md failed") end, token) == nil)
assert(workspace.acquire(function() return 1.5 end, token) == nil)
print("n67 workspace: rooted lifetime, alignment, layout mismatch, range and read failures passed")
