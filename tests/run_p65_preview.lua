-- Exercise the actual single Lua entry extracted from the RW6 package.
local mock = dofile("tests/mock_lvgl.lua")
local env = {
  SCRIPT_PATH = "/preview/", require = function(name) assert(name == "lvgl"); return mock end,
  os = {date = os.date}, math = math, table = table, string = string,
  pairs = pairs, ipairs = ipairs, next = next, type = type, pcall = pcall,
  tostring = tostring, print = print, assert = assert,
}
local app = assert(loadfile(arg[1], "t", env))()
local state = app.status()
assert(not state.compatible and not state.loaded and state.detected_fw == "3.100.031")
local tree = mock.__tree
assert(#tree.roots == 1 and tree.roots[1].props.w == 432 and tree.roots[1].props.h == 514)
local pages, switches, target = {}, 0, false
for _, n in ipairs(tree.nodes) do
  local p = n.props
  if n.kind == "image" then
    pages[assert(p.src:match("loader_(%a+).bin$"))] = n.parent
    assert(n.parent.props.w == 432 and n.parent.props.h == 514)
  elseif n.kind == "label" and p.text == "p65-3.100.031" then
    target = true
  elseif p.w == 78 and p.h == 50 then
    assert(p.align.x_ofs == 328)
    switches = switches + 1
  end
end
assert(target and switches == 2 and pages.main and pages.settings and pages.log and pages.reset and not pages.autostart)
local function tap(page, x, y, width)
  assert(page.props.align.y_ofs == 0)
  for _, n in ipairs(page.children) do
    local a = n.props.align
    if n.on_clicked and a and a.x_ofs == x and a.y_ofs == y then
      assert(n.props.w == width and x + width <= 432)
      n:click()
      return
    end
  end
  error("missing hit target at " .. x .. "," .. y)
end
tap(pages.main, 12, 324, 408)
tap(pages.log, 12, 399, 408)
tap(pages.log, 0, 0, 432)
tap(pages.main, 12, 402, 408)
tap(pages.settings, 12, 89, 408)
tap(pages.settings, 12, 175, 408)
assert(not state.inject_settings and not state.inject_launcher)
tap(pages.settings, 12, 345, 408)
tap(pages.log, 0, 0, 432)
tap(pages.main, 12, 402, 408)
tap(pages.settings, 12, 263, 408)
tap(pages.reset, 6, 6, 72)
assert(not state.inject_settings and not state.inject_launcher)
tap(pages.settings, 12, 263, 408)
tap(pages.reset, 354, 6, 72)
assert(state.inject_settings and state.inject_launcher and not state.loaded)
assert(pages.main.props.align.y_ofs == 0)
print("RW6 preview passed: 432x514, navigation, switches, log, cancel and RAM-only reset")
