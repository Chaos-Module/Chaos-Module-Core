-- ===== UI =====
-- 坐标来自设计稿实测，与 toolchain/assets.py 里被挖空的矩形一一对应。
--
-- 关于 y 值：LVGL 的 label y 是**行框顶部**，不是字形顶部，而 MiSans 的行高
-- 比字号大不少（28px 字约占 37px 行框）。时钟和标题如果只按字形位置摆，两个
-- 行框会叠在一起 —— 真机上就是两行字糊成一团。所以这里按行框排：
-- 时钟 0..32，标题 38..78，中间留 6px，互不重叠。
local L = {
  clock       = { mid = true, y = 0,  size = 24, color = V_TXT3 },
  card1_sub   = { x = 28, y = 148, size = 28, color = V_TXT3 },
  card2_sub   = { x = 28, y = 268, size = 28, color = V_TXT3 },
  action      = { mid = true, y = 336, size = 32, color = V_TXT },
  auto_status = { x = 28, y = 147, size = 28, color = V_TXT2 },
  log_body    = { x = 30, y = 96, w = SCREEN_W - 60, size = 20, color = V_TXT },
}


local CLOCK_LABELS = {}

-- A read-only firmware check must also run with a reduced Lua standard library.
local function clock_text()
  local ok, value = pcall(function() return os.date("%H:%M") end)
  if ok and type(value) == "string" and value:match("^%d%d:%d%d$") then return value end
  return "--:--"
end

local function optional_timer(options)
  local ok, timer = pcall(function() return lvgl.Timer(options) end)
  if ok then return timer end
end

local function font(size)
  local ok, f = pcall(lvgl.Font, F_REGULAR, size)
  if ok then return f end
  return nil
end

local function make_label(parent, spec, text)
  local opts = {
    text = text or "",
    text_color = spec.color or V_TXT,
    text_font = font(spec.size),
    outline_width = 0, border_width = 0, pad_all = 0,
    shadow_width = 0, shadow_opa = 0,
    text_opa = lvgl.OPA(100),
  }
  if spec.mid then
    opts.align = { type = lvgl.ALIGN.TOP_MID, x_ofs = 0, y_ofs = spec.y }
  else
    opts.x = spec.x
    opts.y = spec.y
  end
  if spec.w then opts.w = spec.w end
  return lvgl.Label(parent, opts)
end

-- 满屏层默认带 SCROLLABLE，会吞掉手势 —— 表现是长按表盘进不了表盘选择页。
-- 只清 SCROLLABLE 不够，还要让触摸事件冒泡回固件的表盘容器。
local function make_page(root, image_name, offset_y)
  local o = lvgl.Object(root, {
    w = SCREEN_W, h = SCREEN_H,
    outline_width = 0, border_width = 0, pad_all = 0,
    shadow_width = 0, shadow_opa = 0,
    bg_opa = lvgl.OPA(100), bg_color = V_DEEP,
    align = { type = lvgl.ALIGN.CENTER, x_ofs = 0, y_ofs = offset_y or 3000 },
  })
  o:clear_flag(lvgl.FLAG.SCROLLABLE)
  o:add_flag(lvgl.FLAG.CLICKABLE)
  o:add_flag(lvgl.FLAG.EVENT_BUBBLE)
  local ok, img = pcall(function()
    return lvgl.Image(o, {
      x = 0, y = 0,
      src = SCRIPT_PATH .. image_name,
      zoom = lvgl.IMG_ZOOM_NONE,
      outline_width = 0, border_width = 0, pad_all = 0,
      shadow_width = 0, shadow_opa = 0,
    })
  end)
  if not ok or not img then
    print("[chaos-loader] 图片加载失败 " .. tostring(image_name))
  else
    img:clear_flag(lvgl.FLAG.SCROLLABLE)
    img:add_flag(lvgl.FLAG.CLICKABLE)
    img:add_flag(lvgl.FLAG.EVENT_BUBBLE)
  end
  return o
end

local controls, control_timer = {}, nil
local pressed_control

local function tick_controls(timer)
  if timer ~= control_timer then return end
  for track in pairs(controls) do
    if not track.tick() then controls[track] = nil end
  end
  if next(controls) == nil then
    timer:delete()
    control_timer = nil
  end
end

local function animate_control(track, value)
  track.retarget(value)
  controls[track] = true
  if control_timer then return end
  control_timer = optional_timer { period = 16, repeat_count = -1, paused = true, cb = tick_controls }
  if control_timer then
    local ok, result = pcall(function() return control_timer:resume() end)
    if ok and result ~= false then return end
    pcall(function() control_timer:delete() end)
    control_timer = nil
  end
  track.finish()
  controls[track] = nil
end

