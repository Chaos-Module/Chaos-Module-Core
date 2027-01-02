-- Execute the packaged production loader, including its real coroutine runner.
-- lua tests/loader_updates.lua dist/p67-3.101.043
-- lua tests/loader_updates.lua build/p65-3.100.031/release/full <P65 .031 AP>
local root=assert(arg[1],"expected built target directory")
local function disk(path)
  local f=assert(io.open(path,"rb"));local value=f:read("*a");f:close();return value
end
local script=disk(root.."/loader.lua")
local watch=script:find('local TARGET_DEVICE = "p65"',1,true)~=nil
local watch_props
if watch then
  local ap=assert(io.open(assert(arg[2],'expected P65 .031 AP'),'rb'))
  assert(ap:seek('set',0x2fee6c))
  watch_props=assert(ap:read(159))
  ap:close()
end
local modern=script:find('local TARGET_FIRMWARE = "4.103.053"',1,true)~=nil
local native=script:find('local NATIVE_LOADER = true',1,true)~=nil
local generation=assert(script:match('local ASSETS_DIR = "([^"]+)"'))
local direct = generation:match("^/data/app/watchface/market/") ~= nil
local package_root = direct and generation..'/' or '/package/'
local sliced=native and script:find('"ui_main.bin"',1,true)~=nil
local function is_page_asset(n,name)
  local file = sliced and name:gsub('^loader_', 'ui_') or name
  -- The red action edge is also reused on the offscreen settings page.
  return n.kind=='image' and n.props.src==package_root..file..'.bin'
      and (not sliced or name~='loader_incompatible' or n.props.y==324)
