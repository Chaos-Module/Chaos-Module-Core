-- SPDX-License-Identifier: Apache-2.0
-- P67. Only the packer-supplied flat names are used for output paths.
local lvgl = require("lvgl")
local TARGET_FIRMWARE = @TARGET_FIRMWARE@
local bind_click = @CLICK@
local read_target = @FIRMWARE_CHECK@
local kind, label = "@KIND@", "@SHORT_NAME@"
local entries = {@ENTRIES@}
local font = kind == "font"
local base = "/data/chaos/" .. kind
local index = base .. "/index.txt"
local source = (SCRIPT_PATH or "") .. (font and "font.ttf" or "pack.bin")
local root = lvgl.Object(nil, {w=336,h=480,pad_all=0,border_width=0,bg_color=0,bg_opa=lvgl.OPA(100)})
local function setup(o)
  o:clear_flag(lvgl.FLAG.SCROLLABLE)
  o:add_flag(lvgl.FLAG.EVENT_BUBBLE)
  o:add_flag(lvgl.FLAG.CLICKABLE)
end
setup(root)
local function center(y)
  return {type=lvgl.ALIGN.CENTER,x_ofs=0,y_ofs=y}
end
local function text(parent,s,size,y)
  return lvgl.Label(parent,{text=s,text_font=lvgl.Font("MiSans-Regular",size),
    text_color=0xffffff,align=center(y)})
end
text(root,font and "安装字体" or "安装图标包",32,-176)
local panel=lvgl.Object(root,{w=324,h=144,radius=36,pad_all=0,border_width=0,
  bg_color=0x262626,bg_opa=lvgl.OPA(100),align=center(-18)})
setup(panel)
text(panel,label,28,-24)
local status=text(panel,"等待安装",22,26)
local button=lvgl.Object(root,{w=324,h=84,radius=36,pad_all=0,border_width=0,
  bg_color=0x247af4,bg_opa=lvgl.OPA(100),align=center(138)})
setup(button)
text(button,"安装",30,0)
local function show(s) status:set{text=s} end
local function mkdir(path)
  local rc=os.execute("mkdir "..path)
  return rc==true or rc==0
end
local job,timer
local function open(path,mode)
  local ok, f = pcall(io.open, path, mode)
  assert(ok and f, "文件打开失败")
  job.handles[f]=true
  return f
end
local function close(f)
  local ok=f:close()
  job.handles[f]=nil
  assert(ok,"关闭失败")