local function finish_controls()
  if pressed_control then
    pressed_control.settle(0)
    pressed_control = nil
  end
  for track in pairs(controls) do
    track.finish()
    controls[track] = nil
  end
  if control_timer then
    control_timer:delete()
    control_timer = nil
  end
end

local function make_hit(parent, x, y, w, h, onClicked)
  local o = lvgl.Object(parent, {
    w = w, h = h,
    bg_opa = lvgl.OPA(0), border_width = 0, pad_all = 0,
    shadow_width = 0, shadow_opa = 0, outline_width = 0,
    align = { type = lvgl.ALIGN.TOP_LEFT, x_ofs = x, y_ofs = y },
  })
  o:clear_flag(lvgl.FLAG.SCROLLABLE)
  o:add_flag(lvgl.FLAG.CLICKABLE)
  o:add_flag(lvgl.FLAG.EVENT_BUBBLE)
  if not bind_click(lvgl, o, onClicked) then
    o:clear_flag(lvgl.FLAG.CLICKABLE)
    state.input_unavailable = true
    return o
  end
  if type(o.onevent) == "function" and lvgl.EVENT and lvgl.EVENT.PRESSED
      and lvgl.EVENT.PRESS_LOST and lvgl.EVENT.RELEASED then
    local track = ControlMotion.track(ControlMotion.press(lvgl, o, w, h), 0, 0.14)
    local function release()
      if pressed_control ~= track then return end
      pressed_control = nil
      animate_control(track, 0)
    end
    o:onevent(lvgl.EVENT.PRESSED, function()
      if runner then return end
      if pressed_control then pressed_control.settle(0) end
      controls[track] = nil
      pressed_control = track
      track.settle(1)
    end)
    o:onevent(lvgl.EVENT.PRESS_LOST, release)
    o:onevent(lvgl.EVENT.RELEASED, release)
  end
  return o
end

local views = {}
local OFF_Y = 3000
local visible_page, reset_pending = "main", false

local log_parent = "main"
local function show_page(name)
  if name == "log" then log_parent = visible_page == "settings" and "settings" or "main" end
  local target = views[name] or views.main
  finish_controls()
  visible_page = views[name] and name or "main"
  -- Leaving/re-entering a page never carries a previous destructive consent.
  reset_pending = false
  if ui.purge_action then
    ui.purge_action:set { text = "彻底清除 Chaos" }
    ui.purge_hint:set { text = "" }
  end
  pending_rc_backup = nil
  for _, v in pairs(views) do
    v:set { align = { type = lvgl.ALIGN.CENTER, x_ofs = 0,
                      y_ofs = (v == target) and 0 or OFF_Y } }
  end
  if name == "log" then
    append_log("[CORE] 设置入口：" .. settings_state_text())
    refresh_log_label()
  end
  if name == "auto" and ui.auto_status then
    ui.auto_status:set {
      text = autostart_text(),
      text_color = V_TXT2,
    }
  end
end

