-- RAM-only controls. Targets with a complete build ID can check it read-only.

-- @CHAOS_COMPAT_BEGIN@
-- @CHAOS_P67_V4_RECOVERY@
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
