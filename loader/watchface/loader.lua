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

-- @CHAOS_PRESENTATION@
-- build.py inserts the version from the same Cargo package that builds Core.
local CORE_VERSION = false -- @CHAOS_CORE_VERSION@
local CHAOS_DIR = "/data/chaos"
local CORE_KO_PATH = CHAOS_DIR .. "/chaos_core.ko"
local ASSETS_DIR = false -- @CHAOS_ASSET_DIR@
local PAYLOADS = false -- @CHAOS_PAYLOADS@
local NATIVE_LOADER = false -- @CHAOS_NATIVE_LOADER@
local AUTOSTART_SUPPORTED = TARGET_DEVICE == "p67"
local MODULE_NAME = "chaos_core"
local DEVICE_PATH = "/dev/chaos"
local SETTINGS_CFG = CHAOS_DIR .. "/loader.cfg"
-- 系统设置页那一行由 Core 的 settings_entry 注入，这个文件是它的开关。
local SETTINGS_ENTRY_CFG = CHAOS_DIR .. "/settings.cfg"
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

if NATIVE_LOADER then
  -- Keep failed-cleanup owners rooted even if this installer is reloaded in
  -- the same Lua environment. Only confirmed MPU disable releases an owner.
  local key = "__chaos_n67_staging_owners"
  local owners = rawget(_G, key)
  if type(owners) ~= "table" then owners = {}; rawset(_G, key, owners) end
  state.native_staging_owners = owners
end
-- ===== 基础 IO =====

local function read_all(path, mode)
  if type(io) ~= "table" then return nil end
  local fh = io.open(path, mode or "rb")
  if not fh then return nil, "无法打开 " .. path end
  local ok, body, message = pcall(fh.read, fh, "*a")
  local closed, result = pcall(fh.close, fh)
  if not ok or not closed or not result then return nil, "读取失败 " .. path end
  return body, message
end

local function settings_state_text()
  if not state.inject_settings then return "已关闭，可开启「注入到设置」后更新" end
  local raw = read_all(SETTINGS_STATE, "rb")
  if type(raw) ~= "string" or #raw < 1 then return "未执行" end
  return SETTINGS_STATE_TEXT[raw:byte(1)] or "未知"
end

local function exec(cmd)
  print("[chaos-loader] " .. cmd)
  local rc = os.execute(cmd)
  return rc == true or rc == 0
end

local function write_raw(path, body)
  if read_all(path) == body then return true end
  local f = io.open(path, "wb")
  if not f then return false, "无法写入 " .. path end
  local ok, value = pcall(f.write, f, body)
  local closed, result = pcall(f.close, f)
  if not ok or not value or not closed or not result then
    return false, "写入失败 " .. path
  end
  return true
end

local function remove_file(path)
  local ok, result = pcall(os.remove, path)
  return ok and result
end

local function commit_file(temporary, path)
  if type(os.rename) ~= "function" then return false, "系统不支持原子替换" end
  local ok, result = pcall(os.rename, temporary, path)
  if not ok or not result then return false, "提交失败 " .. path end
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

-- ===== 部署原语 =====

local function cooperate()
  local thread, main = coroutine.running()
  if thread and not main then coroutine.yield() end
end

local COPY_CHUNK = 65536

local function stage_resource(res, dest)
  append_log("部署 " .. dest:match("[^/]+$"))
  local temporary = dest .. ".new"
  local src = io.open(res, "rb")
  if not src then return false, "无法读取 " .. res end
  local out = io.open(temporary, "wb")
  if not out then src:close(); return false, "无法暂存 " .. dest end
  local ok, wrote, why = pcall(function()
    while true do
      local chunk, err = src:read(COPY_CHUNK)
      if err then return false, "读取失败" end
      if chunk == nil then break end
      if #chunk == 0 or not out:write(chunk) then return false, "写入失败" end
      cooperate()
    end
    return true
  end)
  local closed, result = pcall(out.close, out)
  local src_closed, src_result = pcall(src.close, src)
  if not ok or not wrote or not closed or not result or not src_closed or not src_result then
    remove_file(temporary)
    return false, why or "暂存失败"
  end
  local committed, err = commit_file(temporary, dest)
  if not committed then remove_file(temporary) end
  return committed, err
end

