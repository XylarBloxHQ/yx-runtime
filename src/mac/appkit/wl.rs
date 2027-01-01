use std::ffi::{c_char, CString};
use std::sync::OnceLock;
use std::time::Duration;

use super::ui::x11;
use crate::library::{c, library, symbol};
use crate::sys;
use crate::util::*;

extern "C" {
    fn poll(files: *mut [i32; 2], count: usize, milliseconds: i32) -> i32;
}

#[repr(C)]
pub struct Iface {
    name: *const c_char,
    version: i32,
    nreq: i32,
    req: *const Msg,
    nev: i32,
    events: *const Msg,
}

#[repr(C)]
pub struct Msg {
    name: *const c_char,
    sig: *const c_char,
    types: *const usize,
}

unsafe impl Sync for Iface {}

unsafe impl Sync for Msg {}

static NONE: [usize; 24] = [0; 24];

macro_rules! core {
    ($($n:ident { $($r:ident,)* } { $($e:ident,)* })*) => {
        $(
            #[allow(non_camel_case_types, unused, clippy::enum_variant_names)]
            pub mod $n {
                #[repr(u32)]
                #[derive(Clone, Copy)]
                pub enum Request { $($r,)* None_ }

                #[repr(u32)]
                #[derive(Clone, Copy)]
                pub enum Event { $($e,)* None_ }
            }
        )*
    };
}

