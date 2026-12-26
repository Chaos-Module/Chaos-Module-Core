//! Core settings, About and tools pages. Each page owns its tree and clock.
use core::{ffi::c_void, ptr, sync::atomic::{AtomicBool, AtomicPtr, Ordering}};
use crate::{about_data, app, components, platform, ui};

// Keep UI mutations out of the input callback. On 043 a one-shot timer
// can dispatch on the next UI turn without waiting for a full motion frame.
#[cfg(feature = "cube-intake")]
pub(crate) const DISPATCH_MS: u32 = if cfg!(chaos_application_service) { 1 } else { 16 };

pub const SETTINGS_ID:u16=1;
pub const ABOUT_ID:u16=2;
pub const TOOLS_ID:u16=3;
pub(crate) const GROUPS_ID: u16 = 9;
pub(crate) const PURCHASE_ID: u16 = 10;
pub(crate) const AGREEMENT_ID: u16 = 11;
const GROUPS_TITLE: &str = "加入QQ群聊\0";
const PURCHASE_QR: &[u8] = concat!(env!("CHAOS_ASSET_DIR"), "/purchase_qr.bin\0").as_bytes();
const LOGO:&[u8]=concat!(env!("CHAOS_ASSET_DIR"), "/about_logo.bin\0").as_bytes();

struct State {
    root:AtomicPtr<c_void>, clock:AtomicPtr<c_void>, timer:AtomicPtr<c_void>, built:AtomicBool,
}
impl State {
    const fn new()->Self { Self { root:AtomicPtr::new(ptr::null_mut()),clock:AtomicPtr::new(ptr::null_mut()),
        timer:AtomicPtr::new(ptr::null_mut()),built:AtomicBool::new(false) } }
}
static SETTINGS:State=State::new();
static ABOUT:State=State::new();
static TOOLS:State=State::new();
static GROUPS: State = State::new();
static PURCHASE: State = State::new();
static AGREEMENT: State = State::new();

#[cfg(all(feature="cube-intake",chaos_target_generated))]
pub(crate) unsafe fn group_entry(b: &chaos_ui::Backend, parent: *mut c_void, y: i32) {
    unsafe extern "C" fn show(event: *mut c_void) {
        if clicked(event) { crate::navigation::open(GROUPS_ID); }
    }
    chaos_ui::navigation_card(b, parent, chaos_ui::InfoCardSpec {
        y, title: GROUPS_TITLE.as_bytes(), value: "获取更多的支持\0".as_bytes(),
    }, show);
}

unsafe fn support(b: &chaos_ui::Backend, parent: *mut c_void, purchase: bool) {
    let y = if purchase {
        chaos_ui::centered_image(b, &components::image_backend(), parent, 103, PURCHASE_QR.as_ptr().cast(), 260);
        chaos_ui::action_card_with_height(b, parent, 395, 70, "扫码二维码以购买\0".as_bytes(), None);
        chaos_ui::action_card_with_height(b, parent, 473, 70, "QQ群：\0".as_bytes(), None);
        551
    } else { ui::HEADER_H + 6 };
    for (offset, title, number) in [
        (0, "Chaos交流群 #1\0", "1018886448\0"),
        (120, "Chaos交流群 #2\0", "1136278118\0"),
    ] {
        chaos_ui::info_card(b, parent, chaos_ui::InfoCardSpec {
            y: y + offset, title: title.as_bytes(), value: number.as_bytes(),
        });
    }
    if purchase { chaos_ui::list_spacer(b, parent, y + 232, 29); }
}

unsafe fn state(page:*mut c_void)->Option<(&'static State,u16)> {
    if page.is_null() { return None; }
    let id=(*page.cast::<app::FirmwarePageDescriptor>()).page_id;
    match id { SETTINGS_ID=>Some((&SETTINGS,id)),ABOUT_ID=>Some((&ABOUT,id)),
        TOOLS_ID=>Some((&TOOLS,id)), GROUPS_ID=>Some((&GROUPS,id)),
        PURCHASE_ID=>Some((&PURCHASE,id)), AGREEMENT_ID=>Some((&AGREEMENT,id)),_=>None }
}