-- p67 exposes resident module names as the first CSV field in /proc/modules.
-- Core does not create /dev/chaos; retain that probe only for a legacy module.
-- 本项目不做 rmmod：卸载会留下悬空的 app 注册链。
local function module_loaded()
  if NATIVE_LOADER then
    local native = io.open("/dev/chaos_core", "rb")
    if native then native:close(); return true end
    return false
  end
  local modules, err = read_all("/proc/modules", "r")
  if type(modules) == "string" and not err then
    for line in modules:gmatch("[^\r\n]+") do
      if line:match("^%s*([^,%s]+)") == MODULE_NAME then return true end
    end
    -- The legacy module can coexist with a procfs that does not list this name.
    local legacy = io.open(DEVICE_PATH, "rb")
    if legacy then legacy:close(); return true end
    return false
  end
  local legacy = io.open(DEVICE_PATH, "rb")
  if legacy then legacy:close(); return true end
  return nil -- unknown is never permission to insmod or delete resident assets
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

-- Compare against known outputs without importing legacy scripts or requiring
-- a platform-specific hash command.
local function sha256(body)
  local constants = {
    0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,
    0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,
    0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,
    0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,
    0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,
    0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,
    0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,
    0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2,
  }
  local mask = 0xffffffff
  local function rotate(word, bits)
    return ((word >> bits) | (word << (32 - bits))) & mask
  end
  local length = #body
  body = body .. "\128" .. string.rep("\0", (55 - length) % 64)
      .. string.pack(">I4I4", 0, length * 8)
  local hash = {0x6a09e667,0xbb67ae85,0x3c6ef372,0xa54ff53a,0x510e527f,0x9b05688c,0x1f83d9ab,0x5be0cd19}
  local words = {}
  for offset = 1, #body, 64 do
    for i = 1, 16 do
      words[i] = string.unpack(">I4", body, offset + (i - 1) * 4)
    end
    for i = 17, 64 do
      local left, right = words[i-15], words[i-2]
      local s0 = rotate(left, 7) ~ rotate(left, 18) ~ (left >> 3)
      local s1 = rotate(right, 17) ~ rotate(right, 19) ~ (right >> 10)
      words[i] = (words[i-16] + s0 + words[i-7] + s1) & mask
    end
    local a,b,c,d,e,f,g,h = table.unpack(hash)
    for i = 1, 64 do
      local s1 = rotate(e, 6) ~ rotate(e, 11) ~ rotate(e, 25)
      local choose = (e & f) ~ ((~e) & g)
      local t1 = (h + s1 + choose + constants[i] + words[i]) & mask
      local s0 = rotate(a, 2) ~ rotate(a, 13) ~ rotate(a, 22)
      local majority = (a & b) ~ (a & c) ~ (b & c)
      h,g,f,e,d,c,b,a = g,f,e,(d + t1) & mask,c,b,a,(t1 + s0 + majority) & mask
    end
    for i, word in ipairs({a,b,c,d,e,f,g,h}) do hash[i] = (hash[i] + word) & mask end
  end
  return string.format("%08x%08x%08x%08x%08x%08x%08x%08x", table.unpack(hash))
end

