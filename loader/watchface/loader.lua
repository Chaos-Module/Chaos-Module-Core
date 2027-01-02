-- Chaos Watchface Lua Loader (Apache-2.0)
-- Target identity, display and shared pages are selected by build.py.
--
-- 页面外观由设计稿导出的整页图片承担（design/Chaos/Lua加载器*.png ->
-- LVGL v9 bin），本脚本只做三件事：
--   1. 把静态画面铺出去（lvgl.Image）；
--   2. 在图片被"挖空"的位置叠动态文字（时钟、固件版本、状态、日志、开关）；
--   3. 部署并加载 chaos_core.ko。
--
-- 为什么整图：手搓 LVGL 对象永远差设计稿一截，而设计稿本来就是按这块
-- 336x480 屏幕导出的，整图铺屏才能做到像素一致。
--
-- 独立实现分块部署与驻留更新；旧版仅用于行为研究，验证状态见 ROADMAP。

-- @CHAOS_EMBEDDED_RESOURCES@

-- @CHAOS_PRESENTATION@

-- @CHAOS_P67_V4_BEGIN@
-- 内容由 build.py 从 loader/watchface/p67_v4.lua 注入。
-- @CHAOS_P67_V4_END@

-- build.py inserts the version from the same Cargo package that builds Core.
local CORE_VERSION = false -- @CHAOS_CORE_VERSION@
local CHAOS_DIR = "/data/chaos"
local CORE_KO_PATH = CHAOS_DIR .. "/chaos_core.ko"
local ASSETS_DIR = false -- @CHAOS_ASSET_DIR@
local LEGACY_PROJECT = false -- @CHAOS_LEGACY_PROJECT@
local PAYLOADS = false -- @CHAOS_PAYLOADS@
local NATIVE_LOADER = false -- @CHAOS_NATIVE_LOADER@
local AUTOSTART_SUPPORTED = TARGET_DEVICE == "p67"
local MODULE_NAME = "chaos_core"
local DEVICE_PATH = "/dev/chaos"
local SETTINGS_CFG = CHAOS_DIR .. "/loader.cfg"
-- 系统设置页那一行由 Core 的 settings_entry 注入，这个文件是它的开关。
local SETTINGS_ENTRY_CFG = CHAOS_DIR .. "/settings.cfg"
local LAUNCHER_CFG = CHAOS_DIR .. "/launcher.cfg"
-- N67 has no rc.d/insmod boot hook. Its boot-resident loader watchface reads
-- this opt-in written from the same "register to launcher" switch and injects
-- the already deployed Core once after boot.
local BOOT_INJECT_CFG = CHAOS_DIR .. "/boot-inject.cfg"
local SETTINGS_STATE = CHAOS_DIR .. "/settings.state"

-- Core 写回设置注入的结果：0 成功 / 1 版本不符 / 2 页面重建中 / 3 未注册 / 9 其他
local SETTINGS_STATE_TEXT = {
  [0] = "成功", [1] = "结构不符", [2] = "等待重建", [3] = "未注册", [9] = "失败",
}

local RC_PATH = "/data/rc.d/chaos.sh"
local RC_BACKUP_NAME = ".autorun-chaos.sh.bak"
local LEGACY_RC_BACKUP_NAME = ".autorun-1.2.7-alpha.bak"
-- Normalized SHA-256 fingerprints from verified P67 installer packages.
local LEGACY_RC_DIGESTS = {
  [420] = "10af417817c90811891f69135897141ae4eb11fd6d9726b50906377c3b2873ac",
  [7447] = "5a2c85d12a8fc0362e4dc9e4bf2f1a6555cc332868fa058593d5b32aec081225",
  [12349] = "62bde055241d8588334aba3153f6899d176d14d8b1a12da62f3f23196c0805bd",
  [12303] = "3d984268aa4f65b00123900d56647dcb63129fd828a081bac5df00c2fbd93a8b",
  [16541] = "3cda5fd2511a5d557ea7db73d1ea7e133a6b9502250d553c14e468ffb5c983dc",
  [16938] = "be3f55cc26b3186eeaae3c79ce35002d38073ddd019fafda924bae884feb64df",
}
local RC_CONFIRM_SECONDS = 15

-- 核心运行时从 /data/chaos/assets/ 读这些图，Loader 负责把它们放到那儿。
local CORE_ASSETS = false -- @CHAOS_CORE_ASSETS@

-- @CHAOS_COMPAT_BEGIN@
if NATIVE_LOADER then
  -- Keep failed-cleanup owners rooted even if this installer is reloaded in
  -- the same Lua environment. Only confirmed MPU disable releases an owner.
  local key = "__chaos_n67_staging_owners"
  local owners = rawget(_G, key)
  if type(owners) ~= "table" then owners = {}; rawset(_G, key, owners) end
  state.native_staging_owners = owners
end
-- @CHAOS_COMPAT_END@
-- ===== 基础 IO =====

local autostart_text
-- @CHAOS_DEPLOYMENT@
local read_target = false -- @CHAOS_READ_TARGET@

local function settings_state_text()
  if state.read_only then return "只读检查，未访问设置" end
  if not state.inject_settings then return "已关闭，可开启「注入到设置」后更新" end
  local raw = read_all(SETTINGS_STATE, "rb")
  if type(raw) ~= "string" or #raw < 1 then return "未执行" end
  return SETTINGS_STATE_TEXT[raw:byte(1)] or "未知"
end

local function write_raw(path, body)
  if read_all(path) == body then return true end
  local ok, f = pcall(io.open, path, "wb")
  if not ok or not f then return false, "无法写入 " .. path end
  local ok_write, value = pcall(f.write, f, body)
  local ok_close, closed = pcall(f.close, f)
  if not ok_write or not value or not ok_close or not closed then
    return false, "写入失败 " .. path
  end
  return true
end

local function write_file(path, body)
  if read_all(path) == body then return true end
  local temporary = path .. ".new"
  local ok, err = write_raw(temporary, body)
  if ok then ok, err = commit_file(temporary, path) end
  if not ok then remove_file(temporary) end
  return ok, err
end