end
local function read_exact(f,n,message)
  local data,problem=f:read(n)
  assert(not problem and type(data)=="string" and #data==n,message)
  return data
end
local function at_end(f)
  local extra,problem=f:read(1)
  return extra==nil and not problem
end
local function catalog()
  local ok, f, code = pcall(io.open, index, "rb")
  if not ok or not f then
    assert(code==2,"无法读取清单")
    return string.rep(" ",128)
  end
  job.handles[f]=true
  local s=read_exact(f,128,"清单异常")
  assert(at_end(f),"清单异常")
  close(f)
  return s
end
local function allocate(raw)
  local used,row={}
  for offset=1,128,16 do
    local line=raw:sub(offset,offset+15)
    if line==string.rep(" ",16) then
      row=row or offset
    else
      local key=tonumber(line:match("^0([1-8]) "))
      assert(key and not used[key],"清单异常")
      assert(line:sub(4,15):gsub(" +$","")~=label,"同名资源已安装")
      used[key]=true
    end
  end
  assert(row,"没有空闲槽位")
  for i=1,8 do
    if not used[i] then
      local dir=base.."/0"..i
      local dest=font and (base.."/st"..i..".ttf") or dir
      local ok, f, err = pcall(io.open, dest, "rb")
      if ok and f then close(f)
      elseif not ok or err==2 and (font or mkdir(dir)) then
        local line="0"..i.." "..label..string.rep(" ",12-#label).."\n"
        return dest,raw:sub(1,row-1)..line..raw:sub(row+16)
      end
    end
  end
  error("没有可用空槽")
end
local function verify(path,entry)
  local f=open(path,"rb")
  local a,b,left=1,0,entry[2]
  while left>0 do
    local n=math.min(left,4096)
    local s=read_exact(f,n,"资源缺失")
    for i=1,n do
      a=(a+s:byte(i))%65521
      b=(b+a)%65521
    end
    left=left-n
    coroutine.yield()
  end
  assert(at_end(f) and a==entry[3] and b==entry[4],"资源校验失败")
  close(f)
end
local function check_target()
  assert(lvgl.HOR_RES()==336 and lvgl.VER_RES()==480,"设备不匹配")
  local version, matched, message = read_target()
  assert(matched, message)
  assert(not job.version or job.version==version,"固件已变化")
  job.version=version
  assert(type(io)=="table" and type(io.open)=="function" and type(os)=="table"
    and type(os.execute)=="function" and type(os.rename)=="function" and type(os.remove)=="function",
    "当前表盘环境不支持安装")
end
local function install()
  check_target()
  mkdir("/data/chaos")
  mkdir(base)
  local raw=catalog()
  local dest,updated=allocate(raw)
  if not font then job.dir=dest end
  local src=open(source,"rb")
  if not font then assert(read_exact(src,8,"图标包异常")=="CIPK"..string.pack("<I4",#entries),"图标包异常") end
  local total,done=0,0
  for _,entry in ipairs(entries) do total=total+entry[2] end
  for _,entry in ipairs(entries) do
    local name,left=entry[1],entry[2]
    if not font then
      local header=string.pack("<I4I1",left,#name)..name
      assert(read_exact(src,#header,"图标包目录异常")==header,"图标包目录异常")
    end
    local final=font and dest or dest.."/"..name
    local tmp=final..".chaos-part"
    local f=open(tmp,"wb")
    job.files[tmp]=true
    while left>0 do
      local n=math.min(left,16384)
      local chunk=read_exact(src,n,"资源读取失败")
      assert(f:write(chunk),"资源写入失败")
      left,done=left-n,done+n
      show("安装中 "..math.floor(done*100/total).."%")
      coroutine.yield()
    end
    close(f)
    show("正在校验")
    verify(tmp,entry)
    check_target()
    assert(catalog()==raw,"清单已变化")
    assert(os.rename(tmp,final),"保存失败")
    job.files[tmp],job.files[final]=nil,true
  end
  assert(at_end(src),"资源长度异常")
  close(src)
  local tmp=index..".install"
  local f=open(tmp,"wb")
  job.files[tmp]=true
  assert(f:write(updated),"清单写入失败")
  close(f)
  f=open(tmp,"rb")
  assert(read_exact(f,128,"清单校验失败")==updated and at_end(f),"清单校验失败")
  close(f)
  assert(catalog()==raw,"清单已变化")
  check_target()
  assert(os.rename(tmp,index),"清单保存失败")
  job.files={}
  job.dir=nil
end
local function step()
  if not job then return end
  local ok,msg=coroutine.resume(job.thread)
  if ok and coroutine.status(job.thread)~="dead" then
    -- A periodic timer already schedules the next chunk. Some LVGL builds
    -- do not expose the optional ready method.
    if job.ready and not pcall(job.ready,timer) then job.ready=nil end
    return
  end
  pcall(timer.pause,timer)
  for f in pairs(job.handles) do pcall(f.close,f) end
  for path in pairs(job.files) do pcall(os.remove,path) end
  if job.dir then pcall(os.execute,"rmdir "..job.dir) end
  job=nil
  if ok then show("已安装，请到系统美化选择")
  else show(tostring(msg):match("([^:]+)$") or "安装失败") end
end
local function start()
  if type(coroutine)~="table" or type(coroutine.create)~="function"
    or type(coroutine.resume)~="function" or type(coroutine.status)~="function"
    or type(coroutine.yield)~="function" then return false end
  timer=timer or lvgl.Timer{period=20,repeat_count=-1,paused=true,cb=step}
  if not timer or type(timer.resume)~="function" or type(timer.pause)~="function" then
    return false
  end
  job={thread=coroutine.create(install),files={},handles={},
    ready=type(timer.ready)=="function" and timer.ready or nil}
  return timer:resume()~=false
end
local bound=bind_click(lvgl,button,function()
  if job then return end
  local ok,started=pcall(start)
  if not ok or not started then
    job=nil
    show("无法启动安装")
  end
end)
if not bound then
  button:clear_flag(lvgl.FLAG.CLICKABLE)
  show("当前表盘不支持点击")
end
