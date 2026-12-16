-- SPDX-License-Identifier: Apache-2.0
-- Read-only firmware check for targets whose /etc/build.prop contains a
-- complete build identifier. Each exact release has one authoritative key.
return function(version, build, property)
  local unknown = "未知"
  local accessible, open = pcall(function() return io.open end)
  if not accessible or type(open) ~= "function" then
    return unknown, false, "系统未提供文件读取接口"
  end
  local opened, file = pcall(open, "/etc/build.prop", "rb")
  if not opened or not file then return unknown, false, "无法读取固件信息" end
  local read, data = pcall(function()
    local body, problem = file:read(4097)
    if problem or type(body) ~= "string" or #body > 4096 then return nil end
    local extra, fault = file:read(1)
    if extra ~= nil or fault then return nil end
    return body
  end)
  local closed, ok = pcall(function() return file:close() end)
  if not read or not closed or not ok or not data or data:find("%z") then
    return unknown, false, "固件信息读取不完整"
  end

  -- Reject ambiguous records, including duplicate keys with equal values.
  local fields = {}
  for record in (data .. "\n"):gmatch("([^\n]*)\n") do
    local line = record:gsub("\r$", "")
    if line ~= "" and line:sub(1, 1) ~= "#" then
      local key, value = line:match("^([%w._%-]+)=([^\r]*)$")
      if not key or fields[key] ~= nil then return unknown, false, "固件信息格式异常" end
      fields[key] = value
    end
  end
  local actual = fields["ro.build.version"]
  if not actual or #actual > 32 or not actual:match("^%d+%.%d+%.%d+$") then
    return unknown, false, "固件版本无效"
  end
  if type(version) == "table" then
    local entry = version[actual]
    if type(entry) ~= "table" then return actual, false, "固件版本不匹配" end
    build, property = entry.build, entry.property
  elseif actual ~= version then
    return actual, false, "固件版本不匹配"
  else
    property = property or "ro.build.id"
  end
  if property ~= "ro.build.id" and property ~= "ro.build.customer_version" then
    return actual, false, "固件属性无效"
  end
  if type(build) ~= "string" or #build == 0 or fields[property] ~= build then
    return actual, false, "固件构建号不匹配"
  end
  return actual, true, "版本与构建号匹配"
end
