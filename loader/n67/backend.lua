-- SPDX-License-Identifier: Apache-2.0
-- Generated runtime embeds the independently implemented workspace + stage0.
local workspace = (function()
@WORKSPACE@
end)()
local stage_words = { @STAGE_WORDS@ }
local stage_bytes = @STAGE_BYTES@
local M = {}
local BITMAP, RNR, RBAR, RLAR = 0x200e4918, 0xe000ed98, 0xe000ed9c, 0xe000eda0

function M.load_core(ctx)
    if type(ctx.staging_owners) ~= "table" then return nil, "missing persistent n67 staging owner" end
    if next(ctx.staging_owners) then return nil, "previous n67 cleanup incomplete; restart required" end
    for _, name in ipairs({"read32", "write32", "exec", "publish_bootstrap"}) do
        if type(ctx[name]) ~= "function" then return nil, "missing n67 primitive: " .. name end
    end
    for _, name in ipairs({"stage_size", "stage_adler", "bundle_size", "bundle_adler"}) do
        local n = ctx[name]
        if type(n) ~= "number" or n ~= math.floor(n) or n < 0 or n > 0xffffffff then
            return nil, "invalid n67 payload metadata: " .. name
        end
    end
    if ctx.stage_size == 0 or ctx.stage_size > 16384 or ctx.bundle_size < 80 or ctx.bundle_size > 4 * 1024 * 1024 then
        return nil, "n67 payload exceeds memory budget"
    end
    local held, err = workspace.acquire(ctx.read32)
    if not held then return nil, err end
    -- The caller roots this table beyond the backend invocation. A failed NSH
    -- cleanup must not make a still-mapped string eligible for collection.
    ctx.staging_owners[held] = true
    local base, region, claimed = held.base, nil, false
    local function read(address)
        local n = ctx.read32(address)
        if type(n) ~= "number" or n ~= math.floor(n) or n < 0 or n > 0xffffffff then error("invalid NSH memory read") end
        return n
    end
    local function write(address, n)
        if ctx.write32(address, n) ~= true then error("NSH memory write failed") end
        if read(address) ~= n then error("NSH memory write mismatch") end
    end
    local function exec(address)
        if ctx.exec(address) ~= true then error("NSH execution failed") end
    end
    local function barrier() exec(0x0c51d91f) end
    local ok, result = pcall(function()
        -- Serialize our watchface session. Inter-operation firmware MPU
        -- allocation remains an explicit internal-test limitation.
        if ctx.single_loader_session ~= true then error("n67 loader session is not serialized") end
        local bitmap = read(BITMAP)
        for i = 0, 7 do if math.floor(bitmap / 2^i) % 2 == 0 then region = i; break end end
        if not region then error("no free MPU region") end
        claimed = true -- the write can succeed even when its readback fails
        write(BITMAP, bitmap + 2^region)
        for i, value in ipairs(stage_words) do write(base + (i - 1) * 4, value) end
        local request = {0x314e4843, ctx.stage_size, ctx.stage_adler, ctx.bundle_size, ctx.bundle_adler,
                         0x7fffffff, 0, 0, 0xff}
        for i, value in ipairs(request) do write(base + 8 + (i - 1) * 4, value) end
        write(RNR, region)
        write(RBAR, base + 2)
        write(RLAR, base + math.floor((stage_bytes - 1) / 32) * 32 + 3)
        -- Keep this owned span RWX while native code updates its mailbox.
        -- It is disabled again before the owning Lua string is released.
        if ctx.publish_bootstrap(base, stage_bytes) ~= true then error("bootstrap code publication failed") end
        barrier()
        exec(base + 1)
        local code = read(base + 28)
        if code ~= 0 then error("n67 native load failed: " .. tostring(code >= 0x80000000 and code - 0x100000000 or code)) end
        local resident, size, owner = read(base + 32), read(base + 36), read(base + 40)
        if resident < 0x3c000000 or resident % 32 ~= 0 or size == 0 or resident + size > 0x3e000000 or owner > 7 or owner == region then
            error("n67 native residency receipt invalid; restart required")
        end
        return {base = resident, size = size, region = owner}
    end)
    local cleaned, cleanup_error = pcall(function()
        if claimed then
            write(RNR, region); write(RLAR, 0); barrier()
            -- Stage1 may have claimed another region. Clear only our own bit.
            local bitmap = read(BITMAP)
            if math.floor(bitmap / 2^region) % 2 == 1 then write(BITMAP, bitmap - 2^region) end
        end
    end)
    -- Keep holder strongly reachable through the final cleanup operation.
    if #held.holder() ~= 4160 then return nil, "n67 staging owner lost" end
    if not cleaned then return nil, "n67 cleanup failed; restart required: " .. tostring(cleanup_error) end
    ctx.staging_owners[held] = nil
    if not ok then return nil, tostring(result) end
    if ctx.log then ctx.log("n67 resident image loaded; requesting UI registration") end
    return true, result
end

return M
