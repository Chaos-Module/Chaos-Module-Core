-- One-shot manual Core. No boot registration, automatic replacement or removal.
-- @CHAOS_PRESENTATION@
local CORE_VERSION = false -- @CHAOS_CORE_VERSION@
local CHAOS_DIR = "/data/chaos"
local CORE_KO_PATH = CHAOS_DIR .. "/chaos_core.ko"
local REGISTRATION = CHAOS_DIR .. "/core-registration.state"
local ASSETS_DIR = false -- @CHAOS_ASSET_DIR@
local PAYLOADS = false -- @CHAOS_PAYLOADS@
local BUILD_PROP_SHA256 = false -- @CHAOS_BUILD_PROP@
local MODULE_NAME, DEVICE_PATH = "chaos_core", "/dev/chaos"
local AUTOSTART_SUPPORTED, NATIVE_LOADER = false, false
state.manual_only = true
state.inject_settings = false
local function settings_state_text() return "手动版仅注册启动器" end
-- @CHAOS_DEPLOYMENT@

local function matches_device()
  local props, err = read_all("/etc/build.prop")
  if err or not props then return "未知", false end
  local version = props:match("ro%.build%.version=([^\r\n]+)")
  return version or "未知", version == TARGET_FIRMWARE and sha256(props) == BUILD_PROP_SHA256
end

local function can_load()
  local _, matches = matches_device()
  if not matches then return false, "固件不匹配" end
  local loaded = module_loaded()
  if loaded == nil then return false, "无法读取驻留模块列表" end
  if state.loaded or loaded then return false, "Core 已驻留，请重启后再试" end
  return true
end

local function deploy()
  local ok, err = can_load()
  if not ok then return false, err end
  exec("mkdir " .. CHAOS_DIR)
  exec("mkdir " .. CHAOS_DIR .. "/assets")
  exec("mkdir " .. ASSETS_DIR)
  for _, name in ipairs({"about_logo.bin", "chaos_icon.bin", "nav_back.bin", "keyboard_more.bin", "scrolling_header.bin"}) do
    ok, err = stage_resource(SCRIPT_PATH .. name, ASSETS_DIR .. "/" .. name, PAYLOADS[name])
    if not ok then return false, err end
  end
  return stage_resource(SCRIPT_PATH .. "chaos_core.bin", CORE_KO_PATH, PAYLOADS["chaos_core.bin"])
end

local function load_module()
  local ok, err = can_load()
  if not ok then return false, err end
  -- A stale successful registration must never acknowledge a different run.
  local cleared, _, code = os.remove(REGISTRATION)
  if not cleared and code ~= 2 then return false, "旧注册状态无法清除" end
  local ko = read_all(CORE_KO_PATH)
  if not ko or sha256(ko) ~= PAYLOADS["chaos_core.bin"].sha256 then
    return false, "Core 校验失败"
  end
  if not exec("insmod " .. CORE_KO_PATH .. " " .. MODULE_NAME) then
    return false, "insmod 失败：" .. (read_all(REGISTRATION) or "未加载")
  end
  state.loaded = true
  append_log("insmod 已返回，等待应用注册")
  return true
end

local function acknowledge()
  for attempt = 1, 100 do
    local status = read_all(REGISTRATION)
    if status == "registered\n" then
      if module_loaded() ~= true then return false, "注册已返回，驻留未确认" end
      state.registered = true
      return true
    end
    if status and #status > 0 and status ~= "waiting_ui\n" then
      return false, "注册失败：" .. status
    end
    cooperate()
  end
  return false, "模块已加载，应用注册超时"
end

local function install_core()
  if runner then return end
  local ok, err = start_runner({
    {name="校验并部署 Core", body=deploy},
    {name="加载 Core", body=load_module},
    {name="等待应用注册", body=acknowledge},
  }, "已注册 Chaos")
  if not ok then set_status(err, V_ERR) end
end

-- @CHAOS_PAGES@
state.detected_fw, state.compatible = matches_device()
local resident = module_loaded()
state.loaded, state.residency_unknown = resident == true, resident == nil
if not state.compatible then append_log("需要 " .. TARGET_DEVICE .. "-" .. TARGET_FIRMWARE) end
if state.loaded then append_log("Core 已驻留，重启后可重新加载") end
if state.residency_unknown then append_log("无法确认驻留状态，已停止加载") end
append_log("手动版 · 打开 Chaos 可查看设备与版本")
build_ui()
return {status = function() return state end}