pub(crate) fn clicked(event:*mut c_void)->bool {
    if event.is_null() || unsafe { platform::lv_event_get_code(event) != 7 } { return false; }
    #[cfg(all(feature = "cube-intake", chaos_target_generated))]
    return unsafe { crate::motion::accepts_tap(event) };
    #[cfg(not(all(feature = "cube-intake", chaos_target_generated)))]
    true
}
pub unsafe extern "C" fn open_settings(event:*mut c_void) {
    if clicked(event) { open(SETTINGS_ID); }
}
pub unsafe extern "C" fn open_tools(event:*mut c_void) {
    if clicked(event) { open(TOOLS_ID); }
}
#[cfg(all(feature="cube-intake",any(chaos_surface_services, chaos_p65)))]
unsafe extern "C" fn app_icon(event:*mut c_void) {
    if clicked(event) {
        if let Some((i,page))=crate::platform::watch_display::theme::app_page() {
            crate::cube_pages::open_app_icon(i,page);
        }
    }
}
unsafe extern "C" fn open_about(event:*mut c_void) {
    if clicked(event) { open(ABOUT_ID); }
}
pub(crate) unsafe fn open(id:u16) {
    #[cfg(all(feature = "cube-intake", chaos_target_generated))]
    if crate::navigation::open(id) { return; }
    if app::registered() && app::app_id()!=0 {
        platform::activity_page_goto((u32::from(app::app_id())<<16)|u32::from(id),0,0,0);
    }
}

pub(crate) unsafe fn back() {
    #[cfg(all(feature = "cube-intake", chaos_target_generated))]
    if crate::navigation::back() { return; }
    platform::activity_page_back();
}

fn clock(state:&State) {
    let label=state.clock.load(Ordering::Acquire);
    if label.is_null() { return; }
    let mut text=*b"--:--\0";
    ui::format_clock(&mut text);
    unsafe { platform::lvx_label_set_text(label,text.as_ptr()); }
}
unsafe extern "C" fn support_tick(timer: *mut c_void) {
    for page in [&GROUPS, &PURCHASE, &AGREEMENT] {
        if !timer.is_null() && page.timer.load(Ordering::Acquire) == timer { clock(page); }
    }
}
unsafe extern "C" fn settings_tick(timer:*mut c_void) {
    if SETTINGS.timer.load(Ordering::Acquire)==timer && !timer.is_null() { clock(&SETTINGS); }
}
unsafe extern "C" fn about_tick(timer:*mut c_void) {
    if ABOUT.timer.load(Ordering::Acquire)==timer && !timer.is_null() { clock(&ABOUT); }
}
unsafe extern "C" fn tools_tick(timer:*mut c_void) {
    if TOOLS.timer.load(Ordering::Acquire)==timer && !timer.is_null() {
        #[cfg(feature="cube-intake")]
        crate::cube_pages::clock();
        #[cfg(not(feature="cube-intake"))]
        clock(&TOOLS);
    }
}
unsafe fn pause(state:&State) {
    #[cfg(chaos_target_generated)]
    crate::motion::settle();
    let timer=state.timer.load(Ordering::Acquire);
    state.timer.store(ptr::null_mut(),Ordering::Release);
    if !timer.is_null() { platform::lv_timer_del(timer); }
}

pub(crate) unsafe fn body(root:*mut c_void)->*mut c_void {
    let b=components::backend();
    let object=chaos_ui::page_content(&b,root);
    if object.is_null() { return object; }
    #[cfg(all(feature = "cube-intake", chaos_n67_scoped_files))]
    crate::cube_runtime::n67::background(object);
    platform::lv_obj_set_scroll_dir(object,platform::LV_DIR_VER);
    platform::lv_obj_set_scrollbar_mode(object,platform::LV_SCROLLBAR_MODE_OFF);
    #[cfg(all(feature = "cube-intake", chaos_target_generated))]
    crate::scroll_indicator::attach(object);
    object
}

/// The first element is placed at HEADER_H in this viewport. As the list
/// scrolls, the fixed header shades it instead of clipping it at that line.
pub(crate) unsafe fn scrolling_body(root: *mut c_void) -> *mut c_void {
    let list = body(root);
    if !list.is_null() {
        platform::lvx_object_set_size(list, ui::SCREEN_W, ui::SCREEN_H);
        platform::lvx_object_align(list, platform::LV_ALIGN_TOP_LEFT, 0, 0);
        #[cfg(all(feature = "cube-intake", chaos_target_generated))]
        crate::scroll_indicator::resize(list, ui::SCREEN_H);
    }
    list
}

