-- SPDX-License-Identifier: Apache-2.0
-- Inspect the public library surface only. A function's presence does not
-- imply that a particular path or operation is permitted.
return function()
  local function field(lib, name)
    if type(lib) ~= "table" then return "nil" end
    local ok, value = pcall(function() return type(lib[name]) end)
    return ok and value or "denied"
  end
  local api = {
    open = field(io, "open"), execute = field(os, "execute"),
    remove = field(os, "remove"), rename = field(os, "rename"),
  }
  api.complete = api.open == "function" and api.execute == "function"
    and api.remove == "function" and api.rename == "function"
  return api
end