local function build_ui()
  local clock = clock_text()
  local root = lvgl.Object(nil, {
    w = SCREEN_W, h = SCREEN_H,
    outline_width = 0, border_width = 0, pad_all = 0,
    shadow_width = 0, shadow_opa = 0,
    bg_opa = lvgl.OPA(100), bg_color = V_DEEP,
  })
  root:clear_flag(lvgl.FLAG.SCROLLABLE)
  root:add_flag(lvgl.FLAG.CLICKABLE)
  root:add_flag(lvgl.FLAG.EVENT_BUBBLE)

  -- ---- 主页（不支持时换成设计稿里的红色告警版，布局一致） ----
  local main = make_page(root, (state.preview_action or state.compatible) and "loader_main.bin"
                                          or "loader_incompatible.bin")
  views.main = main
  CLOCK_LABELS[#CLOCK_LABELS + 1] = make_label(main, L.clock, clock)
  make_label(main, L.card1_sub, TARGET_DEVICE .. "-" .. TARGET_FIRMWARE)
  local prefix = state.read_only and "设备 " or state.preview_action and "目标 " or ""
  make_label(main, L.card2_sub, prefix .. state.detected_fw .. " Core:" .. (CORE_VERSION or "未知"))
  ui.action_label = make_label(main, L.action,
    state.manual_only and state.compatible and (state.loaded and "Core 已驻留" or
      state.residency_unknown and "驻留状态未知" or "注入 Chaos") or
    state.preview_action or state.compatible and ((state.loaded or state.residency_unknown) and "更新模块" or "注入Chaos!") or "设备不支持！")
  ui.install_progress = StageProgress(lvgl, main, {
    x = 48, y = 382, w = SCREEN_W - 96, track = V_SW_OFF, active = V_ACC, error = V_ERR,
  })

  make_hit(main, 12, 324, SCREEN_W - 24, 70, function()
    if runner then return end
    if state.preview_action then show_page("log"); return end
    if not state.compatible then return end
    install_core()
  end)
  if state.manual_only then
    make_label(main, {mid = true, y = 414, size = 32, color = V_TXT}, "注入日志")
  end
  make_hit(main, 12, 402, SCREEN_W - 24, 70, function()
    show_page(state.manual_only and "log" or "settings")
  end)

  -- ---- 注入设置（设计稿 517 高，比屏幕多 19px，保留滚动） ----
  local settings, apply_settings_switch, apply_launcher_switch
  if not state.manual_only then
    settings = lvgl.Object(root, {
      w = SCREEN_W, h = SCREEN_H,
      outline_width = 0, border_width = 0, pad_all = 0,
      bg_opa = lvgl.OPA(100), bg_color = V_DEEP,
      align = { type = lvgl.ALIGN.CENTER, x_ofs = 0, y_ofs = OFF_Y },
    })
    settings:add_flag(lvgl.FLAG.CLICKABLE)
    settings:add_flag(lvgl.FLAG.EVENT_BUBBLE)
    local ok_img, settings_img = pcall(function()
      return lvgl.Image(settings, {
        x = 0, y = 0,
        src = SCRIPT_PATH .. "loader_settings.bin",
        zoom = lvgl.IMG_ZOOM_NONE,
        outline_width = 0, border_width = 0, pad_all = 0,
        shadow_width = 0, shadow_opa = 0,
      })
    end)
    if ok_img and settings_img then
      settings_img:add_flag(lvgl.FLAG.CLICKABLE)
    end
    views.settings = settings
    CLOCK_LABELS[#CLOCK_LABELS + 1] = make_label(settings, L.clock, clock)

    -- 开关：设计稿是 78x50 的胶囊 + 42px 圆钮。
    -- 点击范围是整个卡片行，不是那个小胶囊 —— 336 宽的屏上点 78x50 实在太小。
    local function make_switch(track_y, row_y, row_h, initial_on, onChange)
      local is_on = initial_on
      local draw = ControlMotion.switch(lvgl, settings, {
        screen_w = SCREEN_W, y = track_y, track_off = V_SW_OFF, track_on = V_ACC,
        knob_off = V_SW_OFF_KNOB, knob_on = V_TXT,
      })
      local track = ControlMotion.track(draw, is_on and 1 or 0, 0.22)

      local function apply(state_on)
        is_on = state_on
        local target = is_on and 1 or 0
        if visible_page == "settings" then
          animate_control(track, target)
        else
          track.settle(target)
        end
      end

      make_hit(settings, 12, row_y, SCREEN_W - 24, row_h, function()
        if runner then return end
        apply(not is_on)
        onChange(is_on)
      end)
      return apply
    end

    apply_settings_switch = make_switch(101, 89, 74, state.inject_settings, function(v)
      settings_dirty = true
      state.inject_settings = v
      append_log("[CFG] 注入到设置=" .. tostring(v))
      refresh_log_label()
    end)
    apply_launcher_switch = make_switch(187, 175, 74, state.inject_launcher, function(v)
      state.inject_launcher = v
      append_log("[CFG] 注册到启动器=" .. tostring(v))
      refresh_log_label()
    end)

    if AUTOSTART_SUPPORTED then
      make_hit(settings, 12, 263, SCREEN_W - 24, 70, function() show_page("auto") end)
    end
    make_hit(settings, 12, AUTOSTART_SUPPORTED and 347 or 263, SCREEN_W - 24, 70, function()
      if runner then return end
      show_page("reset")
      reset_pending = true
    end)
    make_hit(settings, 12, AUTOSTART_SUPPORTED and 429 or 345, SCREEN_W - 24, 70, function() show_page("log") end)
  end

  -- ---- 注入日志 ----
  local log_page = make_page(root, "loader_log.bin")
  views.log = log_page
  CLOCK_LABELS[#CLOCK_LABELS + 1] = make_label(log_page, L.clock, clock)
  ui.log_body = LogView(lvgl, log_page, {
    x = L.log_body.x, y = L.log_body.y, w = L.log_body.w, h = 273,
    font = font(L.log_body.size), color = L.log_body.color,
  })
  make_hit(log_page, 12, 399, SCREEN_W - 24, 70, function()
    log_lines = {}
    refresh_log_label()
  end)

  -- ---- 自启动 ----
  local auto_page
  if AUTOSTART_SUPPORTED then
    auto_page = make_page(root, "loader_autostart.bin")
    views.auto = auto_page
    CLOCK_LABELS[#CLOCK_LABELS + 1] = make_label(auto_page, L.clock, clock)
    ui.auto_status = make_label(auto_page, L.auto_status,
      autostart_text())
    local auto_progress = StageProgress(lvgl, auto_page, {
      x = 28, y = 189, w = 240, track = V_SW_OFF, active = V_ACC, error = V_ERR,
    })

    -- Latest design: explicit register and unregister actions.
    make_hit(auto_page, 12, 205, SCREEN_W - 24, 106, function() run_autostart(true, auto_progress, visible_page) end)
    make_hit(auto_page, 12, 319, SCREEN_W - 24, 106, function() run_autostart(false, auto_progress, visible_page) end)
  end

  if not state.manual_only then
    -- ---- 清除重置：设计页118:875，左上返回，右上红色按钮确认 ----
    local reset_page = make_page(root, "loader_reset.bin")
    views.reset = reset_page
    CLOCK_LABELS[#CLOCK_LABELS + 1] = make_label(reset_page, L.clock, clock)
    if state.preview_action then
      make_label(reset_page, {mid = true, y = 400, size = 24, color = V_TXT2}, "仅预览，不清除数据")
    elseif purge_installation and state.compatible then
      ui.purge_action = make_label(reset_page, {mid = true, y = 400, size = 26, color = V_ERR}, "彻底清除 Chaos")
      ui.purge_hint = make_label(reset_page, {mid = true, y = 436, size = 22, color = V_TXT}, "")
      make_hit(reset_page, 24, 388, SCREEN_W - 48, 72, function()
        if runner or visible_page ~= "reset" or reset_pending ~= true then return end
        reset_pending = "purge"
        ui.purge_action:set { text = "含模块、配置和录屏" }
        ui.purge_hint:set { text = "右上角确认，返回取消" }
      end)
    end
    make_hit(reset_page, SCREEN_W - 78, 6, 72, 72, function()
      if runner or visible_page ~= "reset" or not reset_pending then return end
      if state.preview_action then return end
      -- Consume consent before IO. Returning to this screen always defaults
      -- to the existing reset, including after a failed uninstall.
      local full = reset_pending == "purge"
      show_page("main")
      reset_data(apply_settings_switch, apply_launcher_switch, full)
    end)
  end

  if TARGET_DEVICE == "p67" then
    -- P67 uses the same 72px slot on every loader page. The reset export
    -- already contains its own Back_B and the separate destructive action.
    local function add_back(name, go)
      local page = views[name]
      if not page then return end
      local function back()
        if visible_page == name then go() end
      end
      if name ~= "reset" then
        local icon = lvgl.Image(page, {
          x = 6, y = 6, src = SCRIPT_PATH .. "nav_back.bin", zoom = lvgl.IMG_ZOOM_NONE,
          outline_width = 0, border_width = 0, pad_all = 0, shadow_width = 0, shadow_opa = 0,
        })
        icon:clear_flag(lvgl.FLAG.CLICKABLE)
        icon:clear_flag(lvgl.FLAG.SCROLLABLE)
      end
      make_hit(page, 6, 6, 72, 72, back)
      if name ~= "main" and name ~= "reset" then
        -- Preserve title taps without overlapping the clock or action buttons.
        make_hit(page, 78, 35, 195, 42, back)
      end
    end

    -- The loader is itself a watch face. Its parent is the firmware's
    -- long-press picker. Keep event bubbling and never change faces silently.
    local hint_timer
    add_back("main", function()
      if hint_timer then return end
      CLOCK_LABELS[1]:set { text = "长按切换表盘" }
      hint_timer = optional_timer {
        period = 1800, repeat_count = 1, paused = false,
        cb = function()
          CLOCK_LABELS[1]:set { text = clock_text() }
          hint_timer = nil
        end,
      }
    end)
    add_back("settings", function() show_page("main") end)
    add_back("auto", function() show_page("settings") end)
    add_back("log", function() show_page(log_parent) end)
    add_back("reset", function() show_page("settings") end)
  else
    for _, page in pairs({ settings, log_page, auto_page }) do
      make_hit(page, 0, 0, SCREEN_W, 80, function() show_page("main") end)
    end
    if views.reset then
      make_hit(views.reset, 6, 6, 72, 72, function() show_page("settings") end)
    end
    make_hit(main, 0, 0, 60, 56, function()
      append_log("[INFO] 已在顶层页面")
      refresh_log_label()
    end)
  end

  if state.input_unavailable then set_status("当前表盘点击受限", V_ERR) end

  -- ---- 时钟：15 秒一次，够用且不折腾事件循环 ----
  if clock ~= "--:--" then optional_timer {
    period = 15000, repeat_count = -1, paused = false,
    cb = function()
      local t = clock_text()
      for _, lbl in ipairs(CLOCK_LABELS) do
        lbl:set { text = t }
      end
    end,
  } end

  show_page("main")
end
