-- Chaos Watchface Lua Loader (Apache-2.0)
-- Target: Xiaomi Smart Band 10 Pro (p67-3.101.043)

local TARGET_DEVICE = "p67"
local TARGET_FIRMWARE = "3.101.043"
local CHAOS_VERSION = "2.0.0"
local CHAOS_DIR = "/data/chaos"
local CORE_DIR = CHAOS_DIR .. "/core"
local CORE_KO_PATH = CORE_DIR .. "/chaos_core.ko"
local MODULE_NAME = "chaos_core"

local state = {
    status = "Ready",
    detail = "3.101.043 Chaos:" .. CHAOS_VERSION,
    detected_fw = TARGET_FIRMWARE,
    compatible = true,
    loaded = false,
    logs = {},
}

local function add_log(msg)
    table.insert(state.logs, msg)
    if #state.logs > 30 then
        table.remove(state.logs, 1)
    end
end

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
    local f = io.open("/etc/build.prop", "r") or io.open("/system/build.prop", "r")
    if not f then
        state.detected_fw = TARGET_FIRMWARE
        state.compatible = true
        return true, "Target: " .. TARGET_DEVICE .. "-" .. TARGET_FIRMWARE
    end
    local content = f:read("*a") or ""
    f:close()
    if not content:find(TARGET_FIRMWARE, 1, true) then
        local fw = content:match("ro%.build%.version%.incremental=([^\r\n]+)") or "unknown"
        state.detected_fw = fw
        state.compatible = false
        return false, "Firmware mismatch: " .. fw
    end
    state.detected_fw = TARGET_FIRMWARE
    state.compatible = true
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
    return true, "Core deployed to " .. CORE_KO_PATH
end

function chaos_loader_load(src_dir)
    if is_module_loaded(MODULE_NAME) then
        state.loaded = true
        state.status = "Already Loaded"
        state.detail = "chaos_core is active"
        add_log("[WARN] " .. state.detail)
        return true, state.detail
    end

    local ok, msg = check_target_identity()
    add_log("[INFO] " .. msg)
    if not ok then
        state.status = "Target Error"
        state.detail = msg
        return false, msg
    end

    ok, msg = deploy_core(src_dir)
    add_log((ok and "[INFO] " or "[ERR] ") .. msg)
    if not ok then
        state.status = "Deploy Error"
        state.detail = msg
        return false, msg
    end

    local log_path = CHAOS_DIR .. "/insmod.log"
    local ok_exec, why, code = os.execute("insmod " .. CORE_KO_PATH .. " " .. MODULE_NAME .. " > " .. log_path .. " 2>&1")
    if ok_exec ~= true and ok_exec ~= 0 then
        local err_msg = ""
        local lf = io.open(log_path, "r")
        if lf then
            err_msg = (lf:read("*a") or ""):gsub("%s+$", "")
            lf:close()
        end
        state.status = "Load Error"
        state.detail = "insmod failed (" .. tostring(code or why or ok_exec) .. ")" .. (err_msg ~= "" and (": " .. err_msg) or "")
        add_log("[ERR] " .. state.detail)
        return false, state.detail
    end

    state.loaded = true
    state.status = "Loaded"
    state.detail = "Chaos Core running (manual)"
    add_log("[OK] " .. state.detail)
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

