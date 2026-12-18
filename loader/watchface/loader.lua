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

-- 立即验证所有 os 函数是否正确恢复（用于调试）
print("[chaos-loader] os.recover: " .. tostring(_G._p67_recover_result))
print("[chaos-loader] os.execute type: " .. type(os.execute))
print("[chaos-loader] os.remove type: " .. type(os.remove))
print("[chaos-loader] os.rename type: " .. type(os.rename))
if type(os.execute) == "function" then
  print("[chaos-loader] os.execute=" .. tostring(os.execute))
end
if type(os.remove) == "function" then
  print("[chaos-loader] os.remove=" .. tostring(os.remove))
end
if type(os.rename) == "function" then
  print("[chaos-loader] os.rename=" .. tostring(os.rename))
end

-- @CHAOS_COMPAT_END@
-- build.py inserts the version from the same Cargo package that builds Core.
local CORE_VERSION = false -- @CHAOS_CORE_VERSION@
local CHAOS_DIR = "/data/chaos"
local CORE_KO_PATH = CHAOS_DIR .. "/chaos_core.ko"
local ASSETS_DIR = false -- @CHAOS_ASSET_DIR@
local PAYLOADS = false -- @CHAOS_PAYLOADS@
local NATIVE_LOADER = false -- @CHAOS_NATIVE_LOADER@
local read_target = false -- @CHAOS_READ_TARGET@
local AUTOSTART_SUPPORTED = TARGET_DEVICE == "p67"
local MODULE_NAME = "chaos_core"
local DEVICE_PATH = "/dev/chaos"
local SETTINGS_CFG = CHAOS_DIR .. "/loader.cfg"
-- 系统设置页那一行由 Core 的 settings_entry 注入，这个文件是它的开关。
local SETTINGS_ENTRY_CFG = CHAOS_DIR .. "/settings.cfg"
local LAUNCHER_CFG = CHAOS_DIR .. "/launcher.cfg"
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

-- ===== 语言探测（沿用旧安装器验证过的属性列表） =====
local LANG_OUTPUT = "/data/chaos/lang.txt"
local lang_zh, lang_seen = false, false

local function detect_language()
  local candidates = {
    "persist.locale", "ro.system.language", "persist.sys.language",
    "persist.sys.locale", "ro.product.locale", "sys.language",
    "ro.product.language", "persist.sys.language_code", "ro.miwear.language",
  }
  for _, k in ipairs(candidates) do
    exec("getprop " .. k .. " > " .. LANG_OUTPUT)
    local raw = read_all(LANG_OUTPUT, "r")
    if type(raw) == "string" and #raw > 0 then
      local v = raw:gsub("%s+$", "")
      if #v > 0 then
        lang_seen = true
        if not lang_zh and (v:match("zh") or v:match("CN") or v:match("Chinese")) then
          lang_zh = true
        end
      end
    end
  end
  exec("rm -f " .. LANG_OUTPUT)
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
  local path = CHAOS_DIR .. "/firmware.txt"
  if not exec("getprop ro.build.version > " .. path) then return "未知", false end
  local version = (read_all(path) or ""):gsub("%s+$", "")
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
-- ===== 表盘包目录解析 =====
-- p67-4.103.053 注入的 SCRIPT_PATH 是 io.open 读不了的虚拟前缀（B:1/_lua/_Lua/），
-- 但安装后的包文件实际落在 /data/app/watchface/market/<id>/。优先信任 SCRIPT_PATH，
-- 读不到 chaos_core.bin 时用 nsh 列目录发现真实解包位置。
-- 注意：nsh 在 os.execute 内支持 > 重定向，但 find -type d 兼容性差；
--       改用 ls 枚举条目名，配合逐一 io.open 探测，始终写到 /tmp/ 保证可写。
local MARKET_ROOT = "/data/app/watchface/market"

local function path_readable(path)
  local ok, fh = pcall(io.open, path, "rb")
  if ok and fh then fh:close(); return true end
  return false
end

