//! One firmware-owned root. All callbacks, including timer disposal, run on
//! the UI thread. Views are built on first use and keep their scroll offset.
use crate::{
    contributors, generated_identity,
    platform::{self, IMAGES, UI},
};
use chaos_sdk::cube::{self, HomeCard, HomeCardValue, HomeHostApi, MAX_HOME_CARDS};
use chaos_ui::{self as ui, InfoCardSpec, THEME};
use core::{ffi::c_void, mem, ptr};

type Obj = *mut c_void;
type Click = unsafe extern "C" fn(Obj);
const NIL: Obj = ptr::null_mut();
const TOP: i32 = THEME.header_h;
const NAME: &[u8] = concat!(env!("CHAOS_PROVIDER_NAME"), "\0").as_bytes();
const VERSION: &[u8] = concat!("v", env!("CHAOS_PROVIDER_VERSION"), " · 随包提供\0").as_bytes();
macro_rules! text {
    ($v:literal) => {
        concat!($v, "\0").as_bytes()
    };
}
macro_rules! asset {
    ($v:literal) => {
        concat!(env!("CHAOS_ASSET_DIR"), "/", $v, ".bin\0")
            .as_ptr()
            .cast()
    };
}

#[derive(Clone, Copy, PartialEq)]
#[repr(usize)]
enum Page {
    Home,
    Settings,
    About,
    Modules,
    Detail,
    Notice,
}
#[derive(Clone, Copy)]
struct View {
    surface: Obj,
    clock: Obj,
}
#[derive(Clone, Copy)]
struct Metric {
    spec: HomeCard,
    widget: ui::MetricCard,
}
struct Session {
    root: Obj,
    timer: Obj,
    current: Page,
    views: [View; 6],
    previous: Page,
    cards: [Option<Metric>; MAX_HOME_CARDS],
    group: Obj,
    tools: Obj,
    toggle: Option<ui::Switch>,
    detail: Obj,
    status: Obj,
    notice: Obj,
    notice_body: Obj,
    module_parent: Page,
}
impl Session {
    const EMPTY: Self = Self {
        root: NIL,
        timer: NIL,
        current: Page::Home,
        previous: Page::Home,
        views: [View {
            surface: NIL,
            clock: NIL,
        }; 6],
        cards: [None; MAX_HOME_CARDS],
        group: NIL,
        tools: NIL,
        toggle: None,
        detail: NIL,
        status: NIL,
        notice: NIL,
        notice_body: NIL,
        module_parent: Page::Settings,
    };
}
static mut SESSION: Session = Session::EMPTY;
static mut ENABLED: bool = true;
static mut ALLOW_REGISTER: bool = false;
static mut READING: bool = false;