unsafe fn mount(state:&State,id:u16) {
    #[cfg(feature="cube-intake")]
    if id==TOOLS_ID { return; }
    let root=state.root.load(Ordering::Acquire);
    let b=components::backend();
    let title=match id { SETTINGS_ID|TOOLS_ID=>"更多\0",GROUPS_ID=>GROUPS_TITLE,PURCHASE_ID=>"购买扩展包\0",AGREEMENT_ID=>"用户协议\0",_=>"关于\0" };
    let content = scrolling_body(root);
    let header = components::titled_header(root, title.as_bytes(), ui::back_clicked);
    state.clock.store(header.clock,Ordering::Release);
    if content.is_null() { return; }
    #[cfg(all(feature="cube-intake", chaos_target_generated))]
    if id == AGREEMENT_ID {
        crate::agreement::render(content, false);
        return;
    }
    if matches!(id, GROUPS_ID | PURCHASE_ID) {
        support(&b, content, id == PURCHASE_ID);
        return;
    }
    let top = ui::HEADER_H;
    if id==TOOLS_ID {
        chaos_ui::section_heading(&b,content,top+6,"工具\0".as_bytes());
        chaos_ui::label(&b,content,chaos_ui::LabelSpec {
            text:"暂无已启用功能\0".as_bytes(),x:20,y:top+56,..Default::default()
        });
        return;
    }
    if id==SETTINGS_ID {
        const HAS_CONNECT: bool = cfg!(all(feature="cube-intake", chaos_target_generated));
        #[cfg(all(feature="cube-intake",any(chaos_surface_services, chaos_p65)))]
        let icon=crate::platform::watch_display::theme::app_page().is_some();
        #[cfg(not(all(feature="cube-intake",any(chaos_surface_services, chaos_p65))))]
        let icon=false;
        #[cfg(all(feature="cube-intake",any(chaos_surface_services, chaos_p65)))]
        if icon {
            chaos_ui::navigation_card(&b,content,chaos_ui::InfoCardSpec {y:top+126,
            title:"应用图标\0".as_bytes(),value:"自定义 Chaos 图标\0".as_bytes()},app_icon);
        }
        #[cfg(feature="p2-probe")]
        chaos_ui::navigation_card(&b,content,chaos_ui::InfoCardSpec {y:top+6 + 120 * (i32::from(HAS_CONNECT) + i32::from(icon) + i32::from(cfg!(feature="cube-intake"))),
            title:"插件管理\0".as_bytes(),value:"管理第三方chaos插件\0".as_bytes()},crate::plugin_pages::open);
        #[cfg(all(feature = "cube-intake", chaos_target_generated))]
        chaos_ui::navigation_card(&b,content,chaos_ui::InfoCardSpec {y:top+6,
            title:b"ChaosConnect\0",value:"连接安卓同步器\0".as_bytes()},crate::connect_ui::open);
        let manager_y = top+6 + 120 * (i32::from(HAS_CONNECT) + i32::from(icon));
        #[cfg(all(feature="cube-intake",chaos_target_generated))]
        let manager_y=crate::cube_pages::extension::settings(content,manager_y);
        #[cfg(feature = "cube-intake")]
        chaos_ui::navigation_card(&b,content,chaos_ui::InfoCardSpec {y:manager_y,
            title:"模块管理\0".as_bytes(),value:"管理 Cube 功能包\0".as_bytes()},crate::cube_management::open);
        let about_y = manager_y + 120 * (i32::from(cfg!(feature="p2-probe"))
            + i32::from(cfg!(feature="cube-intake")));
        chaos_ui::navigation_card(&b,content,chaos_ui::InfoCardSpec {y:about_y,
            title:"关于\0".as_bytes(),value:"关于此小程序的信息\0".as_bytes()},open_about);
        #[cfg(feature="cube-intake")]
        chaos_ui::action_card(&b, content, about_y + 120, "动效预览\0".as_bytes(),
            Some(crate::motion_gallery::open));
        #[cfg(all(feature="cube-intake",chaos_target_generated))]
        {
            unsafe extern "C" fn read(event:*mut c_void) {
                if clicked(event) { open(AGREEMENT_ID); }
            }
            chaos_ui::navigation_card(&b,content,chaos_ui::InfoCardSpec {
                y:about_y + 234, title:crate::agreement::TITLE,
                value:"查看软件免责声明\0".as_bytes(),
            },read);
            group_entry(&b, content, about_y + 354);
        }
        return;
    }
    chaos_ui::about_brand_card(&b,&components::image_backend(),content,top+6,LOGO.as_ptr().cast(),
        b"Chaos Core\0",about_data::VERSION);
    chaos_ui::info_card(&b,content,chaos_ui::InfoCardSpec {y:top+236,
        title:"编译时间\0".as_bytes(),value:about_data::BUILD_TIME});
    let runtime=about_data::runtime_info();
    // Fold only the About card's borrowed display text. The runtime model
    // buffer remains the complete value returned by the platform adapter.
    let model_display=chaos_ui::wrap_words(&runtime.model,17);
    let lines=model_display.as_ref().map(|text|text.lines).unwrap_or(1);
    let model=model_display.as_ref().map(|text|text.as_bytes()).unwrap_or(&runtime.model);
    chaos_ui::info_card_lines(&b,content,chaos_ui::InfoCardSpec {y:top+357,
        title:"运行设备\0".as_bytes(),value:model},lines);
    let firmware_y=top+357+chaos_ui::info_card_height(lines)+9;
    let firmware=chaos_ui::wrap_text(&runtime.firmware,10);
    let fw_lines=firmware.as_ref().map(|text|text.lines).unwrap_or(1);
    let firmware=firmware.as_ref().map(|text|text.as_bytes()).unwrap_or(&runtime.firmware);
    chaos_ui::info_card_lines(&b,content,chaos_ui::InfoCardSpec {y:firmware_y,
        title:"固件版本\0".as_bytes(),value:firmware},fw_lines);
    chaos_ui::contributors_card(&b,content,firmware_y+chaos_ui::info_card_height(fw_lines)+9,
        "参与开发的人员\0".as_bytes(),about_data::CONTRIBUTORS);
}

