//! Figma 2:242. UI callbacks only enqueue changes, never read the key file.
use super::*;
use crate::connect::plugin::{
    self as service, access,
    protocol::{RIGHTS, SLOTS},
};
use core::sync::atomic::Ordering::Acquire;
const NAMES: [&str; SLOTS] = ["AstroBox 1\0", "AstroBox 2\0", "AstroBox 3\0"];
static mut NEXT: bool = false;
pub(super) unsafe fn take() -> bool {
    let v = NEXT;
    NEXT = false;
    v
}
pub(super) unsafe fn android() {
    NEXT = false;
}
pub(super) unsafe extern "C" fn open(event: *mut c_void) {
    if core_pages::clicked(event) && (*ptr::addr_of!(CONNECT)).visible {
        NEXT = true;
        core_pages::open(APPROVAL_ID);
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Editor {
    slot: Option<usize>,
    confirm: Option<usize>,
    revision: u32,
    online: u8,
    busy: bool,
    offset: i32,
}
impl Editor {
    pub const fn new() -> Self {
        Self {
            slot: None,
            confirm: None,
            revision: u32::MAX,
            online: 0,
            busy: false,
            offset: 0,
        }
    }
}
unsafe fn action(event: *mut c_void, change: impl FnOnce(&mut Editor)) {
    let page = &mut *ptr::addr_of_mut!(APPROVAL);
    if !page.visible || !page.plugin || !core_pages::clicked(event) || access::busy() {
        return;
    }
    let edit = &mut page.editor;
    if edit.revision != access::REV.load(Acquire) {
        return;
    }
    edit.offset = if page.body.is_null() {
        0
    } else {
        platform::list_scroll_y(page.body)
    };
    change(edit);
    edit.revision = u32::MAX;
}
unsafe extern "C" fn choose<const I: usize>(event: *mut c_void) {
    action(event, |e| {
        e.slot = Some(I);
        e.offset = 0;
    })
}
unsafe extern "C" fn list(event: *mut c_void) {
    action(event, |e| {
        access::hide();
        *e = Editor::new()
    })
}
unsafe extern "C" fn pair(event: *mut c_void) {
    action(event, |e| {
        if let Some(i) = e.slot {
            if access::mask(i).is_none() {
                access::change(i, Some(0))
            }
        }
    })
}
unsafe extern "C" fn toggle<const I: usize>(event: *mut c_void) {
    action(event, |e| {
        let Some(i) = e.slot else { return };
        let Some(mask) = access::mask(i) else { return };
        if I == RIGHTS.len() {
            e.confirm = Some(I);
            return;
        }
        let r = &RIGHTS[I];
        if r.sensitive && mask & r.bit == 0 {
            e.confirm = Some(I)
        } else {
            access::change(i, Some(mask ^ r.bit))
        }
    })
}
unsafe extern "C" fn agree(event: *mut c_void) {
    action(event, |e| {
        let (Some(i), Some(n)) = (e.slot, e.confirm.take()) else {
            return;
        };
        if let Some(mask) = access::mask(i) {
            access::change(i, RIGHTS.get(n).map(|r| mask | r.bit));
        }
    })
}
unsafe extern "C" fn cancel(event: *mut c_void) {
    action(event, |e| e.confirm = None)
}
pub(super) unsafe fn refresh(page: &mut Page) {
    let e = &mut page.editor;
    let rev = access::REV.load(Acquire);
    let online = access::ONLINE.load(Acquire);
    let busy = access::busy();
    if (e.revision, e.online, e.busy) == (rev, online, busy) && !page.body.is_null() {
        return;
    }
    if !page.body.is_null() {
        if e.revision != u32::MAX && e.confirm.is_none() {
            e.offset = platform::list_scroll_y(page.body)
        }
        platform::lvx_object_delete(page.body);
    }
    if page.body_root.is_null() {
        return;
    }
    page.body = core_pages::scrolling_body(page.body_root);
    let parent = page.body;
    if parent.is_null() {
        return;
    }
    e.revision = rev;
    e.online = online;
    e.busy = busy;
    let b = components::backend();
    let mut y = ui::HEADER_H + 6;
    type Click = unsafe extern "C" fn(*mut c_void);
    let info = |at: i32, title: &str, value: &[u8], click: Option<Click>| {
        chaos_ui::wrapping_info_card(
            &b,
            parent,
            InfoCardSpec {
                y: at,
                title: title.as_bytes(),
                value,
            },
            click,
        )
        .map_or(0, |(_, h)| h + 12)
    };
    let button = |at: i32, title: &str, click: Click| {
        chaos_ui::action_card_with_height(&b, parent, at, 88, title.as_bytes(), Some(click));
    };
    if page.failed || access::FAILED.load(Acquire) != 0 {
        y += info(
            y,
            "授权存储异常\0",
            "更改未保存，请检查存储后重试\0".as_bytes(),
            None,
        );
        if page.failed || access::FAILED.load(Acquire) == 2 {
            return;
        }
    }
    let state = |i: usize| match access::mask(i) {
        None => "未配对\0",
        Some(0) if online as usize == i + 1 => "已连接 · 未授权\0",
        Some(0) => "离线 · 未授权\0",
        Some(_) if online as usize == i + 1 => "已连接\0",
        _ => "离线\0",
    };
    let Some(i) = e.slot else {
        let clicks: [Click; SLOTS] = [choose::<0>, choose::<1>, choose::<2>];
        for n in 0..SLOTS {
            y += info(y, NAMES[n], state(n).as_bytes(), Some(clicks[n]));
        }
        return;
    };
    if let Some(index) = e.confirm {
        let (name, desc) = RIGHTS.get(index).map_or(
            ("解除配对\0", "密钥和全部授权将失效\0"),
            |r| (r.name, r.description),
        );
        y += info(y, name, desc.as_bytes(), None);
        button(
            y,
            if index == RIGHTS.len() {
                "确认解除\0"
            } else {
                "确认长期允许\0"
            },
            agree,
        );
        button(y + 100, "取消\0", cancel);
        return;
    }
    y += info(y, NAMES[i], state(i).as_bytes(), Some(list));
    if let Some(mask) = access::mask(i) {
        if let Some(code) = access::display(i) {
            y += info(y, "配对密钥\0", &code, None);
            y += info(
                y,
                "请勿分享\0",
                "仅显示两分钟。输入插件后再授权\0".as_bytes(),
                None,
            );
        }
        let clicks: [Click; 10] = [
            toggle::<0>,
            toggle::<1>,
            toggle::<2>,
            toggle::<3>,
            toggle::<4>,
            toggle::<5>,
            toggle::<6>,
            toggle::<7>,
            toggle::<8>,
            toggle::<9>,
        ];
        for (n, r) in RIGHTS.iter().enumerate() {
            if let Some(name) = match n {
                0 => Some("设备与模块\0"),
                3 => Some("部署与控制\0"),
                7 => Some("系统设置\0"),
                _ => None,
            } {
                chaos_ui::section_heading(&b, parent, y, name.as_bytes());
                y += 49;
            }
            if let Some(h) = chaos_ui::permission_card(
                &b,
                parent,
                InfoCardSpec {
                    y,
                    title: r.name.as_bytes(),
                    value: r.description.as_bytes(),
                },
                mask & r.bit != 0,
                clicks[n],
            ) {
                y += h + 12;
            }
        }
        button(y, "解除配对\0", toggle::<{ RIGHTS.len() }>);
    } else {
        y += info(
            y,
            "首次授权\0",
            "密钥仅交给可信插件。配对后逐项授权\0".as_bytes(),
            None,
        );
        button(y, "生成配对密钥\0", pair);
    }
    button(y + 100, "返回插件列表\0", list);
    if e.offset > 0 {
        platform::list_scroll_to_y(parent, e.offset)
    }
}
pub(super) fn pause() {
    access::hide()
}
pub(super) fn start() -> bool {
    service::start()
}
