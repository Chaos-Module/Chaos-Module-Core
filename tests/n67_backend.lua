-- Execute the generated Lua backend unchanged, with a native-memory model.
local path=assert(arg[1],'generated n67_backend.bin')
local file=assert(io.open(path,'rb'));local source=file:read('*a');file:close()
local cases=0
local function scenario(failure)
  local root,upvalue,object=0x3cf7f000,0x3cf7e200,0x3cf7eff0
  local memory={[upvalue+8]=upvalue+16,[upvalue+16]=object,[upvalue+20]=0xdeadbeef,[upvalue+24]=0x54,
    [object+4]=0x14,[object+12]=4160,[0x200e4918]=0x80}
  local writes,execs,publications={},{},{}
  local claim_read_pending=false
  local env=setmetatable({debug={upvalueid=function()return 'userdata: 0x3cf7e200' end}}, {__index=_G})
  local backend=assert(load(source,'generated-n67-backend','t',env))()
  local function read32(address)
    if failure=='read' then return nil end
    if claim_read_pending and address==0x200e4918 then claim_read_pending=false;return nil end
    return memory[address] or 0
  end
  local ctx={stage_size=1200,stage_adler=123,bundle_size=2000,bundle_adler=456,
    single_loader_session=true,read32=read32,staging_owners={},
    write32=function(address,value)
      writes[#writes+1]={address,value}
      if failure=='cleanup' and address==0xe000eda0 and value==0 then return false end
      memory[address]=value
      if failure=='claim_read' and address==0x200e4918 and #writes==1 then claim_read_pending=true end
      return true
    end,
    publish_bootstrap=function(base,size)
      assert(base==root and size<=4096);publications[#publications+1]={base,size}
      return failure~='cache'
    end,
    exec=function(address)
      execs[#execs+1]=address
      if address==root+1 then
        if failure=='execute' then return false end
        memory[root+28]=failure=='native' and 0xfffffffe or 0
        memory[root+32]=0x3cf90000;memory[root+36]=12320;memory[root+40]=2
        memory[0x200e4918]=memory[0x200e4918]+4 -- resident owns another region
      else assert(address==0x0c51d91f) end
      return true
    end}
  if failure=='busy' then ctx.single_loader_session=false end
  if failure=='regions' then memory[0x200e4918]=255 end
  local ok,reason=backend.load_core(ctx)
  if failure then assert(not ok,tostring(failure)..' wrongly succeeded') else assert(ok,reason) end
  collectgarbage('collect')
  if failure=='cleanup' then
    local held=assert(next(ctx.staging_owners),'failed cleanup released its owner')
    assert(#held.holder()==4160 and memory[0xe000eda0]~=0)
    local count=#writes
    assert(not backend.load_core(ctx),'failed cleanup allowed another load')
    assert(#writes==count,'retry mutated memory despite incomplete cleanup')
    cases=cases+1;return
  end
  assert(next(ctx.staging_owners)==nil,'successful cleanup leaked its owner')
  if #writes>0 then
    assert(memory[0xe000eda0]==0,'temporary execution region remained enabled')
    assert(memory[0x200e4918]%2==0,'temporary region bit not released')
    if not failure then assert(memory[0x200e4918]==0x84,'resident region was released') end
    for _,write in ipairs(writes) do
      assert((write[1]>=root and write[1]<root+4096) or write[1]==0x200e4918
        or write[1]==0xe000ed98 or write[1]==0xe000ed9c or write[1]==0xe000eda0,'unexpected memory mutation')
    end
  end
  cases=cases+1
end
scenario()
for _,failure in ipairs({'read','cache','execute','native','busy','regions','cleanup','claim_read'})do scenario(failure)end
print('N67 Lua backend '..cases..' scenarios passed: owned span, payload request, cleanup, cache and execution failures')
