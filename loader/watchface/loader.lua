-- Chaos Watchface Lua Loader (Apache-2.0)
-- Target: Xiaomi Smart Band 10 Pro (p67-3.101.043)

local TARGET_DEVICE = "p67"
local TARGET_FIRMWARE = "3.101.043"
local CHAOS_DIR = "/data/chaos"
local CORE_DIR = CHAOS_DIR .. "/core"
local CORE_KO_PATH = CORE_DIR .. "/chaos_core.ko"
local MODULE_NAME = "chaos_core"

local state = {
    status = "Ready",
    detail = "Tap Load to start Chaos Core",
    loaded = false,
}

local function file_exists(path)
    local f = io.open(path, "rb")
    if f then
        f:close()
        return true
    end
    return false
end

local function ensure_dir(path)
    os.execute("mkdir -p " .. path)
end

local function is_module_loaded(name)
    local f = io.open("/proc/modules", "r")
    if not f then
        return false
    end
    local content = f:read("*a") or ""
    f:close()
    for line in content:gmatch("[^\r\n]+") do
        local mod = line:match("^([%w_]+)")
        if mod == name then
            return true
        end
    end
    return false
end

local function check_target_identity()
    -- Verify device/firmware identity if system properties are readable
    local f = io.open("/etc/build.prop", "r") or io.open("/system/build.prop", "r")
    if not f then
        return true, "identity check skipped (no build.prop)"
    end
    local content = f:read("*a") or ""
    f:close()
    if not content:find(TARGET_FIRMWARE, 1, true) then
        return false, "Firmware mismatch: expected " .. TARGET_FIRMWARE
    end
    return true, "Target verified: " .. TARGET_DEVICE .. "-" .. TARGET_FIRMWARE
end

local function deploy_core(src_dir)
    local src_ko = (src_dir or ".") .. "/chaos_core.ko"
    if not file_exists(src_ko) then
        return false, "Missing chaos_core.ko in package"
    end
    ensure_dir(CORE_DIR)
    local src = io.open(src_ko, "rb")
    local dst = io.open(CORE_KO_PATH, "wb")
    if not src or not dst then
        if src then src:close() end
        if dst then dst:close() end
        return false, "Failed to copy chaos_core.ko"
    end
    dst:write(src:read("*a"))
    src:close()
    dst:close()
    return true, "Core deployed"
end

function chaos_loader_load(src_dir)
    if is_module_loaded(MODULE_NAME) then
        state.loaded = true
        state.status = "Already Loaded"
        state.detail = "chaos_core is active"
        return true, state.detail
    end

    local ok, msg = check_target_identity()
    if not ok then
        state.status = "Target Error"
        state.detail = msg
        return false, msg
    end

    ok, msg = deploy_core(src_dir)
    if not ok then
        state.status = "Deploy Error"
        state.detail = msg
        return false, msg
    end

    local rc = os.execute("insmod " .. CORE_KO_PATH .. " " .. MODULE_NAME)
    if rc ~= 0 and rc ~= true then
        state.status = "Load Error"
        state.detail = "insmod failed (" .. tostring(rc) .. ")"
        return false, state.detail
    end

    state.loaded = true
    state.status = "Loaded"
    state.detail = "Chaos Core running (manual)"
    return true, state.detail
end

function chaos_loader_unload()
    if not is_module_loaded(MODULE_NAME) then
        state.loaded = false
        state.status = "Not Loaded"
        state.detail = "chaos_core is not active"
        return true, state.detail
    end
    local rc = os.execute("rmmod " .. MODULE_NAME)
    if rc ~= 0 and rc ~= true then
        state.status = "Unload Error"
        state.detail = "rmmod failed (" .. tostring(rc) .. ")"
        return false, state.detail
    end
    state.loaded = false
    state.status = "Unloaded"
    state.detail = "Chaos Core stopped"
    return true, state.detail
end

function chaos_loader_status()
    return state
end

-- Minimal LVGL watchface UI entry (runs when loaded by Vela watchface runtime)
local ok_lvgl, lvgl = pcall(require, "lvgl")
if ok_lvgl and lvgl then
    local root = lvgl.Object(nil, {
        w = 336,
        h = 480,
        bg_color = 0x1C1C1E,
        bg_opa = 255,
        border_width = 0,
    })

    local title = root:Label({
        text = "Chaos Loader",
        text_color = 0xF2F2F2,
        align = { type = lvgl.ALIGN.TOP_MID, y_ofs = 36 },
    })

    local status_lbl = root:Label({
        text = state.status,
        text_color = 0x0A84FF,
        align = { type = lvgl.ALIGN.CENTER, y_ofs = -30 },
    })

    local detail_lbl = root:Label({
        text = state.detail,
        text_color = 0xB3B3B3,
        align = { type = lvgl.ALIGN.CENTER, y_ofs = 10 },
    })

    local btn = root:Object({
        w = 240,
        h = 64,
        radius = 24,
        bg_color = 0x2563EB,
        bg_opa = 255,
        border_width = 0,
        align = { type = lvgl.ALIGN.BOTTOM_MID, y_ofs = -48 },
    })

    btn:Label({
        text = "Load Chaos Core",
        text_color = 0xF2F2F2,
        align = { type = lvgl.ALIGN.CENTER },
    })

    btn:onClicked(function()
        local src_dir = (type(SCRIPT_PATH) == "string" and SCRIPT_PATH:gsub("/$", "")) or "."
        chaos_loader_load(src_dir)
        status_lbl:set({ text = state.status })
        detail_lbl:set({ text = state.detail })
    end)
end