-- 安装器以 _lua/_Lua/<name> 打包所有资源；设备解压时保留该子路径，
-- 所以包内文件的真实位置是 MARKET_ROOT/<id>/_lua/_Lua/<name>，
-- 而非 MARKET_ROOT/<id>/<name>。每次探测都同时检查两种布局。
local LUA_SUBDIR = "_lua/_Lua/"

local function probe_dir(base)
  -- base 末尾含 /
  if path_readable(base .. LUA_SUBDIR .. "chaos_core.bin") then
    return base .. LUA_SUBDIR
  end
  if path_readable(base .. "chaos_core.bin") then
    return base
  end
  return nil
end

local function resolve_package_dir()
  append_log("[调试] SCRIPT_PATH=" .. tostring(SCRIPT_PATH))
  -- 1. 非虚拟路径：SCRIPT_PATH 直接可读（其他固件）
  if type(SCRIPT_PATH) == "string" then
    if path_readable(SCRIPT_PATH .. "chaos_core.bin") then
      append_log("[调试] 包目录: SCRIPT_PATH")
      return SCRIPT_PATH
    end
    append_log("[调试] SCRIPT_PATH 下无 chaos_core.bin")
  end
  -- 2. ls 枚举 market 子目录。
  --    写到 /data/chaos/（由 mkdir 步骤保证存在）而非 /tmp/（NuttX 无此目录）。
  local listing_path = CHAOS_DIR .. "/market.lst"
  pcall(os.remove, listing_path)
  os.execute("ls " .. MARKET_ROOT .. " > " .. listing_path)
  local listing = read_all(listing_path, "r")
  append_log("[调试] ls结果: " .. tostring(listing and listing:gsub("\n","\\n") or "nil"))
  if type(listing) == "string" then
    for entry in listing:gmatch("[^%s\r\n]+") do
      local base = MARKET_ROOT .. "/" .. entry .. "/"
      local found = probe_dir(base)
      if found then
        append_log("[调试] 包目录(ls): " .. found)
        return found
      end
    end
  end
  -- 3. find 兜底：搜 chaos_core.bin，从完整路径倒推目录。
  local find_path = CHAOS_DIR .. "/core_loc.lst"
  pcall(os.remove, find_path)
  os.execute("find " .. MARKET_ROOT .. " -name chaos_core.bin > " .. find_path)
  local found_text = read_all(find_path, "r")
  if type(found_text) == "string" then
    for raw_line in found_text:gmatch("[^\r\n]+") do
      local line = raw_line:match("^%s*(.-)%s*$")
      local dir = line:match("^(.*)/[^/]+$")
      if dir and dir ~= "" and dir ~= MARKET_ROOT then
        append_log("[调试] 包目录(find): " .. dir .. "/")
        return dir .. "/"
      end
    end
  end
  -- 4. 已知包 id 兜底（从历史崩溃栈帧提取）；同时检查 _lua/_Lua/ 子目录
  for _, id in ipairs({"979820260926", "926029268329296"}) do
    local base = MARKET_ROOT .. "/" .. id .. "/"
    local found = probe_dir(base)
    if found then
      append_log("[调试] 包目录(hardcoded): " .. found)
      return found
    end
  end
  append_log("[调试] 未找到包目录")
  return nil
end

-- ===== 包内大文件复制 =====
-- p67-4.103.053：
--   • io.open 对 market 目录无读权限
--   • find / ls 重定向不可用（find 命令不存在，ls > 重定向无效）
--   • SCRIPT_PATH（如 B:6/_lua/_Lua/）对 io.open 不可读，
--     但 nsh cp 命令可以直接使用该路径（LVGL src= 也用这条路径加载图片）
-- 因此：直接 cp SCRIPT_PATH/<name> → dest.new → mv dest，完全绕过 io.open。
-- @CHAOS_COMPAT_END@
-- 按清单分块校验可读的暂存文件，再提交到目标路径。
-- Read back the staged destination in small blocks. Avoid holding an entire
-- Cube in Lua alongside the resident modules and the compositor's buffers.
local function staged_matches(path, expected)
  if not expected then return false end
  local ok, file = pcall(io.open, path, "rb")
  if not ok or not file then return false end
  local left, a, b = expected.size, 1, 0
  local valid, matches = pcall(function()
    while left > 0 do
      local chunk, err = file:read(math.min(left, 2048))
      if err or not chunk or #chunk == 0 or #chunk > left then return false end
      -- 2048 bytes keep both intermediate sums below 2^31.
      for i = 1, #chunk do
        a = a + chunk:byte(i)
        b = b + a
      end
      a, b = a % 65521, b % 65521
      left = left - #chunk
      if left > 0 and left % 65536 < #chunk then cooperate() end
    end
    local extra, err = file:read(1)
    return not extra and not err and b * 65536 + a == expected.adler32
  end)
  local closed, result = pcall(file.close, file)
  return valid and matches and closed and result
