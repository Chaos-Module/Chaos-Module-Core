  -- Static N67 background. The build emits only native solid fills and
  -- lossless indexed/CF5 slices. No decode buffers or scratch files in Lua.
  local function layer(x, y, asset, w, h)
    local opts = {
      x = x, y = y, border_width = 0, outline_width = 0, pad_all = 0,
      shadow_width = 0, shadow_opa = 0, radius = 0,
    }
    local node
    if w then
      opts.w, opts.h = w, h
      opts.bg_color, opts.bg_opa = asset, lvgl.OPA(100)
      node = lvgl.Object(o, opts)
    else
      opts.src, opts.zoom = SCRIPT_PATH .. asset, lvgl.IMG_ZOOM_NONE
      node = lvgl.Image(o, opts)
    end
    -- Only the existing hit targets (created after this background) handle
    -- gestures. Abort UI construction before activating an incomplete page.
    node:clear_flag(lvgl.FLAG.SCROLLABLE)
    node:clear_flag(lvgl.FLAG.CLICKABLE)
    node:add_flag(lvgl.FLAG.EVENT_BUBBLE)
  end
  -- @N67_LAYERS@
