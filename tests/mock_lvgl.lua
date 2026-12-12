-- Minimal LVGL mock used by tests/run_loader.lua
-- It records the object tree so the host can assert on what the loader built
-- without a device or an emulator.

local M = {}

local tree = { nodes = {}, roots = {} }

local function record(node)
  tree.nodes[#tree.nodes + 1] = node
  return node
end

local Obj = {}
Obj.__index = Obj

function Obj:set(tbl)
  for k, v in pairs(tbl or {}) do
    self.props[k] = v
  end
end

function Obj:add_flag(f) self.flags[f] = true end
function Obj:clear_flag(f) self.flags[f] = nil end
function Obj:onClicked(fn) self.on_clicked = fn end
function Obj:onevent(code, fn)
  self.events = self.events or {}
  self.events[code] = fn
end
function Obj:send_event(code)
  if self.events and self.events[code] then self.events[code](self, code) end
end
function Obj:click()
  if self.on_clicked then return self.on_clicked() end
end

function Obj:Label(opts)
  local l = setmetatable({
    kind = "label", props = opts or {}, flags = {}, parent = self,
  }, Obj)
  self.children[#self.children + 1] = l
  return record(l)
end

local function new_obj(kind, parent, opts)
  local o = setmetatable({
    kind = kind, props = opts or {}, flags = {}, parent = parent, children = {},
  }, Obj)
  if parent then parent.children[#parent.children + 1] = o else tree.roots[#tree.roots + 1] = o end
  return record(o)
end

function M.Object(parent, opts) return new_obj("object", parent, opts) end
function M.Image(parent, opts) return new_obj("image", parent, opts) end
function M.Label(parent, opts) return new_obj("label", parent, opts) end

function M.Font(name, size)
  if type(name) ~= "string" then error("Font name must be a string") end
  if type(size) ~= "number" then error("Font size must be a number") end
  return { name = name, size = size }
end

function M.OPA(v)
  assert(type(v) == "number", "OPA needs a number")
  return v
end

function M.HOR_RES() return 336 end
function M.VER_RES() return 480 end
function M.IMG_ZOOM_NONE() return 256 end

M.Timer = function(opts)
  assert(type(opts) == "table", "Timer needs a table")
  assert(type(opts.cb) == "function", "Timer needs a cb")
  local t = { period = opts.period, cb = opts.cb, running = false }
  function t:resume() self.running = true end
  function t:delete() self.running = false; self.deleted = true end
  record({ kind = "timer", props = opts, flags = {}, children = {}, timer = t })
  return t
end

M.FLAG = {
  SCROLLABLE = 16, CLICKABLE = 2, EVENT_BUBBLE = 16384, HIDDEN = 1,
}
M.EVENT = { PRESSED = 1, PRESS_LOST = 3, RELEASED = 8 }
M.ALIGN = {
  CENTER = 9, TOP_MID = 2, TOP_LEFT = 1, LEFT_MID = 7, RIGHT_MID = 8, BOTTOM_MID = 5,
}
M.OPA_MAX = 255

M.__tree = tree
M.__reset = function() tree = { nodes = {}, roots = {} }; M.__tree = tree end

return M