macro_rules! extra {
    ($($n:ident $v:literal { $($r:ident $rs:literal,)* } { $($e:ident $es:literal,)* })*) => {
        $(
            #[allow(non_camel_case_types, unused, clippy::enum_variant_names)]
            pub mod $n {
                use super::*;

                #[repr(u32)]
                #[derive(Clone, Copy)]
                pub enum Request { $($r,)* None_ }

                #[repr(u32)]
                #[derive(Clone, Copy)]
                pub enum Event { $($e,)* None_ }

                static RQ: &[Msg] = &[
                    $(
                        Msg {
                            name: concat!(stringify!($r), "\0").as_ptr() as _,
                            sig: concat!($rs, "\0").as_ptr() as _,
                            types: NONE.as_ptr()
                        },
                    )*
                ];

                static EV: &[Msg] = &[
                    $(
                        Msg {
                            name: concat!(stringify!($e), "\0").as_ptr() as _,
                            sig: concat!($es, "\0").as_ptr() as _,
                            types: NONE.as_ptr()
                        },
                    )*
                ];

                pub static I: Iface = Iface {
                    name: concat!(stringify!($n), "\0").as_ptr() as _,
                    version: $v,
                    nreq: RQ.len() as i32,
                    req: RQ.as_ptr(),
                    nev: EV.len() as i32,
                    events: EV.as_ptr()
                };
            }
        )*
    };
}
core! {
    wl_display { sync, get_registry, } { error, delete_id, }
    wl_registry { bind, } { global, global_remove, }
    wl_compositor { create_surface, create_region, release, } {}
    wl_subcompositor { destroy, get_subsurface, } {}
    wl_subsurface { destroy, set_position, place_above, place_below, set_sync, set_desync, } {}
    wl_shm { create_pool, release, } { format, }
    wl_shm_pool { create_buffer, destroy, resize, } {}
    wl_buffer { destroy, } { release, }
    wl_surface {
        destroy, attach, damage, frame, set_opaque_region, set_input_region, commit,
        set_buffer_transform, set_buffer_scale, damage_buffer, offset, get_release,
    } {
        enter, leave, preferred_buffer_scale, preferred_buffer_transform,
    }
    wl_seat { get_pointer, get_keyboard, get_touch, release, } { capabilities, name, }
    wl_pointer {
        set_cursor, release,
    } {
        enter, leave, motion, button, axis, frame, axis_source, axis_stop, axis_discrete,
        axis_value120, axis_relative_direction, warp,
    }
    wl_keyboard { release, } { keymap, enter, leave, key, modifiers, repeat_info, }
    wl_output { release, } { geometry, mode, done, scale, name, description, }
    wl_region { destroy, add, subtract, } {}
    wl_data_device_manager { create_data_source, get_data_device, release, } {}
    wl_data_device {
        start_drag, set_selection, release,
    } {
        data_offer, enter, leave, motion, drop, selection,
    }
    wl_data_source {
        offer, destroy, set_actions,
    } {
        target, send, cancelled, dnd_drop_performed, dnd_finished, action,
    }
    wl_data_offer {
        accept, receive, destroy, finish, set_actions,
    } {
        offer, source_actions, action,
    }
    wl_callback {} { done, }
}
extra! {
    xdg_wm_base 7 {
        destroy "", create_positioner "n", get_xdg_surface "no", pong "u",
    } {
        ping "u",
    }
    xdg_surface 7 {
        destroy "", get_toplevel "n", get_popup "n?oo", set_window_geometry "iiii",
        ack_configure "u",
    } {
        configure "u",
    }
    xdg_toplevel 7 {
        destroy "", set_parent "?o", set_title "s", set_app_id "s", show_window_menu "ouii",
        move_ "ou", resize "ouu", set_max_size "ii", set_min_size "ii", set_maximized "",
        unset_maximized "", set_fullscreen "?o", unset_fullscreen "", set_minimized "",
    } {
        configure "iia", close "", configure_bounds "4ii", wm_capabilities "5a",
    }
    zxdg_decoration_manager_v1 1 { destroy "", get_toplevel_decoration "no", } {}
    zxdg_toplevel_decoration_v1 1 { destroy "", set_mode "u", unset_mode "", } { configure "u", }
    wp_viewporter 1 { destroy "", get_viewport "no", } {}
    wp_viewport 1 { destroy "", set_source "ffff", set_destination "ii", } {}
    wp_fractional_scale_manager_v1 1 { destroy "", get_fractional_scale "no", } {}
    wp_fractional_scale_v1 1 { destroy "", } { preferred_scale "u", }
    wp_cursor_shape_manager_v1 2 { destroy "", get_pointer "no", get_tablet_tool_v2 "no", } {}
    wp_cursor_shape_device_v1 2 { destroy "", set_shape "uu", } {}
    zwp_pointer_constraints_v1 1 { destroy "", lock_pointer "noo?ou", confine_pointer "noo?ou", } {}
    zwp_locked_pointer_v1 1 {
        destroy "", set_cursor_position_hint "ff", set_region "?o",
    } {
        locked "", unlocked "",
    }
    zwp_relative_pointer_manager_v1 1 { destroy "", get_relative_pointer "no", } {}
    zwp_relative_pointer_v1 1 { destroy "", } { relative_motion "uuffff", }
    zwp_idle_inhibit_manager_v1 1 { destroy "", create_inhibitor "no", } {}
    zwp_idle_inhibitor_v1 1 { destroy "", } {}
    zwp_text_input_manager_v3 1 { destroy "", get_text_input "no", } {}
    zwp_text_input_v3 1 {
        destroy "", enable "", disable "", set_surrounding_text "sii", set_text_change_cause "u",
        set_content_type "uu", set_cursor_rectangle "iiii", commit "", set_available_actions "2a",
        show_input_panel "2", hide_input_panel "2",
    } {
        enter "o", leave "o", preedit_string "?sii", commit_string "?s",
        delete_surrounding_text "uu", done "u", action "2uu", language "2s", preedit_hint "2uuu",
    }
    wp_pointer_warp_v1 1 { destroy "", warp_pointer "ooffu", } {}
    wp_content_type_manager_v1 1 { destroy "", get_surface_content_type "no", } {}
    wp_content_type_v1 1 { destroy "", set_content_type "u", } {}
    xdg_toplevel_icon_manager_v1 1 {
        destroy "", create_icon "n", set_icon "o?o",
    } {
        icon_size "i", done "",
    }
    xdg_toplevel_icon_v1 1 { destroy "", set_name "s", add_buffer "oi", } {}
    zxdg_output_manager_v1 3 { destroy "", get_xdg_output "no", } {}
    zxdg_output_v1 3 {
        destroy "",
    } {
        logical_position "ii", logical_size "ii", done "", name "2s", description "2s",
    }
    zxdg_exporter_v2 1 { destroy "", export_toplevel "no", } {}
    zxdg_exported_v2 1 { destroy "", } { handle "s", }
    xdg_activation_v1 1 { destroy "", get_activation_token "n", activate "so", } {}
    xdg_activation_token_v1 1 {
        set_serial "uo", set_app_id "s", set_surface "o", commit "", destroy "",
    } {
        done "s",
    }
}

