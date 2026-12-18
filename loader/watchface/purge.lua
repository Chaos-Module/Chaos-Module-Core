-- Included only in the P67 043 installer. /data/cube may also contain
-- unrelated applications. Never pass the shared root to a recursive command.
local function purge_installation(steps)
  local ap = "@CHAOS_PURGE_AP@"
  local header = "chaos-cube 1 " .. TARGET_DEVICE .. "-" .. TARGET_FIRMWARE .. " " .. ap
  local catalog = CHAOS_DIR .. "/cube.catalog"
  local function idle()
    return not state.loaded and not state.load_pending and module_loaded() == false
  end

  -- Revoke only a recognized registration. A live UI can still reference
  -- resources and recreate files. A reboot must precede actual erasure.
  local rc, err = read_registration()
  if err then return false, err end
  local legacy = rc and rc ~= build_rc() and legacy_registration(rc)
  if rc and rc ~= build_rc() and not legacy then return false, "启动片段归属不明，已保留" end
  if not idle() then
    local revoked, why = unregister_autostart(legacy and rc or nil)
    if not revoked then return false, why end
    steps.notice = "重启后再彻底清除"
    return false, "自启动片段已撤销。请在管理器应用更改，重启后再次彻底清除"
  end

  -- Do not destroy rollback data from an interrupted application-list edit
  -- or the user's backup of a foreign startup script.
  for _, name in ipairs({"apps.commit", "apps.prepare", "apps-visible.before", "apps-hidden.before"}) do
    local data, problem = read_registration(CHAOS_DIR .. "/" .. name)
    if data or problem then return false, "应用列表有未完成的恢复，请先恢复" end
  end
  for slot = 0, 16 do
    local name = slot == 0 and LEGACY_RC_BACKUP_NAME
        or RC_BACKUP_NAME .. (slot == 1 and "" or "." .. slot)
    local data, problem = read_registration(CHAOS_DIR .. "/" .. name)
    if problem or (data and data ~= build_rc() and not legacy_registration(data)) then
      return false, "请先移出启动备份 " .. name
    end
    if slot % 4 == 0 then cooperate() end
  end

  local body, problem = read_registration(catalog)
  if problem then return false, "模块目录不可读" end
  local listed, candidates, total = {}, {}, 0
  if body then
    if body:sub(1, #header + 1) ~= header .. "\n" or body:sub(-1) ~= "\n" then
      return false, "模块目录与固件不匹配"
    end
    for line in body:sub(#header + 2):gmatch("([^\n]*)\n") do
      local id, hash = line:match("^([a-z][a-z0-9_%-]*) ([0-9a-f]+)$")
      if not id or #id > 31 or #hash ~= 64 or listed[id] or total >= 64 then
        return false, "模块目录损坏，已停止清除"
      end
      total = total + 1
      listed[id], candidates[id] = true, true
    end
  end
  -- Also recognize verified remnants after a previous ordinary reset or
  -- upgrade. A matching folder name alone never proves ownership.
  for _, name in ipairs(CORE_ASSETS) do
    local id = name:match("^cube%-([a-z][a-z0-9_%-]*)%.bin$")
    if id and #id <= 31 then candidates[id] = true end
  end
  for _, id in ipairs({"feature_pack", "font_management", "icon_management", "health_data_edit"}) do
    candidates[id] = true
  end
  local ap_bytes = ap:gsub("..", function(pair) return string.char(tonumber(pair, 16)) end)
  local function archive_owner(path, id)
    local file, _, code = io.open(path, "rb")
    if not file then return nil, code ~= 2 end
    -- Stored ZIP entry manifest.cbm, CBM1, exact AP identity and padded id.
    -- This bounded read identifies data only. It never authorizes a load.
    local bytes, failure = file:read(122)
    local closed = file:close()
    if failure or not closed then return nil, true end
    return bytes and #bytes == 122 and bytes:sub(1, 4) == "PK\3\4"
        and bytes:sub(31, 46) == "manifest.cbmCBM1" and bytes:sub(59, 90) == ap_bytes
        and bytes:sub(91) == id .. string.rep("\0", 32 - #id) or false, false
  end

  local paths = {}
  for id in pairs(candidates) do
    local path = "/data/cube/" .. id
    local owner, failed = archive_owner(path .. "/package.cube", id)
    if id == "feature_pack" and owner == nil and not failed then
      for _, slot in ipairs({"a.cube", "b.cube"}) do
        owner, failed = archive_owner(path .. "/" .. slot, id)
        if failed or owner ~= nil then break end
      end
    end
    if failed or (owner == false and listed[id]) then
      return false, "无法确认模块归属 " .. id
    end
    if owner then
      paths[#paths + 1] = path
    elseif owner == nil then
      local enabled, e = read_registration(path .. "/enabled")
      local status, s = read_registration(path .. "/load.state")
      if e or s then return false, "无法核对模块状态 " .. id end
      local detached = id == "feature_pack" and listed[id]
      local journal, journal_error
      if detached then journal, journal_error = read_registration(path .. "/update.bin") end
      if journal_error then return false, "无法核对扩展包状态" end
      if journal or (enabled == "0" and (status == "disabled\n" or status == "inactive\n")) then
        paths[#paths + 1] = path
      elseif listed[id] then
        -- A catalog line alone is insufficient for recursive deletion.
        -- The slot may already be absent after a partial uninstall.
        if not detached then
          steps.skipped = (steps.skipped or "") .. " " .. id
        end
      end
    end
    cooperate()
  end
  -- Keep the catalog until the last operation, so a failed deletion can
  -- be retried with fresh confirmation. No globs or unvalidated shell paths.
  table.sort(paths)
  local latest, rc_error = read_registration()
  local inventory, list_error = read_registration(catalog)
  if rc_error or list_error or latest ~= rc or inventory ~= body or not idle() then
    return false, "安装状态已改变，请重试"
  end
  local revoked, why = unregister_autostart(legacy and rc or nil)
  if not revoked then return false, why end
  for index, path in ipairs(paths) do
    if not idle() then return false, "驻留状态改变，已停止清除" end
    if not exec("rm -rf " .. path) then return false, "清除失败 " .. path end
    if active_progress then active_progress.steps(index, #paths + 1) end
    cooperate()
  end
  if not idle() then return false, "驻留状态改变，已停止清除" end
  if listed.feature_pack or #paths > 0 then
    -- A default disabled extension slot can be empty after ordinary reset.
    exec("rmdir /data/cube/feature_pack")
  end
  exec("rmdir /data/cube") -- ENOTEMPTY is normal if another host has data.
  return true
end