extern "C" fn no_page(_: u32, _: u32) -> i32 {
    -95
}
extern "C" fn redraw(_: u32) {
    refresh(NIL)
}
static HOST: HomeHostApi = HomeHostApi {
    size: mem::size_of::<HomeHostApi>() as u32,
    abi: 1,
    owner: 1,
    open_page: no_page,
    redraw,
    register_resource_sampler: None,
    register_home_cards: Some(register),
};
fn valid(value: &[u8]) -> bool {
    let Some(n) = value.iter().position(|b| *b == 0) else {
        return false;
    };
    n > 0
        && core::str::from_utf8(&value[..n]).is_ok()
        && !value[..n].iter().any(u8::is_ascii_control)
}
unsafe extern "C" fn register(owner: u32, cards: *const HomeCard, count: u32) -> i32 {
    if !ALLOW_REGISTER
        || owner != HOST.owner
        || cards.is_null()
        || !cards.is_aligned()
        || count == 0
        || count as usize > MAX_HOME_CARDS
    {
        return -22;
    }
    let source = core::slice::from_raw_parts(cards, count as usize);
    for (i, c) in source.iter().enumerate() {
        if c.size != mem::size_of::<HomeCard>() as u32
            || !valid(&c.title)
            || c.progress > 1
            || c.refresh.is_none()
            || source[..i].iter().any(|s| s.key == c.key)
        {
            return -22;
        }
    }
    let mut y = 0;
    for (i, &spec) in source.iter().enumerate() {
        let bar = spec.progress == 1;
        let widget = ui::metric_card(&UI, SESSION.group, y, &spec.title, bar);
        SESSION.cards[i] = Some(Metric { spec, widget });
        y += ui::home_readout_height(bar) + 12;
    }
    (UI.object_align)(SESSION.tools, ui::ALIGN_TOP_LEFT, 0, TOP + y - 2);
    0
}
unsafe extern "C" fn read(key: u32, out: *mut u8, len: u32) -> i32 {
    if !READING {
        return -13;
    }
    let path: &[u8] = match key {
        cube::CPU_USAGE => b"/proc/cpuload\0",
        cube::USER_MEMORY => b"/proc/meminfo\0",
        cube::DATA_STORAGE => return platform::read_storage(out, len),
        _ => return -22,
    };
    platform::chaos_fs_read(path.as_ptr(), out, len)
}
extern "C" fn refresh(timer: Obj) {
    unsafe {
        if SESSION.root.is_null() || (!timer.is_null() && timer != SESSION.timer) || READING {
            return;
        }
        let clock = SESSION.views[SESSION.current as usize].clock;
        ui::label_set_text(&UI, clock, &platform::local_time());
        if SESSION.current != Page::Home || !ENABLED {
            return;
        }
        for i in 0..MAX_HOME_CARDS {
            let Some(card) = SESSION.cards[i] else { break };
            let mut value = HomeCardValue::EMPTY;
            let Some(callback) = card.spec.refresh else {
                continue;
            };
            READING = true;
            let ok = callback(card.spec.key, read, &mut value) == 0
                && valid(&value.text)
                && (-1..=100).contains(&value.percent);
            READING = false;
            card.widget.update(
                &UI,
                if ok { &value.text } else { b"--\0" },
                if ok && value.percent >= 0 {
                    Some(value.percent as u32)
                } else {
                    None
                },
            );
        }
    }
}
unsafe extern "C" fn destroy(_: Obj) {
    let old = ptr::addr_of_mut!(SESSION).replace(Session::EMPTY);
    if !old.timer.is_null() {
        platform::delete_timer(old.timer);
    }
    if old.cards[0].is_some() {
        home_provider::deactivate();
    }
}
pub unsafe fn mount(root: Obj) {
    if root.is_null() || !SESSION.root.is_null() || !platform::on_delete(root, destroy) {
        return;
    }
    SESSION.root = root;
    show(Page::Home);
    SESSION.timer = platform::schedule(refresh, 2000, NIL);
}
unsafe fn visible(obj: Obj, on: bool) {
    if !obj.is_null() {
        if on {
            (UI.object_clear_flag)(obj, ui::FLAG_HIDDEN)
        } else {
            (UI.object_add_flag)(obj, ui::FLAG_HIDDEN)
        }
    }
}
unsafe fn show(page: Page) {
    if SESSION.root.is_null() {
        return;
    }
    let next = page as usize;
    if SESSION.views[next].surface.is_null() && !build(page) {
        return;
    }
    let old = SESSION.current as usize;
    if old != next {
        visible(SESSION.views[old].surface, false);
    }
    SESSION.current = page;
    visible(SESSION.views[next].surface, true);
    refresh(NIL);
}
unsafe extern "C" fn back(_: Obj) {
    let page = match SESSION.current {
        Page::Home => return platform::back(),
        Page::Settings => Page::Home,
        Page::Modules => SESSION.module_parent,
        Page::About => Page::Settings,
        Page::Detail => Page::Modules,
        Page::Notice => SESSION.previous,
    };
    show(page)
}
unsafe extern "C" fn settings(_: Obj) {
    show(Page::Settings)
}
unsafe extern "C" fn about(_: Obj) {
    show(Page::About)
}
unsafe extern "C" fn modules(_: Obj) {
    SESSION.module_parent = SESSION.current;
    show(Page::Modules)
}
unsafe extern "C" fn detail(_: Obj) {
    show(Page::Detail)
}
unsafe fn notice(title: &[u8], body: &[u8]) {
    SESSION.previous = SESSION.current;
    show(Page::Notice);
    ui::label_set_text(&UI, SESSION.notice, title);
    ui::label_set_text(&UI, SESSION.notice_body, body);
}
unsafe extern "C" fn connect(_: Obj) {
    notice(b"ChaosConnect\0", text!("此版本暂不支持连接"))
}
unsafe extern "C" fn icon(_: Obj) {
    notice(text!("应用图标"), text!("此版本仅提供默认图标"))
}
unsafe extern "C" fn beauty(_: Obj) {
    notice(text!("系统美化"), text!("尚未适配此固件"))
}
unsafe extern "C" fn apps(_: Obj) {
    notice(text!("应用管理"), text!("尚未适配此固件"))
}
unsafe extern "C" fn remove(_: Obj) {
    notice(NAME, text!("随包模块仅支持停用"))
}
unsafe extern "C" fn home(_: Obj) {
    show(Page::Home)
}
unsafe extern "C" fn toggle(_: Obj) {
    if SESSION.cards[0].is_none() {
        return;
    }
    ENABLED = !ENABLED;
    if let Some(s) = (&mut *ptr::addr_of_mut!(SESSION.toggle)).as_mut() {
        ui::switch_apply(&UI, s, ENABLED);
    }
    sync_enabled();
}
unsafe fn sync_enabled() {
    visible(SESSION.group, ENABLED);
    if !SESSION.tools.is_null() {
        let mut height = 0;
        if ENABLED {
            for i in 0..MAX_HOME_CARDS {
                let Some(c) = SESSION.cards[i] else { break };
                height += ui::home_readout_height(c.spec.progress == 1) + 12;
            }
        }
        (UI.object_align)(
            SESSION.tools,
            ui::ALIGN_TOP_LEFT,
            0,
            TOP + (height - 2).max(0),
        );
    }
    ui::label_set_text(
        &UI,
        SESSION.status,
        if ENABLED {
            VERSION
        } else {
            text!("已停用 · 本次启动")
        },
    );
    ui::label_set_text(
        &UI,
        SESSION.detail,
        if ENABLED {
            concat!("启用 版本号: ", env!("CHAOS_PROVIDER_VERSION"), "\0").as_bytes()
        } else {
            text!("已停用 · 本次启动")
        },
    );
}
unsafe fn build(page: Page) -> bool {
    let surface = ui::page_surface(&UI, SESSION.root);
    if surface.is_null() {
        return false;
    }
    visible(surface, false);
    let list = ui::page_content(&UI, surface);
    if list.is_null() {
        return false;
    }
    // Keep the fixed controls above a page-wide scrolling viewport.
    (UI.object_set_size)(list, THEME.screen_w, THEME.screen_h);
    (UI.object_align)(list, ui::ALIGN_TOP_LEFT, 0, 0);
    platform::configure_scroll(list);
    let (title, height): (&[u8], i32) = match page {
        Page::Home => (b"Chaos\0", 985),
        Page::Settings => (text!("软件设置"), 679),
        Page::About => (text!("关于"), 1050),
        Page::Modules => (text!("模块管理"), 679),
        Page::Detail => (text!("模块管理"), 632),
        Page::Notice => (text!("提示"), 514),
    };
    let more: Option<ui::HeaderAction> = if page == Page::Home {
        Some((asset!("keyboard_more"), settings))
    } else {
        None
    };
    let fade = (UI.object_create)(surface);
    if !fade.is_null() {
        (UI.object_flatten)(fade);
        (UI.object_clear_flag)(
            fade,
            ui::FLAG_SCROLLABLE | ui::FLAG_CLICKABLE | ui::FLAG_EVENT_BUBBLE,
        );
        (UI.object_align)(fade, ui::ALIGN_TOP_LEFT, 0, 0);
        ui::scrolling_header_fade(&UI, &IMAGES, fade, asset!("scrolling_header"));
    }
    let header = ui::watch_header(
        &UI,
        &IMAGES,
        surface,
        title,
        (asset!("nav_back"), back),
        more,
    );
    SESSION.views[page as usize] = View {
        surface,
        clock: header.clock,
    };
    let nav = |y: i32, title: &[u8], value: &[u8], cb: Click| {
        ui::navigation_card(&UI, list, InfoCardSpec { y, title, value }, cb)
    };
    let info = |y: i32, title: &[u8], value: &[u8]| {
        ui::info_card(&UI, list, InfoCardSpec { y, title, value })
    };
    match page {
        Page::Home => {
            SESSION.group = ui::page_surface(&UI, list);
            SESSION.tools = ui::page_surface(&UI, list);
            if SESSION.tools.is_null() || SESSION.group.is_null() {
                return false;
            }
            (UI.object_set_size)(SESSION.tools, 432, 479);
            (UI.object_set_size)(SESSION.group, 432, 396);
            (UI.object_align)(SESSION.group, ui::ALIGN_TOP_LEFT, 0, TOP);
            ui::section_heading(&UI, SESSION.tools, 0, text!("工具"));
            ui::action_card(&UI, SESSION.tools, 63, text!("系统美化"), Some(beauty));
            ui::action_card(&UI, SESSION.tools, 177, text!("应用管理"), Some(apps));
            ui::action_card(&UI, SESSION.tools, 291, text!("更多"), Some(modules));
            ALLOW_REGISTER = true;
            let status = home_provider::activate(ptr::addr_of!(HOST).cast());
            ALLOW_REGISTER = false;
            if status != 0 || SESSION.cards[0].is_none() {
                ENABLED = false;
            }
            sync_enabled();
        }
        Page::Settings => {
            nav(
                119,
                b"ChaosConnect\0",
                text!("使用插件/app连接模块"),
                connect,
            );
            nav(239, text!("应用图标"), text!("自定义Chaos的icon"), icon);
            nav(
                359,
                text!("插件管理"),
                text!("管理第三方chaos插件"),
                modules,
            );
            nav(479, text!("关于"), text!("关于此小程序的信息"), about);
        }
        Page::About => {
            ui::about_brand_card(
                &UI,
                &IMAGES,
                list,
                123,
                asset!("about_logo"),
                b"Chaos Core\0",
                concat!(env!("CHAOS_VERSION"), "\0").as_bytes(),
            );
            info(
                366,
                text!("编译时间"),
                concat!(env!("CHAOS_BUILD_TIME"), "\0").as_bytes(),
            );
            info(487, text!("运行设备"), generated_identity::DEVICE_NAME);
            info(608, text!("固件版本"), generated_identity::FIRMWARE_VERSION);
            ui::contributors_card(
                &UI,
                list,
                729,
                text!("参与开发的人员"),
                contributors::CONTRIBUTORS,
            );
        }
        Page::Modules => {
            if SESSION.cards[0].is_some() {
                SESSION.status = nav(119, NAME, VERSION, detail).value;
                sync_enabled();
            } else {
                info(119, text!("暂无模块"), text!("未注册主页卡片"));
            }
        }
        Page::Detail => {
            SESSION.toggle =
                ui::toggle_card(&UI, list, 113, text!("开启"), ENABLED, Some(toggle)).switch;
            SESSION.detail = info(227, NAME, VERSION).value;
            ui::action_card_with_background(
                &UI,
                list,
                347,
                106,
                text!("查看主页读数"),
                THEME.accent,
                Some(home),
            );
            ui::action_card_with_background(
                &UI,
                list,
                461,
                106,
                text!("删除模块"),
                THEME.danger,
                Some(remove),
            );
            sync_enabled();
        }
        Page::Notice => {
            let row = info(119, b"\0", b"\0");
            SESSION.notice = row.title;
            SESSION.notice_body = row.value;
        }
    }
    if page != Page::Home {
        ui::list_spacer(&UI, list, height - 1, 1);
    }
    true
}