end

-- @CHAOS_COMPAT_BEGIN@
local function deploy_via_cp(name, dest)
  append_log("[调试] cp方式部署 " .. name)
  local tmp = dest .. ".new"
  pcall(os.remove, tmp)
  -- 源路径优先级：
  -- 1. resolve_package_dir（其他固件/非虚拟路径）
  -- 2. SCRIPT_PATH（p67-4.103.053 虚拟路径，nsh cp 可用）
  local package_dir = resolve_package_dir()
  local src
  if package_dir then
    src = package_dir .. name
    append_log("[调试] 源路径(resolve): " .. src)
  elseif type(SCRIPT_PATH) == "string" then
    src = SCRIPT_PATH .. name
    append_log("[调试] 源路径(SCRIPT_PATH): " .. src)
  else
    return false, "无法确定源路径: " .. name
  end
  if not exec("cp " .. src .. " " .. tmp) then
    pcall(os.remove, tmp)
    return false, "cp 失败: " .. src
  end
  if not staged_matches(tmp, PAYLOADS and PAYLOADS[name]) then
    pcall(os.remove, tmp)
    return false, "暂存资源校验失败 " .. name
  end
  if not exec("mv " .. tmp .. " " .. dest) then
    pcall(os.remove, tmp)
    return false, "mv 失败: " .. dest
  end
  append_log("[调试] ✓ cp部署成功: " .. dest)
  return true
end

