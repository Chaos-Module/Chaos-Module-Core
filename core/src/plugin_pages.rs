//! UI-owner plugin page directory. Core owns the object tree; modules supply
//! only SDK-registered render/close callbacks. No module IDs are special-cased.
use core::{ffi::c_void, ptr};
use chaos_sdk::PageRegistration;
use crate::{app, components, platform, ui};
use crate::plugin_files::{Snapshot,State as FileState,NO_APPROVAL};

pub const PAGE_ID: u16 = 4;
const LIMIT: usize = 64;
static mut PAGES: [Option<PageRegistration>; LIMIT] = [None; LIMIT];
static mut ROOT: *mut c_void = ptr::null_mut();
static mut TREE: *mut c_void = ptr::null_mut();
static mut SELECTED: Option<usize> = None;
static mut MOUNTED: Option<usize> = None;
static mut VISIBLE: bool = false;
static mut FILES:Snapshot=Snapshot::EMPTY;
static mut SCANNING:bool=false;
static mut REQUESTED:u32=0;
static mut PENDING:Option<usize>=None;
const BACK_ICON:&[u8]=concat!(env!("CHAOS_ASSET_DIR"),"/nav_back.bin\0").as_bytes();

unsafe extern "C" fn configure_content(content:*mut c_void) {
    if !content.is_null() {
        platform::lv_obj_set_scroll_dir(content,platform::LV_DIR_VER);
        platform::lv_obj_set_scrollbar_mode(content,platform::LV_SCROLLBAR_MODE_OFF);
    }
}
static DRAWING:chaos_ui::PluginUi=chaos_ui::PluginUi::new(
    components::backend(),ui::overlay_backend(),back,configure_content);

unsafe fn clear() {
    let mounted=MOUNTED;MOUNTED=None;
    if let Some(index)=mounted {
        if let Some(page)=PAGES[index] {(page.close)();}
    }
    let tree=TREE; TREE=ptr::null_mut();
    if !tree.is_null() {platform::lvx_object_delete(tree);}
}

unsafe fn mount() {
    clear();
    if ROOT.is_null() || !VISIBLE {return;}
    let b=components::backend();
    TREE=chaos_ui::page_surface(&b,ROOT);
    if TREE.is_null() {return;}
    if let Some(index)=SELECTED {
        if let Some(page)=PAGES[index] {
            MOUNTED=Some(index);
            if (page.render)((&DRAWING as *const chaos_ui::PluginUi).cast(),TREE)==0 {
                ui::add_image(TREE,BACK_ICON,6,6);return;
            }
            clear();
            TREE=chaos_ui::page_surface(&b,ROOT);
            if TREE.is_null() {return;}
            chaos_ui::label(&b,TREE,chaos_ui::LabelSpec {text:"页面创建失败\0".as_bytes(),
                x:20,y:100,..Default::default()});
        }
    }
    ui::add_image(TREE,BACK_ICON,6,6);
    let header=chaos_ui::titled_header(&b,&ui::overlay_backend(),TREE,"插件管理\0".as_bytes(),back);
    let mut clock=*b"--:--\0";ui::format_clock(&mut clock);
    if !header.clock.is_null() {platform::lvx_label_set_text(header.clock,clock.as_ptr());}
    let content=chaos_ui::page_content(&b,TREE);configure_content(content);
    if content.is_null() {return;}
    let mut y=6;
    if SCANNING {
        chaos_ui::section_heading(&b,content,y,"正在读取插件…\0".as_bytes());
        y+=50;
    } else if FILES.error {
        chaos_ui::section_heading(&b,content,y,"读取插件目录失败\0".as_bytes());
        y+=50;
    } else {
        for index in 0..FILES.len {
            let entry=FILES.entries[index];
            let registered=if entry.approved<LIMIT {PAGES[entry.approved]}else{None};
            let title=registered.as_ref().map(|page|page.title.as_slice()).unwrap_or(&entry.id);
            let status=match entry.state {
                FileState::Ready=>"点击启用",FileState::Active=>if registered.is_some(){"已启用"}else{"已启用（无页面）"},
                FileState::Duplicate=>"重复插件",FileState::Unapproved=>"未批准",FileState::Invalid=>"校验失败",
                FileState::RestartRequired=>"需重启",FileState::Failed=>"启用失败，可重试",
            };
            let mut subtitle=[0u8;128];let mut used=0;
            if entry.approved<LIMIT {
                let version=entry.version;
                let length=version.iter().position(|b|*b==0).unwrap_or(version.len());
                if length<64 {
                    subtitle[..length].copy_from_slice(&version[..length]);used=length;
                    subtitle[used..used+3].copy_from_slice(b" / ");used+=3;
                }
            }
            subtitle[used..used+status.len()].copy_from_slice(status.as_bytes());
            let spec=chaos_ui::InfoCardSpec {y,title,value:&subtitle};
            if entry.approved!=NO_APPROVAL && matches!(entry.state,FileState::Ready|FileState::Failed)
                || entry.state==FileState::Active && registered.is_some() {
                chaos_ui::navigation_card(&b,content,spec,OPEN[index]);
            }else{chaos_ui::info_card(&b,content,spec);}
            y+=120;
        }
    }
    if y==6 {
        chaos_ui::section_heading(&b,content,6,"暂无插件\0".as_bytes());
        y=60;
    }
    if FILES.truncated && !SCANNING {
        chaos_ui::section_heading(&b,content,y,"仅显示前64个插件\0".as_bytes());y+=50;
    }
    chaos_ui::list_spacer(&b,content,y,20);
}

