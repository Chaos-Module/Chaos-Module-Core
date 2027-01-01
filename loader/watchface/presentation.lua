-- Shared 10 Pro installer presentation. Device size is supplied by the build.
local SCREEN_W, SCREEN_H = 336, 480 -- @CHAOS_DISPLAY@
local lvgl = require("lvgl")
local inspect_file_api = false -- @CHAOS_FILE_API@
local bind_click = false -- @CHAOS_CLICK@
local LogView = false -- @CHAOS_LOG_VIEW@
local StageProgress = false -- @CHAOS_STAGE_PROGRESS@
local ControlMotion = false -- @CHAOS_CONTROL_MOTION@

local TARGET_DEVICE = "p67" -- @CHAOS_TARGET_DEVICE@
local TARGET_FIRMWARE = "3.101.043" -- @CHAOS_TARGET_FIRMWARE@
local V_DEEP = 0x000000
local V_TXT = 0xFFFFFF
local V_TXT2 = 0xA8A8A8
local V_TXT3 = 0x999999
local V_ACC = 0x2478F5
-- 关闭态开关。设计稿只画了打开态（蓝底白钮），关闭态原本用 0x3A3A3C，
-- 在纯黑背景上基本等于看不见。改成白底 + 深色钮：两种状态都清晰。
local V_SW_OFF = 0xE5E5EA
local V_SW_OFF_KNOB = 0x3A3A3C
local V_OK = 0x30D158
local V_ERR = 0xFF453A
local F_REGULAR = "MiSans-Regular"

-- 真机教训：默认主题会给 image / label 挂上 shadow 与 outline，
-- 表现为每个字下面都有一层偏移 2~3px 的灰影，看起来像"字重影"。
-- 所有自建对象一律显式清零，不要依赖主题默认值。
local FLAT = {
  outline_width = 0,
  border_width = 0,
  pad_all = 0,
  shadow_width = 0,
  shadow_opa = 0,
  shadow_ofs_x = 0,
  shadow_ofs_y = 0,
}

-- ===== 状态 =====
local state = {
  loaded = false,
  compatible = true,
  detected_fw = TARGET_FIRMWARE,
  inject_settings = true,
  inject_launcher = true,
}
local log_lines = {}
-- 日志框内可容纳的行数：框高 293px，20px 字的行高约 26px。
-- 必须在 refresh_log_label 之前声明：Lua 的 local 不是提升的，
-- 函数体里引用一个尚未声明的 local 会静默变成读全局 nil。
local ui = {}                 -- UI 句柄表，build_ui 填充
local runner, active_step, active_index, active_pipeline, success_message
local settings_dirty, launcher_dirty = false, false
local pending_rc_backup

-- 日志：按显示宽度拆行（中文算 2 个单位），最多保留 96 行。
local append_log
function append_log(message)
  local text = tostring(message):gsub("[\r\n]", " ")
  -- 同时输出到 shell 日志
  print("[chaos-loader] " .. text)
  local first, i, units, rows = 1, 1, 0, 0
  while i <= #text and rows < 12 do
    local byte = text:byte(i)
    local length = byte >= 0xF0 and 4 or byte >= 0xE0 and 3 or byte >= 0xC0 and 2 or 1
    local width = length >= 3 and 2 or 1
    if units + width > math.floor((SCREEN_W - 76) / 10) then
      log_lines[#log_lines + 1] = text:sub(first, i - 1)
      first, units, rows = i, 0, rows + 1
    end
    units = units + width
    i = i + length
  end
  if first < i then log_lines[#log_lines + 1] = text:sub(first, i - 1) end
  while #log_lines > 96 do table.remove(log_lines, 1) end
end

local function refresh_log_label()
  if not ui.log_body then return end
  local text = #log_lines > 0 and table.concat(log_lines, "\n") or "暂无日志"
  if TARGET_DEVICE == "p65" and #log_lines > 9 and state.last_message then
    -- The scrollable label opens at the top. Keep the latest result visible
    -- even after a retry, without discarding the earlier diagnostic steps.
    text = (state.last_result and "[OK] " or "[ERR] ") .. state.last_message .. "\n" .. text
  end
  ui.log_body:set_text(text)
end

local function log_file_api()
  local api = state.file_api
  append_log("os.ex=" .. api.execute .. " os.rm=" .. api.remove)
  append_log("os.rename=" .. api.rename)
  append_log("io.open=" .. api.open)
-- @CHAOS_COMPAT_BEGIN@
  -- p67 诊断（保留用于问题排查）
  append_log("rcv:" .. tostring(_G._p67_recover_result):sub(1, 60))

  -- 详细输出 os 函数恢复状态
  append_log("os.execute type: " .. type(os.execute))
  append_log("os.remove type: " .. type(os.remove))
  append_log("os.rename type: " .. type(os.rename))

  if type(os.execute) == "function" then
    append_log("os.execute=" .. tostring(os.execute))
  end
  if type(os.remove) == "function" then
    append_log("os.remove=" .. tostring(os.remove))
  end
  if type(os.rename) == "function" then
    append_log("os.rename=" .. tostring(os.rename))
  end
-- @CHAOS_COMPAT_END@
end

local function set_status(text, color)
  append_log(text)
  if ui.action_label then
    ui.action_label:set { text = text, text_color = color or V_TXT }
  end
  refresh_log_label()
end