-- @CHAOS_COMPAT_END@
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
  local out = io.open(tmp, "wb")
  if not out then src:close(); return false, "自启动核心无法写入" end
  local left = expected.size
  while left > 0 do
    local chunk = src:read(math.min(left, 16384))
    if not chunk or #chunk == 0 or not out:write(chunk) then break end
    left = left - #chunk
    if left % 65536 < #chunk then cooperate() end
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
local function deployment_steps()
  return {
-- @CHAOS_COMPAT_BEGIN@
    { name = "1 部署独立资源", body = function()
-- @CHAOS_DIRECT_043@
    { name = "1 检查安装器", body = function()
-- @CHAOS_COMPAT_END@
        local ready, why = ready_for_changes()
        if not ready then return false, why end
-- @CHAOS_COMPAT_BEGIN@
        -- Use one-level fixed paths on both targets. A nonzero mkdir result
        -- can mean EEXIST; staged writes report actual deployment failures.
        exec("mkdir " .. CHAOS_DIR)
        exec("mkdir " .. CHAOS_DIR .. "/assets")
        exec("mkdir " .. ASSETS_DIR)
        -- P67 通过包内文件投递，避免 Lua 同时持有资源与模块映像。
        for _, name in ipairs(CORE_ASSETS) do
          local is_embedded = EMBEDDED_RESOURCES and EMBEDDED_RESOURCES[name]
          local ok, err
          if is_embedded then
            ok, err = stage_resource(name, ASSETS_DIR .. "/" .. name)
          else
            ok, err = deploy_via_cp(name, ASSETS_DIR .. "/" .. name)
          end
          if not ok then return false, err end
        end
-- @CHAOS_DIRECT_043@
        if type(SCRIPT_PATH) ~= "string" or SCRIPT_PATH:gsub("/+", "/") ~= ASSETS_DIR .. "/" then
          return false, "安装器目录不匹配"
        end
        exec("mkdir " .. CHAOS_DIR)
        for _, name in ipairs(CORE_ASSETS) do
          local file = io.open(ASSETS_DIR .. "/" .. name, "rb")
          if not file then return false, "缺少资源 " .. name end
          file:close()
        end
-- @CHAOS_COMPAT_END@
        return true
      end },
    { name = "2 保存选项", body = function()
        local ready, why = ready_for_changes()
        if not ready then return false, why end
        -- Existing preferences survive updates unless the user changed a switch.
        local fresh = not state.loaded and module_loaded() == false
        local function save_launcher()
          if not fresh and not launcher_dirty then return true end
          return write_file(LAUNCHER_CFG, string.char(state.inject_launcher and 1 or 0))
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
        -- chaos_core.bin 同样用 cp 绕过 Lua io 沙箱。
        if NATIVE_LOADER then
          for _, name in ipairs({"n67-stage1.bin","chaos_core.n67b","n67_backend.bin"}) do
            local ok, err = deploy_via_cp(name, CHAOS_DIR .. "/" .. name)
            if not ok then return false, err end
          end
        end
        return deploy_via_cp("chaos_core.bin", CORE_KO_PATH)
      end },
-- @CHAOS_DIRECT_043@
    { name = "3 校验核心", body = function()
        if not staged_matches(PACKAGE_CORE, PAYLOADS["chaos_core.bin"]) then
          return false, "核心校验失败"
        end
        -- A previously registered startup script still uses the private KO.
        if read_registration() == build_rc() then return sync_boot_core() end
        return true
      end },
-- @CHAOS_COMPAT_END@
    { name = "4 加载或等待重启", body = function()
        local ready, why = ready_for_changes()
        if not ready then return false, why end
        local loaded = module_loaded()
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
-- @CHAOS_COMPAT_BEGIN@
        if not exec("insmod " .. CORE_KO_PATH .. " " .. MODULE_NAME) then
-- @CHAOS_DIRECT_043@
        if not exec("insmod " .. PACKAGE_CORE .. " " .. MODULE_NAME) then
-- @CHAOS_COMPAT_END@
          return false, "insmod失败，请查看日志"
        end
        state.loaded = true -- insmod returned; app registration remains asynchronous
        success_message = "已注入Chaos"
        return true
      end },
  }
end

local function install_core()
  state.loaded = state.loaded or module_loaded()
  local ok, err = start_runner(deployment_steps())
  if not ok then
    append_log("[ERR] " .. tostring(err))
    refresh_log_label()
  end
end

local function reset_data(apply_settings_switch, apply_launcher_switch)
  local ok, err = start_runner({ { name = "正在清除数据", body = function()
    local ready, reason = ready_for_changes()
    if not ready then return false, reason end
    local unregistered, why = unregister_autostart()
    if not unregistered then return false, why end
    if not exec("rm -rf " .. CHAOS_DIR) then return false, "安装目录删除失败" end
    state.inject_settings, state.inject_launcher = true, true
    settings_dirty, launcher_dirty = true, true
    apply_settings_switch(true)
    apply_launcher_switch(true)
    log_lines = {}
    append_log("安装目录已删除，请重启设备")
    if AUTOSTART_SUPPORTED then append_log("自启动已撤销，请到管理器应用/重建") end
    return true
  end } }, "清除完成")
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
  local ok, err = start_runner({ { name = "处理自启动片段", body = operation } },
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
  exec("mkdir " .. CHAOS_DIR)
  detect_language()
  local saved = read_all(SETTINGS_ENTRY_CFG)
  if saved and #saved == 1 then state.inject_settings = saved:byte(1) ~= 0 end
  state.inject_launcher = read_all(LAUNCHER_CFG) ~= string.char(0)
  local resident = module_loaded()
  state.loaded, state.residency_unknown = resident == true, resident == nil
  if not read_target then state.detected_fw, state.compatible = detect_firmware() end
  if not state.compatible then
    append_log("[WARN] 固件不匹配: " .. state.detected_fw .. "，需要 " .. TARGET_FIRMWARE)
  end
end

local ok, err = pcall(build_ui)
if not ok then
  print("[chaos-loader] UI 构建失败: " .. tostring(err))
end

return {
  status = function() return state end,
}
