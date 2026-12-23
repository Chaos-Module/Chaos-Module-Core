-- p67-4.103.053 专属 Lua 补丁 (Apache-2.0)
-- 目标：Xiaomi Smart Band 10 Pro，固件 4.103.053 (CONBINE_LTALM078_T4.103.053)
--
-- 本文件由 build.py 嵌入 loader.lua 的 P67_V4_BEGIN … P67_V4_END
-- 段，以及 preview.lua 中对应的 P67_V4_RECOVERY 占位段。
-- 仅在上述目标下编译进最终安装器，其余目标不包含本文件内容。
--
-- 恢复机制（独立实现，行为对照 Canopus recover_execute.lua 研究得出）：
--   固件在 luaopen_os 完成后立即通过 rawset 把 execute / remove / rename 置 nil。
--   脚本顶层执行时 pmain 仍在调用栈上，可以重新触发 luaopen_os 并在
--   _LOADED.__newindex 拦截完整的 os 表，从中取出三个函数再写回。
--
-- 关键时序：本块必须在所有 local 变量声明（尤其 local BAND9_PRO_DIR 等）
-- 之前完成执行；pmain 离开调用栈后无法再恢复。
--
-- pmain 地址由设备实测得出，只对 4.103.053 AP (sha256 808c3c53…08ca13b1) 有效。
-- 如需适配其他固件，在脚本顶部加入诊断循环打印调用栈，找到最底层 C 帧地址即可。

_G._p67_recover_result = (function()
    local D = debug
    if type(D) ~= "table" or type(D.getinfo) ~= "function" then
        return "debug unavail"
    end
    local registry = D.getregistry()
    if type(registry) ~= "table" then return "no registry" end

    -- 状态键防止在同一 Lua 状态下重复尝试（例如重新加载表盘后）。
    local STATE_KEY = "p67.os.recover.v4"
    if rawget(registry, STATE_KEY) then return "already attempted" end

    -- 固件 4.103.053 专用 pmain 地址（Thumb，bit-0 已清零）。
    local PMAIN_ADDR = 0x0c8e89c8

    local function address(fn)
        if type(fn) ~= "function" then return nil end
        local text = tostring(fn)
        local hex = text:match("^function:%s*0[xX](%x+)$")
                 or text:match("^function:%s*(%x+)$")
        local value = hex and tonumber(hex, 16)
        return value and value - value % 2  -- 清除 Thumb bit
    end

    local old_os = os
    if type(old_os) ~= "table" then return "no os table" end
    -- 其他固件（3.101.043 等）不禁用 execute；直接返回，不动现有状态。
    if type(old_os.execute) == "function" then return "execute already available" end

    -- 遍历调用栈找到 pmain 帧，读取它的三个参数：path / loop / root。
    local init, path, loop, root
    for level = 1, 32 do
        local info = D.getinfo(level, "fS")
        if not info then break end
        if info.what == "C" and address(info.func) == PMAIN_ADDR then
            init = info.func
            local _, v1 = D.getlocal(level, 1)
            local _, v2 = D.getlocal(level, 2)
            local _, v3 = D.getlocal(level, 3)
            path, loop, root = v1, v2, v3
            break
        end
    end
    if not init then return "pmain not in stack" end

    -- 首次脚本加载时，pmain 的 slot-3 存放的是 pmain_error_handler（function），
    -- 真正的 root userdata 被缓存在 registry["luavgl_key"]。
    -- 重新进入时 slot-3 已经是 root userdata，无需此修正。
    local cached_root = false
    if type(path) == "string" and type(loop) == "userdata" and type(root) == "function" then
        root = rawget(registry, "luavgl_key")
        if type(root) ~= "userdata" then
            return "luavgl_key not userdata: " .. type(root)
        end
        cached_root = true
    end
    if type(path) ~= "string" or type(loop) ~= "userdata" or type(root) ~= "userdata" then
        return "bad args: path=" .. type(path)
            .. " loop=" .. type(loop)
            .. " root=" .. type(root)
    end

    -- _LOADED["os"] 必须仍指向当前 os 表，且不能已有元表（其他代码已在拦截）。
    local loaded = rawget(registry, "_LOADED")
    if type(loaded) ~= "table" or rawget(loaded, "os") ~= old_os then
        return "unexpected _LOADED state"
    end
    if D.getmetatable(loaded) ~= nil then return "_LOADED already has metatable" end

    local stop, saved_ex, saved_rm, saved_rename = {}, nil, nil, nil
    rawset(registry, STATE_KEY, {status = "attempted"})

    -- 安装 __newindex：当 luaopen_os 把新 os 表写入 _LOADED 时，
    -- 我们先从中取出三个函数，再抛出哨兵错误阻止后续包路径覆写。
    D.setmetatable(loaded, {
        __newindex = function(t, key, value)
            if key == "os" then
                if type(value) == "table" then
                    saved_ex     = rawget(value, "execute")
                    saved_rm     = rawget(value, "remove")
                    saved_rename = rawget(value, "rename")
                end
                error(stop, 0)
            end
            rawset(t, key, value)
        end,
    })
    rawset(loaded, "os", nil)

    -- 保护 dataman.meta：luavgl_key 的第四个字段是析构函数，
    -- 而原始 root 参数的第四个字段才是 dataman。重新调用 pmain 时会把
    -- dataman.meta 覆写为析构函数地址，必须临时置 nil 并在结束后恢复。
    -- （参考 Canopus pmain-startup-fix-2026-09-10.md 的分析。）
    local old_dataman = rawget(registry, "dataman.meta")
    if cached_root then rawset(registry, "dataman.meta", nil) end

    local ok, err = pcall(init, path, loop, root)

    -- 无论成功或失败，立即恢复现场：移除元表，把 os 写回，恢复 dataman。
    if cached_root then rawset(registry, "dataman.meta", old_dataman) end
    D.setmetatable(loaded, nil)
    rawset(loaded, "os", old_os)
    rawset(_G, "os", old_os)

    -- 预期路径：pcall 以哨兵错误返回（ok=false，err==stop）。
    -- 任何其他结果（ok=true 或 err~=stop）均意味着拦截失败。
    if ok or err ~= stop then
        rawset(registry, STATE_KEY, {status = "failed"})
        return "intercept failed ok=" .. tostring(ok) .. " err=" .. tostring(err)
    end
    if type(saved_ex) ~= "function" then
        rawset(registry, STATE_KEY, {status = "no_execute"})
        return "execute not captured type=" .. type(saved_ex)
    end

    -- 把三个函数写回原 os 表（rawset 绕过可能存在的元表）。
    rawset(old_os, "execute", saved_ex)
    if type(saved_rm)     == "function" then rawset(old_os, "remove",  saved_rm)     end
    if type(saved_rename) == "function" then rawset(old_os, "rename",  saved_rename) end
    rawset(registry, STATE_KEY, {status = "recovered"})
    return "OK ex="     .. tostring(saved_ex)
        .. " rm="      .. tostring(saved_rm)
        .. " rename="  .. tostring(saved_rename)
end)()

