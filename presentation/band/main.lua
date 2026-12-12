-- SPDX-License-Identifier: Apache-2.0
-- O66 watchface entry. The only effects are LVGL updates in this face.
local lv = require("lvgl")
local ui = Band(lv,profile,SCRIPT_PATH)
local root = ui.root()
local W,H = profile.width,profile.height
local min,max,abs = math.min,math.max,math.abs
local values = {files=true,hello=true,hidden=true,connect=true,animation=1}
local stack = {}
local current,transition,gesture,timer,controls
local velocity,fade = 0,0

local function state(id)
  return {id=id,page=Pages[id],offset=0}
end

local function render(s)
  local p=s.page
  local view={surface=ui.surface(root),state=s}
  if p.rows then
    for _,r in ipairs(p.rows) do
      if r.radio and not values[r.radio] then values[r.radio]=1 end
      if r.status then r.sub=values[r.status] and "已启用" or "已停用" end
    end
    view.list=ui.list(view.surface,p.rows,values,p.bottom)
    view.list.scroll(s.offset,0)
    if p.bottom then ui.footer(view.surface,p.bottom) end
  elseif p.confirm then
    ui.confirm(view.surface,p.confirm,p.name)
  elseif p.keyboard then
    view.kb=ui.keyboard(view.surface)
    s.keyX=s.keyX or 0
    view.kb.move(s.keyX)
  end
  ui.header(view.surface,p.top or "back")
  return view
end

local tick
local function animate()
  if timer then return end
  timer=lv.Timer{period=16,repeat_count=-1,paused=true,cb=function(t)
    if t~=timer then return end
    if not tick() then timer=nil t:delete() end
  end}
  timer:resume()
end

local function stopControls()
  if controls then controls.finish() controls=nil end
  velocity,fade=0,0
  if current.list then current.list.scroll(current.state.offset,0) end
end

local function apply(t,progress)
  t.pos=max(0,min(1,progress))
  if t.reveal then
    t.upper.surface:set{x=0}
    t.reveal(t.pos)
  else
    ui.push(t.lower.surface,t.veil,t.upper.surface,t.pos)
  end
end

local function settle(t,goal)
  t.drag=false
  t.goal=goal
  t.track.retarget(goal)
  animate()
end