#[derive(Clone, Copy)]
#[allow(dead_code)]
pub struct Argument(pub u64);

impl From<i32> for Argument {
    fn from(v: i32) -> Argument {
        Argument(v as u32 as u64)
    }
}

impl From<u32> for Argument {
    fn from(v: u32) -> Argument {
        Argument(v as u64)
    }
}

impl From<usize> for Argument {
    fn from(v: usize) -> Argument {
        Argument(v as u64)
    }
}

impl From<f64> for Argument {
    fn from(v: f64) -> Argument {
        Argument((v * 256.0).round() as i32 as u32 as u64)
    }
}

impl From<&CString> for Argument {
    fn from(v: &CString) -> Argument {
        Argument(v.as_ptr() as u64)
    }
}

pub fn fixed(v: u64) -> f64 {
    v as u32 as i32 as f64 / 256.0
}

pub struct Lib {
    lib: usize,
    pub dpy: usize,
    marshal: usize,
    dispatcher: usize,
    version: usize,
    prepare: usize,
    read: usize,
    cancel: usize,
    pending: usize,
    flush: usize,
    roundtrip: usize,
    error: usize,
}

static L: OnceLock<Option<Lib>> = OnceLock::new();

pub fn lib() -> Option<&'static Lib> {
    L.get_or_init(|| {
        if std::env::var("YX_DESK").as_deref() == Ok("x11") {
            return None;
        }
        let lib = library("libwayland-client.so.0");
        if lib == 0 {
            return None;
        }
        let f = |n| symbol(lib, n);
        let dpy = unsafe { c!(f("wl_display_connect"), (usize) -> usize, 0) };
        if dpy == 0 {
            return None;
        }
        Some(Lib {
            lib,
            dpy,
            marshal: f("wl_proxy_marshal_array_flags"),
            dispatcher: f("wl_proxy_add_dispatcher"),
            version: f("wl_proxy_get_version"),
            prepare: f("wl_display_prepare_read"),
            read: f("wl_display_read_events"),
            cancel: f("wl_display_cancel_read"),
            pending: f("wl_display_dispatch_pending"),
            flush: f("wl_display_flush"),
            roundtrip: f("wl_display_roundtrip"),
            error: f("wl_display_get_error"),
        })
    })
    .as_ref()
}

fn loaded() -> &'static Lib {
    lib().expect("Wayland")
}

pub fn core(n: &str) -> usize {
    symbol(loaded().lib, &format!("{n}_interface"))
}

pub type Handler = unsafe fn(usize, usize, u32, &[u64; 20]);

unsafe extern "C" fn dispatch(f: usize, p: usize, op: u32, _: usize, a: *const [u64; 20]) -> i32 {
    std::mem::transmute::<usize, Handler>(f)(rd_data(p), p, op, &*a);
    0
}

unsafe fn rd_data(p: usize) -> usize {
    static G: OnceLock<usize> = OnceLock::new();
    c!(
        *G.get_or_init(|| symbol(loaded().lib, "wl_proxy_get_user_data")),
        (usize) -> usize,
        p
    )
}

pub fn listen(p: usize, handler: Handler, data: usize) -> usize {
    if p != 0 {
        unsafe {
            c!(
                loaded().dispatcher,
                (usize, usize, usize, usize) -> i32,
                p,
                dispatch as *const () as usize,
                handler as usize,
                data
            );
        }
    }
    p
}

pub fn version(p: usize) -> u32 {
    unsafe { c!(loaded().version, (usize) -> u32, p) }
}

fn send(p: usize, op: u32, iface: usize, ver: u32, flags: u32, arguments: &[Argument]) -> usize {
    if p == 0 {
        return 0;
    }
    let mut list = [Argument(0); 20];
    list[..arguments.len()].copy_from_slice(arguments);
    unsafe {
        c!(
            loaded().marshal,
            (usize, u32, usize, u32, u32, *const Argument) -> usize,
            p,
            op,
            iface,
            ver,
            flags,
            list.as_ptr()
        )
    }
}

