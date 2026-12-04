-- SPDX-License-Identifier: Apache-2.0
-- Independent read-only proof of a Lua-owned 32-byte aligned staging span.
-- It does not grant execute permission or emit NSH memory writes.
local M = {}
local RAM_FIRST, RAM_END = 0x3c000000, 0x3e000000
local SIZE, CAPACITY = 4096 + 64, 4096

local function valid_pointer(value, bytes)
    return type(value) == "number" and value == math.floor(value)
        and value >= RAM_FIRST and value + bytes <= RAM_END and value % 4 == 0
end

local function new_holder()
    -- Returning from this factory closes root before acquire inspects UpVal.
    -- A capture created inside acquire would still point into its active stack.
    local root = string.rep("\0", SIZE)
    return function() return root end
end

function M.acquire(read32, upvalue_id)
    if type(read32) ~= "function" then return nil, "missing read-only memory reader" end
    upvalue_id = upvalue_id or (debug and debug.upvalueid)
    if type(upvalue_id) ~= "function" then return nil, "debug.upvalueid unavailable" end
    -- This is the only upvalue. Keeping holder reachable owns the complete
    -- TString for the entire staged operation, including all error cleanup.
    local holder = new_holder()
    local ok, token = pcall(upvalue_id, holder, 1)
    if not ok then return nil, "cannot identify held upvalue" end
    local digits = tostring(token):match("0[xX]([0-9a-fA-F]+)")
    local upvalue = digits and tonumber(digits, 16)
    if not valid_pointer(upvalue, 32) then return nil, "upvalue outside target heap" end
    local function read(address)
        if not valid_pointer(address, 4) then error("read outside target heap") end
        local value = read32(address)
        if type(value) ~= "number" or value ~= math.floor(value) or value < 0 or value > 0xffffffff then
            error("invalid memory word")
        end
        return value
    end
    local checked, result = pcall(function()
        if read(upvalue + 8) ~= upvalue + 16 or read(upvalue + 24) % 256 ~= 0x54 then
            error("unexpected closed UpVal/TValue layout")
        end
        local object = read(upvalue + 16)
        if not valid_pointer(object, 16 + SIZE) or read(object + 4) % 256 ~= 0x14 or read(object + 12) ~= SIZE then
            error("unexpected TString layout")
        end
        local data = object + 16
        local base = math.floor((data + 31) / 32) * 32
        if base < data or base + CAPACITY > data + SIZE then error("workspace exceeds held string") end
        return { base = base, size = CAPACITY, holder = holder }
    end)
    if not checked then return nil, tostring(result) end
    return result
end

return M