-- LVGL Watchface UI matching design/Chaos/Lua加载器.png (336x480)
local ok_lvgl, lvgl = pcall(require, "lvgl")
if ok_lvgl and lvgl then
    check_target_identity()
    if is_module_loaded(MODULE_NAME) then
        state.loaded = true
    end

    local C_BG = 0x000000
    local C_CARD = 0x1C1C1E
    local C_LOG_BG = 0x2C2C2E
    local C_BLUE = 0x0A84FF
    local C_RED = 0xFF2D20
    local C_TXT = 0xFFFFFF
    local C_SUB = 0x8E8E93

    local function make_font(sz)
        local ok_f, f = pcall(lvgl.Font, "MiSans-Regular", sz)
        return ok_f and f or nil
    end
    local F_SM = make_font(20)
    local F_MD = make_font(24)
    local F_LG = make_font(28)

    local root = lvgl.Object(nil, {
        w = 336,
        h = 480,
        bg_color = C_BG,
        bg_opa = 255,
        border_width = 0,
        pad_all = 0,
    })

    local function make_time_header(parent, title_text)
        parent:Label({
            text = os.date("%H:%M"),
            text_color = C_SUB,
            text_font = F_SM,
            align = { type = lvgl.ALIGN.TOP_MID, y_ofs = 10 },
        })
        parent:Label({
            text = title_text,
            text_color = C_TXT,
            text_font = F_LG,
            align = { type = lvgl.ALIGN.TOP_MID, y_ofs = 38 },
        })
    end

    -- Log Page created first (behind main_page) and hidden
    local log_page = root:Object({
        w = 336,
        h = 480,
        bg_color = C_BG,
        bg_opa = 255,
        border_width = 0,
        pad_all = 0,
    })
    log_page:set({ hidden = true })
    make_time_header(log_page, "注入日志")

    local log_box = log_page:Object({
        x = 12,
        y = 84,
        w = 312,
        h = 296,
        radius = 36,
        bg_color = C_LOG_BG,
        bg_opa = 255,
        border_width = 0,
    })
    local log_lbl = log_box:Label({
        x = 20,
        y = 20,
        w = 272,
        text = "",
        text_color = C_TXT,
        text_font = F_SM,
    })

    local clear_btn = log_page:Object({
        x = 12,
        y = 396,
        w = 312,
        h = 72,
        radius = 36,
        bg_color = C_CARD,
        bg_opa = 255,
        border_width = 0,
    })
    clear_btn:Label({
        text = "CLEAR",
        text_color = C_TXT,
        text_font = F_MD,
        align = { type = lvgl.ALIGN.CENTER },
    })

    -- Main Page created last so it is on top
    local main_page = root:Object({
        w = 336,
        h = 480,
        bg_color = C_BG,
        bg_opa = 255,
        border_width = 0,
        pad_all = 0,
    })
    make_time_header(main_page, "Chaos加载器")

    -- Card 1: 支持机型
    local card1 = main_page:Object({
        x = 12,
        y = 84,
        w = 312,
        h = 104,
        radius = 36,
        bg_color = C_CARD,
        bg_opa = 255,
        border_width = 0,
    })
    card1:Label({
        x = 24,
        y = 18,
        text = "支持机型",
        text_color = C_TXT,
        text_font = F_MD,
    })
    card1:Label({
        x = 24,
        y = 58,
        text = TARGET_DEVICE .. "-" .. TARGET_FIRMWARE,
        text_color = C_SUB,
        text_font = F_SM,
    })

    -- Card 2: 设备固件和模块版本
    local card2 = main_page:Object({
        x = 12,
        y = 198,
        w = 312,
        h = 104,
        radius = 36,
        bg_color = C_CARD,
        bg_opa = 255,
        border_width = 0,
    })
    card2:Label({
        x = 24,
        y = 18,
        text = "设备固件和模块版本",
        text_color = C_TXT,
        text_font = F_MD,
    })
    local ver_lbl = card2:Label({
        x = 24,
        y = 58,
        text = state.detected_fw .. " Chaos:" .. CHAOS_VERSION,
        text_color = C_SUB,
        text_font = F_SM,
    })

    -- Primary Button: 注入Chaos! / 设备不支持！
    local inject_btn = main_page:Object({
        x = 12,
        y = 314,
        w = 312,
        h = 72,
        radius = 36,
        bg_color = state.compatible and C_BLUE or C_RED,
        bg_opa = 255,
        border_width = 0,
    })
    local inject_lbl = inject_btn:Label({
        text = state.compatible and (state.loaded and "已注入Chaos" or "注入Chaos!") or "设备不支持！",
        text_color = C_TXT,
        text_font = F_MD,
        align = { type = lvgl.ALIGN.CENTER },
    })

    -- Secondary Button: 注入设置/注入日志
    local log_btn = main_page:Object({
        x = 12,
        y = 396,
        w = 312,
        h = 72,
        radius = 36,
        bg_color = C_CARD,
        bg_opa = 255,
        border_width = 0,
    })
    log_btn:Label({
        text = "注入设置/注入日志",
        text_color = C_TXT,
        text_font = F_MD,
        align = { type = lvgl.ALIGN.CENTER },
    })

    local function refresh_logs()
        log_lbl:set({ text = table.concat(state.logs, "\n") })
    end

    inject_btn:onClicked(function()
        if not state.compatible then
            return
        end
        local src_dir = (type(SCRIPT_PATH) == "string" and SCRIPT_PATH:gsub("/$", "")) or "."
        local ok, _ = chaos_loader_load(src_dir)
        inject_lbl:set({ text = ok and "已注入Chaos" or "注入失败" })
        ver_lbl:set({ text = state.detected_fw .. " Chaos:" .. CHAOS_VERSION })
        refresh_logs()
    end)

    log_btn:onClicked(function()
        refresh_logs()
        main_page:set({ hidden = true })
        log_page:set({ hidden = false })
    end)

    clear_btn:onClicked(function()
        state.logs = {}
        refresh_logs()
        log_page:set({ hidden = true })
        main_page:set({ hidden = false })
    end)
end