local function read_registration(path)
  local f, err, code = io.open(path or RC_PATH, "rb")
  if not f then
    if code == 2 then return nil end -- ENOENT, not an unreadable foreign file
    return nil, err or "无法确认启动片段"
  end
  local ok, body, problem = pcall(f.read, f, 65537)
  local closed, result = pcall(f.close, f)
  if not ok or problem or not closed or not result or (body and #body > 65536) then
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

local function autostart_text()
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

local function register_autostart()
  if not AUTOSTART_SUPPORTED then return false, "当前目标不支持开机加载片段" end
  local body, err = read_registration()
  if err then return false, err end
  if body and body ~= build_rc() then return false, "请先取消现有注册并在管理器重建" end
  if body == build_rc() then return true end -- idempotent: no probe/flash write
  local ready, why = manager_ready()
  if not ready then return false, why end
  local ok, problem = write_file(RC_PATH, build_rc())
  if not ok then return false, problem end
  return true
end

-- Reset user data without uninstalling code or invalidating image paths held
-- by the resident Core. Keep all asset generations, including legacy paths.
local RESET_LIST = CHAOS_DIR .. "/.reset-list"
local RESET_TRASH = CHAOS_DIR .. "/.reset-trash"
local function reset_entries()
  if not exec("ls " .. CHAOS_DIR .. " > " .. RESET_LIST) then
    remove_file(RESET_LIST)
    return nil, "无法读取清理目录"
  end
  local f = io.open(RESET_LIST, "rb")
  if not f then return nil, "无法读取清理列表" end
  local ok, raw, read_error = pcall(f.read, f, 65537)
  local closed, result = pcall(f.close, f)
  local removed = remove_file(RESET_LIST)
  if not ok or read_error or not closed or not result or not removed or type(raw) ~= "string" or #raw > 65536 then
    return nil, "清理列表读取失败"
  end
  raw = raw:gsub("\r\n", "\n")
  -- Exact target NSH emits '<directory>:\n', then ' <name>[/]\n'.
  local header = CHAOS_DIR .. ":\n"
  if raw:sub(1, #header) ~= header or raw:sub(-1) ~= "\n" then return nil, "清理目录格式异常" end
  local entries = {}
  for line in raw:sub(#header + 1):gmatch("[^\n]+") do
    local name = line:match("^ (.+)$")
    if not name then return nil, "清理目录项异常" end
    local directory = name:sub(-1) == "/"
    if directory then name = name:sub(1, -2) end
    if name ~= "." and name ~= ".." and name ~= ".reset-list" then
      if name == "" or name:find("/", 1, true) or name:find("%c") or name:find(" ->", 1, true) then
        return nil, "清理目录项不支持"
      end
      local registration_backup = name == LEGACY_RC_BACKUP_NAME or name == RC_BACKUP_NAME
          or name:match("^%.autorun%-chaos%.sh%.bak%.%d+$")
      if name ~= "assets" and name ~= "chaos_core.ko" and not registration_backup then
        entries[#entries + 1] = {name = name, directory = directory}
      end
    end
  end
  return entries
end

local function clear_user_data()
  local entries, err = reset_entries()
  if not entries then return false, err end
  -- All shell paths are fixed. Move arbitrary directory names using the Lua
  -- file API before removing the fixed trash path; never interpolate names.
  for _, entry in ipairs(entries) do
    if entry.name == ".reset-trash" then
      if not exec("rm -rf " .. RESET_TRASH) then return false, "残留数据清除失败" end
    end
  end
  for _, entry in ipairs(entries) do
    if entry.name ~= ".reset-trash" then
      local path = CHAOS_DIR .. "/" .. entry.name
      if entry.directory then
        local ok, result = pcall(os.rename, path, RESET_TRASH)
        if not ok or not result then return false, "数据目录清理失败" end
        if not exec("rm -rf " .. RESET_TRASH) then return false, "数据目录删除失败" end
      elseif not remove_file(path) then
        return false, "数据文件清理失败"
      end
      cooperate()
    end
  end
  local remaining, why = reset_entries()
  if not remaining then return false, why end
  if #remaining > 0 then return false, "部分数据未清除" end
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
  local file = io.open("/dev/chaos_core", "wb")
  if not file then return false, "Core控制入口未就绪" end
  local wrote, value = pcall(file.write,file,"R")
  local closed, result = pcall(file.close,file)
  if not wrote or not value or not closed or not result then return false, "Core页面注册失败" end
  local status = io.open("/dev/chaos_core", "rb")
  if not status then return false, "Core状态不可读" end
  local raw = status:read(12);status:close()
  if not raw or #raw~=12 or raw:sub(1,4)~="CHN1" or raw:sub(5,8)~=string.rep("\0",4) or raw:byte(9)~=1 then
    return false, "Core页面注册未确认"
  end
  return true
end
local function detect_firmware()
  if NATIVE_LOADER then return TARGET_FIRMWARE, native_identity() end
  local path = CHAOS_DIR .. "/firmware.txt"
  if not exec("getprop ro.build.version > " .. path) then return "未知", false end
  local version = (read_all(path) or ""):gsub("%s+$", "")
  remove_file(path)
  return version ~= "" and version or "未知", version == TARGET_FIRMWARE
end

-- ===== 安装流水线：每步一拍，让界面在步骤之间转一圈 =====
local function deployment_steps()
  return {
    { name = "1 部署独立资源", body = function()
        -- Use one-level fixed paths on both targets. A nonzero mkdir result
        -- can mean EEXIST; staged writes report actual deployment failures.
        exec("mkdir " .. CHAOS_DIR)
        exec("mkdir " .. CHAOS_DIR .. "/assets")
        exec("mkdir " .. ASSETS_DIR)
        for _, name in ipairs(CORE_ASSETS) do
          local ok, err = stage_resource(SCRIPT_PATH .. name, ASSETS_DIR .. "/" .. name)
          if not ok then return false, err end
        end
        return true
      end },
    { name = "2 保存选项", body = function()
        -- Existing preferences survive updates unless the user changed a switch.
        if (state.loaded or module_loaded() ~= false) and not settings_dirty then return true end
        local value = string.char(state.inject_settings and 1 or 0)
        local ok, err = write_file(SETTINGS_CFG, value)
        if not ok then return false, err end
        return write_file(SETTINGS_ENTRY_CFG, value)
      end },
    { name = "3 提交核心", body = function()
        -- Commit last. New KO references only the deployed asset directory.
        if NATIVE_LOADER then
          for _, name in ipairs({"n67-stage1.bin","chaos_core.n67b","n67_backend.bin"}) do
            local ok, err=stage_resource(SCRIPT_PATH..name,CHAOS_DIR.."/"..name)
            if not ok then return false,err end
          end
        end
        return stage_resource(SCRIPT_PATH .. "chaos_core.bin", CORE_KO_PATH)
      end },
    { name = "4 加载或等待重启", body = function()
        local loaded = module_loaded()
        if state.loaded or loaded ~= false then
          state.loaded, state.update_pending = state.loaded or loaded == true, true
          success_message = "已更新，请重启"
          append_log("仅更新磁盘；驻留Core保持运行，重启生效")
          return true
        end
        if NATIVE_LOADER then
          local ok, why = load_native_core()
          if not ok then return false, why end
          success_message = "已注入Chaos"
          return true
        end
        if not exec("insmod " .. CORE_KO_PATH .. " " .. MODULE_NAME) then
          return false, "insmod失败，请查看日志"
        end
        state.loaded = true -- insmod returned; app registration remains asynchronous
        success_message = "已注入Chaos"
        return true
      end },
  }
end

local active_progress

local function stop_runner(timer, ok, message)
  timer:delete()
  if runner == timer then runner = nil end
  active_step = nil
  if active_progress then
    active_progress.finish(ok)
    active_progress = nil
  end
  append_log((ok and "[OK] " or "[ERR] ") .. tostring(message))
  if ok then
    ui.action_label:set { text = success_message, text_color = V_TXT }
    if ui.auto_status then ui.auto_status:set { text = autostart_text(), text_color = V_TXT2 } end
  else
    ui.action_label:set { text = "失败，请查看日志", text_color = V_ERR }
    if ui.auto_status then ui.auto_status:set { text = "失败，请查看日志", text_color = V_ERR } end
  end
  refresh_log_label()
end

local function run_next_step(timer)
  if active_progress then active_progress.tick() end
  local item = active_pipeline[active_index]
  if not item then
    stop_runner(timer, true, "运行完成")
    return
  end
  if not active_step then
    ui.action_label:set { text = item.name, text_color = V_TXT }
    active_step = coroutine.create(item.body)
    return
  end
  local ok, result, why = coroutine.resume(active_step)
  if not ok then stop_runner(timer, false, "失败: " .. tostring(result)); return end
  if coroutine.status(active_step) ~= "dead" then return end
  active_step = nil
  if result == false then stop_runner(timer, false, tostring(why or "失败")); return end
  if active_progress and active_index < #active_pipeline then
    active_progress.steps(active_index, #active_pipeline)
  end
  active_index = active_index + 1
end

local function start_runner(steps, message, progress)
  if runner then return false, "正在运行" end
  active_pipeline = steps
  success_message = message or "已完成"
  active_index = 1
  active_step = nil
  ui.action_label:set { text = "正在准备，请稍候", text_color = V_TXT }
  local timer = lvgl.Timer {
    period = 20, repeat_count = -1, paused = true,
    cb = function(t)
      local ok, message = pcall(run_next_step, t)
      if not ok then stop_runner(t, false, "运行失败: " .. tostring(message)) end
    end,
  }
  if not timer then return false, "无法创建定时器" end
  runner = timer
  active_progress = progress or ui.install_progress
  if active_progress then active_progress.begin() end
  timer:resume()
  return true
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
    local unregistered, why = unregister_autostart()
    if not unregistered then return false, why end
    local cleared, problem = clear_user_data()
    if not cleared then return false, problem end
    state.inject_settings, state.inject_launcher = true, true
    settings_dirty = true
    apply_settings_switch(true)
    apply_launcher_switch(true)
    log_lines = {}
    append_log("配置和数据已清除；运行文件保留")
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
exec("mkdir " .. CHAOS_DIR)
detect_language()
local saved = read_all(SETTINGS_ENTRY_CFG)
if saved and #saved == 1 then state.inject_settings = saved:byte(1) ~= 0 end
local resident = module_loaded()
state.loaded, state.residency_unknown = resident == true, resident == nil
state.detected_fw, state.compatible = detect_firmware()
if not state.compatible then
  append_log("[WARN] 固件不匹配: " .. state.detected_fw .. "，需要 " .. TARGET_FIRMWARE)
end

local ok, err = pcall(build_ui)
if not ok then
  print("[chaos-loader] UI 构建失败: " .. tostring(err))
end

return {
  status = function() return state end,
}
