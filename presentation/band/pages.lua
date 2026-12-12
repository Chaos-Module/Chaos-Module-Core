-- SPDX-License-Identifier: Apache-2.0
-- Design values, not hardware readings. Only local demo state may change.
local function link(title,route,sub)
  return {title=title,route=route,sub=sub}
end
local function group(title) return {title=title,group=true} end
local function toggle(title,key) return {title=title,toggle=key} end
local function radio(key,...)
  local rows={}
  for _,title in ipairs({...}) do rows[#rows+1]={title=title,radio=key} end
  return {rows=rows}
end
local function action(title,route,color)
  return {title=title,route=route,color=color}
end
local blue,red=0x2478f5,0xf52427
local function module(name,key,route)
  return {rows={toggle("开启",key),{title=name,status=key,sub="已启用"},
    action("进入模块页面",route,blue),action("删除模块","remove",red)}}
end
local pages={
  home={top="more",rows={
    {title="CPU 占用",sub="67%"},
    {title="内存占用",sub="78M/91M",meter=78/91},
    {title="存储占用",sub="78M/91M",meter=78/91},
    group("工具"),link("系统美化","theme"),link("应用管理","apps"),link("更多","tools")}},
  settings={rows={
    link("ChaosConnect","connect","连接模块与应用"),
    link("应用图标","icons","自定义 Chaos 图标"),
    link("模块管理","modules","管理第三方模块"),
    link("关于","about","版本与开发者")}},
  about={rows={{title="Chaos Core",sub="2.0.0"},{title="运行设备",sub="小米手环 10"},
    {title="设备代号",sub="O66"},{title="固件版本",sub="3.1.33"},
    link("界面演示","demo")}},
  demo={rows={link("单选","choice"),link("对话输入","input"),link("模块管理","modules"),
    link("文件管理","files"),link("删除确认","delete")}},
  connect={rows={toggle("连接","connect"),group("权限"),link("模块权限","perms"),link("应用权限","perms")}},
  perms={rows={toggle("查看文件","read"),toggle("更改文件","write"),toggle("下载文件","download")}},
  modules={expand=true,rows={link("文件管理","fileModule","Chaos Studio"),
    link("Hello World","helloModule","Chaos Studio")}},
  fileModule=module("文件管理","files","files"),
  helloModule=module("Hello World","hello","hello"),
  hello={rows={{title="Hello World",sub="Chaos Studio"},link("界面演示","demo")}},
  tools={rows={group("工具"),link("文件管理","files"),link("亮度","brightness"),
    link("自动熄屏","timeout"),link("震动","vibration"),link("遮盖熄屏","cover"),
    link("屏幕翻转","rotation"),link("日期设置","date"),link("时间设置","time"),
    link("系统关于","about"),link("NSH 终端","terminal"),group("实验性功能"),
    link("触控点","touch"),link("设备蓝牙名称","input"),link("灵动点","island"),
    link("截屏与录屏","capture"),link("省电模式","saving"),link("快应用动画","animation")}},
  apps={rows={link("批量操作","batch"),toggle("深度隐藏","hidden"),link("应用列表","batch")}},
  batch={rows={toggle("Hello World","helloApp"),toggle("文件管理","filesApp")}},
  theme={rows={group("字体和图标"),link("更换字体","fonts"),link("更换图标","icons"),
    group("启动器设置"),link("应用列表设置","layout"),link("控制按钮样式","buttons"),
    group("背景模糊"),link("模糊模式","blur"),link("模糊区域","zones"),
    link("模糊参数","params"),group("其他"),link("重启后设置","restart")}},
  fonts=radio("font","MiSans","系统默认"),icons=radio("icon","官方图标","第三方图标 1","第三方图标 2"),
  layout=radio("layout","标准","紧凑"),buttons=radio("buttons","默认","模糊","S541 同款"),
  blur=radio("blur","关闭","静态背景","全透明"),zones={rows={toggle("控制中心","control"),toggle("小部件","widgets")}},
  params=radio("blurLevel","低","中","高"),restart={rows={toggle("恢复字体","resetFont"),toggle("恢复模糊","resetBlur")}},
  choice=radio("choice","选项一","选项二"),brightness=radio("brightness","自动亮度","500 nit","1000 nit","2000 nit"),
  timeout=radio("timeout","5 秒","10 秒","15 秒","30 秒"),vibration={rows={toggle("右滑震动","haptic")}},
  cover={rows={toggle("遮盖熄屏","cover")}},rotation={rows={toggle("屏幕翻转","rotate")}},
  date={rows={{title="日期设置",sub="2026-12-12"}}},time={rows={{title="时间设置",sub="09:28"}}},
  touch={rows={toggle("触控点","touch")}},island={rows={toggle("灵动点","island")}},
  capture=radio("format","APNG","GIF"),saving={rows={toggle("省电模式","saving")}},
  animation=radio("animation","开启动画","关闭动画"),
  terminal={rows={link("输入命令","input"),{title="输出",sub="—"}}},
  files={bottom="refresh",rows={{title="当前路径",sub="/data/chaos"},link("assets","folder"),
    link("notes.txt","menu"),link("icon.png","picture"),link("cube.status","hex")}},
  folder={bottom="refresh",rows={{title="当前路径",sub="assets"},link("上级目录","back"),link("icon.png","picture")}},
  menu={rows={{title="文件名",sub="notes.txt"},{title="路径",sub="/data/chaos"},
    link("查看文本","text"),link("查看 HEX","hex"),link("重命名","input"),action("删除文件","delete",red)}},
  text={bottom="more",rows={{title="notes.txt",sub="/data/chaos"},{title="Chaos Core",sub="小米手环 10"},
    {title="文件版本",sub="2.0.0"}}},
  picture={bottom="more",rows={{title="文件名",sub="icon.png"},{title="路径",sub="/data/chaos"}}},
  hex={bottom="more",rows={{title="0000",sub="43 68 61 6F"},{title="0004",sub="73 20 43 6F"}}},
  delete={confirm="确认删除",name="「notes.txt」？"},
  remove={confirm="确认移除",name="当前模块？"},
  input={top="collapse",keyboard=true},
}
return pages