local function finish(t)
  local inFront=t.goal==1
  if inFront then
    if not t.back then stack[#stack+1]=t.lower.state end
    current=t.upper
    t.lower.surface:delete()
  else
    if t.back then stack[#stack]=nil end
    current=t.lower
    t.upper.surface:delete()
  end
  t.veil:delete()
  current.surface:set{x=0}
  transition=nil
end

local function begin(id,card,drag)
  local back=id=="back"
  if back and #stack==0 then return end
  stopControls()
  local t={back=back,drag=drag,goal=back and 0 or 1}
  if back then
    -- Recreate the two layers in paint order, never the entire navigation stack.
    t.lower=render(stack[#stack])
    t.veil=ui.shade(root)
    t.upper=render(current.state)
    current.surface:delete()
  else
    t.lower=current
    t.veil=ui.shade(root)
    t.upper=render(state(id))
    if card then
      local overlay=ui.shade(root)
      t.reveal=ui.reveal(overlay,card,current.state.offset)
      t.overlay=overlay
    end
  end
  transition=t
  t.track=Motion.track(function(p) apply(t,p) end,back and 1 or 0,0.23)
  if not drag then settle(t,t.goal) end
  return t
end

local function clickRow(item,index)
  local row=item.row
  if row.route then
    if row.color==0x2478f5 and values[row.route]==false then return end
    return begin(row.route,current.state.page.expand and item or nil,false)
  end
  stopControls()
  if row.toggle then
    local on=not values[row.toggle]
    values[row.toggle]=on
    for _,it in ipairs(current.list.items) do
      if it.row.status==row.toggle then it.detail:set{text=on and "已启用" or "已停用"} end
    end
    controls=Motion.track(item.draw,on and 0 or 1,0.16)
    controls.retarget(on and 1 or 0)
  elseif row.radio and values[row.radio]~=index then
    current.list.items[values[row.radio]].draw(0)
    values[row.radio]=index
    controls=Motion.track(item.draw,0,0.15)
    controls.retarget(1)
  end
  if controls then animate() end
end

local function itemAt(x,y)
  if not current.list or x<7 or x>=W-7 or y<94 then return end
  if current.state.page.bottom and y>=H-95 then return end
  local pos=y+current.state.offset
  for i,item in ipairs(current.list.items) do
    local r=item.row
    if pos>=item.y and pos<item.y+item.h and (r.route or r.toggle or r.radio) then return item,i end
  end
end

local function tap(g)
  local x,y=g.x,g.y
  local page=current.state.page
  local center=abs(x-W/2)<=profile.capWidth/2
  if center and y<93 then
    begin(page.top=="more" and "settings" or "back")
  elseif center and y>=H-94 and (page.confirm or page.bottom) then
    if page.bottom=="refresh" then
      local s=current.state
      controls=Motion.track(function(v) s.offset=v current.list.scroll(v,0) end,s.offset,0.17)
      controls.retarget(0)
      animate()
    else
      begin("back")
    end
  elseif current.kb then
    if x>=156 and y>=141 and y<=190 then begin("back") else current.kb.tap(x,y) end
  elseif g.item then
    clickRow(g.item,g.index)
  end
end

local function scroll(pos)
  local list=current.list
  local s=current.state
  s.offset=min(list.limit,max(0,pos))
  fade=31
  list.scroll(s.offset,1)
end

tick=function()
  if transition then
    local t=transition
    if t.drag then return false end
    if t.track.tick() then return true end
    if t.overlay then t.overlay:delete() end
    finish(t)
    return false
  end
  if controls and not controls.tick() then controls=nil end
  if not gesture and abs(velocity)>0.45 then
    local old=current.state.offset
    scroll(old+velocity)
    velocity=current.state.offset==old and 0 or velocity*0.89
  elseif not gesture and fade>0 then
    fade=fade-1
    current.list.scroll(current.state.offset,min(1,fade/11))
  end
  return controls~=nil or (not gesture and fade>0)
end

local function unpress(g)
  if g.item then ui.highlight(g.item,false) end
end
local function press(x,y)
  if gesture then unpress(gesture) end
  if transition and transition.reveal then return end
  local g={x=x,y=y,lastX=x,lastY=y,speed=0}
  gesture=g
  if transition then
    g.mode="back"
    g.start=transition.pos
    transition.drag=true
  else
    velocity=0
    g.item,g.index=itemAt(x,y)
    if g.item then ui.highlight(g.item,true) end
  end
end

local function move(x,y)
  local g=gesture
  if not g then return end
  local dx,dy=x-g.x,y-g.y
  if not g.mode then
    if max(abs(dx),abs(dy))<6 then return end
    unpress(g)
    if current.kb and g.y>=305 then
      g.mode="keys"
      g.start=current.state.keyX
    elseif dx>0 and dx>abs(dy) and #stack>0 then
      g.mode="back"
      g.start=1
      begin("back",nil,true)
    elseif current.list and current.list.limit>0 and abs(dy)>=abs(dx) then
      g.mode="scroll"
      g.start=current.state.offset
    else
      g.mode="ignore"
    end
  end
  if g.mode=="back" then
    if x~=g.lastX then g.speed=x-g.lastX end
    transition.track.settle(max(0,min(1,g.start-dx/W)))
  elseif g.mode=="keys" then
    current.state.keyX=max(0,min(current.kb.limit,g.start-dx))
    current.kb.move(current.state.keyX)
  elseif g.mode=="scroll" then
    if y~=g.lastY then g.speed=min(38,max(-38,g.lastY-y)) end
    scroll(g.start-dy)
  end
  g.lastX,g.lastY=x,y
end

local function release(cancel)
  local g=gesture
  if not g then return end
  gesture=nil
  unpress(g)
  if g.mode=="back" then
    local t=transition
    local goal=t.goal
    if cancel then
      goal=t.back and 1 or 0
    elseif abs(g.lastX-g.x)>5 then
      goal=(t.pos<0.64 or (g.speed>8 and g.lastX-g.x>22)) and 0 or 1
    elseif g.y<93 then
      goal=0
    end
    settle(t,goal)
  elseif g.mode=="scroll" then
    velocity=cancel and 0 or g.speed
    animate()
  elseif not g.mode and not cancel then
    tap(g)
  elseif fade>0 then animate() end
end

current=render(state("home"))
local E=lv.EVENT
local function pointer(_,code)
  if code==E.PRESS_LOST then release(true) return end
  local x,y=lv.indev.get_act():get_point()
  if code==E.PRESSED then
    press(x,y)
  elseif code==E.PRESSING then
    move(x,y)
  elseif code==E.RELEASED then
    move(x,y)
    release(false)
  end
end
for _,event in ipairs({E.PRESSED,E.PRESSING,E.RELEASED,E.PRESS_LOST}) do
  root:onevent(event,pointer)
end
return {
  status=function()
    return current.state.id,current.state.offset,#stack,transition and transition.pos,values
  end
}
