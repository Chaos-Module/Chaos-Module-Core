-- Headless harness: load loader.lua against the LVGL mock and assert on the
-- object tree it produced. Run with:
--   luac -p loader/watchface/loader.lua
--   lua5.4 tests/run_loader.lua <assets_dir>

local assets_dir = arg[1] or "dist/p67-3.101.043"

-- ---- globals the device runtime provides ----
SCRIPT_PATH = assets_dir .. "/"
local real_exec = os.execute
local executed = {}
local files = { ["/proc/modules"]="", ["/data/chaos/settings.state"] = string.char(0) }
os.execute = function(cmd)
  executed[#executed + 1] = cmd
  if cmd:match("^getprop") then
    local key,path=cmd:match("^getprop ([%w._]+) > (.+)$")
    if path then files[path] = key=="ro.build.version" and "3.101.043\n"
      or key=="ro.build.customer_version" and "CONBINE_LTALM078_T3.101.043_08041658\n" or "" end
    return 0
  end
  if cmd:match("^rm ") then return 0 end
  if cmd:match("^mkdir") then return 0 end
  if cmd:match("^insmod") then return 0 end
  return 0
end

local real_open = io.open
io.open = function(path, mode)
  if mode == "wb" then
    files[path] = ""
    return {
      write = function(_, s) files[path] = files[path] .. s; return true end,
      close = function() return true end,
    }
  end
  if files[path] then
    local body = files[path]
    local pos = 1
    return {
      read = function(_, n)
        if n == "*a" then
          local rest = body:sub(pos)
          pos = #body + 1
          return rest
        end
        if pos > #body then return nil end
        local chunk = body:sub(pos, pos + (n or 4096) - 1)
        pos = pos + #chunk
        return chunk
      end,
      close = function() return true end,
    }
  end
  return real_open(path, mode)
end

local mock = dofile("tests/mock_lvgl.lua")
package.loaded["lvgl"] = mock

-- ---- run the loader ----
local chunk, err = loadfile(arg[2] or "dist/p67-3.101.043/loader.lua")
if not chunk then error("load failed: " .. tostring(err)) end
local ok, result = pcall(chunk)
if not ok then error("loader raised: " .. tostring(result)) end

-- ---- assertions ----
local tree = mock.__tree
local failures = {}
local function check(cond, msg)
  if not cond then failures[#failures + 1] = msg end
end

local images, labels, objects, timers = {}, {}, {}, {}
for _, n in ipairs(tree.nodes) do
  if n.kind == "image" then images[#images + 1] = n
  elseif n.kind == "label" then labels[#labels + 1] = n
  elseif n.kind == "timer" then timers[#timers + 1] = n
  elseif n.kind == "object" then objects[#objects + 1] = n end
end

check(#tree.roots == 1, "expected exactly one root object, got " .. #tree.roots)
check(#images >= 4, "expected >=4 page images, got " .. #images)
check(#timers >= 1, "expected a clock timer, got " .. #timers)
local version_visible=false
for _, item in ipairs(labels) do
  if item.props.text:find("Core:" .. (arg[3] or "未知"),1,true) then version_visible=true end
  check(not item.props.text:find("Chaos:",1,true),"old Chaos version label remained")
end
check(version_visible,"Core package version label missing")

-- every image source must exist on disk
for _, img in ipairs(images) do
  local src = img.props.src
  check(type(src) == "string", "image without src string")
  if type(src) == "string" then
    local f = real_open(src, "rb")
    check(f ~= nil, "image source missing on disk: " .. src)
    if f then f:close() end
  end
end

-- every label must carry a font and a text string
for _, l in ipairs(labels) do
  check(type(l.props.text) == "string", "label without text")
  check(type(l.props.text_font) == "table", "label without resolved font")
  if l.props.text_font then
    check(l.props.text_font.size >= 16 and l.props.text_font.size <= 48,
      "implausible font size " .. tostring(l.props.text_font.size))
  end
end

-- clickable surfaces: action, nav, switches, back, three page buttons
local clickable = 0
for _, o in ipairs(tree.nodes) do
  if o.on_clicked then clickable = clickable + 1 end
end
check(clickable >= 8, "expected >=8 clickable surfaces, got " .. clickable)

-- no full-screen page may start on screen except the main page
local on_screen = 0
for _, o in ipairs(tree.nodes) do
  local full = o.kind == "object" and o.props.w == 336 and o.props.h == 480
  if full and o.props.align and o.props.align.y_ofs == 0 then
    on_screen = on_screen + 1
  end
end
check(on_screen == 1, "expected exactly one visible page, got " .. on_screen)

-- fonts must all be the system face
for _, l in ipairs(labels) do
  if l.props.text_font then
    check(l.props.text_font.name == "MiSans-Regular",
      "unexpected font " .. tostring(l.props.text_font.name))
  end
end

-- Open the actual settings-page log hit target. This executes the loader's
-- status reader, catching forward-local/global scope errors and stale logging.
local settings_page
for _, img in ipairs(images) do
  if img.props.src:match("loader_settings%.bin$") then settings_page = img.parent end
end
local opened_log = false
for _, o in ipairs(objects) do
  if o.parent == settings_page and o.props.align and o.props.align.y_ofs == 429 then
    o:click()
    opened_log = true
    break
  end
end
check(opened_log, "settings log navigation target missing")
local status_visible = false
for _, l in ipairs(labels) do
  if l.props.text:find("设置入口：成功", 1, true) then status_visible = true end
end
check(status_visible, "log did not display the Core settings result")

-- A fresh Lua session must detect an already resident KO even though Core
-- does not expose the legacy /dev/chaos device. Exact CSV names matter.
local action
for _, o in ipairs(objects) do
  if o.on_clicked and o.props.align and o.props.align.y_ofs == 324 then action = o end
end
check(action ~= nil, "injection action missing")
if action then
  local before = #tree.nodes
  files["/proc/modules"] = "chaos_core,0,0,0,0x20010000,16272,0x20020000,512\n"
  action:click()
  check(#tree.nodes == before + 1, "resident Core did not start a disk-update timer")
  -- A second tap must not start a concurrent deployment.
  action:click()
  check(#tree.nodes == before + 1, "duplicate tap started another deployment")
  files["/proc/modules"] = "chaos_core_backup,0,0,0,0x20010000,16272,0x20020000,512\n"
  action:click()
  check(#tree.nodes == before + 1, "running deployment was not serialized")
end

print(string.format("nodes=%d images=%d labels=%d objects=%d timers=%d clickable=%d execs=%d",
  #tree.nodes, #images, #labels, #objects, #timers, clickable, #executed))

if #failures > 0 then
  print("FAILURES:")
  for _, f in ipairs(failures) do print("  - " .. f) end
  os.exit(1)
end
print("ALL CHECKS PASSED")
os.execute = real_exec