unsafe fn select(index:usize,event:*mut c_void) {
    if event.is_null() || platform::lv_event_get_code(event)!=7 || SCANNING || index>=FILES.len {return;}
    let entry=FILES.entries[index];
    if entry.approved>=LIMIT {return;}
    if entry.state==FileState::Active && PAGES[entry.approved].is_some() {
        SELECTED=Some(entry.approved);mount();
    } else if matches!(entry.state,FileState::Ready|FileState::Failed) && crate::p2_probe::request_enable(&entry) {
        PENDING=Some(entry.approved);SCANNING=true;mount();
    }
}
unsafe extern "C" fn back(event:*mut c_void) {
    if event.is_null() || platform::lv_event_get_code(event)!=7 {return;}
    let selected=SELECTED;SELECTED=None;
    if selected.is_some() {refresh();} else {platform::activity_page_back();}
}
pub unsafe extern "C" fn open(event:*mut c_void) {
    if !event.is_null() && platform::lv_event_get_code(event)==7 && app::registered() {
        platform::activity_page_goto((u32::from(app::app_id())<<16)|u32::from(PAGE_ID),0,0,0);
    }
}

/// Stop displaying callbacks before invoking module deactivation. Failed stop
/// retains registration so the still-active module can be opened again.
pub unsafe fn close(index:usize) {
    if SELECTED==Some(index) || MOUNTED==Some(index) {
        clear();SELECTED=None;
    }
}
pub unsafe fn set(index:usize,page:Option<PageRegistration>) {
    if index>=LIMIT {return;}
    close(index);
    PAGES[index]=page;
}
unsafe fn refresh() {
    clear();SELECTED=None;PENDING=None;SCANNING=true;
    REQUESTED=crate::p2_probe::request_refresh();mount();
}
pub unsafe fn apply_scan(snapshot:&Snapshot,generation:u32) {
    if generation.wrapping_sub(REQUESTED)>i32::MAX as u32 {return;}
    FILES=*snapshot;SCANNING=false;
    if !VISIBLE {return;}
    if let Some(index)=PENDING {
        PENDING=None;
        if FILES.entries[..FILES.len].iter().any(|entry|entry.approved==index && entry.state==FileState::Active)
            && PAGES[index].is_some() {SELECTED=Some(index);}
    }
    let (selected,mounted)=(SELECTED,MOUNTED);
    if selected.is_none() || mounted.is_none() {mount();}
}
pub extern "C" fn on_create(_: *mut c_void,root:*mut c_void,_:*mut c_void)->i32 {
    unsafe {clear();ROOT=root;SELECTED=None;VISIBLE=false;}0
}
pub extern "C" fn on_resume(_: *mut c_void)->i32 {
    unsafe {VISIBLE=true;refresh();}0
}
pub extern "C" fn on_pause(_: *mut c_void)->i32 {
    unsafe {VISIBLE=false;clear();SELECTED=None;PENDING=None;}0
}
pub extern "C" fn on_destroy(page:*mut c_void)->i32 {
    on_pause(page);unsafe{ROOT=ptr::null_mut();}0
}

macro_rules! open_callbacks {
    ($(($name:ident,$index:expr)),* $(,)?) => {
        $(unsafe extern "C" fn $name(event:*mut c_void) {select($index,event);})*
        const OPEN:[unsafe extern "C" fn(*mut c_void);LIMIT]=[$($name),*];
    };
}
// Individual C callbacks avoid exposing firmware event internals to plugins.
open_callbacks! {
    (open0,0),(open1,1),(open2,2),(open3,3),(open4,4),(open5,5),(open6,6),(open7,7),
    (open8,8),(open9,9),(open10,10),(open11,11),(open12,12),(open13,13),(open14,14),(open15,15),
    (open16,16),(open17,17),(open18,18),(open19,19),(open20,20),(open21,21),(open22,22),(open23,23),
    (open24,24),(open25,25),(open26,26),(open27,27),(open28,28),(open29,29),(open30,30),(open31,31),
    (open32,32),(open33,33),(open34,34),(open35,35),(open36,36),(open37,37),(open38,38),(open39,39),
    (open40,40),(open41,41),(open42,42),(open43,43),(open44,44),(open45,45),(open46,46),(open47,47),
    (open48,48),(open49,49),(open50,50),(open51,51),(open52,52),(open53,53),(open54,54),(open55,55),
    (open56,56),(open57,57),(open58,58),(open59,59),(open60,60),(open61,61),(open62,62),(open63,63),
}