pub fn req(p: usize, op: u32, a: &[Argument]) {
    send(p, op, 0, 0, 0, a);
}

pub fn destroy(p: usize, op: u32) {
    send(p, op, 0, 0, 1, &[]);
}

pub fn make(p: usize, op: u32, iface: usize, arguments: &[Argument]) -> usize {
    if p == 0 {
        0
    } else {
        send(p, op, iface, version(p), 0, arguments)
    }
}

pub fn bind(reg: usize, name: u32, iface: usize, n: &str, offered: u32) -> usize {
    let n = CString::new(n).unwrap();
    let known = unsafe { (*(iface as *const Iface)).version } as u32;
    let ver = offered.min(known);
    send(
        reg,
        wl_registry::Request::bind as u32,
        iface,
        ver,
        0,
        &[name.into(), (&n).into(), ver.into(), 0u32.into()],
    )
}

pub fn registry() -> usize {
    send(
        loaded().dpy,
        wl_display::Request::get_registry as u32,
        core("wl_registry"),
        1,
        0,
        &[0u32.into()],
    )
}

pub fn is_loaded() -> bool {
    matches!(L.get(), Some(Some(_))) || x11::on().is_some()
}

pub fn flush() {
    if let Some(desk) = x11::on() {
        return desk.flush();
    }
    if let Some(Some(lib)) = L.get() {
        unsafe {
            c!(lib.flush, (usize) -> i32, lib.dpy);
        }
    }
}

pub fn roundtrip() {
    if let Some(desk) = x11::on() {
        return desk.round();
    }
    unsafe {
        c!(loaded().roundtrip, (usize) -> i32, loaded().dpy);
    }
}

pub fn connection_fd() -> i32 {
    if let Some(desk) = x11::on() {
        return desk.connection_fd();
    }
    unsafe {
        c!(
            symbol(loaded().lib, "wl_display_get_fd"),
            (usize) -> i32,
            loaded().dpy
        )
    }
}

#[macro_export]
macro_rules! wl_req {
    ($p:expr, $i:ident.$r:ident $(, $a:expr)*) => {
        $crate::mac::appkit::wl::req(
            $p,
            $crate::mac::appkit::wl::$i::Request::$r as u32,
            &[$($a.into()),*]
        )
    };
}

fn pending() -> bool {
    let lib = loaded();
    let handled = unsafe { c!(lib.pending, (usize) -> i32, lib.dpy) };
    if handled < 0 {
        lost();
    }
    handled > 0
}

fn lost() -> ! {
    let error = unsafe { c!(loaded().error, (usize) -> i32, loaded().dpy) };
    eprintln!(
        "yx: the connection to the desktop was lost: {}",
        std::io::Error::from_raw_os_error(error)
    );
    unsafe { crate::sys::_exit(1) }
}

pub fn before_sleep() -> bool {
    if let Some(desk) = x11::on() {
        return !desk.events();
    }
    let lib = loaded();
    if unsafe { c!(lib.prepare, (usize) -> i32, lib.dpy) } != 0 {
        pending();
        flush();
        return false;
    }
    flush();
    true
}

pub fn after_sleep(readable: bool) {
    if let Some(desk) = x11::on() {
        if readable {
            desk.events();
        }
        return;
    }
    let lib = loaded();
    unsafe {
        if readable {
            if c!(lib.read, (usize) -> i32, lib.dpy) < 0 {
                lost();
            }
        } else {
            c!(lib.cancel, (usize) -> (), lib.dpy);
        }
    }
    pending();
}

const TIME_BETWEEN_LOOKS: Duration = Duration::from_micros(500);

pub fn collect_from_now_on() {
    if x11::on().is_none() {
        collector();
    }
}

pub fn collector() -> i32 {
    static BELL: OnceLock<i32> = OnceLock::new();
    *BELL.get_or_init(|| {
        let bell = sys::new_bell();
        std::thread::Builder::new()
            .name("desktop".into())
            .stack_size(64 << 10)
            .spawn(move || unsafe { collect(bell) })
            .expect("no more threads");
        bell
    })
}

