//! Native preview of the shared controls on the actual watch UI.
use crate::{components, core_pages, platform, ui};
use chaos_ui::{ButtonKind, ButtonSpec, RadioVisual, Switch};
use core::{ffi::c_void, ptr};

pub(crate) const PAGE_ID: u16 = 8;

struct Gallery {
    root: *mut c_void,
    clock: *mut c_void,
    timer: *mut c_void,
    progress: *mut c_void,
    switch: Option<Switch>,
    reduced: Option<Switch>,
    choices: Option<[RadioVisual; 2]>,
    selected: usize,
    mounted: bool,
}

impl Gallery {
    const fn new(root: *mut c_void) -> Self {
        Self {
            root,
            clock: ptr::null_mut(),
            timer: ptr::null_mut(),
            progress: ptr::null_mut(),
            switch: None,
            reduced: None,
            choices: None,
            selected: 0,
            mounted: false,
        }
    }

    unsafe fn mount(&mut self) {
        let b = components::backend();
        let overlay = ui::overlay_backend();
        let body = core_pages::scrolling_body(self.root);
        self.clock = components::titled_header(self.root, "动效预览\0".as_bytes(), ui::back_clicked).clock;
        if body.is_null() { return; }
        let top = ui::HEADER_H;
        self.switch = chaos_ui::compact_toggle_card(
            &b, body, top + 6, "开关\0".as_bytes(), false, Some(toggle),
        ).switch;
        self.choices = Some([
            chaos_ui::retained_radio_card(&b, body, top + 91, "选项一\0".as_bytes(), true, select::<0>),
            chaos_ui::retained_radio_card(&b, body, top + 207, "选项二\0".as_bytes(), false, select::<1>),
        ]);
        chaos_ui::section_heading(&b, body, top + 329, "进度\0".as_bytes());
        self.progress = (overlay.progress_create)(body, 26, top + 385, 284, 13);
        chaos_ui::button(
            &b, body, ButtonSpec::new(top + 416, ButtonKind::Primary, "推进\0".as_bytes()), progress::<100>,
        );
        chaos_ui::button(
            &b, body, ButtonSpec::new(top + 498, ButtonKind::Secondary, "归零\0".as_bytes()), progress::<0>,
        );
        #[cfg(chaos_target_generated)]
        {
            self.reduced = chaos_ui::compact_toggle_card(
                &b, body, top + 580, "减少动态效果\0".as_bytes(),
                crate::motion::reduced_motion(), Some(toggle_reduced),
            ).switch;
        }
        let bottom = top + 664;
        #[cfg(chaos_application_service)]
        let bottom = {
            // Read past draws before this page starts its own entry slide.
            let mut text = [0; 80];
            if let Some(value) = crate::page_transition::intervals::readout(&mut text) {
                chaos_ui::info_card_lines(&b, body, chaos_ui::InfoCardSpec {
                    y: bottom, title: "切页绘制间隔\0".as_bytes(), value,
                }, 3);
                bottom + chaos_ui::info_card_height(3) + 8
            } else {
                bottom
            }
        };
        chaos_ui::list_spacer(&b, body, bottom, 12);
    }
}

// The native page, timer and click callbacks run on the UI thread.
static mut GALLERY: Gallery = Gallery::new(ptr::null_mut());

pub(crate) unsafe extern "C" fn open(event: *mut c_void) {
    if core_pages::clicked(event) { core_pages::open(PAGE_ID); }
}

pub(crate) extern "C" fn on_create(_: *mut c_void, root: *mut c_void, _: *mut c_void) -> i32 {
    on_pause(ptr::null_mut());
    unsafe { ptr::addr_of_mut!(GALLERY).write(Gallery::new(root)); }
    0
}

pub(crate) extern "C" fn on_resume(_: *mut c_void) -> i32 {
    unsafe {
        let gallery = &mut *ptr::addr_of_mut!(GALLERY);
        if gallery.root.is_null() { return 0; }
        if !gallery.mounted {
            gallery.mount();
            gallery.mounted = true;
        }
        if !gallery.clock.is_null() && gallery.timer.is_null() {
            gallery.timer = platform::lv_timer_create(clock_tick, 1000, ptr::null_mut());
        }
        update_clock(gallery.clock);
    }
    0
}

pub(crate) extern "C" fn on_pause(_: *mut c_void) -> i32 {
    unsafe {
        let timer = ptr::addr_of_mut!(GALLERY.timer).replace(ptr::null_mut());
        if !timer.is_null() { platform::lv_timer_del(timer); }
        #[cfg(chaos_target_generated)]
        crate::motion::settle();
    }
    0
}

pub(crate) extern "C" fn on_destroy(page: *mut c_void) -> i32 {
    on_pause(page);
    unsafe {
        #[cfg(chaos_target_generated)]
        crate::motion::forget_tree(GALLERY.root);
        ptr::addr_of_mut!(GALLERY).write(Gallery::new(ptr::null_mut()));
    }
    0
}

unsafe extern "C" fn clock_tick(timer: *mut c_void) {
    if !timer.is_null() && timer == GALLERY.timer {
        update_clock(GALLERY.clock);
    }
}

unsafe fn update_clock(label: *mut c_void) {
    if label.is_null() { return; }
    let mut text = *b"--:--\0";
    ui::format_clock(&mut text);
    platform::lvx_label_set_text(label, text.as_ptr());
}

unsafe extern "C" fn toggle(event: *mut c_void) {
    if !core_pages::clicked(event) { return; }
    if let Some(switch) = (*ptr::addr_of_mut!(GALLERY.switch)).as_mut() {
        let on = !switch.on;
        components::switch_to(switch, on);
    }
}

#[cfg(chaos_target_generated)]
unsafe extern "C" fn toggle_reduced(event: *mut c_void) {
    if !core_pages::clicked(event) { return; }
    let reduced = !crate::motion::reduced_motion();
    crate::motion::set_reduced_motion(reduced);
    if let Some(switch) = (*ptr::addr_of_mut!(GALLERY.reduced)).as_mut() {
        components::switch_to(switch, reduced);
    }
}

unsafe extern "C" fn select<const INDEX: usize>(event: *mut c_void) {
    if !core_pages::clicked(event) || GALLERY.selected == INDEX { return; }
    if let Some(choices) = GALLERY.choices {
        let previous = GALLERY.selected;
        GALLERY.selected = INDEX;
        components::radio_to(choices[previous], false);
        components::radio_to(choices[INDEX], true);
    }
}

unsafe extern "C" fn progress<const PERCENT: u32>(event: *mut c_void) {
    if core_pages::clicked(event) && !GALLERY.progress.is_null() {
        (ui::overlay_backend().progress_set)(GALLERY.progress, PERCENT);
    }
}
