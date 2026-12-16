-- SPDX-License-Identifier: Apache-2.0
-- Exercise only resource input errors. The test environment has no OS APIs,
-- writable files, successful output handles, device paths or native content.
local file = assert(io.open("loader/watchface/deployment.lua", "r"))
local source = assert(file:read("*a"))
assert(file:close())
local errors = assert(source:match("(local function stage_resource%([^\n]+.-)\nend\n"))
local fixture = "sample.dat"
local cases = 0

local function check(reason, open_file, expect_close)
  local logs, opens, closes = {}, 0, 0
  local env = {
    type = type, pcall = pcall, tostring = tostring,
    append_log = function(line) logs[#logs + 1] = line end,
    EMBEDDED_RESOURCES = setmetatable({}, {
      __index = function(_, key) assert(key == fixture) end,
      __len = function() error("lazy resources have no array length") end,
    }),
  }
  if open_file then
    env.io = {open = function(path, mode)
      opens = opens + 1
      assert(mode == "rb" and path == "sample/" .. fixture)
      return open_file(function() closes = closes + 1 end)
    end}
  end
  local stage = assert(load(errors .. "\nend\nreturn stage_resource", "resource-errors", "t", env))()
  local ok, message = stage("sample/" .. fixture, "unused/" .. fixture)
  assert(ok == false and message == reason, tostring(message))
  assert(opens == (open_file and 1 or 0) and closes == (expect_close and 1 or 0))
  assert(not table.concat(logs):find("键数", 1, true))
  cases = cases + 1
end

check("文件接口不可用 sample.dat")
check("打开文件时发生异常 sample.dat", function() error("simulated exception") end)
check("当前路径找不到 sample.dat", function() return nil, "missing", 2 end)
check("没有读取权限 sample.dat", function() return nil, "denied", 13 end)
check("无法打开 sample.dat (5)", function() return nil, "other", 5 end)
check("无法打开 sample.dat", function() return nil end)
for _, read in ipairs({function() return nil, "read error" end, function() error("read") end}) do
  check("读取失败 sample.dat", function(close)
    return {read = read, close = function() close() return true end}
  end, true)
end
for _, finish in ipairs({function() return nil, "close error" end, function() error("close") end,
                         function() return false end}) do
  check("关闭失败 sample.dat", function(close)
    return {read = function() return "sample" end, close = function() close() return finish() end}
  end, true)
end
print(("Watchface resource diagnostics: %d failure cases passed"):format(cases))