unsafe fn ring_if_something_waits(bell: i32) {
    let lib = loaded();
    if c!(lib.prepare, (usize) -> i32, lib.dpy) == 0 {
        c!(lib.cancel, (usize) -> (), lib.dpy);
    } else {
        sys::ring(bell);
    }
}

unsafe fn collect(bell: i32) {
    let lib = loaded();
    let queue = c!(symbol(lib.lib, "wl_display_create_queue"), (usize) -> usize, lib.dpy);
    let prepare_queue = symbol(lib.lib, "wl_display_prepare_read_queue");
    let mut desktop = [connection_fd(), 1];
    loop {
        c!(prepare_queue, (usize, usize) -> i32, lib.dpy, queue);
        ring_if_something_waits(bell);
        poll(&mut desktop, 1, -1);
        if c!(lib.read, (usize) -> i32, lib.dpy) < 0 {
            return sys::ring(bell);
        }
        ring_if_something_waits(bell);
        std::thread::sleep(TIME_BETWEEN_LOOKS);
    }
}

pub fn nothing_collected() -> bool {
    let handled = pending();
    flush();
    !handled
}

pub fn take_collected(rung: bool) {
    if rung {
        let mut count = 0u64;
        unsafe { sys::read(collector(), &raw mut count as *mut _, 8) };
    }
    pending();
}

pub struct Eye {
    queue: usize,
    surface: usize,
    call: usize,
    since: f64,
}

unsafe impl Send for Eye {}

impl Eye {
    pub fn new(surface: usize) -> Box<Eye> {
        let lib = loaded();
        let f = |n| symbol(lib.lib, n);
        unsafe {
            let queue = c!(f("wl_display_create_queue"), (usize) -> usize, lib.dpy);
            let s = c!(f("wl_proxy_create_wrapper"), (usize) -> usize, surface);
            c!(f("wl_proxy_set_queue"), (usize, usize) -> (), s, queue);
            Box::new(Eye {
                queue,
                surface: s,
                call: 0,
                since: 0.0,
            })
        }
    }

    unsafe fn answer(pointer: usize, p: usize, _: u32, _: &[u64; 20]) {
        let eye = &mut *(pointer as *mut Eye);
        if eye.call == p {
            eye.call = 0;
        }
        gone(p);
    }

    pub fn sees(&mut self, time: f64) -> bool {
        const LATE: f64 = 0.25;

        static DISPATCH: OnceLock<usize> = OnceLock::new();
        let lib = loaded();
        let dispatch =
            *DISPATCH.get_or_init(|| symbol(lib.lib, "wl_display_dispatch_queue_pending"));
        if unsafe { c!(dispatch, (usize, usize) -> i32, lib.dpy, self.queue) } < 0 {
            lost();
        }
        if self.call == 0 && time - self.since > 0.1 {
            self.call = make(
                self.surface,
                wl_surface::Request::frame as u32,
                core("wl_callback"),
                &[0u32.into()],
            );
            let me = self as *mut Eye as usize;
            listen(self.call, Eye::answer, me);
            self.since = time;
        }
        self.call == 0 || time - self.since <= LATE
    }
}

unsafe fn gone(p: usize) {
    c!(symbol(loaded().lib, "wl_proxy_destroy"), (usize) -> (), p)
}

impl Drop for Eye {
    fn drop(&mut self) {
        unsafe {
            if self.call != 0 {
                gone(self.call);
            }
            c!(
                symbol(loaded().lib, "wl_proxy_wrapper_destroy"),
                (usize) -> (),
                self.surface
            );
            c!(
                symbol(loaded().lib, "wl_event_queue_destroy"),
                (usize) -> (),
                self.queue
            );
        }
    }
}

pub unsafe fn array<T: Copy>(a: u64) -> Vec<T> {
    let (n, p): (usize, usize) = (read_at(a as usize), read_at(a as usize + 16));
    (0..n / std::mem::size_of::<T>())
        .map(|i| read_at(p + i * std::mem::size_of::<T>()))
        .collect()
}
