-- No filesystem, OS commands or module loading are available to the checker.
local env = { type=type, pcall=pcall }
local check = assert(loadfile("loader/watchface/identity.lua", "t", env))()
local version, build = "4.103.053", "CONBINE_LTALM078_T4.103.053"
local header, footer = "ro.build.version=" .. version .. "\n", "ro.build.id=" .. build
local body = header .. "ro.build.customer_version=CONBINE_LTALM078_T\n" .. footer
local calls = 0
local function test(data, valid, fault, expected)
  local opened, closed, reads = 0, 0, 0
  if fault ~= "missing" then
    env.io = { open = function(path, mode)
      assert(path == "/etc/build.prop" and mode == "rb")
      if fault == "deny" then return nil end
      if fault == "throw" then error("restricted") end
      opened = opened + 1
      return {
        read = function(_, n)
          reads = reads + 1
          if fault == "read" then error("read") end
          if fault == "io" then return data, "short read" end
          if reads == 1 then assert(n == 4097); return data:sub(1, n) end
          assert(n == 1 and reads == 2)
          if fault == "more" then return "x" end
          if fault == "eof" then return nil, "IO error" end
          return nil
        end,
        close = function()
          closed = closed + 1
          if fault == "close" then error("close") end
          return fault ~= "unconfirmed"
        end,
      }
    end }
  end
  local actual, matched, reason = check(version, build)
  assert(matched == valid and type(reason) == "string" and #reason > 0, fault or data)
  assert(not expected or actual == expected)
  assert(opened == closed and opened <= 1)
  calls = calls + 1
end
for _,fault in ipairs({"missing","deny","throw","read","io","more","eof","close","unconfirmed"}) do
  test(body, false, fault)
end
test(body, true, nil, version)
test(body:gsub("\n", "\r\n") .. "\r\n", true)
test("# comment\n" .. body, true)
test(body .. "\n#" .. string.rep("a", 4096 - #body - 2), true)
test(body .. "\n#" .. string.rep("a", 4097 - #body - 2), false)
test("ro.build.version=3.101.043\n" .. footer, false, nil, "3.101.043")
for _,bad in ipairs({"", header, footer, header .. header .. footer, body .. "\n" .. footer,
                     body .. "\nro.build.id=other", body .. "\0", body .. " ", body .. "\rX",
                     body .. "_alt", "broken\n" .. body, "extra." .. body, body .. "\n =x"}) do
  test(bad, false)
end
local legacy = "CONBINE_LTALM078_T3.101.043_08041658"
local old = "ro.build.version=3.101.043\nro.build.id=CONBINE_LTALM078_T3.101.043\n"
  .."ro.build.customer_version="..legacy.."\n"
test(old, false, nil, "3.101.043")
-- Give each call a fresh property stream.
local function field(data, version, build, key, expected)
  env.io = {open=function()
    local first = true
    return {read=function() if first then first=false; return data end end,close=function() return true end}
  end}
  local _, ok = check(version, build, key)
  assert(ok == expected)
  calls=calls+1
end
field(old, "3.101.043", legacy, "ro.build.customer_version", true)
field(old, "3.101.043", legacy, "ro.build.id", false)
field(body, version, build, "ro.build.customer_version", false)
field(body, version, version, "ro.build.version", false)
local routes = {
  ["3.101.043"] = {build=legacy, property="ro.build.customer_version"},
  ["4.103.053"] = {build=build, property="ro.build.id"},
}
local function route(data, expected)
  local opened, closed = 0, 0
  env.io = {open=function(path, mode)
    assert(path == "/etc/build.prop" and mode == "rb")
    opened=opened+1
    local first = true
    return {read=function() if first then first=false; return data end end,
            close=function() closed=closed+1; return true end}
  end}
  local actual, accepted = check(routes)
  assert(accepted == (expected ~= nil) and (not expected or expected == actual))
  assert(opened == 1 and closed == 1)
  calls=calls+1
end
route(old, "3.101.043")
route(body, version)
route((body:gsub("4%.103%.053", "4.103.054")))
route((old:gsub("_08041658", "")))
route(header .. "ro.build.customer_version=" .. build .. "\nro.build.id=" .. legacy)
route(old .. body)
routes[version].property=nil
route(body)
print(("watchface identity: %d read-only cases passed"):format(calls))