-- 立即打印恢复结果，便于在 NSH 日志中确认时序。
print("[chaos-loader] os.recover: " .. tostring(_G._p67_recover_result))
print("[chaos-loader] os.execute type: " .. type(os.execute))
print("[chaos-loader] os.remove  type: " .. type(os.remove))
print("[chaos-loader] os.rename  type: " .. type(os.rename))
if type(os.execute) == "function" then
    print("[chaos-loader] os.execute=" .. tostring(os.execute))
end
if type(os.remove) == "function" then
    print("[chaos-loader] os.remove=" .. tostring(os.remove))
end
if type(os.rename) == "function" then
    print("[chaos-loader] os.rename=" .. tostring(os.rename))
end

-- ===== io.open 读通道恢复 =====
-- 行为规格（来自对 Canopus band-11 安装器的只读研究，独立实现）：
-- 该系列固件把 io.open 替换为带 VFS 路径审计的 Lua 包装闭包，
-- 原始 C opener 保留为该闭包的第 1 个上值；受限路径（market 解包目录、
-- 设备节点）只能经原始 opener 访问。
-- 本目标符号库没有实测的 opener 地址可供强校验（区别于 Canopus 的
-- PROFILE.io_open 匹配），因此采用三层兜底：
--   1) 上值必须是 C 函数（getinfo what=="C"），排除取到另一个 Lua 包装；
--   2) io.open 本身已是 C 函数时直接使用，不做任何替换；
--   3) 经该 opener 读到的每个部署产物仍必须通过清单 size + Adler-32
--      校验（staged_matches），错拿上值只会导致部署失败，不会写坏目标。
_G._p67_io_recover_result, _G._chaos_open = (function()
    local D = debug
    if type(D) ~= "table" or type(D.getupvalue) ~= "function" or type(D.getinfo) ~= "function" then
        return "debug unavail", nil
    end
    if type(io) ~= "table" or type(io.open) ~= "function" then
        return "no io.open", nil
    end
    local open = io.open
    local wrapped = D.getinfo(open, "S")
    if type(wrapped) ~= "table" then return "no info", nil end
    if wrapped.what == "C" then
        for i = 1, 5 do
            local name, value = D.getupvalue(open, i)
            if not name then break end
            print("[chaos-loader] io.open upvalue " .. i .. ": " .. tostring(name)
                .. " " .. type(value) .. " " .. tostring(value))
        end
        return "unwrapped", open
    end
    local _, original = D.getupvalue(open, 1)
    if type(original) ~= "function" then return "no upvalue", nil end
    local original_info = D.getinfo(original, "S")
    if type(original_info) ~= "table" or original_info.what ~= "C" then
        return "upvalue not C", nil
    end
    return "OK " .. tostring(original), original
end)()
print("[chaos-loader] io.recover: " .. tostring(_G._p67_io_recover_result))
if type(_G._chaos_open) == "function" then
    print("[chaos-loader] control io.open=" .. tostring(_G._chaos_open))
end
