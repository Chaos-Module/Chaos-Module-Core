-- Run the entry extracted from the watchface. No real IO is exposed to Lua.
local root = assert(arg[1])
local function read(name)
  local file = assert(io.open(root .. "/" .. name, "rb"))
  local body = file:read("*a")
  file:close()
  return body
end
local script = read("loader.lua")
local core, status = "/data/chaos/chaos_core.ko", "/data/chaos/core-registration.state"
local generation = assert(script:match('local ASSETS_DIR = "([^"]+)"'))
local cases = 0
local function run(scenario)
  local calls, writes, polls = 0, 0, 0
  local mock = dofile("tests/mock_lvgl.lua")
  local files = {["/etc/build.prop"] = read("build.prop"), ["/proc/modules"] = "",
                 [status] = "registered\n", [core] = "previous"}
  for _, name in ipairs({"about_logo.bin", "chaos_icon.bin", "nav_back.bin", "keyboard_more.bin", "scrolling_header.bin", "chaos_core.bin"}) do
    files["/package/" .. name] = read(name)
  end
  if scenario == "wrong" then files["/etc/build.prop"] = files["/etc/build.prop"]:gsub("320","360") end
  if scenario == "resident" then files["/proc/modules"] = "chaos_core,1,0\n" end
  if scenario == "unknown" then files["/proc/modules"] = nil end
  if scenario == "bad-ko" then files["/package/chaos_core.bin"] = "damaged" end
  if scenario == "oversize" then files["/package/chaos_core.bin"] = read("chaos_core.bin") .. "!" end
  if scenario == "first" then files[status], files[core] = nil, nil end
  if scenario == "bad-icon" then files["/package/chaos_icon.bin"] = "damaged" end
  local function open(path, mode)
    if mode == "wb" then
      assert(path:match("^/data/chaos/.+%.new$"))
      writes = writes + 1
      files[path] = ""
      return {write=function(_, data)
                assert(scenario ~= "oversize" or path ~= core .. ".new")
                files[path] = files[path] .. data
                return true
              end,
              close=function() return true end}
    end
    if path == status and calls > 0 then
      polls = polls + 1
      if (scenario == "success" or scenario == "first" or scenario == "lost") and polls == 3 then
        files[status] = "registered\n"
        if scenario == "lost" then files["/proc/modules"] = "" end
      end
      if scenario == "busy" then files[status] = "app_ids_occupied\n" end
    end
    if files[path] == nil then return nil, "missing", 2 end
    local data, pos = files[path], 1
    return {read=function(_, n)
      if path:match("^/package/") then
        assert(type(n) == "number" and n == #read(path:match("[^/]+$")) + 1)
      end
      if n == "*a" then return data end
      if pos > #data then return nil end
      local piece = data:sub(pos, pos + n - 1)
      pos = pos + #piece
      return piece
    end, close=function() return true end}
  end
  local env = {SCRIPT_PATH="/package/", require=function(n) assert(n=="lvgl"); return mock end,
    print=function() end, io={open=open}, os={date=os.date}, math=math, string=string,
    table=table, coroutine=coroutine, pairs=pairs, ipairs=ipairs, next=next, type=type,
    pcall=pcall, tostring=tostring, assert=assert}
  env.os.rename = function(src,dst)
    assert(src == dst .. ".new" and files[src])
    if scenario == "rename" and dst == core then return nil end
    files[dst], files[src] = files[src], nil
    return true
  end
  env.os.remove = function(path)
    assert(path == status or path:match("%.new$"))
    if scenario == "stale" and path == status then return nil, "denied", 13 end
    if not files[path] then return nil, "missing", 2 end
    files[path] = nil
    return true
  end
  env.os.execute = function(cmd)
    if cmd:match("^mkdir /data/chaos") then return 0 end
    assert(cmd == "insmod " .. core .. " chaos_core",cmd)
    assert(files[core] == read("chaos_core.bin") and not files[status])
    for _, name in ipairs({"chaos_icon.bin", "about_logo.bin", "nav_back.bin", "keyboard_more.bin", "scrolling_header.bin"}) do
      assert(files[generation .. "/" .. name] == read(name))
    end
    calls = calls + 1
    if scenario == "command" then return 1 end
    files[status] = "waiting_ui\n"
    files["/proc/modules"] = "chaos_core,0,0\n"
    return 0
  end
  local api = assert(load(script, "manual-loader", "t", env))()
  local state, button = api.status()
  assert(state.manual_only and not state.inject_settings and state.inject_launcher)
  for _, node in ipairs(mock.__tree.nodes) do
    local a = node.props.align
    if node.on_clicked and a and a.y_ofs == 324 then button = node end
    if node.kind == "image" then assert(files[node.props.src] or read(node.props.src:match("[^/]+$"))) end
  end
  local function tap()
    button:click()
    button:click()
    for i=1,150 do
      for _, n in ipairs(mock.__tree.nodes) do
        if n.timer and n.timer.running then n.timer.cb(n.timer) end
      end
    end
  end
  tap()
  if scenario == "success" or scenario == "first" then
    assert(state.registered and state.loaded and state.last_result and calls == 1 and polls == 3)
    tap()
    assert(calls == 1 and writes == 6)
  elseif scenario == "wrong" or scenario == "unknown" or scenario == "resident" then
    assert(not state.registered and calls == 0 and writes == 0)
  elseif scenario == "bad-ko" or scenario == "bad-icon" or scenario == "rename" or scenario == "oversize" then
    assert(not state.last_result and files[core] == "previous" and calls == 0)
    assert(not files[core .. ".new"])
    if scenario == "oversize" then assert(state.last_message:match("超出清单大小")) end
  elseif scenario == "stale" then
    assert(not state.last_result and calls == 0)
  else
    assert(state.last_result == false and not state.registered and calls == 1)
    if scenario == "timeout" then assert(polls == 100 and state.loaded) end
    if scenario == "busy" then assert(state.last_message:match("app_ids_occupied")) end
    if scenario == "lost" then assert(state.last_message:match("驻留未确认")) end
  end
  cases = cases + 1
end
for _, case in ipairs({"success","first","wrong","unknown","resident","bad-ko","bad-icon","oversize",
                       "stale","rename","busy","command","timeout","lost"}) do
  run(case)
end
print("RW6 packaged Lua passed " .. cases .. " manual deployment scenarios")