local function build_rc()
  local L = {}
  local function w(s) L[#L + 1] = s end
  w("set +e")
  w("echo start > " .. CHAOS_DIR .. "/autostart.log")
  w("insmod " .. CORE_KO_PATH .. " " .. MODULE_NAME)
  w("echo insmod >> " .. CHAOS_DIR .. "/autostart.log")
  w("echo done >> " .. CHAOS_DIR .. "/autostart.log")
  return table.concat(L, "\n") .. "\n"
end

local function read_registration(path)
  local ok, f, err, code = pcall(io.open, path or RC_PATH, "rb")
  if not ok or not f then
    if code == 2 then return nil end -- ENOENT, not an unreadable foreign file
    return nil, err or "无法确认启动片段"
  end
  local ok_read, body, problem = pcall(f.read, f, 65537)
  local ok_close, closed = pcall(f.close, f)
  if not ok_read or problem or not ok_close or not closed or (body and #body > 65536) then
    return nil, "无法读取启动片段"
  end
  return body or ""
end

local function legacy_registration(body)
  local normalized = body:gsub("^\239\187\191", ""):gsub("\r\n", "\n")
  normalized = (normalized .. "\n"):gsub("[ \t]+\n", "\n"):gsub("\n+$", "\n")
  local digest = LEGACY_RC_DIGESTS[#normalized]
  return digest ~= nil and sha256(normalized) == digest
end

function autostart_text()
  if not AUTOSTART_SUPPORTED then return "当前目标暂不支持" end
  local body, err = read_registration()
  if err then return "启动片段不可读" end
  if body == build_rc() then return "已注册，去管理器应用" end
  if body then return "已有同名启动片段" end
  return "未注册（手动加载）"
end

local function backup_registration(body)
  if direct_package then exec("mkdir " .. CHAOS_DIR) end
  for slot = 1, 16 do
    local path = CHAOS_DIR .. "/" .. RC_BACKUP_NAME .. (slot == 1 and "" or "." .. slot)
    local backup, err = read_registration(path)
    if err then return false, "无法检查启动片段备份" end
    if not backup then
      if read_registration() ~= body then return false, "启动片段已变化，请重试" end
      if not commit_file(RC_PATH, path) then return false, "备份启动片段失败" end
      if read_registration(path) ~= body then return false, "无法核对启动片段备份" end
      append_log("已备份启动片段 " .. path)
      return true
    end
  end
  return false, "备份位置已满，启动片段已保留"
end

local function unregister_autostart(confirmed)
  if not AUTOSTART_SUPPORTED then return true end
  local body, err = read_registration()
  if err then return false, err end
  if confirmed then
    if body ~= confirmed then return false, "启动片段已变化，请重试" end
    local ok, why = backup_registration(body)
    if not ok then return false, why end
  elseif body and body ~= build_rc() then
    return false, "请先到自启动页取消现有注册"
  elseif body and not remove_file(RC_PATH) then
    return false, "撤销失败"
  end
  local after, read_error = read_registration()
  if after or read_error then return false, "无法确认片段已撤销" end
  append_log("注册已撤销，去管理器应用/重建")
  return true
end

-- Never create rc.d or touch manager gates/configuration. Directory io.open is
-- not a directory test on NuttX: probe a private file inside the existing dir.
local function probe_directory(directory)
  local path = directory .. "/.chaos-module2-probe"
  local f, _, code = io.open(path, "rb")
  if f then f:close(); return false, "探针被占用" end
  if code ~= 2 then return false, "探针不可读" end
  local ok = write_raw(path, "chaos-module2\n")
  if not ok then remove_file(path); return false end
  if not remove_file(path) then return false, "探针清理失败" end
  return true
end

local function manager_ready()
  local ok, err = probe_directory("/data/rc.d")
  if ok then return true end
  if err then return false, err end
  local writable, why = probe_directory("/data")
  if why then return false, why end
  return false, writable and "请先安装自启动管理器" or "/data不可写"
end

-- @CHAOS_COMPAT_BEGIN@
-- @CHAOS_DIRECT_043@
local PACKAGE_CORE = ASSETS_DIR .. "/chaos_core.bin"
local sync_boot_core
-- @CHAOS_COMPAT_END@
local function register_autostart()
  if not AUTOSTART_SUPPORTED then return false, "当前目标不支持开机加载片段" end
  local body, err = read_registration()
  if err then return false, err end
  if body and body ~= build_rc() then return false, "请先取消现有注册并在管理器重建" end
  if body == build_rc() then return true end -- idempotent: no probe/flash write
  local ready, why = manager_ready()
  if not ready then return false, why end
-- @CHAOS_COMPAT_BEGIN@
-- @CHAOS_DIRECT_043@
  local saved, problem = sync_boot_core()
  if not saved then return false, problem end
-- @CHAOS_COMPAT_END@
  local ok, problem = write_file(RC_PATH, build_rc())
  if not ok then return false, problem end
  return true
end

-- Fail closed: unknown/OTA firmware must not load or register a native KO.
-- @CHAOS_COMPAT_BEGIN@
local function native_read32(address)
  if type(address) ~= "number" or address % 4 ~= 0 then return nil end
  local output = CHAOS_DIR .. "/native-word.txt"
  if not exec(string.format("mw %08x 4 > %s", address, output)) then return nil end
  local text = read_all(output) or ""
  local digits = text:match("=%s*0[xX]([0-9a-fA-F]+)") or text:match("%-%>%s*0[xX]([0-9a-fA-F]+)")
  return digits and tonumber(digits, 16) or nil
end
local function native_identity()
  for _, item in ipairs({{0x0c080810, TARGET_FIRMWARE}}) do
    local text, offset = item[2] .. "\0", 0
    while offset < #text do
      local word = native_read32(item[1] + offset)
      if not word then return false end
      for i = 1, math.min(4, #text-offset) do
        if word % 256 ~= text:byte(offset+i) then return false end
        word = math.floor(word/256)
      end
      offset = offset + 4
    end
  end
  return true
end
local function load_native_core()
  local source = read_all(CHAOS_DIR .. "/n67_backend.bin")
  local compiler = loadstring or load
  local code, problem
  if loadstring then
    code, problem = compiler(source or "")
  else
    code, problem = compiler(source or "", "n67_backend", "t", _ENV)
  end
  if not code then return false, "加载器脚本无效: " .. tostring(problem) end
  local ok, backend = pcall(code)
  if not ok or type(backend) ~= "table" then return false, "加载器接口无效" end
  local stage, bundle = PAYLOADS["n67-stage1.bin"], PAYLOADS["chaos_core.n67b"]
  local function run_address(address) return exec(string.format("exec 0x%08x", address)) end
  local loaded, why = backend.load_core {
    stage_path = CHAOS_DIR .. "/n67-stage1.bin", bundle_path = CHAOS_DIR .. "/chaos_core.n67b",
    stage_size=stage.size,stage_adler=stage.adler32,bundle_size=bundle.size,bundle_adler=bundle.adler32,
    single_loader_session=true,read32=native_read32,
    staging_owners=state.native_staging_owners,
    write32=function(address,value) return exec(string.format("mw %08x=%08x",address,value)) end,
    exec=run_address,log=append_log,
    publish_bootstrap=function()
      -- Exact-target stock cache flush registers; internal device-test package.
      for _, address in ipairs({0x07ffa034,0x07ffc034}) do
        if not exec(string.format("mw %08x=00000001",address)) or not run_address(0x0c51d91f) then return false end
      end
      return true
    end,
  }
  if not loaded then return false, tostring(why) end
  state.loaded = true -- native image owns a driver even if UI registration fails
  local ok, file = pcall(io.open, "/dev/chaos_core", "wb")
  if not ok or not file then return false, "Core控制入口未就绪" end
  local ok_write, wrote = pcall(file.write, file, "R")
  local ok_close, closed = pcall(file.close, file)
  if not ok_write or not wrote or not ok_close or not closed then return false, "Core页面注册失败" end
  local ok_status, status = pcall(io.open, "/dev/chaos_core", "rb")
  if not ok_status or not status then return false, "Core状态不可读" end
  local raw = status:read(12); status:close()
  if not raw or #raw~=12 or raw:sub(1,4)~="CHN1" or raw:sub(5,8)~=string.rep("\0",4) or raw:byte(9)~=1 then
    return false, "Core页面注册未确认"
  end
  return true
end
-- @CHAOS_COMPAT_END@
local function detect_firmware()
-- @CHAOS_COMPAT_BEGIN@
  if NATIVE_LOADER then return TARGET_FIRMWARE, native_identity() end
-- @CHAOS_COMPAT_END@
  -- Merely opening the 043 installer after uninstall must not recreate
  -- /data/chaos. Do not overwrite a pre-existing or unreadable probe.
  local path = direct_package and "/data/.chaos-043-version.tmp" or CHAOS_DIR .. "/firmware.txt"
  if direct_package then
    local previous, err = read_registration(path)
    if previous or err then return "未知", false end
  end
  local ok = exec("getprop ro.build.version > " .. path)
  local version = ok and (read_all(path) or ""):gsub("%s+$", "") or ""
  remove_file(path)
  return version ~= "" and version or "未知", version == TARGET_FIRMWARE
end

-- A restricted watchface may expose the release but no deployment APIs.
-- Do not create files, probe other paths or try a different backend in that case.
local function ready_for_changes()
  state.file_api = inspect_file_api()
  if read_target then
    state.detected_fw, state.identity_ok, state.identity_message = read_target()
    if not state.identity_ok then return false, state.identity_message end
  elseif not state.file_api.complete then
    -- Older packages normally read the release through a deployment API.
    -- Never show their compiled-in target as an observed release.
    state.detected_fw = "未知"
  end
  if not state.file_api.complete then
    return false, "当前表盘环境不支持部署"
  end
  return true
end

-- @CHAOS_COMPAT_BEGIN@
-- 资源部署（净室方案，行为规格来自对 Canopus band-11 安装器的只读研究）：
--   • p67-4.103.053 真机实测（2026-12-19 部署日志）：NSH cp 对所有候选源
--     一律 open_rdfd failed: 2——虚拟前缀 B:5/_lua/_Lua/、market 解包目录
--     /data/app/watchface/market/<id>/ 全部被 VFS 读审计拒绝。cp/mv 通道
--     在该固件上不可用，已彻底移除。
--   • 可用通道（Canopus 同思路独立实现）：固件把 io.open 换成 Lua 包装
--     闭包，原始 C opener 保留为第 1 个上值；p67_v4.lua 恢复出
--     _G._chaos_open 后即可直读受限路径，再经 io.open("wb") 暂存写盘。
--     本目标符号库无实测 opener 地址，不做地址强校验；错拿上值只会读失败。
--   • 安全兜底：落盘产物一律经 staged_matches 的 size + Adler-32 清单校验
--     后才提交，错读不可能写坏目标。
local MARKET_ROOT = "/data/app/watchface/market"
local LUA_SUBDIR = "_lua/_Lua/"

local function market_ids()
  local ids = {}
  local seen = {}
  local function add(id)
    if type(id) == "string" and #id > 0 and id:find("[^%w]") == nil and not seen[id] then
      seen[id] = true
      ids[#ids + 1] = id
    end
  end
  local listing_path = CHAOS_DIR .. "/market.lst"
  pcall(os.remove, listing_path)
  os.execute("ls " .. MARKET_ROOT .. " > " .. listing_path)
  local listing = read_all(listing_path, "r")
  pcall(os.remove, listing_path)
  if type(listing) == "string" then
    append_log("[调试] ls结果: " .. tostring(listing:gsub("\n", "\\n")))
    for entry in listing:gmatch("[^%s\r\n]+") do
      add((entry:gsub("/+$", "")))
    end
  end
  for _, id in ipairs({"979820260926", "926029268329296"}) do add(id) end
  return ids
end

local market_tree
local function list_market_tree()
  if market_tree then return market_tree end
  local path = CHAOS_DIR .. "/market-tree.txt"
  pcall(os.remove, path)
  os.execute("ls -R " .. MARKET_ROOT .. " > " .. path)
  local text = read_all(path, "r")
  pcall(os.remove, path)
  market_tree = type(text) == "string" and text or ""
  local shown = market_tree:gsub("\n", "\\n")
  append_log("[调试] 递归目录: " .. shown:sub(1, 6000))
  return market_tree
end

local function package_sources(name)
  local sources = {}
  local seen = {}
  local function add(path)
    if type(path) == "string" and not seen[path] then
      seen[path] = true
      sources[#sources + 1] = path
    end
  end
  if type(SCRIPT_PATH) == "string" then add(SCRIPT_PATH .. name) end
  for line in list_market_tree():gmatch("[^\r\n]+") do
    local listed = line:match("^(.-):%s*$")
    if listed then add(listed .. "/" .. name) end
  end
  for _, id in ipairs(market_ids()) do
    add(MARKET_ROOT .. "/" .. id .. "/" .. LUA_SUBDIR .. name)
    add(MARKET_ROOT .. "/" .. id .. "/" .. name)
    add(MARKET_ROOT .. "/" .. id .. "/_Lua/" .. name)
    add(MARKET_ROOT .. "/" .. id .. "/_Lua/_Lua/" .. name)
    add(MARKET_ROOT .. "/" .. id .. "/resources/" .. LUA_SUBDIR .. name)
  end
  return sources
end

local read_source_prefix
local staged_matches

local function stage_body(body, tmp, expected)
  local out, _, code = io.open(tmp, "wb")
  if not out and code == 2 then
    exec("mkdir " .. CHAOS_DIR)
    out = io.open(tmp, "wb")
  end
  if not out then return false end
  local ok_write = true
  local offset, length = 1, #body
  while offset <= length do
    local chunk_end = math.min(offset + 65535, length)
    local ok, wrote = pcall(function() return out:write(body:sub(offset, chunk_end)) end)
    if not ok or not wrote then ok_write = false; break end
    offset = chunk_end + 1
    if direct_package then checkpoint(chunk_end - offset + 65635) end
  end
  local ok_close, closed = pcall(out.close, out)
  if not ok_write or not ok_close or not closed then return false end
  return staged_matches(tmp, expected)
end

-- 直读通道：经恢复的原始 opener 一次性读出包内资源（清单校验在落盘后进行）。
local function read_package_resource(src, expected)
  local open = _G._chaos_open
  if type(open) ~= "function" then return nil, "no-opener" end
  local ok, file, open_err, open_code = pcall(open, src, "rb")
  if not ok then return nil, "call-error:" .. tostring(file) end
  if not file then
    return nil, "open-failed:" .. tostring(open_err) .. "/" .. tostring(open_code)
  end
  local ok_read, body, read_err = pcall(file.read, file, expected and expected.size + 1 or "*a")
  pcall(file.close, file)
  if not ok_read then return nil, "read-error:" .. tostring(body) end
  if type(body) ~= "string" then return nil, "read-nil:" .. tostring(read_err) end
  if expected and #body ~= expected.size then
    return nil, "size:" .. tostring(#body) .. "/" .. tostring(expected.size)
  end
  return body
end

local function u32le(s, at)
  local a, b, c, d = s:byte(at, at + 3)
  if not d then return nil end
  return a + b * 256 + c * 65536 + d * 16777216
end

-- 4.103.053 不把安装包展开成 _lua/_Lua 目录；资源都在 market/<id>/resource.bin
-- 的 watchface 容器里。按 installer/package.py 的公开布局按名称定位并只读取
-- 当前资源块，避免把整个 3 MB 容器加载进 Lua 内存。
local function read_container_resource(path, name, expected)
  local file, err, code = io.open(path, "rb")
  if not file then
    return nil, "open:" .. tostring(err) .. "/" .. tostring(code)
  end
  local ok, body, why = pcall(function()
    local header = file:read(0x158)
    if type(header) ~= "string" or #header < 0x158 then return nil, "short-header" end
    if u32le(header, 1) ~= 0x1234A55A then return nil, "bad-magic" end
    local count = u32le(header, 0xD9)
    local table_offset = u32le(header, 0xDD)
    if not count or not table_offset or count <= 0 or count > 1024 then
      return nil, "bad-table"
    end
    if not file:seek("set", table_offset) then return nil, "seek-table" end
    local table_data = file:read(count * 16)
    if type(table_data) ~= "string" or #table_data < count * 16 then
      return nil, "short-table"
    end
    local wanted = "_lua/_Lua/" .. name
    for index = 0, count - 1 do
      local at = index * 16 + 1
      local offset = u32le(table_data, at + 8)
      local length = u32le(table_data, at + 12)
      if offset and length and length >= 20 and file:seek("set", offset) then
        local block_head = file:read(20)
        if type(block_head) == "string" and #block_head == 20 then
          local packed = u32le(block_head, 1)
          local payload_length = packed % 16777216
          local name_length = math.floor(packed / 16777216)
          if name_length > 0 and payload_length > 0
              and length == 20 + name_length + payload_length then
            local member = file:read(name_length)
            if member == wanted then
              local data = file:read(payload_length)
              if type(data) ~= "string" or #data ~= payload_length then
                return nil, "short-payload"
              end
              if expected and #data ~= expected.size then
                return nil, "size:" .. tostring(#data) .. "/" .. tostring(expected.size)
              end
              return data
            end
          end
        end
      end
    end
    return nil, "member-missing"
  end)
  pcall(file.close, file)
  if not ok then return nil, "error:" .. tostring(body) end
  if type(body) ~= "string" then return nil, tostring(why) end
  return body
end

local function container_paths()
  local paths, seen = {}, {}
  for _, id in ipairs(market_ids()) do
    local path = MARKET_ROOT .. "/" .. id .. "/resource.bin"
    if not seen[path] then
      seen[path] = true
      paths[#paths + 1] = path
    end
  end
  return paths
end

local function deploy_resource(name, dest)
  append_log("[调试] 直读部署 " .. name)
  local tmp = dest .. ".new"
  local expected = PAYLOADS and PAYLOADS[name]
  local open = _G._chaos_open
  if type(open) ~= "function" then
    if TARGET_DEVICE ~= "n67" then
      return false, "io直读通道不可用(" .. tostring(_G._p67_io_recover_result) .. ")"
    end
    -- @CHAOS_N67_COPY_BEGIN@
    -- N67 3.1.190 没有 p67-v4 的控制 io.open 通道；保留原有 NSH cp/mv
    -- 暂存路径，并在 mv 提交前用清单的 size 与 Adler-32 校验暂存文件。
    local failures = {}
    local function try_copy(src)
      pcall(os.remove, tmp)
      if exec("cp " .. src .. " " .. tmp) and staged_matches(tmp, expected) then
        if exec("mv " .. tmp .. " " .. dest) then
          local prefix = src:match("^(.*)/[^/]+$")
          read_source_prefix = prefix and (prefix .. "/") or nil
          append_log("[调试] ✓ cp部署成功: " .. dest)
          return true
        end
        failures[#failures + 1] = src .. "(mv失败)"
      else
        failures[#failures + 1] = src .. "(cp或校验失败)"
      end
      pcall(os.remove, tmp)
      return false
    end
    if read_source_prefix and try_copy(read_source_prefix .. name) then return true end
    for _, src in ipairs(package_sources(name)) do
      if try_copy(src) then return true end
    end
    append_log("[调试] 全部候选源失败: " .. table.concat(failures, " | "))
    return false, "cp部署失败: " .. name
    -- @CHAOS_N67_COPY_END@
  end
  local sources = {}
  if read_source_prefix then sources[#sources + 1] = read_source_prefix .. name end
  for _, src in ipairs(package_sources(name)) do sources[#sources + 1] = src end
  local failures = {}
  for _, path in ipairs(container_paths()) do
    pcall(os.remove, tmp)
    local body, reason = read_container_resource(path, name, expected)
    if type(body) == "string" then
      if stage_body(body, tmp, expected) then
        append_log("[调试] 源路径(容器): " .. path .. "#" .. name)
        local ok, err = commit_file(tmp, dest)
        if not ok then pcall(os.remove, tmp) end
        if ok then append_log("[调试] ✓ 容器部署成功: " .. dest) end
        return ok, err
      end
      failures[#failures + 1] = path .. "#" .. name .. "(校验失败)"
    else
      failures[#failures + 1] = path .. "#" .. name .. "(容器:" .. tostring(reason) .. ")"
    end
  end
  for _, src in ipairs(sources) do
    pcall(os.remove, tmp)
    local body, reason = read_package_resource(src, expected)
    if type(body) == "string" then
      if stage_body(body, tmp, expected) then
        local prefix = src:match("^(.*)/[^/]+$")
        read_source_prefix = prefix and (prefix .. "/") or nil
        append_log("[调试] 源路径(直读): " .. src)
        local ok, err = commit_file(tmp, dest)
        if not ok then pcall(os.remove, tmp) end
        if ok then append_log("[调试] ✓ 直读部署成功: " .. dest) end
        return ok, err
      end
      failures[#failures + 1] = src .. "(校验失败)"
    else
      failures[#failures + 1] = src .. "(不可读)[" .. tostring(reason) .. "]"
    end
  end
  append_log("[调试] 全部候选源失败: " .. table.concat(failures, " | "))
  return false, "资源直读失败: " .. name
end

-- @CHAOS_COMPAT_END@
-- 按清单分块校验可读的暂存文件，再提交到目标路径。
-- Validate bounded blocks. Each string.byte call returns 16 bytes at once,
-- without a temporary table or one Lua/C call per byte. Reduce every 2 KiB
-- so that both Adler-32 sums also fit on the 32-bit Lua target.
local byte = string.byte
local function adler_block(chunk, a, b)
  local tail = #chunk - #chunk % 16
  for i = 1, tail, 16 do
    local c1,c2,c3,c4,c5,c6,c7,c8,c9,c10,c11,c12,c13,c14,c15,c16 = byte(chunk, i, i + 15)
    a=a+c1; b=b+a; a=a+c2; b=b+a; a=a+c3; b=b+a; a=a+c4; b=b+a
    a=a+c5; b=b+a; a=a+c6; b=b+a; a=a+c7; b=b+a; a=a+c8; b=b+a
    a=a+c9; b=b+a; a=a+c10; b=b+a; a=a+c11; b=b+a; a=a+c12; b=b+a
    a=a+c13; b=b+a; a=a+c14; b=b+a; a=a+c15; b=b+a; a=a+c16; b=b+a
  end
  for i = tail + 1, #chunk do
    a = a + byte(chunk, i)
    b = b + a
  end
  return a % 65521, b % 65521
end

function staged_matches(path, expected, source)
  if not expected then return false end
  local ok, file = pcall(io.open, path, "rb")
  if not ok or not file then return nil end
  local left, a, b, processed = expected.size, 1, 0, 0
  local valid, matches = pcall(function()
    while left > 0 do
      local limit = math.min(left, 2048)
      local chunk, err = file:read(limit)
      if err or not chunk or #chunk == 0 or #chunk > limit then return false end
      if source then
        local original, problem = source:read(#chunk)
        if problem or original ~= chunk then return false end
      end
      a, b = adler_block(chunk, a, b)
      left, processed = left - #chunk, processed + #chunk
      if direct_package then
        if active_progress and path == PACKAGE_CORE and not source and processed % 16384 == 0 then
          active_progress.steps(26 + 69 * (expected.size - left) / expected.size, 100)
        end
        checkpoint(source and 2 * #chunk or #chunk)
      elseif NATIVE_LOADER and active_pipeline and active_pipeline.fast then
        -- Reuse checks span many small files. Count the last chunk too:
        -- resetting the budget per file used to starve input for a whole stage.
        checkpoint(#chunk)
      elseif left > 0 and processed >= 65536 then cooperate(); processed = 0 end
    end
    if source then
      local extra, err = source:read(1)
      if extra or err then return false end
    end
    local extra, err = file:read(1)
    return not extra and not err and b * 65536 + a == expected.adler32
  end)
  local closed, result = pcall(file.close, file)
  return valid and matches and closed and result
end
-- @CHAOS_COMPAT_BEGIN@
-- @CHAOS_DIRECT_043@
-- Keep the boot manager on a verified private image. Manual loading never
-- writes this file. Do not point an unattended boot command at a watchface.
sync_boot_core = function()
  local expected = PAYLOADS["chaos_core.bin"]
  if staged_matches(CORE_KO_PATH, expected) then return true end
  local tmp = CORE_KO_PATH .. ".new"
  local src = io.open(PACKAGE_CORE, "rb")
  if not src then return false, "核心不可读" end
  local out, _, code = io.open(tmp, "wb")
  if not out and code == 2 then
    exec("mkdir " .. CHAOS_DIR)
    out = io.open(tmp, "wb")
  end
  if not out then src:close(); return false, "自启动核心无法写入" end
  local left = expected.size
  while left > 0 do
    local chunk = src:read(math.min(left, 4096))
    if not chunk or #chunk == 0 or not out:write(chunk) then break end
    left = left - #chunk
    checkpoint(2 * #chunk)
  end
  src:close()
  if not out:close() or left ~= 0 or not staged_matches(tmp, expected) then
    remove_file(tmp)
    return false, "自启动核心校验失败"
  end
  local ok, err = commit_file(tmp, CORE_KO_PATH)
  if not ok then remove_file(tmp) end
  return ok, err
end
-- @CHAOS_COMPAT_END@
-- ===== 安装流水线：每步一拍，让界面在步骤之间转一圈 =====
-- On a fresh 043 launch the Cube worker must verify the catalog SHA-256,
-- target, ABI and image before activation. Check archive availability here
-- without replaying every byte in the foreground Lua VM. If seeking is
-- unavailable, fall back to the complete installer checksum.
local function check_archive(path, expected)
  local opened, file = pcall(io.open, path, "rb")
  if not opened or not file then return nil end
  local ok, matches = pcall(function()
    local header, err = file:read(4)
    if err or header ~= "PK\003\004" then return false end
    if type(file.seek) ~= "function" then return nil end
    local supported, length = pcall(file.seek, file, "end", 0)
    if not supported or type(length) ~= "number" then return nil end
    return length == expected.size
  end)
  local closed, result = pcall(file.close, file)
  if not ok or not closed or not result then return false end
  if matches == nil then return staged_matches(path, expected) end
  return matches
end

local function registration_text(status)
  local key = status and status:match("^([a-z_]+)\n$")
  local reason = {
    waiting_ui = "等待界面线程", registered = "应用已注册",
    app_ids_occupied = "应用 ID 已占用", page_rejected = "主页注册被拒绝",
    registration_rejected = "应用注册被拒绝", timer_unavailable = "无法创建注册定时器",
    invalid_installer_slot = "安装器目录选择无效",
  }
  return key and (reason[key] or key:sub(1, 40)) or "无完整回执"
end

local function deployment_steps(boot)
  -- Only auto-start may reuse a prior deployment. Never trust a directory,
  -- a file length or a marker alone: run the same full checksum as staging.
  local reuse = NATIVE_LOADER and boot == true
  if direct_package and (state.detected_fw ~= TARGET_FIRMWARE or not state.compatible) then
    return nil, "固件版本不匹配"
  end
  return {
    fast = direct_package or reuse,
-- @CHAOS_COMPAT_BEGIN@
    { name = "1 部署独立资源", body = function()
-- @CHAOS_DIRECT_043@
    { name = "1 检查安装器", percent = 25, body = function()
-- @CHAOS_COMPAT_END@
        local ready, why = ready_for_changes()
        if not ready then return false, why end
-- @CHAOS_COMPAT_BEGIN@
        -- Use one-level fixed paths on both targets. A nonzero mkdir result
        -- can mean EEXIST; staged writes report actual deployment failures.
        exec("mkdir " .. CHAOS_DIR)
        exec("mkdir " .. CHAOS_DIR .. "/assets")
        exec("mkdir " .. ASSETS_DIR)
        for index, name in ipairs(CORE_ASSETS) do
          local dest = ASSETS_DIR .. "/" .. name
          if not (reuse and staged_matches(dest, PAYLOADS[name])) then
            local ok, err
            if EMBEDDED_RESOURCES and EMBEDDED_RESOURCES[name] then
              ok, err = stage_resource(name, dest)
            else
              ok, err = deploy_resource(name, dest)
            end
            if not ok then return false, err end
          end
          if active_progress then active_progress.steps(index, 4 * #CORE_ASSETS) end
        end
-- @CHAOS_DIRECT_043@
        local current = type(SCRIPT_PATH) == "string" and SCRIPT_PATH:gsub("/+", "/")
        if LEGACY_PROJECT and current == LEGACY_PROJECT .. "/" then
          append_log("使用旧版工程目录")
          ASSETS_DIR = LEGACY_PROJECT
          PACKAGE_CORE = ASSETS_DIR .. "/chaos_core.bin"
        elseif current ~= ASSETS_DIR .. "/" then
          append_log("实际 " .. tostring(SCRIPT_PATH))
          append_log("预期 " .. ASSETS_DIR .. "/")
          return false, "安装器目录不匹配，请重新导入原包"
        end
        append_log("表盘 " .. ASSETS_DIR:match("/market/([^/]+)"))
        exec("mkdir " .. CHAOS_DIR)
        local fresh = not state.loaded and module_loaded() == false
            and read_registration() ~= build_rc()
        for index, name in ipairs(CORE_ASSETS) do
          local expected = PAYLOADS[name]
          local verify = fresh and expected.native_cube and check_archive or staged_matches
          local valid = verify(ASSETS_DIR .. "/" .. name, expected)
          if not valid then
            return false, (valid == nil and "资源不可读 " or "资源校验失败 ") .. name
          end
          if active_progress then active_progress.steps(index, 4 * #CORE_ASSETS) end
          checkpoint(4096)
        end
        append_log("资源检查通过 " .. #CORE_ASSETS .. " 项")
-- @CHAOS_COMPAT_END@
        return true
      end },
    { name = "2 保存选项", percent = direct_package and 26, body = function()
        local ready, why = ready_for_changes()
        if not ready then return false, why end
        -- Existing preferences survive updates unless the user changed a switch.
        if reuse and not launcher_dirty and not settings_dirty then return true end
        local fresh = not state.loaded and module_loaded() == false
        local function save_launcher()
          if not fresh and not launcher_dirty then return true end
          local value = string.char(state.inject_launcher and 1 or 0)
          local ok, err = write_file(LAUNCHER_CFG, value)
          if not ok or not NATIVE_LOADER then return ok, err end
          return write_file(BOOT_INJECT_CFG, value)
        end
        -- Enable the destination before removing the previous entry.
        if state.inject_launcher then
          local ok, err = save_launcher()
          if not ok then return false, err end
        end
        if fresh or settings_dirty then
          local value = string.char(state.inject_settings and 1 or 0)
          local ok, err = write_file(SETTINGS_CFG, value)
          if not ok then return false, err end
          ok, err = write_file(SETTINGS_ENTRY_CFG, value)
          if not ok then return false, err end
        end
        if not state.inject_launcher then return save_launcher() end
        return true
      end },
-- @CHAOS_COMPAT_BEGIN@
    { name = "3 提交核心", body = function()
        local ready, why = ready_for_changes()
        if not ready then return false, why end
        -- Commit last. New KO references only the deployed asset directory.
        if NATIVE_LOADER then
          for _, name in ipairs({"n67-stage1.bin","chaos_core.n67b","n67_backend.bin"}) do
            local dest = CHAOS_DIR .. "/" .. name
            if not (reuse and staged_matches(dest, PAYLOADS[name])) then
              local ok, err = deploy_resource(name, dest)
              if not ok then return false, err end
            end
          end
          if not PAYLOADS["chaos_core.bin"] then
            append_log("原生核心校验通过，已提交")
            return true
          end
        end
        local ok, err = deploy_resource("chaos_core.bin", CORE_KO_PATH)
        if ok then append_log("核心校验通过，已提交") end
        return ok, err
      end },
-- @CHAOS_DIRECT_043@
    { name = "3 校验核心", percent = 95, body = function()
        local valid = staged_matches(PACKAGE_CORE, PAYLOADS["chaos_core.bin"])
        if not valid then
          return false, valid == nil and "chaos_core.bin 不可读" or "chaos_core.bin 校验失败"
        end
        append_log("核心校验通过 " .. PAYLOADS["chaos_core.bin"].size .. " 字节")
        -- A previously registered startup script still uses the private KO.
        if AUTOSTART_SUPPORTED and read_registration() == build_rc() then return sync_boot_core() end
        return true
      end },
-- @CHAOS_COMPAT_END@
    { name = "4 加载或等待重启", body = function()
        -- Let the loader paint this step before the synchronous load.
        if reuse then cooperate() end
        local ready, why = ready_for_changes()
        if not ready then return false, why end
        local loaded = module_loaded()
        if TARGET_DEVICE == "p65" and not state.loaded and loaded == nil then
          return false, "无法确认 /proc/modules，未加载 Core"
        end
        if state.loaded or loaded ~= false then
          state.loaded, state.update_pending = state.loaded or loaded == true, true
          success_message = "已更新，请重启"
          append_log("仅更新磁盘；驻留Core保持运行，重启生效")
          return true
        end
-- @CHAOS_COMPAT_BEGIN@
        if NATIVE_LOADER then
          local ok, why = load_native_core()
          if not ok then return false, why end
          success_message = "已注入Chaos"
          return true
        end
-- @CHAOS_COMPAT_END@
        append_log("加载 Chaos Core")
        if LEGACY_PROJECT then
          -- The host accepts a closed two-value selector, never a Lua path.
          local path = CHAOS_DIR .. "/installer.slot"
          local slot = ASSETS_DIR == LEGACY_PROJECT and "1" or "0"
          local saved, why = write_file(path, slot)
          if not saved or read_all(path) ~= slot then
            return false, why or "无法确认安装器目录选择"
          end
        end
        local receipt = CHAOS_DIR .. "/core-registration.state"
        if direct_package then
          local previous, err = read_registration(receipt)
          if err or (previous and not remove_file(receipt)) then
            return false, "无法清理旧的注册状态"
          end
        end
        local command = "insmod " .. (direct_package and PACKAGE_CORE or CORE_KO_PATH) .. " " .. MODULE_NAME
        -- P65 NSH foreground execution returns the loader status. Only
        -- 10 Pro acknowledges a separate background dispatch here.
        -- 4.103.053 runs inside the restricted watchface Lua environment:
        -- a foreground insmod would block the LVGL timer driving the UI.
-- @CHAOS_COMPAT_BEGIN@
        local background = TARGET_DEVICE == "p67"
-- @CHAOS_DIRECT_043@
        local background = direct_package and TARGET_DEVICE == "p67"
-- @CHAOS_COMPAT_END@
        local started, code, kind = exec(background and command .. " &" or command)
        if not started then
          if direct_package then
            local status = read_registration(receipt)
            if status then append_log("注册 " .. registration_text(status)) end
          end
          return false, "insmod 失败 " .. tostring(kind or "rc") .. "=" .. tostring(code)
        end
        if direct_package then
          -- Registration is asynchronous. Yield between polls, and never
          -- issue a second insmod if the first job's outcome is uncertain.
          state.load_pending = true
          append_log("insmod 已返回，等待注册")
          local last, read_error
          local deadline = type(os.time) == "function" and os.time() + 6
          for attempt = 1, 110 do
            local pause = attempt <= 4 and 1 or (attempt <= 12 and 3 or 12)
            for _ = 1, pause do cooperate() end
            -- Core writes this receipt from its UI registration timer. A
            -- successful spawn alone does not mean the launcher has an app.
            local status, problem = read_registration(receipt)
            last, read_error = status, problem
            if status == "registered\n" and (TARGET_DEVICE ~= "p65" or module_loaded() == true) then
              state.load_pending = false
              append_log("注册 " .. registration_text(status))
              break
            end
            if status and status:match("\n$") and status ~= "waiting_ui\n" and status ~= "registered\n" then
              return false, registration_text(status) .. "，请重启后重试"
            end
            if deadline and os.time() >= deadline then break end
          end
          if state.load_pending then
            local reason = read_error and "回执读取失败" or last == "registered\n"
                and "注册已返回，Core 驻留未确认" or registration_text(last)
            return false, "加载超时 " .. reason .. "，请重启"
          end
        end
        state.loaded = true
        success_message = "已注入Chaos"
        return true
      end },
  }
end

local function install_core(boot)
  if runner then return end
  if direct_package then
    append_log(TARGET_DEVICE .. "-" .. state.detected_fw .. " Core " .. CORE_VERSION)
  end
  if state.load_pending then
    if module_loaded() ~= true then set_status("加载未确认，请重启", V_ERR); return end
    state.load_pending, state.loaded = false, true
  end
  state.loaded = state.loaded or module_loaded()
  local steps, reason = deployment_steps(boot)
  if not steps then set_status(reason, V_ERR); return end
  local ok, err = start_runner(steps)
  if not ok then
    append_log("[ERR] " .. tostring(err))
    refresh_log_label()
  end
end

-- @CHAOS_PURGE@

local function reset_data(apply_settings_switch, apply_launcher_switch, full)
  local steps = {fast = full}
  steps[1] = { name = full and "正在彻底清除" or "正在清除数据", body = function()
    local ready, reason = ready_for_changes()
    if not ready then return false, reason end
    if full then
      if not purge_installation or state.preview_action or not state.compatible
          or state.detected_fw ~= TARGET_FIRMWARE then return false, "固件不匹配" end
      local removed, why = purge_installation(steps)
      if not removed then return false, why end
    else
      local unregistered, why = unregister_autostart()
      if not unregistered then return false, why end
    end
    if not exec("rm -rf " .. CHAOS_DIR) then return false, "安装目录删除失败" end
    state.inject_settings, state.inject_launcher = true, true
    settings_dirty, launcher_dirty = true, true
    apply_settings_switch(true)
    apply_launcher_switch(true)
    log_lines = {}
    if steps.skipped then
      success_message = "已清理，请看日志"
      append_log("未发现归属凭据，已跳过" .. steps.skipped)
    else
      append_log(full and "Chaos 及模块数据已清除，可移除安装器表盘" or "安装目录已删除，请重启设备")
    end
    if AUTOSTART_SUPPORTED then append_log("自启动已撤销，请到管理器应用/重建") end
    return true
  end }
  local ok, err = start_runner(steps, full and "已彻底清除" or "清除完成")
  if not ok then set_status(err, V_ERR) end
end

local function run_autostart(register, auto_progress, visible_page)
  if runner then return end
  if register and not state.compatible then set_status("固件不匹配", V_ERR); return end
  local confirmation = pending_rc_backup
  pending_rc_backup = nil
  local snapshot
  if not register then
    local body, err = read_registration()
    if err then
      ui.auto_status:set { text = "启动片段不可读", text_color = V_ERR }
      append_log("[ERR] " .. err)
      return
    end
    if confirmation and confirmation.body ~= body then
      ui.auto_status:set { text = "片段已变化，请重试", text_color = V_TXT2 }
      return
    end
    if body and body ~= build_rc() then
      if not legacy_registration(body) then
        if visible_page ~= "auto" then return end
        local now = os.time()
        if not confirmation or now > confirmation.expires then
          pending_rc_backup = {body = body, expires = now + RC_CONFIRM_SECONDS}
          ui.auto_status:set { text = "再点取消，备份片段", text_color = V_TXT2 }
          append_log("再点「取消注册」将停用并备份 " .. RC_PATH)
          return
        end
      end
      snapshot = body
    end
  end
  local operation = function()
    local ready, reason = ready_for_changes()
    if not ready then return false, reason end
    -- Write only the selected registration. The manager regenerates its
    -- startup configuration after the user applies the change.
    if not register then return unregister_autostart(snapshot) end
    local ok, why = register_autostart()
    if ok then append_log("片段已注册；请去管理器点击应用/重建，未验证开机执行") end
    return ok, why
  end
  local ok, err = start_runner({ fast = direct_package, { name = "处理自启动片段", body = operation } },
    "请到管理器重建", auto_progress)
  if not ok then set_status(err, V_ERR) end
end

-- @CHAOS_PAGES@

-- ===== 启动 =====
local ready, reason = ready_for_changes()
if not ready then
  state.compatible, state.read_only, state.manual_only = false, true, true
  AUTOSTART_SUPPORTED = false
  state.preview_action = "无法部署 · 查看日志"
  append_log("设备版本 " .. state.detected_fw)
  log_file_api()
  append_log(reason)
else
  if not direct_package then exec("mkdir " .. CHAOS_DIR) end
  local saved = read_all(SETTINGS_ENTRY_CFG)
  if saved and #saved == 1 then state.inject_settings = saved:byte(1) ~= 0 end
  state.inject_launcher = read_all(LAUNCHER_CFG) ~= string.char(0)
  local resident = module_loaded()
  state.loaded, state.residency_unknown = resident == true, resident == nil
  if TARGET_DEVICE == "p65" then
    append_log("打开安装器时 Core " .. (resident == nil and "驻留未知" or resident and "已驻留" or "未加载"))
    if resident then
      append_log("注册 " .. registration_text(read_registration(CHAOS_DIR .. "/core-registration.state")))
    end
  end
  if not read_target then state.detected_fw, state.compatible = detect_firmware() end
  if not state.compatible then
    append_log("[WARN] 固件不匹配: " .. state.detected_fw .. "，需要 " .. TARGET_FIRMWARE)
  end
end

local ok, err = pcall(build_ui)
if not ok then
  print("[chaos-loader] UI 构建失败: " .. tostring(err))
end

-- N67 boot path: the loader is the resident watchface, so it is already
-- running when the device finishes booting. After one explicit deployment has
-- written boot-inject.cfg, schedule one automatic injection per boot.
if ok and NATIVE_LOADER and state.compatible and state.inject_launcher
    and not state.loaded and not state.load_pending then
  local boot_timer = optional_timer {
    period = 400, repeat_count = -1, paused = true,
    cb = function(timer)
      timer:delete()
      boot_timer = nil
      if runner or state.manual_only or not state.compatible or state.loaded or state.load_pending then return end
      if not state.inject_launcher or read_all(BOOT_INJECT_CFG) ~= string.char(1) then return end
      append_log("[BOOT] 开机自动注入 Chaos")
      refresh_log_label()
      install_core(true)
    end,
  }
  if boot_timer then boot_timer:resume() end
end

return {
  status = function() return state end,
}
