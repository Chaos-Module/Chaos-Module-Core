-- RAM-only preview. No device services, deployment, or filesystem access.
-- @CHAOS_PRESENTATION@
local CORE_VERSION = false -- @CHAOS_CORE_VERSION@
local AUTOSTART_SUPPORTED = false
state.compatible = false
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
append_log("仅界面预览，未加载 Core")
build_ui()
return { status = function() return state end }