pub extern "C" fn on_create(page:*mut c_void,root:*mut c_void,_data:*mut c_void)->i32 {
    if let Some((state,_id))=unsafe {state(page)} {
        unsafe { pause(state); }
        #[cfg(feature="cube-intake")]
        if _id==TOOLS_ID { unsafe {crate::cube_pages::create(root);} }
        state.root.store(root,Ordering::Release);
        state.clock.store(ptr::null_mut(),Ordering::Release);
        state.built.store(false,Ordering::Release);
    }
    0
}
pub extern "C" fn on_resume(page:*mut c_void)->i32 {
    if let Some((state,id))=unsafe {state(page)} {
        #[cfg(all(feature="cube-intake", chaos_target_generated))]
        if id != AGREEMENT_ID && !crate::agreement::accepted() { return 0; }
        if state.root.load(Ordering::Acquire).is_null() { return 0; }
        if !state.built.load(Ordering::Acquire) {
            state.built.store(true,Ordering::Release);
            unsafe { mount(state,id); }
        }
        let cube_tools=cfg!(feature="cube-intake") && id==TOOLS_ID;
        #[cfg(feature="cube-intake")]
        if cube_tools { unsafe {crate::cube_pages::resume();} }
        if (cube_tools || !state.clock.load(Ordering::Acquire).is_null()) && state.timer.load(Ordering::Acquire).is_null() {
            let cb:platform::LvTimerCb=match id {
                SETTINGS_ID=>settings_tick,TOOLS_ID=>tools_tick,GROUPS_ID|PURCHASE_ID|AGREEMENT_ID=>support_tick,_=>about_tick,
            };
            state.timer.store(unsafe {platform::lv_timer_create(cb,1000,ptr::null_mut())},Ordering::Release);
        }
        clock(state);
    }
    0
}
pub extern "C" fn on_pause(page:*mut c_void)->i32 {
    if let Some((state,_id))=unsafe {state(page)} {
        unsafe {pause(state);}
        #[cfg(all(feature="cube-intake", chaos_target_generated))]
        if _id==AGREEMENT_ID { unsafe { crate::agreement::cancel_confirmation(); } }
        #[cfg(feature="cube-intake")]
        if _id==TOOLS_ID { unsafe {crate::cube_pages::pause();} }
    }
    0
}
pub extern "C" fn on_destroy(page:*mut c_void)->i32 {
    if let Some((state,_id))=unsafe {state(page)} {
        #[cfg(chaos_target_generated)]
        unsafe { crate::motion::forget_tree(state.root.load(Ordering::Acquire)); }
        unsafe {pause(state);}
        #[cfg(feature="cube-intake")]
        if _id==TOOLS_ID { unsafe {crate::cube_pages::destroy();} }
        #[cfg(all(feature="cube-intake", chaos_target_generated))]
        if _id==AGREEMENT_ID { unsafe {crate::agreement::reset();} }
        state.root.store(ptr::null_mut(),Ordering::Release);
        state.clock.store(ptr::null_mut(),Ordering::Release);
        state.built.store(false,Ordering::Release);
    }
    0
}
