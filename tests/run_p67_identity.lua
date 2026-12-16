-- Run the extracted entry without shell access. Only the exact property file
-- can be opened and every other access is counted, even inside pcall().
local root = assert(arg[1])
local legacy = arg[2] == "legacy"
local installer = legacy or arg[2] == "installer"
local file = assert(io.open(root .. "/build.prop", "rb"))
local props = assert(file:read("*a"))
assert(file:close())
local function run(content, expected, version, modern)
  local mock, attempts, closed = dofile("tests/mock_lvgl.lua"), {}, 0
  if modern then
    mock.EVENT.CLICKED = 7
    local object = mock.Object
    mock.Object = function(...)
      local node = object(...)
      node.onClicked, node.Label = false, false
      if modern == "both" then node.onClicked = function() error("duplicate binding") end end
      if modern == "none" then node.onevent = false end
      return node
    end
  end
  local env = {
    SCRIPT_PATH = "/preview/", require = function(name) assert(name == "lvgl"); return mock end,
    os = {date=os.date}, math=math, table=table, string=string, ipairs=ipairs, pairs=pairs,
    next=next, type=type, pcall=pcall, tostring=tostring, print=print, assert=assert,
  }
  if modern == "limited" then
    env.os, mock.Timer = nil, nil
  elseif modern == "protected" then
    env.os = setmetatable({}, {__index=function() error("restricted") end})
  elseif modern == "no_remove" or modern == "no_execute" or modern == "no_rename" then
    local function blocked() attempts[#attempts+1] = "unexpected operation"; error("restricted") end
    env.os.execute, env.os.remove, env.os.rename = blocked, blocked, blocked
    env.os[modern:sub(4)] = nil
  elseif modern == "denied" then
    env.os.date = function() error("unavailable") end
    mock.Timer = function() error("no timers") end
  elseif modern == "no_timer" then
    mock.Timer = function() error("no timers") end
  end
  if content ~= nil then
    env.io = {open=function(path, mode)
      attempts[#attempts+1] = path .. ":" .. mode
      if not content then return nil, "denied" end
      local pos = 1
      return {
        read=function(_, size)
          if pos > #content then return nil end
          local result = content:sub(pos, pos + size - 1)
          pos = pos + #result
          return result
        end,
        close=function() closed=closed+1; return true end,
      }
    end}
  end
  local state = assert(loadfile(root .. "/loader.lua", "t", env))().status()
  if legacy then version, expected = "未知", nil end
  assert(state.identity_ok == expected and state.detected_fw == version, state.identity_message)
  assert(state.read_only and not state.file_api.complete)
  if modern == "protected" then
    assert(state.file_api.execute == "denied" and state.file_api.remove == "denied")
  else
    for _, field in ipairs({"execute", "remove", "rename"}) do
      assert(state.file_api[field] == type(env.os and env.os[field]))
    end
  end
  assert(not state.loaded and not state.compatible)
  local tree = mock.__tree
  assert(#tree.roots == 1 and tree.roots[1].props.w == 336 and tree.roots[1].props.h == 480)
  local pages, unknown_clocks = {}, 0
  for _, n in ipairs(tree.nodes) do
    if n.kind == "label" and n.props.text == "--:--" then unknown_clocks = unknown_clocks + 1 end
    if n.kind == "image" then pages[n.props.src:match("loader_(%a+).bin$")] = n.parent end
  end
  assert(pages.main and pages.log and not pages.autostart)
  if modern == "limited" or modern == "denied" or modern == "protected" then
    assert(unknown_clocks == (installer and 2 or 4))
  else
    assert(unknown_clocks == 0)
  end
  if installer then
    assert(state.read_only and not pages.settings and not pages.reset)
  else
    assert(pages.settings and pages.reset)
  end
  for _, n in ipairs(pages.main.children) do
    local a = n.props.align
    if a and a.y_ofs == 324 then
      if modern == "none" then
        assert(state.input_unavailable and not n.flags[mock.FLAG.CLICKABLE])
      elseif modern then
        assert(not n.on_clicked and n.events[mock.EVENT.CLICKED])
        n:send_event(mock.EVENT.PRESSED)
        n:send_event(mock.EVENT.RELEASED)
        n:send_event(mock.EVENT.CLICKED)
      else
        n:click()
      end
    end
  end
  assert((pages.log.props.align.y_ofs == 0) == (modern ~= "none"))
  if modern ~= "none" then
    local observed, diagnostic = false, false
    for _, n in ipairs(tree.nodes) do
      if n.kind == "label" then
        local value = n.props.text
        if value:find("设备 " .. version .. " Core:", 1, true) then observed = true end
        if value:find("os.ex=", 1, true) then
          local text = value:gsub("\n", "")
          assert(text:find("os.ex=" .. state.file_api.execute .. " os.rm=" .. state.file_api.remove, 1, true))
          assert(text:find("os.rename=" .. state.file_api.rename, 1, true))
          assert(text:find("io.open=" .. state.file_api.open, 1, true))
          diagnostic = true
        end
      end
    end
    assert(observed and diagnostic)
  end
  assert(table.concat(attempts, ",") == (not legacy and content ~= nil and "/etc/build.prop:rb" or ""))
  assert(closed == (not legacy and content and 1 or 0))
end
run(props, true, "4.103.053")
run(props, true, "4.103.053", true)
run(props, true, "4.103.053", "both")
run(props, true, "4.103.053", "none")
run(props, true, "4.103.053", "limited")
run(props, true, "4.103.053", "denied")
run(props, true, "4.103.053", "no_timer")
for _, fault in ipairs({"protected", "no_execute", "no_remove", "no_rename"}) do
  run(props, true, "4.103.053", fault)
end
run(props:gsub("LTALM078_T4", "LTALM078_T9"), false, "4.103.053")
run(props:gsub("4%.103%.053", "3.101.043"), false, "3.101.043")
run(props .. props, false, "未知")
run(nil, false, "未知")
run(false, false, "未知")
print((legacy and "P67 restricted 043 installer" or installer and "P67 restricted 053 installer" or "P67 read-only watchface") ..
      ": exact OTA, other Build, old version, duplicate, restricted I/O, clocks, timers and both click APIs passed")