end
local names={}
local asset_list=assert(script:match('local CORE_ASSETS = ({[^}]+})'))
for name in asset_list:gmatch('"([^"]+)"') do names[#names+1]=name end
assert(#names>=5,"missing runtime asset list")
local payloads={}
if not sliced then payloads[package_root..'chaos_core.bin']=disk(root..'/chaos_core.ko') end
for _,n in ipairs(names) do payloads[package_root..n]=disk(root..'/assets/'..n) end
if native then for _,n in ipairs({'n67_backend.bin','n67-stage1.bin','chaos_core.n67b'}) do payloads[package_root..n]=disk(root..'/assets/'..n) end end
local CORE=sliced and '/data/chaos/chaos_core.n67b' or '/data/chaos/chaos_core.ko'
local RECEIPT='/data/chaos/core-registration.state'
local RC='/data/rc.d/chaos.sh'
local BACKUP='/data/chaos/.autorun-chaos.sh.bak'
local PRIOR_BACKUP='/data/chaos/.autorun-1.2.7-alpha.bak'
-- Optional fixtures come from user's old packages. CI uses a synthetic script
-- with a known digest, so no legacy implementation is checked in.
local alpha=not watch and arg[2] and disk(arg[2]) or string.rep('a',419)..'\n'
local alpha_script=arg[2] and script or script:gsub(
  '%[420%] = "%x+"',
  '[420] = "8f34cd2709ad285c259cdb1c6887019cabd074083e0fe929107507327ac4262e"')

local cases=0
local function scenario(options)
  options=options or {}
  local files={["/proc/modules"]=""}
  local mounted=options.mounted or package_root
  if watch then files['/etc/build.prop']=options.wrong_build and watch_props..' ' or watch_props end
  if modern then files['/etc/build.prop']=options.wrong_firmware
      and 'ro.build.version=4.103.054\nro.build.id=CONBINE_LTALM078_T4.103.054\n'
      or 'ro.build.version=4.103.053\nro.build.id=CONBINE_LTALM078_T4.103.053\n' end
  local memory={[0x200e4918]=0x80,[0x3cf7e208]=0x3cf7e210,[0x3cf7e210]=0x3cf7eff0,
    [0x3cf7e214]=0xdeadbeef,[0x3cf7e218]=0x54,[0x3cf7eff4]=0x14,[0x3cf7effc]=4160}
  for address,text in pairs({[0x0c080810]=options.wrong_firmware and '3.1.191' or '3.1.190',
      [0x0c080850]=options.wrong_build and 'OTHER' or 'CONBINE_LTALM054_T1190_09161923_release_6006'}) do
    text=text..'\0';for offset=0,#text-1,4 do
      local value=0;for byte=0,3 do value=value+(text:byte(offset+byte+1) or 0)*256^byte end
      memory[address+offset]=value
    end
  end
  for path,body in pairs(payloads) do files[mounted..path:sub(#package_root+1)]=body end
  files['/data/chaos/settings.cfg']=options.settings or '\0'
  files['/data/chaos/launcher.cfg']=options.launcher
  files['/data/chaos/loader.cfg']='user-preference'
  files['/data/chaos/user.cfg']='keep-user-data'
  files['/data/chaos/assets/home_header.bin']='legacy-running-resource'
  if options.loaded then
    files['/proc/modules']='chaos_core,0,0,0,0x20010000,29116,0,0\n'
    files[CORE]='old-core'
    if native then files['/dev/chaos_core']='CHN1'..string.rep('\0',4)..'\1'..string.rep('\0',3) end
  elseif options.legacy_loaded then
    files['/dev/chaos']='legacy-status'
  elseif options.similar then files['/proc/modules']='chaos_core_backup,0,0,0\n' end
  if options.foreign then files[RC]='foreign-owner\n' end
  if options.registration then files[RC]=options.registration end
  if options.backup then files[BACKUP]=options.backup end
  if options.prior_backup then files[PRIOR_BACKUP]=options.prior_backup end
  if options.corrupt then
    local path=mounted..options.corrupt
    files[path]=options.same_size and string.char(255-files[path]:byte(1))..files[path]:sub(2)
        or files[path]..'damaged'
  end
  local commands,renames,writes={}, {}, {}
  local dirs={['/data']=true,['/data/chaos']=true}
  if options.empty_root then dirs['/data/chaos']=nil end
  if options.existing_assets then dirs['/data/chaos/assets']=true;dirs[generation]=true end
  if options.manager then dirs['/data/rc.d']=true end
  local mock=dofile('tests/mock_lvgl.lua')
  local function open(path,mode)
    mode=mode or 'r'
    if native and path==RC then error('N67 must not access P67 autostart registration') end
    if options.proc_missing and path=="/proc/modules" then return nil,"missing",2 end
    if options.unreadable==path and mode~='wb' then return nil,'permission denied',13 end
    if native and path=='/dev/chaos_core' and mode=='wb' then
      if not files[path] then return nil,'missing',2 end
      return {write=function(_,body)assert(body=='R');files[path]='CHN1'..string.rep('\0',4)..'\1'..string.rep('\0',3);return true end,
        close=function()return true end}
    end
    if mode=='wb' then
      local parent=path:match('^(.*)/[^/]+$')
      if not dirs[parent] then return nil,'no directory',2 end
      if options.open_fail==path then return nil,'full',28 end
      files[path]='';writes[#writes+1]=path
      return {
        write=function(_,body)
          if options.write_fail==path then return nil,'full' end
          files[path]=files[path]..(options.short_write==path and body:sub(1,-2) or body)
          return true
        end,
        close=function() if options.close_fail==path then return nil,'I/O error' end return true end,
      }
    end
    local value=files[path]
    if not value then return nil,'missing',2 end
    local pos=1
    return {
      seek=function(_,whence,off)
        if options.no_seek then return nil,'not supported' end
        assert(whence=='end' and off==0)
        pos=#value+1
        return #value
      end,
      read=function(_,n)
        if options.read_fail==path then return nil,'I/O error' end
        if n=='*a' then local rest=value:sub(pos);pos=#value+1;return rest end
        if pos>#value then return nil end
        local result=value:sub(pos,pos+n-1);pos=pos+#result
        if options.measure and (path:sub(1,#package_root)==package_root or path:match('^/data/chaos/')) then
          options.measure(#result,path)
        end
        return result
      end,
      close=function() return true end,
    }
  end
  local now=100000
  local env=setmetatable({SCRIPT_PATH=options.script_path or mounted,require=function(n) assert(n=='lvgl');return mock end,
    print=function()end,io={open=open},os={date=os.date,clock=options.clock,time=function()return now end},debug={upvalueid=function()return 'userdata: 0x3cf7e200' end}}, {__index=_G})
  env.os.execute=function(cmd)
    commands[#commands+1]=cmd
    if native and cmd:match('^mw ') then
      local address,value=cmd:match('^mw (%x+)=(%x+)$')
      if address then memory[tonumber(address,16)]=tonumber(value,16);return 0 end
      address=assert(cmd:match('^mw (%x+) 4 > '));local path=cmd:match(' > (.+)$')
      files[path]=string.format('0x%s = 0x%08x\n',address,memory[tonumber(address,16)] or 0);return 0
    end
    if native and cmd:match('^exec ') then
      local address=tonumber(cmd:match('0x(%x+)$'),16)
      if address==0x3cf7f001 then
        memory[0x3cf7f01c]=0;memory[0x3cf7f020]=0x3cf90000;memory[0x3cf7f024]=16000;memory[0x3cf7f028]=2
        memory[0x200e4918]=memory[0x200e4918]+4
        files['/dev/chaos_core']='CHN1'..string.rep('\0',4)..'\0'..string.rep('\0',3)
      else assert(address==0x0c51d91f) end
      return 0
    end
    local dir=cmd:match('^mkdir %-p (.+)$')
    if dir then
      error('installer must use one-level mkdir: '..cmd)
    end
    dir=cmd:match('^mkdir ([/%w._-]+)$')
    if dir then
      if options.mkdir_fail==dir or files[dir] then return 1 end
      if dirs[dir] then return 1 end -- EEXIST must not abort deployment
      local parent=dir:match('^(.*)/[^/]+$')
      if not dirs[parent] then return 1 end
      dirs[dir]=true;return 0
    end
    local key,path=cmd:match('^getprop ([%w._]+) > (.+)$')
    if key then
      files[path]=key=='ro.build.version' and (options.wrong_firmware and '3.101.044\n' or '3.101.043\n')
        or key=='ro.build.customer_version' and (options.wrong_build and 'OTHER\n' or 'CONBINE_LTALM078_T3.101.043_08041658\n') or ''
      return 0
    end
    if native and (cmd=='ls -R /data/app/watchface/market > /data/chaos/market-tree.txt'
        or cmd=='ls /data/app/watchface/market > /data/chaos/market.lst') then
      -- The mock mounts only SCRIPT_PATH, without alternate market roots.
      return 1
    end
    local from,to=cmd:match('^cp ([/%w._-]+) ([/%w._-]+)$')
    if from then
      local body=files[from]
      local target=open(to,'wb')
      if not body or not target then return 1 end
      local wrote=target:write(body)
      local closed=target:close()
      return wrote and closed and 0 or 1
    end
    from,to=cmd:match('^mv ([/%w._-]+) ([/%w._-]+)$')
    if from then return env.os.rename(from,to) and 0 or 1 end
    if cmd:match('^insmod ') then
      assert(not native,'N67 must never invoke insmod')
      assert(cmd=='insmod '..(direct and mounted..'chaos_core.bin' or CORE)..' chaos_core'..((watch or modern) and '' or ' &'),'unexpected load command')
      if options.exit_code then return nil,'exit',options.exit_code end
      if options.insmod_fail then return 1 end
      if not options.defer_load then
        files['/proc/modules']='chaos_core,0,0,0\n'
        files[RECEIPT]=options.registration_result or 'registered\n'
      end
      return 0
    end
    if cmd=='rmdir /data/cube' or cmd=='rmdir /data/cube/feature_pack' then
      local path=cmd:sub(7)
      for _,tree in ipairs({files,dirs}) do
        for name in pairs(tree) do if name:sub(1,#path+1)==path..'/' then return 1 end end
      end
      dirs[path]=nil;return 0
    end
    local removed=cmd:match('^rm %-f (.+)$')
    if removed then files[removed]=nil;return 0 end
    removed=cmd:match('^rm %-rf (.+)$')
    if removed and (options.reset_fail or options.fail_tree==removed) then return 1 end
    if removed then
      for name in pairs(files) do if name==removed or name:sub(1,#removed+1)==removed..'/' then files[name]=nil end end
      for name in pairs(dirs) do if name==removed or name:sub(1,#removed+1)==removed..'/' then dirs[name]=nil end end
      return 0
    end
    error('unexpected shell command '..cmd)
  end
  env.os.remove=function(path)
    if options.remove_fail==path then return nil,'I/O error' end
    if not files[path] then return nil,'missing',2 end
    files[path]=nil;return true
  end
  env.os.rename=function(from,to)
    if options.rename_fail==to then return nil,'I/O error' end
    assert(files[from] or dirs[from],'missing rename source')
    if to==CORE and not direct then
      for _,name in ipairs(names) do assert(files[generation..'/'..name]==files[package_root..name],'KO committed before resources') end
    end
    renames[#renames+1]={from,to}
    if dirs[from] then
      assert(not dirs[to] and not files[to],'rename directory target occupied')
      local moved={};for name,body in pairs(files) do
        if name:sub(1,#from+1)==from..'/' then moved[to..name:sub(#from+1)]=body;files[name]=nil end
      end
      for name,body in pairs(moved) do files[name]=body end
      local moved_dirs={};for name in pairs(dirs) do
        if name==from or name:sub(1,#from+1)==from..'/' then moved_dirs[to..name:sub(#from+1)]=true;dirs[name]=nil end
      end
      for name in pairs(moved_dirs) do dirs[name]=true end
    else files[to]=files[from];files[from]=nil end
    return true
  end
  local api=assert(load(options.alpha_fixture and alpha_script or script,'packaged-loader','t',env))()
  local function hit(y,x)
    local hidden
    for _,n in ipairs(mock.__tree.nodes) do
      if n.on_clicked and n.props.align and n.props.align.y_ofs==y and (not x or n.props.align.x_ofs==x) then
        if n.parent.props.align.y_ofs==0 then return n end
        hidden=hidden or n -- Some tests deliberately deliver stale hidden events.
      end
    end
    if hidden then return hidden end
    error('missing hit '..y)
  end
  local function drain(observe)
    for iteration=1,5000 do
      local pending=false
      for _,n in ipairs(mock.__tree.nodes) do
        if n.kind=='timer' and n.timer.running and not n.timer.deleted then
          pending=true;n.timer.cb(n.timer)
          if observe then observe(n.timer) end
        end
      end
      if not pending then return end
    end
    error('runner did not finish')
  end
  local function click(y,x) hit(y,x):click();drain() end
  local function visible(image)
    for _,n in ipairs(mock.__tree.nodes) do
      if is_page_asset(n,image) then
        return n.parent.props.align.y_ofs==0
      end
    end
    return false
  end
  local function action_text()
    for _,n in ipairs(mock.__tree.nodes) do
      if n.kind=='label' and n.props.align and n.props.align.y_ofs==336 then return n.props.text end
    end
  end
  local function loads()
    local count=0
    for _,cmd in ipairs(commands) do if cmd:match('^insmod ') then
      assert(not native,'N67 must never invoke insmod') count=count+1 end end
    return count
  end
  local function unchanged()
    assert(files[CORE]=='old-core','prior KO changed on failed update')
    assert(files['/data/chaos/assets/home_header.bin']=='legacy-running-resource')
    assert(files['/data/chaos/loader.cfg']=='user-preference')
    assert(files['/data/chaos/user.cfg']=='keep-user-data')
    assert(loads()==0,'updated a resident KO with insmod')
  end
  return {files=files,commands=commands,renames=renames,writes=writes,hit=hit,click=click,drain=drain,loads=loads,api=api,unchanged=unchanged,dirs=dirs,visible=visible,action_text=action_text,tree=mock.__tree,advance=function(seconds)now=now+seconds end}
end
local function test(name,body) body();cases=cases+1;print('PASS '..name) end

if watch then
  local slot='/data/chaos/installer.slot'
  local legacy='/data/app/watchface/market/990000000065/_lua/_Lua/'
  assert(package_root=='/data/app/watchface/market/979820260926/_lua/_Lua/')
  local function log(s)
    s.click(402);s.click(345)
    for _,node in ipairs(s.tree.nodes) do
      local text=node.kind=='label' and node.props.text
      if text and text:find('设置入口：',1,true) then return (text:gsub('\n','')) end
    end
    error('no on-screen log')
  end
  for index,path in ipairs({package_root,legacy}) do
    test('P65 direct load and on-screen log at '..path,function()
      local s=scenario{mounted=path,empty_root=true}
      s.click(324)
      assert(s.api.status().last_result and s.loads()==1 and s.files[slot]==tostring(index-1))
      assert(not s.files[CORE])
      local text=log(s)
      assert(text:match('^%[OK%]') and text:find(path:match('market/(%d+)'),1,true))
      assert((text:find('使用旧版工程目录',1,true)~=nil)==(path==legacy))
      assert(text:find('核心校验通过',1,true) and text:find('应用已注册',1,true))
    end)
  end
  test('P65 refuses an unexpected mount before writing any files',function()
    local path='/data/app/watchface/market/111111111111/_lua/_Lua/'
    local s=scenario{mounted=path}
    s.click(324)
    local text=log(s)
    assert(s.loads()==0 and #s.writes==0 and text:find('安装器目录不匹配',1,true))
    assert(text:find('实际 '..path,1,true) and text:find('预期 '..package_root,1,true))
  end)
  test('P65 wrong build and resident Core never overwrite the active slot',function()
    for _,options in ipairs({{wrong_build=true},{loaded=true,mounted=legacy}}) do
      local s=scenario(options)
      s.files[slot]='0'
      s.click(324)
      assert(s.files[slot]=='0' and s.loads()==0)
      if options.wrong_build then assert(s.api.status().read_only and #s.writes==0)
      else assert(s.api.status().update_pending) end
    end
  end)
  for _,case in ipairs({
      {{corrupt='chaos_core.bin',same_size=true,mounted=legacy},0,'chaos_core.bin 校验失败'},
      {{unreadable=package_root..names[1]},0,'资源不可读 '..names[1]},
      {{short_write=slot..'.new'},0,'无法确认安装器目录选择'},
      {{proc_missing=true},0,'无法确认 /proc/modules'},
      {{insmod_fail=true},1,'insmod 失败 rc=1'},
      {{exit_code=7},1,'insmod 失败 exit=7'},
      {{registration_result='page_rejected\n'},1,'主页注册被拒绝'},
      {{registration_result='waiting_ui\n'},1,'加载超时 等待界面线程'},
      {{defer_load=true},1,'加载超时 无完整回执'},
  }) do
    test('P65 '..case[3],function()
      local s=scenario(case[1])
      s.click(324)
      local text=log(s)
      assert(s.api.status().last_result==false and s.loads()==case[2],text)
      assert(text:find('[ERR] '..case[3],1,true),text)
    end)
  end
  print('ALL '..cases..' P65 INSTALLER SCENARIOS PASSED')
  return
end

test('entry switches persist independently across installs and resident updates',function()
  local s=scenario{}
  assert(s.api.status().inject_launcher and not s.api.status().inject_settings)
  s.click(89);s.click(175);s.click(324)
  assert(s.api.status().loaded and s.loads()==(native and 0 or 1))
  assert(s.files['/data/chaos/settings.cfg']=='\1')
  assert(s.files['/data/chaos/launcher.cfg']=='\0')
  local update=scenario{loaded=true,settings='\1',launcher='\0'}
  assert(update.api.status().inject_settings and not update.api.status().inject_launcher)
  update.click(175);update.click(324)
  assert(update.api.status().update_pending and update.loads()==0)
  assert(update.files['/data/chaos/launcher.cfg']=='\1')
  assert(update.files['/data/chaos/settings.cfg']=='\1')
  assert(update.files['/data/chaos/loader.cfg']=='user-preference')
  local only=scenario{loaded=true,settings='\1'}
  only.click(175);only.click(324)
  assert(only.files['/data/chaos/launcher.cfg']=='\0' and only.files['/data/chaos/settings.cfg']=='\1')
  local legacy=scenario{launcher='\0\1'}
  assert(legacy.api.status().inject_launcher)
end)

local function cleared(s)
  for _,tree in ipairs({s.files,s.dirs}) do
    for path in pairs(tree) do
      assert(path~='/data/chaos' and not path:match('^/data/chaos/'),'reset left '..path)
    end
  end
end

if not native then
  test('P67 loader reserves back slots for child pages and returns to the caller',function()
    local s=scenario{}
    local function check(page,embedded)
      assert(s.visible('loader_'..page))
      local hit=s.hit(6,6)
      assert(hit.props.w==72 and hit.props.h==72)
      local count=0
      for _,node in ipairs(hit.parent.children) do
        if node.props.src==package_root..'nav_back.bin' then
          assert(node.props.x==6 and node.props.y==6)
          count=count+1
        end
      end
      assert(count==(embedded and 0 or 1))
      return hit
    end
    local function no_root_back(screen, image)
      assert(screen.visible(image))
      local root
      for _,n in ipairs(screen.tree.nodes) do
        if is_page_asset(n,image) then root=n.parent end
      end
      assert(root)
      for _,n in ipairs(root.children) do
        assert(n.props.src~=package_root..'nav_back.bin')
        local a=n.props.align
        assert(not (n.on_clicked and a and a.y_ofs<80 and a.x_ofs<78))
      end
    end
    no_root_back(s,'loader_main')
    no_root_back(scenario{wrong_firmware=true},modern and 'loader_main' or 'loader_incompatible')
    s.click(402)
    local settings=check('settings')
    s.click(429)
    local log=check('log')
    settings:click();assert(s.visible('loader_log'))
    log:click();check('settings')
    s.click(263)
    check('autostart'):click();check('settings')
    s.click(347)
    check('reset',true):click()
    check('settings'):click()
    no_root_back(s,'loader_main')
    assert(s.loads()==0 and s.files['/data/chaos/user.cfg']=='keep-user-data')
  end)
  test('P67 settings back artwork and hit share the original 72px slot',function()
    local s=scenario{}
    s.click(402)
    assert(s.visible('loader_settings'))
    local page,icon,back,title
    for _,n in ipairs(s.tree.nodes) do
      if is_page_asset(n,'loader_settings') then page=n.parent end
      if n.parent==page and n.props.src==package_root..'nav_back.bin' then icon=n end
      local a=n.props.align
      if page and n.parent==page and n.on_clicked and a then
        if a.x_ofs==6 and a.y_ofs==6 then back=n end
        if a.x_ofs==78 and a.y_ofs==35 then title=n end
      end
    end
    assert(icon and icon.parent==page and icon.props.x==6 and icon.props.y==6)
    assert(back and back.props.w==72 and back.props.h==72)
    back:click();s.drain()
    assert(s.visible('loader_main') and s.loads()==0)
    s.click(402)
    assert(s.visible('loader_settings') and title and title.props.w==195 and title.props.h==42)
    title:click();s.drain()
    assert(s.visible('loader_main') and s.loads()==0)
  end)
end

test('confirmed reset removes the exact installation tree once',function()
  local s=scenario{loaded=true,existing_assets=true}
  s.files['/data/chaos-other/file']='neighbor'
  s.files['/data/cube/file']='cube'
  s.files['/data/chaos/.hidden']='private'
  s.dirs['/data/chaos/empty']=true
  s.click(402);s.click(native and 263 or 347);s.click(6,258);s.click(6,258)
  cleared(s)
  assert(s.dirs['/data'] and s.files['/data/chaos-other/file']=='neighbor' and s.files['/data/cube/file']=='cube')
  local count=0
  for _,cmd in ipairs(s.commands) do
    if cmd:match('^rm %-rf ') then assert(cmd=='rm -rf /data/chaos');count=count+1 end
  end
  assert(count==1)
end)
if modern then
  test('053 retains its separate deployment path',function()
    local s=scenario()
    s.click(324)
    assert(s.api.status().last_result and s.loads()==1)
    local copies=0
    for _,cmd in ipairs(s.commands) do if cmd:match('^cp ') then copies=copies+1 end end
    assert(copies==#names+1 and s.files[CORE]==payloads[package_root..'chaos_core.bin'])
  end)
  return
end

test('installer controls cancel press feedback and reverse from the live switch position', function()
  local s = scenario{}
  s.click(402)
  local hit = s.hit(89)
  local overlay = hit.children[1]
  local knob
  for _, node in ipairs(hit.parent.children) do
    if node.props.w == 78 and node.props.align.y_ofs == 101 then knob = node.children[1] end
  end
  assert(knob and knob.props.align.x_ofs == 4)
  hit:send_event(1)
  assert(overlay.props.bg_opa > 0)
  hit:send_event(3)
  s.drain()
  assert(overlay.props.bg_opa == 0 and not s.api.status().inject_settings)
  hit:click()
  local timer = s.tree.nodes[#s.tree.nodes].timer
  assert(timer and timer.running and s.api.status().inject_settings)
  timer.cb(timer)
  timer.cb(timer)
  local intermediate = knob.props.align.x_ofs
  assert(intermediate > 4 and intermediate < 32)
  hit:click()
  assert(not s.api.status().inject_settings and knob.props.align.x_ofs == intermediate)
  assert(s.tree.nodes[#s.tree.nodes].timer == timer)
  s.drain()
  assert(knob.props.align.x_ofs == 4 and timer.deleted)
  hit:click()
  local leave_timer = s.tree.nodes[#s.tree.nodes].timer
  if native then s.hit(0):click() else s.hit(6,6):click() end
  assert(leave_timer.deleted and knob.props.align.x_ofs == 32)
end)

test('installation progress advances with completed stages', function()
  local function progress(s)
    for _, node in ipairs(s.tree.nodes) do
      if node.props.y == 382 and node.props.w == 240 then return node, node.children[1] end
    end
    error('installer progress strip missing')
  end
  local s = scenario{}
  local rail, fill = progress(s)
  local hidden = 1
  assert(rail.flags[hidden])
  s.hit(324):click()
  assert(not rail.flags[hidden] and fill.flags[hidden])
  local partial = false
  s.drain(function(timer)
    if timer.running and not fill.flags[hidden] then
      assert(fill.props.w < rail.props.w)
      partial = true
    end
  end)
  assert(partial and fill.props.w == rail.props.w and s.api.status().loaded)
  if not native then
    local failed = scenario{insmod_fail=true}
    failed.click(324)
    local failed_rail, failed_fill = progress(failed)
    assert(failed_fill.props.w > 0 and failed_fill.props.w < failed_rail.props.w)
    assert(failed_fill.props.bg_color == 0xFF453A)
    assert(failed.action_text() == '失败，请查看日志')
  end
end)

  test('installer creates absolute directories one level at a time and tolerates EEXIST',function()
    for _,options in ipairs({{empty_root=true},{existing_assets=true}}) do
      local s=scenario(options);s.click(324)
      assert(s.api.status().loaded,'plain mkdir failed to deploy resources')
      for _,name in ipairs(names) do assert(s.files[generation..'/'..name]==payloads[package_root..name]) end
      for _,cmd in ipairs(s.commands) do assert(not cmd:find('mkdir -p ',1,true)) end
    end
  end)
if direct then
  test('direct loading requires the current face, all resources and an intact KO',function()
    for _,opts in ipairs({{script_path='/other/'},{unreadable=package_root..names[1]},
        {corrupt='chaos_core.bin'},{corrupt='chaos_core.bin',same_size=true},
        {read_fail=package_root..'chaos_core.bin'},{empty_root=true,mkdir_fail='/data/chaos'}}) do
      local s=scenario(opts);s.click(324)
      assert(s.loads()==0 and not s.files[CORE])
    end
    local s=scenario{};s.click(324)
    assert(s.loads()==1 and not s.files[CORE] and not s.dirs['/data/chaos/assets'])
    for _,cmd in ipairs(s.commands) do assert(not cmd:match('^cp ') and not cmd:match('^mv ')) end
  end)
else
  test('directory failures stop at actual writes before Core commit or execution',function()
    for _,options in ipairs({{empty_root=true,mkdir_fail='/data/chaos'},
        {mkdir_fail='/data/chaos/assets'},{mkdir_fail=generation}}) do
      local s=scenario(options);s.click(324)
      assert(not s.api.status().loaded and not s.files[CORE])
      assert(s.loads()==0)
      for _,cmd in ipairs(s.commands) do assert(not cmd:match('^exec ')) end
      assert(s.action_text()=='失败，请查看日志')
    end
    local s=scenario{loaded=true,mkdir_fail=generation};s.click(324)
    s.unchanged();assert(not s.api.status().update_pending)
  end)
test('failed or truncated staging never replaces the resident Core',function()
  local image=sliced and 'chaos_core.n67b' or 'chaos_core.bin'
  for _,opts in ipairs({{corrupt=image},{read_fail=CORE..'.new'},
      {short_write=CORE..'.new'},{corrupt=image,same_size=true}}) do
    opts.loaded=true
    local s=scenario(opts);s.click(324);s.unchanged()
    assert(not s.api.status().update_pending and not s.files[CORE..'.new'])
  end
end)
end
test('log retains more than ten lines inside a clipped scrollable viewport',function()
  local s=scenario{}
  -- Direct injection no longer fills the log with one line per copied file.
  for i=1,(direct and 6 or 1) do s.click(324) end
  s.click(402);s.click(native and 345 or 429)
  local log
  for _,node in ipairs(s.tree.nodes) do
    if node.kind=='label' and node.props.text:find('设置入口：',1,true) then log=node end
  end
  assert(log and log.parent.flags[16])
  assert(log.parent.props.h==273 and log.parent.props.w==276)
  local _,lines=log.props.text:gsub('\n','')
  assert(lines>=10,'log text still truncated to ten lines')
  s.click(399);assert(log.props.text=='暂无日志')
end)

if native then
  if sliced then
    test('N67 auto-start yields across file boundaries and leaves navigation usable',function()
      for _,timed in ipairs({false,true}) do
        local bytes,peak,t,turns=0,0,0,0
        local s=scenario{
          clock=function() return t end,
          measure=function(n,path)
            if path==CORE or path:sub(1,#generation)==generation then
              bytes=bytes+n
              if timed then t=t+0.008 end
            end
          end,
        }
        s.files['/data/chaos/boot-inject.cfg']='\1'
        for _,name in ipairs(names) do s.files[generation..'/'..name]=payloads[package_root..name] end
        for _,name in ipairs({'n67-stage1.bin','chaos_core.n67b','n67_backend.bin'}) do
          s.files['/data/chaos/'..name]=payloads[package_root..name]
        end
        local visited=false
        s.drain(function()
          if bytes>0 then
            turns=turns+1;peak=math.max(peak,bytes);bytes=0
            if not visited then
              visited=true
              local settings=s.hit(402)
              settings:send_event(1)
              local feedback=settings.children[1].props.bg_opa
              settings:send_event(8);settings:click()
              assert(s.visible('loader_settings'))
              s.hit(263):click();assert(s.visible('loader_settings'),'reset must stay locked')
              s.hit(345):click();assert(s.visible('loader_log'))
              s.hit(0):click();assert(s.visible('loader_main'))
              assert(feedback>0,'no navigation feedback while busy')
            end
          end
        end)
        print('N67 UI budget',timed,peak,turns)
        assert(visited and turns>1 and peak<=(timed and 2048 or 26623),'UI read slice exceeded')
        assert(s.api.status().loaded and s.api.status().last_result)
      end
    end)
    test('N67 automatic restart reuses only fully verified files and repairs one damaged resource',function()
      for _,damaged in ipairs({false,names[1],'chaos_core.n67b'}) do
        local s=scenario{}
        s.files['/data/chaos/boot-inject.cfg']='\1'
        local function seed(name,path)
          local bytes=payloads[package_root..name]
          if name==damaged then bytes=string.char((bytes:byte(1)+1)%256)..bytes:sub(2) end
          s.files[path..'/'..name]=bytes
        end
        for _,name in ipairs(names) do seed(name,generation) end
        for _,name in ipairs({'n67-stage1.bin','chaos_core.n67b','n67_backend.bin'}) do
          seed(name,'/data/chaos')
        end
        s.drain()
        assert(s.api.status().loaded and s.loads()==0)
        local copies=0
        for _,cmd in ipairs(s.commands) do if cmd:match('^cp ') then copies=copies+1 end end
        assert(copies==(damaged and 1 or 0),'unexpected boot copies: '..copies)
        assert(s.files[generation..'/'..names[1]]==payloads[package_root..names[1]])
        assert(s.files[CORE]==payloads[package_root..'chaos_core.n67b'])
      end
    end)
  end
  test('N67 packaged installer stages and loads through the owned-memory backend',function()
    local s=scenario();s.click(324)
    assert(s.api.status().loaded and not s.api.status().update_pending)
    assert(s.files[CORE] and s.files['/data/chaos/chaos_core.n67b']==payloads[package_root..'chaos_core.n67b'])
    if sliced then assert(not s.files['/data/chaos/chaos_core.ko']) end
    assert(s.files['/dev/chaos_core']:byte(9)==1,'UI registration was not confirmed')
    assert(s.loads()==0,'N67 used p67 loading command')
    assert(s.files['/data/chaos/native-word.txt'])
    s.click(324);assert(s.api.status().update_pending)
    assert(not s.files[RC],'N67 wrote an unsupported boot script')
  end)
  test('N67 has no autostart page or actions; reset and log use the compact settings layout',function()
    local s=scenario{foreign=true};s.click(324);s.click(402)
    assert(s.visible('loader_settings'))
    for _,node in ipairs(s.tree.nodes) do
      if node.kind=='image' then assert(not node.props.src:find('loader_autostart',1,true)) end
      if node.on_clicked and node.props.align then
        assert(node.props.align.y_ofs~=205 and node.props.align.y_ofs~=319,'N67 retained autostart actions')
      end
    end
    s.click(263);assert(s.visible('loader_reset'))
    s.click(6,6);assert(s.visible('loader_settings'))
    s.click(345);assert(s.visible('loader_log'))
    s.click(0);assert(s.visible('loader_main'))
    s.click(402);s.click(263);s.click(6,258)
    assert(s.visible('loader_main') and s.action_text()=='清除完成')
    assert(s.files[RC]=='foreign-owner\n','N67 reset touched P67 autostart registration')
    for _,node in ipairs(s.tree.nodes) do
      if node.kind=='label' then assert(not node.props.text:find('自启动',1,true)) end
    end
  end)
  test('N67 accepts the requested version without reading its Build string',function()
    local s=scenario{wrong_build=true};s.click(324)
    assert(s.api.status().loaded)
    for _,cmd in ipairs(s.commands) do assert(not cmd:match('^mw 0c08085'),'N67 read the Build identity') end
  end)
  test('N67 rejects wrong firmware before native execution',function()
    for _,options in ipairs({{wrong_firmware=true}}) do
      local s=scenario(options);s.click(324);assert(not s.api.status().loaded)
      for _,cmd in ipairs(s.commands) do assert(not cmd:match('^exec '),'mismatched target executed native code') end
    end
  end)
  print('ALL N67 PACKAGED LUA INSTALLER SCENARIOS PASSED');return
end

test('043 opens without recreating the install directory or probing locale',function()
  local s=scenario{empty_root=true}
  assert(not s.dirs['/data/chaos'] and not s.files['/data/.chaos-043-version.tmp'])
  assert(#s.commands==1 and s.commands[1]=='getprop ro.build.version > /data/.chaos-043-version.tmp')
  assert(s.api.status().compatible)
end)
test('043 only delegates approved Cube digests on a fresh manual launch',function()
  local cube,archives,bytes=nil,0,0
  for _,name in ipairs(names) do
    if name:match('^cube%-[%w_%-]+%.bin$') then
      cube=name;archives=archives+1;bytes=bytes+#payloads[package_root..name]
    end
  end
  if not cube then return end
  local read,ticks,after_dispatch=0,0,0
  local function measure(n,path)
    if path:match('/cube%-[%w_%-]+%.bin$') then read=read+n end
  end
  local s=scenario{measure=measure}
  s.hit(324):click()
  s.drain(function()
    ticks=ticks+1
    if s.loads()>0 then after_dispatch=after_dispatch+1 end
  end)
  assert(s.loads()==1 and s.api.status().last_result and read==4*archives)
  assert(after_dispatch<=3,'registration receipt was already available')
  print('043 fresh Cube preflight: '..read..' of '..bytes..' bytes, '..ticks..' callbacks')
  for _,options in ipairs({{corrupt=cube},{corrupt=cube,same_size=true},
      {read_fail=package_root..cube},{unreadable=package_root..cube}}) do
    s=scenario(options);s.click(324);assert(s.loads()==0 and not s.api.status().last_result)
  end
  for _,options in ipairs({{no_seek=true},{loaded=true}}) do
    read=0;options.measure=measure;s=scenario(options)
    local p=package_root..cube
    s.files[p]=s.files[p]:sub(1,-2)..string.char(255-s.files[p]:byte(-1))
    s.click(324)
    assert(read>4*archives and s.loads()==0 and not s.api.status().last_result)
  end
end)
test('043 slices IO across files and waits for actual background residency',function()
  local bytes,ticks,waits=0,0,0
  local s=scenario{defer_load=true,clock=function() return 0 end,measure=function(n) bytes=bytes+n end}
  for pass=1,2 do
    bytes=0
    s.hit(324):click()
    s.drain(function(timer)
      assert(timer.period==2 and bytes<32768,'unbounded installer callback')
      bytes=0;ticks=ticks+1
      if s.loads()==1 and not s.api.status().loaded then
        waits=waits+1
        assert(not s.api.status().last_result)
        if waits==1 then s.files['/proc/modules']='chaos_core,0,0,0\n';s.files[RECEIPT]='waiting_ui\n' end
        if waits==17 then s.files[RECEIPT]='registered\n' end
      end
    end)
    assert(s.api.status().loaded and s.api.status().last_result and s.loads()==1)
  end
  assert(ticks>25 and waits>=17)
end)
test('043 load timeout never reports success or resubmits the job',function()
  local s=scenario{defer_load=true}
  s.files[RECEIPT]='registered\n'
  s.hit(324):click()
  s.drain(function() if s.loads()>0 then s.advance(1) end end)
  assert(s.api.status().last_result==false and not s.api.status().loaded)
  local count=#s.writes
  s.click(324)
  assert(s.loads()==1 and #s.writes==count)
end)
test('043 rejected app registration or stale unreadable receipt cannot succeed',function()
  local s=scenario{registration_result='page_rejected\n'}
  s.click(324)
  assert(s.loads()==1 and not s.api.status().last_result)
  local r=scenario{remove_fail=RECEIPT}
  r.files[RECEIPT]='registered\n'
  r.click(324)
  assert(r.loads()==0 and not r.api.status().last_result)
end)
test('043 a torn procfs record cannot authorize a duplicate load',function()
  local s=scenario{clock=function() error('clock unavailable') end}
  s.files['/proc/modules']='other,0,0\0chaos_core,0,0'
  s.click(324)
  assert(s.loads()==0 and s.api.status().update_pending)
end)
test('043 clock budget interrupts even short bursts',function()
  local bytes,t=0,0
  local s=scenario{clock=function() return t end,measure=function(n) bytes=bytes+n;t=t+.01 end}
  bytes=0
  s.hit(324):click()
  s.drain(function() assert(bytes<=8192);bytes=0 end)
  assert(s.api.status().last_result)
end)
test('fresh install and similar module name load exactly once',function()
  local s=scenario{similar=true};s.click(324)
  assert(s.loads()==1);if direct then assert(not s.files[CORE]) else assert(s.files[CORE]==payloads[package_root..'chaos_core.bin']) end
  s.click(324);assert(s.loads()==1);assert(s.api.status().update_pending)
end)
test('043 installs once without shell copies and reuses only verified files',function()
  local s=scenario()
  s.click(324)
  assert(s.loads()==1 and s.api.status().last_result)
  local commits=#s.renames
  local writes=#s.writes
  s.click(324)
  assert(s.loads()==1 and s.api.status().last_result)
  assert(#s.renames==commits and #s.writes==writes,'identical update rewrote the deployment')
  local asset=generation..'/'..names[1]
  local contents=s.files[asset]
  s.files[asset]=string.char(255-contents:byte(1))..contents:sub(2)
  s.click(324)
  assert(not s.api.status().last_result and s.files[asset]~=contents and #s.renames==commits and s.loads()==1)
  for _,cmd in ipairs(s.commands) do
    assert(not cmd:match('^cp ') and not cmd:match('^mv ') and not cmd:match('^find ') and not cmd:match('^ls '))
  end
end)
test('043 rejects a damaged resource or inaccessible package before loading',function()
  for _,options in ipairs({{corrupt=names[1],same_size=true},
      {unreadable=package_root..names[1]},{read_fail=package_root..'chaos_core.bin'}}) do
    local s=scenario(options)
    s.click(324)
    assert(not s.api.status().last_result and not s.files[CORE] and s.loads()==0)
  end
end)
test('P67 checks only the firmware version once per session, ignoring Build',function()
  local s=scenario{wrong_build=true};s.click(324)
  assert(s.api.status().loaded and s.loads()==1)
  s.click(324);assert(s.api.status().update_pending)
  local versions=0
  for _,cmd in ipairs(s.commands) do
    assert(not cmd:find('ro.build.customer_version',1,true),'P67 queried Build')
    if cmd:find('getprop ro.build.version ',1,true) then versions=versions+1 end
  end
  assert(versions==1,'firmware version was checked repeatedly')
end)
test('resident update preserves config, assets and callbacks; duplicate tap/clear/switch are blocked',function()
  local s=scenario{loaded=true}
  s.hit(324):click();s.hit(324):click();s.hit(347):click();s.hit(6,258):click();s.hit(89):click();s.drain()
  assert(s.loads()==0);assert(s.api.status().update_pending)
  if direct then assert(s.files[CORE]=='old-core') else assert(s.files[CORE]==payloads[package_root..'chaos_core.bin']) end
  assert(s.files['/data/chaos/settings.cfg']=='\0');assert(s.files['/data/chaos/loader.cfg']=='user-preference')
  assert(s.files['/data/chaos/user.cfg']=='keep-user-data')
  assert(s.files['/data/chaos/assets/home_header.bin']=='legacy-running-resource')
end)
test('resident 1.2.7 Alpha defers Core load and preserves legacy data',function()
  local s=scenario{legacy_loaded=true,manager=true,foreign=true}
  s.click(324)
  assert(s.loads()==0 and s.api.status().update_pending)
  if direct then assert(not s.files[CORE]) else assert(s.files[CORE]==payloads[package_root..'chaos_core.bin']) end
  assert(s.files['/data/chaos/user.cfg']=='keep-user-data')
  assert(s.files['/data/chaos/assets/home_header.bin']=='legacy-running-resource')
  assert(s.files[RC]=='foreign-owner\n')
end)
test('explicit Alpha cancellation backs up the registration and permits a staged update',function()
  local s=scenario{legacy_loaded=true,manager=true,registration=alpha,alpha_fixture=true}
  s.click(324)
  assert(s.files[RC]==alpha and not s.files[BACKUP])
  s.click(205)
  assert(s.files[RC]==alpha and not s.files[BACKUP])
  s.click(319)
  assert(not s.files[RC] and s.files[BACKUP]==alpha)
  local status
  for _,label in ipairs(s.tree.nodes) do
    if label.kind=='label' and label.props.text=='未注册（手动加载）' then status=label end
  end
  assert(status and status.props.text_color==0xA8A8A8)
  assert(s.files['/data/chaos/user.cfg']=='keep-user-data')
  assert(s.files['/data/chaos/settings.cfg']=='\0')
  s.click(89);s.click(324)
  assert(s.files['/data/chaos/settings.cfg']=='\1')
  assert(s.api.status().update_pending and s.loads()==0)
  s.click(319)
  assert(s.files[BACKUP]==alpha)
end)
test('existing backups are preserved and a failed rename leaves the startup file intact',function()
  local occupied=scenario{manager=true,registration=alpha,backup='other backup',alpha_fixture=true}
  occupied.click(319)
  assert(not occupied.files[RC])
  assert(occupied.files[BACKUP]=='other backup' and occupied.files[BACKUP..'.2']==alpha)
  local failed=scenario{manager=true,registration=alpha,rename_fail=BACKUP,alpha_fixture=true}
  failed.click(319)
  assert(failed.files[RC]==alpha and not failed.files[BACKUP])
  assert(failed.files['/data/chaos/user.cfg']=='keep-user-data')
end)
test('unknown startup content is backed up only after a timely second tap',function()
  local changed=string.char(alpha:byte(1) ~ 1)..alpha:sub(2)
  local s=scenario{manager=true,registration=changed,alpha_fixture=true}
  s.click(402);s.click(263)
  assert(s.visible('loader_autostart'))
  s.click(319)
  assert(s.files[RC]==changed and not s.files[BACKUP])
  s.advance(16);s.click(319)
  assert(s.files[RC]==changed and not s.files[BACKUP])
  s.click(319)
  assert(not s.files[RC] and s.files[BACKUP]==changed)
  assert(s.files['/data/chaos/user.cfg']=='keep-user-data')
end)
test('backing out or replacing startup content invalidates confirmation',function()
  local s=scenario{manager=true,registration='unknown startup',alpha_fixture=true}
  s.click(402);s.click(263);s.click(319)
  s.click(6,6);assert(s.visible('loader_settings'));s.click(263);s.click(319)
  assert(s.files[RC]=='unknown startup' and not s.files[BACKUP])
  s.files[RC]='new startup'
  s.click(319)
  assert(s.files[RC]=='new startup' and not s.files[BACKUP])
  s.click(319)
  assert(s.files[RC]=='new startup' and not s.files[BACKUP])
end)
local legacy_fixtures = {alpha}
for i=3,#arg do legacy_fixtures[#legacy_fixtures+1] = disk(arg[i]) end
test('all known startup variants and Windows line endings preserve original bytes on backup',function()
  for _,body in ipairs(legacy_fixtures) do
    local formatted = '\239\187\191' .. (body:gsub('\n', ' \r\n')):gsub('\r\n$', '')
    for _,variant in ipairs({body,formatted}) do
      local s=scenario{manager=true,registration=variant,alpha_fixture=true}
      s.click(319)
      assert(not s.files[RC] and s.files[BACKUP]==variant, 'legacy startup not recognized')
    end
  end
end)
test('reset requires explicit Alpha cancellation before erasing backups',function()
  local s=scenario{manager=true,registration=alpha,alpha_fixture=true,prior_backup='an older backup'}
  s.click(347);s.click(6,258)
  assert(s.files[RC]==alpha and not s.files[BACKUP])
  assert(s.files['/data/chaos/user.cfg']=='keep-user-data')
  s.click(319);assert(s.files[BACKUP]==alpha and s.files[PRIOR_BACKUP]=='an older backup')
  s.click(347);s.click(6,258);cleared(s);assert(not s.files[RC])
  assert(not s.files['/data/chaos/user.cfg'])
end)
for name,opts in pairs({
  open_error={open_fail=CORE..'.new'},write_error={write_fail=CORE..'.new'},
  close_error={close_fail=CORE..'.new'},
  rename_error={rename_fail=CORE},
  unknown_firmware={wrong_firmware=true},
}) do test(name..' keeps the prior boot payload',function()
  if direct then
    local owner=scenario{manager=true};owner.click(205)
    opts.registration=assert(owner.files[RC])
  end
  opts.loaded=true;local s=scenario(opts);s.click(324);s.unchanged()
  assert(not s.api.status().update_pending)
end) end

test('missing manager neither creates rc.d nor registers a slice',function()
  local s=scenario{};s.click(324);s.click(205)
  assert(not s.files[RC]);assert(not s.dirs['/data/rc.d'])
  for _,cmd in ipairs(s.commands) do assert(not cmd:find('mkdir -p /data/rc.d',1,true)) end
end)
test('registration is independent of manual loading',function()
  local s=scenario{manager=true};s.click(205);assert(s.files[RC])
end)
test('independent register/unregister buttons and idempotent repeated registration',function()
  local s=scenario{manager=true};s.click(324);s.click(205)
  local rc=assert(s.files[RC]);assert(rc:sub(1,7)=='set +e\n')
  assert(rc:find('insmod '..CORE..' chaos_core',1,true))
  for _,bad in ipairs({'sleep','if ','&','/data/rc.d/.autorun','/data/rc '}) do assert(not rc:find(bad,1,true)) end
  for line in rc:gmatch('[^\n]+') do assert(#line<=255) end
  local before,commands=#s.writes,#s.commands;s.click(205)
  assert(#s.writes==before,'idempotent registration rewrote slice or probe')
  assert(#s.commands==commands,'idempotent registration issued a shell mutation')
  s.click(319);assert(not s.files[RC]);s.click(319);assert(not s.files[RC]);s.click(205);assert(s.files[RC]==rc)
  for _,path in ipairs(s.writes) do
    assert(path~='/data/rc' and not path:find('.autorun',1,true) and not path:find('autorun.json',1,true))
  end
end)

test('foreign and unreadable slices are never replaced or removed',function()
  for _,options in ipairs({{manager=true,foreign=true},{manager=true,foreign=true,unreadable=RC}}) do
    local s=scenario(options);s.click(324);s.click(205);s.click(319);s.click(347);s.click(6,258)
    assert(s.files[RC]=='foreign-owner\n')
    if direct then assert(not s.files[CORE]) else assert(s.files[CORE]) end
  end
end)
if direct then
  test('registered startup updates only the private KO and rejects partial writes', function()
    local fresh=scenario{manager=true}
    fresh.click(205)
    local rc=assert(fresh.files[RC])
    assert(fresh.files[CORE]==payloads[package_root..'chaos_core.bin'])
    local previous=scenario{loaded=true,registration=rc,short_write=CORE..'.new'}
    previous.click(324);previous.unchanged()
    assert(not previous.files[CORE..'.new'] and not previous.api.status().update_pending)
    local update=scenario{loaded=true,registration=rc}
    update.click(324)
    assert(update.files[CORE]==fresh.files[CORE] and update.loads()==0)
    assert(update.api.status().update_pending and not update.dirs['/data/chaos/assets'])
  end)
end
test('registration rename failure does not claim registration',function()
  local s=scenario{manager=true,rename_fail=RC};s.click(324);s.click(205);assert(not s.files[RC])
end)
test('resident reset unregisters and deletes disk assets without unloading Core',function()
  local s=scenario{manager=true};s.click(324);s.click(205);assert(s.files[RC])
  s.click(347);s.click(6,258);assert(not s.files[RC]);cleared(s);assert(s.api.status().loaded);assert(s.visible('loader_main'));assert(s.action_text()=='清除完成');assert(not s.files['/data/chaos/user.cfg'])
end)
test('deletion failure preserves registration and payload',function()
  local s=scenario{manager=true,remove_fail=RC};s.click(324);s.click(205);s.click(319);s.click(347);s.click(6,258)
  assert(s.files[RC]);assert(s.files[CORE]==payloads[package_root..'chaos_core.bin'])
end)
test('unknown residency permits data reset including runtime files',function()
  for _,options in ipairs({{proc_missing=true},{read_fail='/proc/modules'},{unreadable='/proc/modules'}}) do
    local s=scenario(options);s.click(324);assert(s.loads()==0);assert(s.api.status().update_pending)
    s.click(347);s.click(6,258);cleared(s);assert(not s.files['/data/chaos/user.cfg'])
  end
end)
test('packaged registration keeps the private boot path; cancellation works on changed firmware',function()
  local s=scenario{manager=true};s.click(324)
  local loads=s.loads();local commands=#s.commands;s.click(205)
  local registered=assert(s.files[RC],'production registration did not create its rc.d slice')
  assert(s.loads()==loads,'registration unexpectedly loaded Core')
  assert(#s.commands==commands,'registration unexpectedly invoked a shell command')
  local recovery=scenario{manager=true,registration=registered,wrong_firmware=true}
  recovery.click(319);assert(not recovery.files[RC]);assert(recovery.loads()==0)
end)
local function expect_files_equal(before,after)
  for name,body in pairs(before) do assert(after[name]==body,'unexpected mutation: '..name) end
  for name,body in pairs(after) do assert(before[name]==body,'unexpected file: '..name) end
end
local function snapshot(files)
  local copy={};for name,body in pairs(files) do copy[name]=body end;return copy
end

test('opening reset and cancelling perform no IO and revoke the confirmation',function()
  local s=scenario{manager=true};s.click(324);s.click(205)
  local before=snapshot(s.files);local writes,commands=#s.writes,#s.commands
  s.click(347);assert(s.visible('loader_reset'));expect_files_equal(before,s.files)
  assert(#s.writes==writes and #s.commands==commands,'opening confirmation performed IO')
  s.click(6,6);assert(s.visible('loader_settings'))
  s.click(6,258);expect_files_equal(before,s.files)
  assert(#s.writes==writes and #s.commands==commands,'cancel or late confirm performed IO')
end)
test('reset confirmation removes owned registration and only Chaos data once',function()
  local protocol=scenario{manager=true};protocol.click(324);protocol.click(205)
  local s=scenario{manager=true,registration=assert(protocol.files[RC])}
  s.files['/data/unrelated.txt']='preserve'
  s.files['/data/rc']='manager-chain';s.files['/data/rc.d/.autorun.on']='manager-gate'
  s.click(6,258);assert(s.files[RC],'confirmation fired before opening its page')
  s.click(347);assert(s.files[RC]);assert(s.files['/data/chaos/user.cfg'])
  s.click(6,258);assert(not s.files[RC]);assert(not s.files['/data/chaos/user.cfg'])
  assert(s.files['/data/unrelated.txt']=='preserve')
  assert(s.files['/data/rc']=='manager-chain' and s.files['/data/rc.d/.autorun.on']=='manager-gate')
  assert(s.visible('loader_main'));assert(s.action_text()=='清除完成');local commands=#s.commands;s.click(6,258)
  assert(#s.commands==commands,'duplicate reset repeated deletion')
  cleared(s)
end)
test('failed deletion stays on homepage and requires fresh confirmation',function()
  local s=scenario{reset_fail=true}
  s.dirs['/data/chaos/documents']=true;s.files['/data/chaos/documents/item']='data'
  s.click(347);s.click(6,258)
  assert(s.visible('loader_main'));assert(s.action_text()=='失败，请查看日志');assert(s.files['/data/chaos/documents/item']=='data')
  local commands=#s.commands;s.click(6,258);assert(#s.commands==commands,'failed deletion silently retried')
end)
test('online reset clears nested data and diagnostics and all runtime generations',function()
  local s=scenario{manager=true};s.click(324);s.click(205)
  s.dirs['/data/chaos/custom dir']=true;s.dirs['/data/chaos/custom dir/nested']=true
  s.files['/data/chaos/custom dir/nested/file']='private'
  s.files['/data/chaos/settings.trace']='trace';s.files['/data/chaos/panic.state']='panic'
  s.files['/data/chaos/.hidden']='hidden';s.files['/data/chaos/user name.cfg']='config'
  s.files['/data/chaos/assets/old-generation/image.bin']='keep-old-image'
  assert(s.files[CORE])
  s.click(347);s.click(6,258)
  assert(s.visible('loader_main'));assert(s.action_text()=='清除完成');assert(s.api.status().loaded);assert(not s.files[RC])
  assert(s.api.status().inject_settings and s.api.status().inject_launcher)
  cleared(s)
end)
test('fresh confirmation tolerates an already absent directory',function()
  local s=scenario{}
  for i=1,2 do
    s.click(347);s.click(6,258);cleared(s);assert(s.action_text()=='清除完成')
  end
end)

local CATALOG='/data/chaos/cube.catalog'
local AP=assert(script:match('local ap = "([a-f0-9]+)"'))
local HEADER='chaos-cube 1 p67-3.101.043 '..AP..'\n'
local function row(id) return id..' '..string.rep('a',64)..'\n' end
local function confirm_purge(s)
  s.click(402);s.click(347);s.click(388);s.click(6,258)
end
local function sample(s)
  s.dirs['/data/cube']=true
  s.files[CATALOG]=HEADER..row('file_management')..row('feature_pack')..row('keyboard')
  s.files['/data/cube/file_management/package.cube']=payloads[package_root..'cube-file_management.bin']
    or 'PK\3\4'..string.rep('\0',26)..'manifest.cbmCBM1'..string.rep('\0',12)
      ..AP:gsub('..',function(s) return string.char(tonumber(s,16)) end)..'file_management'..string.rep('\0',17)
  s.files['/data/cube/file_management/settings/choice']='keep until confirmation'
  s.files['/data/cube/feature_pack/update.bin']='journal'
  s.files['/data/cube/keyboard/enabled']='0'
  s.files['/data/cube/keyboard/load.state']='disabled\n'
  s.files['/data/chaos/media/test']='capture'
end
test('purge opt-in cancels on back and never leaks into ordinary reset',function()
  local s=scenario{};sample(s)
  local before=snapshot(s.files)
  s.click(402);s.click(347);s.click(388);s.click(6,6);s.click(6,258)
  expect_files_equal(before,s.files)
  s.click(347);s.click(6,258);cleared(s)
  assert(s.files['/data/cube/keyboard/enabled']=='0')
end)
test('confirmed purge removes owned cubes, media and RC once while preserving neighbors',function()
  local p=scenario{manager=true};p.click(324);p.click(205)
  local s=scenario{manager=true,registration=assert(p.files[RC])};sample(s)
  for _,path in ipairs({'/data/apps.json','/data/rc','/data/rc.d/.autorun.on','/data/chaos-other/file',
    '/data/cube/keyboard_other/x','/data/cube/browser/x','/data/cube/brightness/foreign'}) do s.files[path]='neighbor' end
  s.files[CATALOG]=s.files[CATALOG]..row('browser')
  confirm_purge(s);cleared(s)
  assert(s.api.status().last_result and not s.files[RC] and s.action_text()=='已清理，请看日志')
  assert(not s.files['/data/cube/keyboard/enabled'] and not s.files['/data/cube/feature_pack/update.bin'])
  assert(not s.files['/data/cube/file_management/settings/choice'] and s.dirs['/data/cube'])
  for name,value in pairs(s.files) do
    if name:match('^/data/') then assert(value=='neighbor' or value==payloads[name],name) end
  end
  for _,path in ipairs({'/data/apps.json','/data/rc','/data/rc.d/.autorun.on','/data/chaos-other/file',
    '/data/cube/keyboard_other/x','/data/cube/browser/x','/data/cube/brightness/foreign'}) do assert(s.files[path]=='neighbor') end
  local count=#s.commands;s.click(6,258);assert(#s.commands==count)
end)
test('complete purge removes an empty extension slot and never recurses through an unowned directory',function()
  local s=scenario{};sample(s)
  s.files['/data/cube/feature_pack/update.bin']=nil
  s.dirs['/data/cube/feature_pack']=true
  confirm_purge(s)
  assert(s.action_text()=='已彻底清除' and not s.dirs['/data/cube'])
  local f=scenario{};sample(f)
  f.files['/data/cube/feature_pack/update.bin']=nil
  f.files['/data/cube/feature_pack/unrelated']='preserve'
  confirm_purge(f)
  assert(f.files['/data/cube/feature_pack/unrelated']=='preserve')
end)
test('resident or uncertain purge unregisters but defers disk removal to a cold confirmation',function()
  local p=scenario{manager=true};p.click(324);p.click(205)
  for _,options in ipairs({{loaded=true},{legacy_loaded=true},{proc_missing=true}}) do
    options.registration=assert(p.files[RC])
    local s=scenario(options);sample(s);confirm_purge(s)
    assert(not s.files[RC] and s.files[CATALOG] and s.files['/data/cube/keyboard/enabled'])
    assert(s.action_text()=='重启后再彻底清除' and not s.api.status().last_result)
    local rail
    for _,node in ipairs(s.tree.nodes) do
      if node.props.x==48 and node.props.y==382 and node.props.w==240 then rail=node end
    end
    assert(rail and rail.flags[1],'deferred purge left a stale progress strip visible')
    for _,cmd in ipairs(s.commands) do assert(not cmd:match('^rm %-rf') and not cmd:match('^rmmod')) end
  end
end)
test('purge rejects damaged catalogs, unsafe paths and mismatched archive owners',function()
  for _,data in ipairs({HEADER..row('../x'),HEADER..row('file_management;rm'),HEADER..row('a')..row('a'),
    HEADER..row(string.rep('b',32)),HEADER..'cut short',HEADER:gsub('3%.101%.043','3.101.044'),
    HEADER:gsub(AP,string.rep('0',64)),HEADER..row('keyboard')}) do
    local s=scenario{};sample(s);s.files[CATALOG]=data
    s.files['/data/cube/keyboard/package.cube']='wrong owner'
    confirm_purge(s)
    assert(s.files[CATALOG] and s.files['/data/cube/keyboard/enabled'] and not s.api.status().last_result)
  end
end)
test('foreign startup, backup and pending app recovery are preserved',function()
  for _,opts in ipairs({{foreign=true},{backup='foreign'},{unreadable=CATALOG},{journal=true}}) do
    local s=scenario(opts);sample(s)
    if opts.journal then s.files['/data/chaos/apps.commit']='recover' end
    local before=snapshot(s.files);confirm_purge(s);expect_files_equal(before,s.files)
    assert(not s.api.status().last_result)
  end
end)
test('purge rechecks the inventory and registration after yielding',function()
  for _,path in ipairs({CATALOG,RC}) do
    local s=scenario{};sample(s)
    s.click(347);s.click(388);s.hit(6,258):click()
    local ticks=0
    s.drain(function()
      ticks=ticks+1
      if ticks==5 then s.files[path]='changed' end
    end)
    assert(not s.api.status().last_result and s.files[path]=='changed')
    assert(s.files['/data/cube/keyboard/enabled'] and s.files['/data/chaos/media/test'])
  end
end)
test('purge retry retains its catalog until removal completes and drops only an empty shared root',function()
  local opts={fail_tree='/data/cube/file_management'}
  local s=scenario(opts);sample(s);confirm_purge(s)
  assert(s.files[CATALOG] and not s.api.status().last_result)
  opts.fail_tree=nil;confirm_purge(s);cleared(s)
  assert(s.api.status().last_result and not s.dirs['/data/cube'])
end)
test('043 full bundle can identify exact CBM1 remnants after ordinary reset',function()
  local s=scenario{}
  local archives=0
  for _,name in ipairs(names) do
    local id=name:match('^cube%-([a-z][a-z0-9_%-]*)%.bin$')
    if id then
      s.files['/data/cube/'..id..'/package.cube']=payloads[package_root..name]
      archives=archives+1
    end
  end
  confirm_purge(s)
  assert(s.api.status().last_result)
  for path in pairs(s.files) do assert(not path:match('^/data/cube/.+/package.cube$'),path) end
  print('CBM1 archives checked',archives)
end)
print(string.format('ALL %d UPDATE/AUTORUN/RESET SCENARIOS PASSED',cases))
