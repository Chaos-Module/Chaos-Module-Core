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

local function read_all(path, mode)
  if type(io) ~= "table" then return nil end
  local ok, fh = pcall(io.open, path, mode or "rb")
  if not ok or not fh then return nil, "无法打开 " .. path end
  local ok_read, body, message = pcall(fh.read, fh, "*a")
  local ok_close, closed = pcall(fh.close, fh)
  if not ok_read or not ok_close or not closed then return nil, "读取失败 " .. path end
  return body, message
end

local function exec(cmd)
  print("[chaos-loader] " .. cmd)
  local rc = os.execute(cmd)
  return rc == true or rc == 0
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

-- ===== 部署原语 =====

local function cooperate()
  local thread, main = coroutine.running()
  if thread and not main then coroutine.yield() end
end

local COPY_CHUNK = 65536

local function stage_resource(res, dest, expected)
  append_log("部署 " .. dest:match("[^/]+$"))
  local temporary = dest .. ".new"

  -- 优先从嵌入式资源读取
  local embedded_name = res:match("([^/]+)$")
  local body

  -- 按名称懒加载的代理表没有数组长度，不能用 # 判断包内资源数量。
  if EMBEDDED_RESOURCES and EMBEDDED_RESOURCES[embedded_name] then
    body = EMBEDDED_RESOURCES[embedded_name]
    append_log("[调试] ✓ 从嵌入资源读取: " .. #body .. " 字节")
  else
    -- 大文件本来就单独存放。打开失败不能证明打包时遗漏了资源。
    append_log("[资源] 包内文件 " .. embedded_name)
    if type(io) ~= "table" or type(io.open) ~= "function" then
      return false, "文件接口不可用 " .. embedded_name
    end
    local ok_src, src, _, code = pcall(io.open, res, "rb")
    if not ok_src then return false, "打开文件时发生异常 " .. embedded_name end
    if not src then
      if code == 2 then return false, "当前路径找不到 " .. embedded_name end
      if code == 13 then return false, "没有读取权限 " .. embedded_name end
      local reason = type(code) == "number" and (" (" .. tostring(code) .. ")") or ""
      return false, "无法打开 " .. embedded_name .. reason
    end
    -- A manifest bounds the allocation even for an oversized watchface file.
    -- Read one extra byte to distinguish an exact match from a truncated prefix.
    local ok_read, content = pcall(src.read, src, expected and expected.size + 1 or "*a")
    local ok_close, closed, close_err = pcall(src.close, src)
    if not ok_read or type(content) ~= "string" then
      return false, "读取失败 " .. embedded_name
    end
    if not ok_close or closed == false or (closed == nil and close_err ~= nil) then
      return false, "关闭失败 " .. embedded_name
    end
    body = content
    append_log("[调试] ✓ 从文件系统读取: " .. #body .. " 字节")
  end

  if not body or #body == 0 then
    append_log("[调试] 资源体为空或nil")
    return false, "资源为空 " .. res
  end

  -- 验证资源大小和校验和。sha256 仅在清单携带了 sha256 时计算：
  -- 纯 Lua 实现会把整份 body 复制一份再逐字建表，802KB 的 cube 包
  -- 会瞬间吃掉数 MB 堆，是部署期 OOM 的主要来源之一。
  if expected then
    append_log("[调试] 验证: 大小 " .. #body .. "/" .. expected.size)
    if #body > expected.size then return false, "资源超出清单大小 " .. embedded_name end
    if #body ~= expected.size then
      append_log("[调试] 大小不符!")
      return false, "资源大小不符 " .. res .. ": " .. #body .. " != " .. expected.size
    end
    if expected.sha256 then
      local actual_sha = sha256(body)
      append_log("[调试] SHA256: " .. actual_sha:sub(1, 16) .. "...")
      if actual_sha ~= expected.sha256 then
        append_log("[调试] 校验和不符!")
        return false, "资源校验失败 " .. res
      end
    end
    append_log("[调试] ✓ 验证通过")
  end

  -- 写入目标文件：分块写入，避免底层 write 一次性拷贝整份 body。
  append_log("[调试] 写入到: " .. temporary)
  local ok_out, out = pcall(io.open, temporary, "wb")
  if not ok_out or not out then
    append_log("[调试] 打开目标文件失败")
    return false, "无法暂存 " .. dest
  end

  local write_failed
  local offset = 1
  local length = #body
  while offset <= length do
    local chunk_end = offset + 65535
    if chunk_end > length then chunk_end = length end
    local ok_write, write_result = pcall(function() return out:write(body:sub(offset, chunk_end)) end)
    if not ok_write or not write_result then
      append_log("[调试] 分块写入失败于 " .. offset)
      write_failed = true
      break
    end
    offset = chunk_end + 1
  end
  local ok_close, closed = pcall(out.close, out)
  if write_failed or not ok_close or not closed then
    remove_file(temporary)
    return false, "写入失败"
  end
  append_log("[调试] ✓ 写入成功")

  append_log("[调试] 提交: " .. temporary .. " -> " .. dest)
  local committed, err = commit_file(temporary, dest)
  if not committed then
    append_log("[调试] 提交失败: " .. tostring(err))
    remove_file(temporary)
  else
    append_log("[调试] ✓ 提交成功")
    -- 部署完成即释放缓存，避免 21 份资源字符串全部常驻到流水线结束。
    if EMBEDDED_RESOURCES_DATA and EMBEDDED_RESOURCES_DATA[embedded_name] ~= nil then
      EMBEDDED_RESOURCES_DATA[embedded_name] = nil
    end
  end
  return committed, err
end

-- p67 exposes resident module names as the first CSV field in /proc/modules.
-- The optional P67 font compatibility endpoint can exist only while Core
-- is resident. Older deployments may also own the path. Neither permits reload.
-- 本项目不做 rmmod：卸载会留下悬空的 app 注册链。
local direct_package = (TARGET_DEVICE == "p67" and TARGET_FIRMWARE == "3.101.043")
                    or (TARGET_DEVICE == "p65" and TARGET_FIRMWARE == "3.100.031")
local function module_loaded()
  if NATIVE_LOADER then
    local ok, native = pcall(io.open, "/dev/chaos_core", "rb")
    if ok and native then native:close(); return true end
    return false
  end
  local modules, err = read_all("/proc/modules", "r")
  if type(modules) == "string" and not err then
    for line in modules:gmatch("[^\r\n]+") do
      if line:match("^%s*([^,%s]+)") == MODULE_NAME then return true end
    end
    -- The legacy module can coexist with a procfs that does not list this name.
    local ok, legacy = pcall(io.open, DEVICE_PATH, "rb")
    if ok and legacy then legacy:close(); return true end
    -- P67 procfs can interleave records during concurrent registrations.
    -- A torn read is never evidence that a second load or removal is safe.
    if direct_package and modules:find("\0", 1, true) then return nil end
    return false
  end
  local ok, legacy = pcall(io.open, DEVICE_PATH, "rb")
  if ok and legacy then legacy:close(); return true end
  return nil -- unknown is never permission to insmod or delete resident assets
end

local active_progress
-- A slice spans files. A missing, coarse or frozen clock must not turn a
-- large package into a single callback. Check only between bounded IO calls.
local clock = type(os.clock) == "function" and os.clock
local function slice_time()
  if clock then
    local ok, value = pcall(clock)
    if ok and type(value) == "number" then return value end
    clock = nil
  end
  return nil
end
local slice_start, slice_bytes
local function checkpoint(n)
  slice_bytes = slice_bytes + n
  if slice_bytes >= 24576 or (slice_start and (slice_time() or slice_start) - slice_start >= 0.006) then
    cooperate()
  end
end

local function stop_runner(timer, ok, message)
  timer:delete()
  if runner == timer then runner = nil end
  active_step = nil
  if active_progress then
    -- A deferred purge is a completed decision, not a running operation.
    -- Leave the explanatory status text, but remove the stale white strip so
    -- the page cannot look frozen while the user restarts the device.
    if not ok and active_pipeline and active_pipeline.notice
        and active_progress.dismiss then
      active_progress.dismiss()
    else
      active_progress.finish(ok)
    end
    active_progress = nil
  end
  state.last_result = ok
  state.last_message = ok and success_message or message
  append_log((ok and "[OK] " or "[ERR] ") .. tostring(state.last_message))
  if ok then
    ui.action_label:set { text = success_message, text_color = V_TXT }
    if ui.auto_status then ui.auto_status:set { text = autostart_text(), text_color = V_TXT2 } end
  else
    ui.action_label:set { text = active_pipeline.notice or "失败，请查看日志", text_color = V_ERR }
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
    if not active_pipeline.fast then return end
  end
  if active_pipeline.fast then
    slice_start, slice_bytes = slice_time(), 0
  end
  local ok, result, why = coroutine.resume(active_step)
  if not ok then stop_runner(timer, false, "失败: " .. tostring(result)); return end
  if coroutine.status(active_step) ~= "dead" then return end
  active_step = nil
  if result == false then stop_runner(timer, false, tostring(why or "失败")); return end
  if active_progress and active_index < #active_pipeline then
    if item.percent then active_progress.steps(item.percent, 100)
    else active_progress.steps(active_index, #active_pipeline) end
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
    period = steps.fast and 2 or 20, repeat_count = -1, paused = true,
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
