-- RAM-only controls. Targets with a complete build ID can check it read-only.

-- @CHAOS_COMPAT_BEGIN@
-- p67-4.103.053 os.execute 恢复
-- 完全按照 Canopus recover_execute.lua 逻辑实现
-- 关键：root=function 时是 pmain_error_handler，真正的 root 在 registry["luavgl_key"]
_G._p67_recover_result = (function()
    local D = debug
    if type(D) ~= "table" or type(D.getinfo) ~= "function" then
        return "debug unavail"
    end
    local registry = D.getregistry()
    if type(registry) ~= "table" then return "no registry" end
    local STATE_KEY = "p67.os.recover.v4"
    if rawget(registry, STATE_KEY) then return "already attempted" end

    -- pmain 地址（从设备实测，固件 4.103.053 专用）
    local PMAIN_ADDR = 0x0c8e89c8

    local function address(fn)
        if type(fn) ~= "function" then return nil end
        local text = tostring(fn)
        local hex = text:match("^function:%s*0[xX](%x+)$") or text:match("^function:%s*(%x+)$")
        local value = hex and tonumber(hex, 16)
        return value and value - value % 2
    end

    local old_os = os
    if type(old_os) ~= "table" then return "no os table" end
    -- 如果 execute 已经可用（其他固件），直接返回
    if type(old_os.execute) == "function" then return "execute already available" end

    local init, path, loop, root
    for level = 1, 32 do
        local info = D.getinfo(level, "fS")
        if not info then break end
        if info.what == "C" and address(info.func) == PMAIN_ADDR then
            init = info.func
            local _, v1 = D.getlocal(level, 1)
            local _, v2 = D.getlocal(level, 2)
            local _, v3 = D.getlocal(level, 3)
            path, loop, root = v1, v2, v3
            break
        end
    end
    if not init then return "pmain not in stack" end

    -- 关键：当 root=function 时，说明这是 pmain_error_handler（slot 3）
    -- 真正的 root (userdata) 在 registry["luavgl_key"]
    local cached_root = false
    if type(path) == "string" and type(loop) == "userdata" and type(root) == "function" then
        root = rawget(registry, "luavgl_key")
        if type(root) ~= "userdata" then
            return "luavgl_key not userdata: "..type(root)
        end
        cached_root = true
    end
    if type(path) ~= "string" or type(loop) ~= "userdata" or type(root) ~= "userdata" then
        return "bad args: path="..type(path).." loop="..type(loop).." root="..type(root)
    end

    local loaded = rawget(registry, "_LOADED")
    if type(loaded) ~= "table" or rawget(loaded, "os") ~= old_os then
        return "unexpected _LOADED state"
    end
    if D.getmetatable(loaded) ~= nil then return "_LOADED already has metatable" end

    local stop, saved_ex, saved_rm, saved_rename = {}, nil, nil, nil
    rawset(registry, STATE_KEY, {status="attempted"})

    D.setmetatable(loaded, {
        __newindex = function(t, key, value)
            if key == "os" then
                if type(value) == "table" then
                    saved_ex = rawget(value, "execute")
                    saved_rm = rawget(value, "remove")
                    saved_rename = rawget(value, "rename")
                end
                error(stop, 0)
            end
            rawset(t, key, value)
        end,
    })
    rawset(loaded, "os", nil)

    -- 保护 dataman.meta（Canopus pmain-startup-fix，防止写坏数据管理器）
    local old_dataman = rawget(registry, "dataman.meta")
    if cached_root then rawset(registry, "dataman.meta", nil) end

    local ok, err = pcall(init, path, loop, root)

    if cached_root then rawset(registry, "dataman.meta", old_dataman) end
    D.setmetatable(loaded, nil)
    rawset(loaded, "os", old_os)
    rawset(_G, "os", old_os)

    if ok or err ~= stop then
        rawset(registry, STATE_KEY, {status="failed"})
        return "intercept failed ok="..tostring(ok).." err="..tostring(err)
    end
    if type(saved_ex) ~= "function" then
        rawset(registry, STATE_KEY, {status="no_execute"})
        return "execute not captured type="..type(saved_ex)
    end

    rawset(old_os, "execute", saved_ex)
    if type(saved_rm) == "function" then rawset(old_os, "remove", saved_rm) end
    if type(saved_rename) == "function" then rawset(old_os, "rename", saved_rename) end
    rawset(registry, STATE_KEY, {status="recovered"})
    return "OK ex="..tostring(saved_ex).." rm="..tostring(saved_rm).." rename="..tostring(saved_rename)
end)()

-- @CHAOS_COMPAT_END@
-- @CHAOS_PRESENTATION@
local CORE_VERSION = false -- @CHAOS_CORE_VERSION@
local AUTOSTART_SUPPORTED = false
local read_target = false -- @CHAOS_READ_TARGET@
state.compatible = false
state.preview_ram_only = TARGET_DEVICE == "p65"
state.preview_action = "界面预览 · 查看日志"

local function settings_state_text()
  return "预览模式，设置仅在本页生效"
end

local function reset_data(apply_settings, apply_launcher)
  state.inject_settings, state.inject_launcher = true, true
  apply_settings(true)
  apply_launcher(true)
  log_lines = {}
  append_log("预览开关已重置，设备数据未改动")
end

-- @CHAOS_PAGES@
if read_target then
  state.read_only, state.file_api = true, inspect_file_api()
  state.observed_fw, state.identity_ok, state.identity_message = read_target()
  state.detected_fw = state.observed_fw
  append_log("设备版本 " .. state.observed_fw)
  log_file_api()
  append_log(state.identity_message)
  state.preview_action = "固件检查 · 查看日志"
end
append_log("仅界面预览，未加载 Core")
build_ui()
return { status = function() return state end }
