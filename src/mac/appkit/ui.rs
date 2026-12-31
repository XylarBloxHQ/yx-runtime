use crate::order::*;
use std::collections::HashMap;
use std::ffi::{c_void, CString};
use std::sync::atomic::{AtomicBool, AtomicU32};
use std::sync::{Arc, Mutex, Once, OnceLock};

use super::keys::{self, Keys};
use super::wl::{self, *};
use crate::mac::cpu::clock;
use crate::sys::*;
use crate::wl_req;

pub mod x11;

#[derive(Debug, Clone)]
pub enum Raw {
    Motion {
        win: usize,
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
        t: f64,
    },
    Button {
        win: usize,
        n: usize,
        down: bool,
        x: f64,
        y: f64,
        t: f64,
    },

    Scroll {
        win: usize,
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
        precise: bool,
        phase: usize,
        t: f64,
    },
    Enter {
        win: usize,
        x: f64,
        y: f64,
        t: f64,
    },
    Leave {
        win: usize,
        t: f64,
    },
    Key {
        win: usize,
        code: u16,
        down: bool,
        again: bool,
        flags: usize,
        text: String,
        plain: String,
        t: f64,
    },
    Flags {
        win: usize,
        code: u16,
        flags: usize,
        t: f64,
    },
    Focus {
        win: usize,
        on: bool,
    },
    Active {
        win: usize,
        on: bool,
    },
    Resized {
        win: usize,
    },
    State {
        win: usize,
        full: bool,
        max: bool,
        hidden: bool,
    },
    Scale {
        win: usize,
    },
    Draw {
        win: usize,
    },
    Close {
        win: usize,
    },
    Screens,
    Clipboard,
    Ime {
        before: u32,
        after: u32,
        commit: String,
        marked: Option<(String, i32, i32)>,
    },
}

pub struct Area {
    pub surface: usize,
    w: AtomicU32,
    h: AtomicU32,
    scale: AtomicU32,
    mhz: AtomicU32,
    resizes: AtomicU32,
    alive: AtomicBool,
    taken: AtomicBool,
    visible: AtomicBool,
}

impl Area {
    fn new(surface: usize, mhz: u32) -> Arc<Area> {
        Arc::new(Area {
            surface,
            w: Default::default(),
            h: Default::default(),
            scale: Default::default(),
            mhz: AtomicU32::new(mhz),
            resizes: Default::default(),
            alive: AtomicBool::new(true),
            taken: Default::default(),
            visible: AtomicBool::new(true),
        })
    }

    pub fn visible(&self) -> bool {
        self.visible.load(Acquire)
    }

    pub fn size(&self) -> (u32, u32) {
        (self.w.load(Acquire), self.h.load(Acquire))
    }

    pub fn scale(&self) -> f64 {
        self.scale.load(Relaxed) as f64 / 120.0
    }

    pub fn refresh(&self) -> f64 {
        self.mhz.load(Relaxed) as f64 / 1000.0
    }

    #[cfg(test)]
    pub fn resizes(&self) -> u32 {
        self.resizes.load(Acquire)
    }

    pub fn alive(&self) -> bool {
        self.alive.load(Acquire)
    }
}

impl Drop for Area {
    fn drop(&mut self) {
        if let Some(desk) = x11::on() {
            return desk.destroy(self.surface);
        }
        wl::destroy(self.surface, wl_surface::Request::destroy as u32);
        wl::flush();
    }
}

#[derive(Default, Clone, Debug)]
pub struct Output {
    pub name: u32,
    proxy: usize,
    xdg: usize,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub pixel_width: i32,
    pub pixel_height: i32,
    pub millimeters: (i32, i32),
    pub mhz: i32,
    scale: i32,
    turned: bool,
    logical: bool,
    pub title: String,
}

impl Output {
    pub fn factor(&self) -> f64 {
        if self.w > 0 {
            self.pixel_width as f64 / self.w as f64
        } else {
            1.0
        }
    }
}

struct Buffer {
    id: usize,
    map: usize,
    len: usize,
    busy: bool,
    w: i32,
    h: i32,
}

impl Drop for Buffer {
    fn drop(&mut self) {
        if let Some(desk) = x11::on() {
            return desk.free_picture(self.id);
        }
        wl::destroy(self.id, wl_buffer::Request::destroy as u32);
        unsafe {
            munmap(self.map as *mut c_void, self.len);
        }
    }
}

pub struct Win {
    pub key: usize,
    pub area: Arc<Area>,
    xdg: usize,
    top: usize,
    deco: usize,
    view: usize,
    frac: usize,
    idle: usize,
    content: usize,
    pub w: i32,
    pub h: i32,
    exact: Option<(u32, u32)>,
    host_size: Option<(i32, i32)>,
    render_scale: RenderScale,
    pub x: i32,
    pub y: i32,
    next: (i32, i32, [bool; 4]),
    free: (i32, i32),
    pub full: bool,
    pub max: bool,
    pub active: bool,
    hidden: bool,
    pub ready: bool,
    buffers: Vec<Buffer>,
    on: Vec<usize>,
    scale: u32,
    pub owner: usize,
    pub parts: Vec<Part>,
}

pub struct Part {
    pub key: usize,
    pub area: Arc<Area>,
    sub: usize,
    view: usize,
    pub at: (i32, i32, i32, i32),
    buffers: Vec<Buffer>,
}

impl Drop for Part {
    fn drop(&mut self) {
        self.area.alive.store(false, Release);
        self.area.resizes.fetch_add(1, Release);
        if let Some(desk) = x11::on() {
            return desk.hide(self.area.surface);
        }
        wl::destroy(self.view, 0);
        wl::destroy(self.sub, wl_subsurface::Request::destroy as u32);
    }
}

#[derive(Clone, PartialEq, Default)]
pub enum Cursor {
    #[default]
    Arrow,
    Shape(u32),
    Image(Arc<(Vec<u32>, (i32, i32), (i32, i32), (i32, i32))>),
    Hidden,
}

#[derive(Default)]
struct Globals {
    compositor: usize,
    sub: usize,
    shm: usize,
    window_manager: usize,
    deco: usize,
    viewporter: usize,
    frac: usize,
    shapes: usize,
    constraints: usize,
    relative: usize,
    idle: usize,
    text: usize,
    warp: usize,
    content: usize,
    icon: usize,
    xdg_out: usize,
    activation: usize,
    foreign_exporter: usize,
    data: usize,
    seat: usize,
}

#[derive(Default)]
struct Mouse {
    proxy: usize,
    shape: usize,
    serial: u32,
    over: usize,
    real: (f64, f64),
    pos: (f64, f64),
    free: bool,
    lock: usize,
    rel: usize,
    locked: bool,
    rest: (f64, f64),
    jump: Option<(f64, f64, f64)>,
    down: Vec<u32>,
    image: usize,
    image_view: usize,
    image_buf: Option<Buffer>,
    shown: Option<Cursor>,
    axis: [f64; 2],
    notches: [i32; 2],
    finger: bool,
    wheel: bool,
    stop: bool,
    gliding: bool,
}

#[derive(Default)]
struct Clip {
    dev: usize,
    offers: HashMap<usize, Vec<String>>,
    now: usize,
    mine: usize,
    text: String,
    pub count: usize,
}

#[derive(Default)]
struct Ime {
    proxy: usize,
    on: bool,
    inside: bool,
    serial: u32,
    marked: Option<(String, i32, i32)>,
    commit: String,
    del: (u32, u32),
    had: bool,
}

#[derive(Default)]
pub struct Ui {
    globals: Globals,
    reg: usize,
    pub outputs: Vec<Output>,
    pub wins: Vec<Win>,
    mouse: Mouse,
    keys: Keys,
    keyboard: usize,
    pub focus: usize,
    serial: u32,
    clip: Clip,
    ime: Ime,
    pub out: Vec<Raw>,
    pub cursor: Cursor,
    pub hides: i32,
    pub global: (f64, f64),
}

static UI: Mutex<Option<Ui>> = Mutex::new(None);
static PORTAL_EXPORTS: Mutex<Option<HashMap<usize, String>>> = Mutex::new(None);

unsafe fn on_export_handle(_: usize, proxy: usize, op: u32, args: &[u64; 20]) {
    if op == zxdg_exported_v2::Event::handle as u32 {
        let mut exports = PORTAL_EXPORTS.lock().unwrap();
        if let Some(handle) = exports.as_mut().and_then(|map| map.get_mut(&proxy)) {
            *handle = crate::util::astr(args[0] as *const u8);
        }
    }
}

pub fn portal_parent(key: usize) -> (String, usize) {
    let export = with(|ui| {
        let exporter = ui.globals.foreign_exporter;
        let Some(window) = ui.win(key).filter(|w| w.ready && w.area.surface != 0) else {
            return (String::new(), 0);
        };
        if x11::on().is_some() {
            return (format!("x11:{:x}", window.area.surface), 0);
        }
        if exporter == 0 {
            return (String::new(), 0);
        }
        let proxy = wl::make(
            exporter,
            zxdg_exporter_v2::Request::export_toplevel as u32,
            &zxdg_exported_v2::I as *const _ as usize,
            &[0u32.into(), window.area.surface.into()],
        );
        if proxy != 0 {
            PORTAL_EXPORTS
                .lock()
                .unwrap()
                .get_or_insert_default()
                .insert(proxy, String::new());
            wl::listen(proxy, on_export_handle, 0);
        }
        (String::new(), proxy)
    });
    let (parent, proxy) = export;
    if proxy == 0 {
        return (parent, 0);
    }
    wl::roundtrip();
    let handle = PORTAL_EXPORTS
        .lock()
        .unwrap()
        .as_mut()
        .and_then(|map| map.remove(&proxy));
    match handle.filter(|handle| !handle.is_empty()) {
        Some(handle) => (format!("wayland:{handle}"), proxy),
        None => {
            release_portal_parent(proxy);
            (String::new(), 0)
        }
    }
}

pub fn release_portal_parent(proxy: usize) {
    if proxy != 0 {
        wl::destroy(proxy, zxdg_exported_v2::Request::destroy as u32);
        wl::flush();
    }
}

pub fn with<T>(f: impl FnOnce(&mut Ui) -> T) -> T {
    let mut g = UI.lock().unwrap();
    f(g.get_or_insert_with(|| Ui {
        mouse: Mouse {
            free: true,
            ..Default::default()
        },
        ..Default::default()
    }))
}

pub fn now() -> f64 {
    clock::mac_uptime() as f64 / 1e9
}

pub fn display() -> Option<usize> {
    match x11::on() {
        Some(desk) => Some(desk.pictures()),
        None => wl::lib().map(|lib| lib.dpy),
    }
}

pub fn start() -> bool {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        if wl::lib().is_none() {
            match x11::desk() {
                Some(desk) => x11::start(desk),
                None => eprintln!("yx: no Wayland or X11 desktop found, so no window can open"),
            }
            return;
        }
        let registry = wl::registry();
        with(|u| u.reg = registry);
        wl::listen(registry, on_registry, 0);
        wl::roundtrip();
        wl::roundtrip();
        with(|ui| {
            ui.seat_extras();
            if ui.outputs.is_empty() {
                eprintln!("yx: the desktop has no screen");
            }
        });
        wl::flush();
    });
    wl::is_loaded()
}

unsafe fn on_registry(_: usize, reg: usize, op: u32, a: &[u64; 20]) {
    let name = a[0] as u32;
    if op == wl_registry::Event::global_remove as u32 {
        with(|ui| {
            if let Some(i) = ui.outputs.iter().position(|o| o.name == name) {
                let outputs = ui.outputs.remove(i);
                wl::destroy(outputs.xdg, zxdg_output_v1::Request::destroy as u32);
                for w in &mut ui.wins {
                    w.on.retain(|p| *p != outputs.proxy);
                }
                ui.out.push(Raw::Screens);
            }
        });
        return;
    }
    let n = crate::util::astr(a[1] as *const u8);
    let value = a[2] as u32;
    let bind = |max: u32| wl::bind(reg, name, wl::core(&n), &n, value.min(max));

    macro_rules! ext {
        ($i:ident, $v:expr) => {
            wl::bind(reg, name, &$i::I as *const _ as usize, &n, value.min($v))
        };
    }
    with(|ui| {
        let globals = &mut ui.globals;
        match &*n {
            "wl_compositor" => globals.compositor = bind(6),
            "wl_subcompositor" => globals.sub = bind(1),
            "wl_shm" => globals.shm = bind(1),
            "wl_data_device_manager" => globals.data = bind(3),
            "wl_seat" if globals.seat == 0 => {
                globals.seat = bind(9);
                wl::listen(globals.seat, on_seat, 0);
            }
            "xdg_wm_base" => {
                globals.window_manager = ext!(xdg_wm_base, 6);
                wl::listen(
                    globals.window_manager,
                    |_, p, _, a| wl_req!(p, xdg_wm_base.pong, a[0] as u32),
                    0,
                );
            }
            "zxdg_decoration_manager_v1" => globals.deco = ext!(zxdg_decoration_manager_v1, 1),
            "wp_viewporter" => globals.viewporter = ext!(wp_viewporter, 1),
            "wp_fractional_scale_manager_v1" => {
                globals.frac = ext!(wp_fractional_scale_manager_v1, 1)
            }
            "wp_cursor_shape_manager_v1" => globals.shapes = ext!(wp_cursor_shape_manager_v1, 1),
            "zwp_pointer_constraints_v1" => {
                globals.constraints = ext!(zwp_pointer_constraints_v1, 1)
            }
            "zwp_relative_pointer_manager_v1" => {
                globals.relative = ext!(zwp_relative_pointer_manager_v1, 1)
            }
            "zwp_idle_inhibit_manager_v1" => globals.idle = ext!(zwp_idle_inhibit_manager_v1, 1),
            "zwp_text_input_manager_v3" => globals.text = ext!(zwp_text_input_manager_v3, 1),
            "wp_pointer_warp_v1" => globals.warp = ext!(wp_pointer_warp_v1, 1),
            "wp_content_type_manager_v1" => globals.content = ext!(wp_content_type_manager_v1, 1),
            "xdg_toplevel_icon_manager_v1" => globals.icon = ext!(xdg_toplevel_icon_manager_v1, 1),
            "xdg_activation_v1" => globals.activation = ext!(xdg_activation_v1, 1),
            "zxdg_exporter_v2" => globals.foreign_exporter = ext!(zxdg_exporter_v2, 1),
            "zxdg_output_manager_v1" => {
                globals.xdg_out = ext!(zxdg_output_manager_v1, 3);
                let xdg_out = globals.xdg_out;
                for o in &mut ui.outputs {
                    o.watch(xdg_out);
                }
            }
            "wl_output" => {
                let mut output = Output {
                    name,
                    proxy: bind(4),
                    scale: 1,
                    mhz: 60000,
                    ..Default::default()
                };
                wl::listen(output.proxy, on_output, name as usize);
                if globals.xdg_out != 0 {
                    output.watch(globals.xdg_out);
                }
                ui.outputs.push(output);
            }
            _ => {}
        }
    });
}

impl Output {
    fn watch(&mut self, m: usize) {
        if self.xdg == 0 {
            self.xdg = wl::listen(
                wl::make(
                    m,
                    zxdg_output_manager_v1::Request::get_xdg_output as u32,
                    &zxdg_output_v1::I as *const _ as usize,
                    &[0u32.into(), self.proxy.into()],
                ),
                on_xdg_output,
                self.name as usize,
            );
        }
    }
}

unsafe fn on_output(name: usize, _: usize, op: u32, a: &[u64; 20]) {
    let i = |k: usize| a[k] as u32 as i32;
    with(|ui| {
        let Some(outputs) = ui.outputs.iter_mut().find(|o| o.name == name as u32) else {
            return;
        };
        let e = |k: wl_output::Event| k as u32 == op;
        use wl_output::Event;
        if e(Event::geometry) {
            if !outputs.logical {
                (outputs.x, outputs.y) = (i(0), i(1));
            }
            outputs.millimeters = (i(2), i(3));
            outputs.turned = i(7) & 1 != 0;
            if outputs.title.is_empty() {
                outputs.title = crate::util::astr(a[6] as *const u8);
            }
        } else if e(Event::mode) {
            if a[0] & 1 != 0 {
                (outputs.pixel_width, outputs.pixel_height, outputs.mhz) =
                    (i(1), i(2), if i(3) > 0 { i(3) } else { 60000 });
            }
        } else if e(Event::scale) {
            outputs.scale = i(0).max(1);
        } else if e(Event::description) {
            outputs.title = crate::util::astr(a[0] as *const u8);
        } else if e(Event::done) {
            if outputs.turned && outputs.pixel_width > outputs.pixel_height {
                std::mem::swap(&mut outputs.pixel_width, &mut outputs.pixel_height);
            }
            if !outputs.logical {
                (outputs.w, outputs.h) = (
                    outputs.pixel_width / outputs.scale,
                    outputs.pixel_height / outputs.scale,
                );
            }
            ui.out.push(Raw::Screens);
            ui.refresh_areas();
        }
    });
}

unsafe fn on_xdg_output(name: usize, _: usize, op: u32, a: &[u64; 20]) {
    let i = |k: usize| a[k] as u32 as i32;
    with(|ui| {
        let Some(outputs) = ui.outputs.iter_mut().find(|o| o.name == name as u32) else {
            return;
        };
        if op == zxdg_output_v1::Event::logical_position as u32 {
            (outputs.x, outputs.y) = (i(0), i(1));
        } else if op == zxdg_output_v1::Event::logical_size as u32 {
            (outputs.w, outputs.h, outputs.logical) = (i(0), i(1), true);
        }
    })
}

unsafe fn on_xdg(key: usize, p: usize, _: u32, a: &[u64; 20]) {
    wl_req!(p, xdg_surface.ack_configure, a[0] as u32);
    with(|u| u.configure(key));
}

unsafe fn on_top(key: usize, _: usize, op: u32, a: &[u64; 20]) {
    with(|ui| {
        if op == xdg_toplevel::Event::close as u32 {
            ui.out.push(Raw::Close { win: key })
        } else if op == xdg_toplevel::Event::configure as u32 {
            let array: Vec<u32> = wl::array(a[2]);
            if let Some(w) = ui.win(key) {
                w.next = (
                    a[0] as i32,
                    a[1] as i32,
                    [1, 2, 4, 9].map(|s| array.contains(&s)),
                );
            }
        }
    });
}

unsafe fn on_frac(key: usize, _: usize, _: u32, a: &[u64; 20]) {
    with(|u| u.rescale(key, a[0] as u32))
}

unsafe fn on_surface(key: usize, _: usize, op: u32, a: &[u64; 20]) {
    with(|ui| {
        let whole = ui.globals.frac == 0;
        let Some(w) = ui.win(key) else { return };
        if op == wl_surface::Event::enter as u32 {
            w.on.push(a[0] as usize);
        } else if op == wl_surface::Event::leave as u32 {
            w.on.retain(|p| *p != a[0] as usize);
        } else if op == wl_surface::Event::preferred_buffer_scale as u32 && whole {
            return ui.rescale(key, a[0] as u32 * 120);
        }
        ui.refresh_areas();
    });
}

unsafe fn on_buffer(id: usize, p: usize, _: u32, _: &[u64; 20]) {
    with(|ui| {
        if let Some(buffer) = ui.win(id).and_then(|w| {
            w.buffers
                .iter_mut()
                .chain(w.parts.iter_mut().flat_map(|p| p.buffers.iter_mut()))
                .find(|b| b.id == p)
        }) {
            buffer.busy = false;
        }
    })
}

#[derive(Clone, Copy)]
struct RenderScale(f64);

impl RenderScale {
    const NATIVE: Self = Self(1.0);

    fn for_wayland(viewport: usize) -> Self {
        if viewport == 0 {
            return Self::NATIVE;
        }
        static SCALE: OnceLock<RenderScale> = OnceLock::new();
        *SCALE.get_or_init(|| {
            let percent = std::env::var("YX_RENDER_SCALE")
                .ok()
                .and_then(|value| value.parse::<u32>().ok())
                .filter(|value| (50..=100).contains(value))
                .unwrap_or(100);
            Self(f64::from(percent) / 100.0)
        })
    }

    fn to_guest(self, host: i32) -> i32 {
        (f64::from(host) * self.0).round() as i32
    }

    fn to_host(self, guest: i32) -> i32 {
        (f64::from(guest) / self.0).round() as i32
    }

    fn output(self, mut output: Output) -> Output {
        output.x = self.to_guest(output.x);
        output.y = self.to_guest(output.y);
        output.w = self.to_guest(output.w);
        output.h = self.to_guest(output.h);
        output.pixel_width = self.to_guest(output.pixel_width);
        output.pixel_height = self.to_guest(output.pixel_height);
        output
    }
}

fn pixels(points: i32, scale: u32) -> u32 {
    ((points as u32 * scale + 60) / 120).max(1)
}

impl Ui {
    pub fn guest_outputs(&self) -> impl Iterator<Item = Output> + '_ {
        let scale = RenderScale::for_wayland(self.globals.viewporter);
        self.outputs
            .iter()
            .cloned()
            .map(move |output| scale.output(output))
    }

    pub fn win(&mut self, key: usize) -> Option<&mut Win> {
        self.wins.iter_mut().find(|w| w.key == key)
    }

    pub fn output_of(&self, key: usize) -> Option<&Output> {
        let on = self
            .wins
            .iter()
            .find(|w| w.key == key)
            .and_then(|w| w.on.last().copied());
        self.outputs
            .iter()
            .find(|o| Some(o.proxy) == on)
            .or(self.outputs.first())
    }

    fn refresh_areas(&mut self) {
        let list: Vec<_> = self
            .wins
            .iter()
            .map(|w| self.output_of(w.key).map_or(60000, |o| o.mhz) as u32)
            .collect();
        for (w, m) in self.wins.iter().zip(list) {
            for area in std::iter::once(&w.area).chain(w.parts.iter().map(|p| &p.area)) {
                if area.mhz.swap(m, Relaxed) != m {
                    area.resizes.fetch_add(1, Release);
                }
            }
        }
    }

    fn configure(&mut self, key: usize) {
        let first = self.guest_outputs().next().unwrap_or(Output {
            w: 1920,
            h: 1080,
            ..Default::default()
        });
        let Some(w) = self.win(key) else { return };
        let (nw, nh, [max, full, active, hidden]) = w.next;
        let mut raws = vec![];
        let free = !max && !full;
        let host_size = (nw > 0 && nh > 0).then_some((nw, nh));
        let host_size_changed = w.host_size != host_size;
        w.host_size = host_size;
        let (nw, nh) = if let Some((width, height)) = host_size {
            (
                w.render_scale.to_guest(width).max(1),
                w.render_scale.to_guest(height).max(1),
            )
        } else if free {
            w.free
        } else {
            (w.w, w.h)
        };
        if free {
            w.free = (nw, nh);
        }
        if w.exact.is_some() {
        } else if full {
            (w.x, w.y) = (first.x, first.y);
        } else {
            w.x = w.x.min(first.x + first.w - nw).max(first.x);
            w.y = w.y.min(first.y + first.h - nh).max(first.y);
        }
        if (full, max, hidden) != (w.full, w.max, w.hidden) {
            (w.full, w.max, w.hidden) = (full, max, hidden);
            raws.push(Raw::State {
                win: key,
                full,
                max,
                hidden,
            });
        }
        let other = w.exact.is_some_and(|size| size != w.area.size());
        if (nw, nh) != (w.w, w.h) || host_size_changed || other || !w.ready {
            (w.w, w.h) = (nw, nh);
            w.apply();
            if w.ready {
                raws.push(Raw::Resized { win: key });
            }
        }
        if active != w.active {
            w.active = active;
            raws.push(Raw::Active {
                win: key,
                on: active,
            });
        }
        w.ready = true;
        if !w.taken() {
            raws.push(Raw::Draw { win: key });
        }
        self.out.extend(raws);
    }

    fn rescale(&mut self, key: usize, scale: u32) {
        let Some(w) = self.win(key) else { return };
        if w.scale == scale || scale == 0 {
            return;
        }
        w.scale = scale;
        w.apply();
        let ready = w.ready;
        if ready {
            self.out.push(Raw::Scale { win: key });
            self.out.push(Raw::Draw { win: key });
        }
    }

    pub fn set_icon(&mut self, key: usize, name: &str) {
        if let (Some(desk), Some(w)) = (x11::on(), self.win(key)) {
            return desk.icon(w.area.surface);
        }
        if self.globals.icon == 0 {
            return;
        }
        let i = wl::make(
            self.globals.icon,
            xdg_toplevel_icon_manager_v1::Request::create_icon as u32,
            &xdg_toplevel_icon_v1::I as *const _ as usize,
            &[0u32.into()],
        );
        wl_req!(
            i,
            xdg_toplevel_icon_v1.set_name,
            &CString::new(name).unwrap()
        );
        let icon = self.globals.icon;
        if let Some(w) = self.win(key) {
            wl_req!(icon, xdg_toplevel_icon_manager_v1.set_icon, w.top, i);
        }
        wl::destroy(i, xdg_toplevel_icon_v1::Request::destroy as u32);
    }

    pub fn raise(&mut self, key: usize, token: &str) {
        let time = self.serial;
        if let (Some(desk), Some(w)) = (x11::on(), self.win(key)) {
            return desk.raise(w.area.surface, time);
        }
        let activation = self.globals.activation;
        if activation == 0 || token.is_empty() {
            return;
        }
        let Ok(text) = CString::new(token) else {
            return;
        };
        if let Some(w) = self.win(key) {
            wl_req!(
                activation,
                xdg_activation_v1.activate,
                &text,
                w.area.surface
            );
        }
        wl::flush();
    }

    fn update_idle(&mut self) {
        let (m, f) = (self.globals.idle, self.focus);
        for w in &mut self.wins {
            let on = w.taken() && w.key == f;
            if on && w.idle == 0 {
                w.idle = wl::make(
                    m,
                    zwp_idle_inhibit_manager_v1::Request::create_inhibitor as u32,
                    &zwp_idle_inhibitor_v1::I as *const _ as usize,
                    &[0u32.into(), w.area.surface.into()],
                );
            } else if !on && w.idle != 0 {
                wl::destroy(w.idle, 0);
                w.idle = 0;
            }
        }
    }

    pub fn take(&mut self, key: usize, owner: usize) -> Option<Arc<Area>> {
        let content = self.globals.content;
        let w = self.win(key).filter(|w| w.ready)?;
        w.owner = owner;
        let area = w.area.clone();
        if !area.taken.swap(true, AcqRel) {
            if let Some(desk) = x11::on() {
                desk.taken(area.surface);
            }
            w.content = wl::make(
                content,
                wp_content_type_manager_v1::Request::get_surface_content_type as u32,
                &wp_content_type_v1::I as *const _ as usize,
                &[0u32.into(), area.surface.into()],
            );
            wl_req!(w.content, wp_content_type_v1.set_content_type, 3u32);
            self.update_idle();
        }
        Some(area)
    }

    pub fn part(
        &mut self,
        win: usize,
        key: usize,
        at: (i32, i32, i32, i32),
        gpu: bool,
    ) -> Option<Arc<Area>> {
        let (c, sub, vp) = (
            self.globals.compositor,
            self.globals.sub,
            self.globals.viewporter,
        );
        if sub == 0 && x11::on().is_none() || at.2 <= 0 || at.3 <= 0 {
            return None;
        }
        let w = self.win(win).filter(|w| w.ready)?;
        let new = !w.parts.iter().any(|p| p.key == key);
        if let (true, Some(desk)) = (new, x11::on()) {
            let area = Area::new(desk.child(w.area.surface), w.area.mhz.load(Relaxed));
            area.taken.store(gpu, Release);
            if gpu {
                desk.taken(area.surface);
            }
            w.parts.push(Part {
                key,
                area,
                sub: 0,
                view: 0,
                at: (0, 0, 0, 0),
                buffers: vec![],
            });
        } else if new {
            let surface = wl::make(
                c,
                wl_compositor::Request::create_surface as u32,
                wl::core("wl_surface"),
                &[0u32.into()],
            );
            let s = wl::make(
                sub,
                wl_subcompositor::Request::get_subsurface as u32,
                wl::core("wl_subsurface"),
                &[0u32.into(), surface.into(), w.area.surface.into()],
            );
            wl_req!(s, wl_subsurface.set_desync);

            let r = wl::make(
                c,
                wl_compositor::Request::create_region as u32,
                wl::core("wl_region"),
                &[0u32.into()],
            );
            wl_req!(surface, wl_surface.set_input_region, r);
            wl::destroy(r, wl_region::Request::destroy as u32);
            let view = wl::make(
                vp,
                wp_viewporter::Request::get_viewport as u32,
                &wp_viewport::I as *const _ as usize,
                &[0u32.into(), surface.into()],
            );
            let area = Area::new(surface, w.area.mhz.load(Relaxed));
            area.taken.store(gpu, Release);
            w.parts.push(Part {
                key,
                area,
                sub: s,
                view,
                at: (0, 0, 0, 0),
                buffers: vec![],
            });
        }
        w.place_part(key, at);
        wl::flush();
        self.win(win)?
            .parts
            .iter()
            .find(|p| p.key == key)
            .map(|p| p.area.clone())
    }

    pub fn end_part(&mut self, win: usize, key: usize) {
        if let Some(w) = self.win(win) {
            let n = w.parts.len();
            w.parts.retain(|p| p.key != key);
            if n != w.parts.len() && !w.taken() {
                wl_req!(w.area.surface, wl_surface.commit);
            }
        }
    }

    pub fn close(&mut self, key: usize) {
        let Some(i) = self.wins.iter().position(|w| w.key == key) else {
            return;
        };
        if self.mouse.over == key {
            self.unlock();
            self.mouse.over = 0;
            self.mouse.down.clear();
        }
        let mut w = self.wins.remove(i);
        w.parts.clear();
        w.area.alive.store(false, Release);
        w.area.resizes.fetch_add(1, Release);
        if let Some(desk) = x11::on() {
            desk.hide(w.area.surface);
        }
        for p in [w.idle, w.content, w.frac, w.view, w.deco, w.top, w.xdg] {
            wl::destroy(p, 0);
        }
        if self.focus == key {
            self.focus = 0;
        }
        wl::flush();
    }
}

impl Win {
    fn new(wish: &Wish, area: Arc<Area>, output: &Output, scale: u32) -> Win {
        Win {
            key: wish.key,
            area,
            xdg: 0,
            top: 0,
            deco: 0,
            view: 0,
            frac: 0,
            idle: 0,
            content: 0,
            w: wish.w,
            h: wish.h,
            exact: None,
            host_size: None,
            render_scale: RenderScale::NATIVE,
            x: output.x + ((output.w - wish.w) / 2).max(0),
            y: output.y + ((output.h - wish.h) / 2).max(0),
            next: (0, 0, [false; 4]),
            free: (wish.w, wish.h),
            full: false,
            max: false,
            active: false,
            hidden: false,
            ready: false,
            buffers: vec![],
            on: vec![],
            scale,
            owner: 0,
            parts: vec![],
        }
    }

    pub fn taken(&self) -> bool {
        self.area.taken.load(Acquire)
    }

    pub fn place_part(&mut self, key: usize, at: (i32, i32, i32, i32)) {
        let (s, main, busy) = (self.scale, self.area.surface, self.taken());
        let Some(parts) = self.parts.iter_mut().find(|p| p.key == key) else {
            return;
        };
        let new = (pixels(at.2.max(1), s), pixels(at.3.max(1), s));
        if parts.at == at && parts.area.size() == new {
            return;
        }
        if (parts.at.0, parts.at.1) != (at.0, at.1) {
            wl_req!(
                parts.sub,
                wl_subsurface.set_position,
                self.render_scale.to_host(at.0),
                self.render_scale.to_host(at.1)
            );
            if !busy {
                wl_req!(main, wl_surface.commit);
            }
        }
        parts.at = at;
        if let Some(desk) = x11::on() {
            desk.place(parts.area.surface, (at.0, at.1), new);
        }
        let area = &parts.area;
        if area.size() != new || area.scale.load(Relaxed) != s {
            area.w.store(new.0, Release);
            area.h.store(new.1, Release);
            area.scale.store(s, Relaxed);
            area.resizes.fetch_add(1, Release);
            wl_req!(
                parts.view,
                wp_viewport.set_destination,
                self.render_scale.to_host(at.2.max(1)),
                self.render_scale.to_host(at.3.max(1))
            );
        }
    }

    fn apply(&mut self) {
        let area = &self.area;
        let near = (pixels(self.w, self.scale), pixels(self.h, self.scale));
        let (w, h) = self.exact.unwrap_or(near);
        area.w.store(w, Release);
        area.h.store(h, Release);
        area.scale.store(self.scale, Relaxed);
        area.resizes.fetch_add(1, Release);
        let (width, height) = self.host_size.unwrap_or((
            self.render_scale.to_host(self.w),
            self.render_scale.to_host(self.h),
        ));
        wl_req!(self.view, wp_viewport.set_destination, width, height);
    }

    pub fn title(&self, text: &str) {
        if let Some(desk) = x11::on() {
            return desk.title(self.area.surface, text);
        }
        wl_req!(
            self.top,
            xdg_toplevel.set_title,
            &CString::new(text.replace('\0', "")).unwrap()
        );
    }

    pub fn limits(&self, min: (i32, i32), max: (i32, i32)) {
        if let Some(desk) = x11::on() {
            return desk.limits(self.area.surface, min, max);
        }
        let scale = self.render_scale;
        wl_req!(
            self.top,
            xdg_toplevel.set_min_size,
            scale.to_host(min.0),
            scale.to_host(min.1)
        );
        wl_req!(
            self.top,
            xdg_toplevel.set_max_size,
            scale.to_host(max.0),
            scale.to_host(max.1)
        );
    }

    pub fn fullscreen(&self, on: bool) {
        if let Some(desk) = x11::on() {
            return desk.fullscreen(self.area.surface, on);
        }
        if on {
            wl_req!(self.top, xdg_toplevel.set_fullscreen, 0u32);
        } else {
            wl_req!(self.top, xdg_toplevel.unset_fullscreen);
        }
    }

    pub fn maximise(&self, on: bool) {
        if let Some(desk) = x11::on() {
            return desk.maximise(self.area.surface, on);
        }
        if on {
            wl_req!(self.top, xdg_toplevel.set_maximized);
        } else {
            wl_req!(self.top, xdg_toplevel.unset_maximized);
        }
    }

    pub fn border(&self, on: bool) {
        if let Some(desk) = x11::on() {
            return desk.border(self.area.surface, on);
        }
        wl_req!(
            self.deco,
            zxdg_toplevel_decoration_v1.set_mode,
            if on { 2u32 } else { 1 }
        );
    }

    pub fn minimise(&self) {
        if let Some(desk) = x11::on() {
            return desk.minimise(self.area.surface);
        }
        wl_req!(self.top, xdg_toplevel.set_minimized);
    }

    pub fn resize(&mut self, w: i32, h: i32) -> bool {
        if self.full || self.max {
            return false;
        }
        self.free = (w, h);
        if (w, h) == (self.w, self.h) {
            return false;
        }
        (self.w, self.h) = (w, h);
        self.host_size = None;
        if let Some(desk) = x11::on() {
            let size = (pixels(w, self.scale), pixels(h, self.scale));
            desk.resize(self.area.surface, size);
            self.exact = Some(size);
            (self.next.0, self.next.1) = (w, h);
        }
        self.apply();
        true
    }
}

fn send(
    buffers: &mut Vec<Buffer>,
    s: usize,
    shm: usize,
    key: usize,
    pic: &[u32],
    w: i32,
    h: i32,
) -> bool {
    if w <= 0 || h <= 0 {
        return true;
    }
    buffers.retain(|b| b.busy || (b.w, b.h) == (w, h));
    let i = match buffers.iter().position(|b| !b.busy) {
        Some(i) => i,
        None if buffers.len() >= 3 => return false,
        None => {
            let Some(buffer) = Buffer::new(shm, w, h, key) else {
                return true;
            };
            buffers.push(buffer);
            buffers.len() - 1
        }
    };
    let buffer = &mut buffers[i];
    buffer.fill(pic);
    if let Some(desk) = x11::on() {
        desk.show(s, buffer.id);
        super::door::shown();
        return true;
    }
    buffer.busy = true;
    wl_req!(s, wl_surface.attach, buffer.id, 0, 0);
    wl_req!(s, wl_surface.damage_buffer, 0, 0, w, h);
    wl_req!(s, wl_surface.commit);
    super::door::shown();
    true
}

impl Buffer {
    fn new(shm: usize, w: i32, h: i32, key: usize) -> Option<Buffer> {
        if let Some(desk) = x11::on() {
            return Some(Buffer {
                id: desk.new_picture(w, h),
                map: 0,
                len: 0,
                busy: false,
                w,
                h,
            });
        }
        let len = (w * h * 4) as usize;
        let (fd, map) = unsafe {
            let fd = memfd_create(c"yx".as_ptr(), 1);
            ftruncate(fd, len as i64);
            let pointer = mmap(std::ptr::null_mut(), len, PROT_RW, 1, fd, 0);
            if pointer == MAP_FAILED {
                close(fd);
                return None;
            }
            (fd, pointer as usize)
        };
        let p = wl::make(
            shm,
            wl_shm::Request::create_pool as u32,
            wl::core("wl_shm_pool"),
            &[0u32.into(), fd.into(), (len as i32).into()],
        );
        let id = wl::make(
            p,
            wl_shm_pool::Request::create_buffer as u32,
            wl::core("wl_buffer"),
            &[
                0u32.into(),
                0.into(),
                w.into(),
                h.into(),
                (w * 4).into(),
                0u32.into(),
            ],
        );
        wl::destroy(p, wl_shm_pool::Request::destroy as u32);
        unsafe {
            close(fd);
        }
        wl::listen(id, on_buffer, key);
        Some(Buffer {
            id,
            map,
            len,
            busy: false,
            w,
            h,
        })
    }

    fn fill(&mut self, pic: &[u32]) {
        if let Some(desk) = x11::on() {
            if pic.len() >= (self.w * self.h) as usize {
                desk.fill(self.id, pic, self.w, self.h);
            }
            return;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(
                pic.as_ptr(),
                self.map as *mut u32,
                pic.len().min(self.len / 4),
            );
        }
    }
}

pub struct Wish<'a> {
    pub key: usize,
    pub title: &'a str,
    pub w: i32,
    pub h: i32,
    pub min: (i32, i32),
    pub max: (i32, i32),
    pub parent: usize,
    pub full: bool,
    pub borderless: bool,
}

pub fn open(o: Wish) -> bool {
    if !start() {
        return false;
    }
    let ok = with(|ui| {
        if let Some(desk) = x11::on() {
            ui.open_on_x11(desk, &o);
            return true;
        }
        let globals = &ui.globals;
        if globals.compositor == 0 || globals.window_manager == 0 || globals.shm == 0 {
            return false;
        }
        let up = ui
            .wins
            .iter()
            .find(|w| w.key == o.parent)
            .map_or(0, |w| w.top);
        let iface = |i: &'static Iface| i as *const _ as usize;
        let key = o.key;
        let surface = wl::listen(
            wl::make(
                globals.compositor,
                wl_compositor::Request::create_surface as u32,
                wl::core("wl_surface"),
                &[0u32.into()],
            ),
            on_surface,
            key,
        );
        let xdg = wl::listen(
            wl::make(
                globals.window_manager,
                xdg_wm_base::Request::get_xdg_surface as u32,
                iface(&xdg_surface::I),
                &[0u32.into(), surface.into()],
            ),
            on_xdg,
            key,
        );
        let top = wl::listen(
            wl::make(
                xdg,
                xdg_surface::Request::get_toplevel as u32,
                iface(&xdg_toplevel::I),
                &[0u32.into()],
            ),
            on_top,
            key,
        );
        let deco = wl::make(
            globals.deco,
            zxdg_decoration_manager_v1::Request::get_toplevel_decoration as u32,
            iface(&zxdg_toplevel_decoration_v1::I),
            &[0u32.into(), top.into()],
        );
        wl_req!(
            deco,
            zxdg_toplevel_decoration_v1.set_mode,
            if o.borderless { 1u32 } else { 2 }
        );
        let view = wl::make(
            globals.viewporter,
            wp_viewporter::Request::get_viewport as u32,
            iface(&wp_viewport::I),
            &[0u32.into(), surface.into()],
        );
        let frac = wl::listen(
            wl::make(
                globals.frac,
                wp_fractional_scale_manager_v1::Request::get_fractional_scale as u32,
                iface(&wp_fractional_scale_v1::I),
                &[0u32.into(), surface.into()],
            ),
            on_frac,
            key,
        );
        wl_req!(top, xdg_toplevel.set_app_id, &CString::new("yx").unwrap());
        if up != 0 {
            wl_req!(top, xdg_toplevel.set_parent, up);
        }
        let outputs = ui.outputs.first().cloned().unwrap_or_default();
        let scale = if view == 0 {
            120
        } else {
            (outputs.factor() * 120.0).round() as u32
        };
        let render_scale = RenderScale::for_wayland(view);
        let area = Area::new(surface, outputs.mhz as u32);
        let mut w = Win::new(&o, area, &render_scale.output(outputs), scale);
        w.render_scale = render_scale;
        (w.xdg, w.top, w.deco, w.view, w.frac) = (xdg, top, deco, view, frac);
        w.title(o.title);
        w.limits(o.min, o.max);
        if o.full {
            w.fullscreen(true);
        }
        ui.wins.push(w);
        wl_req!(surface, wl_surface.commit);
        true
    });
    if !ok {
        eprintln!("yx: this desktop cannot show windows (no xdg-shell)");
        return false;
    }
    let end = now() + 2.0;
    while !with(|u| u.win(o.key).is_none_or(|w| w.ready)) && now() < end {
        wl::roundtrip();
    }
    true
}

pub fn show(key: usize, pic: &[u32], w: i32, h: i32) -> bool {
    let r = with(|ui| {
        let shm = ui.globals.shm;
        ui.win(key).is_none_or(|x| {
            x.taken() || !x.ready || send(&mut x.buffers, x.area.surface, shm, key, pic, w, h)
        })
    });
    wl::flush();
    r
}

pub fn show_part(win: usize, key: usize, pic: &[u32], w: i32, h: i32) -> bool {
    let r = with(|ui| {
        let shm = ui.globals.shm;
        ui.win(win)
            .and_then(|x| x.parts.iter_mut().find(|p| p.key == key))
            .is_none_or(|p| {
                if let Some(desk) = x11::on() {
                    desk.cut_out(p.area.surface, pic, w, h);
                }
                send(&mut p.buffers, p.area.surface, shm, win, pic, w, h)
            })
    });
    wl::flush();
    r
}

unsafe fn on_seat(_: usize, p: usize, op: u32, a: &[u64; 20]) {
    if op != wl_seat::Event::capabilities as u32 {
        return;
    }
    let caps = a[0];
    with(|ui| {
        if caps & 1 != 0 && ui.mouse.proxy == 0 {
            ui.mouse.proxy = wl::listen(
                wl::make(
                    p,
                    wl_seat::Request::get_pointer as u32,
                    wl::core("wl_pointer"),
                    &[0u32.into()],
                ),
                on_pointer,
                0,
            );
            ui.mouse.shape = wl::make(
                ui.globals.shapes,
                wp_cursor_shape_manager_v1::Request::get_pointer as u32,
                &wp_cursor_shape_device_v1::I as *const _ as usize,
                &[0u32.into(), ui.mouse.proxy.into()],
            );
        } else if caps & 1 == 0 && ui.mouse.proxy != 0 {
            ui.unlock();
            wl::destroy(ui.mouse.shape, 0);
            wl::destroy(ui.mouse.proxy, wl_pointer::Request::release as u32);
            if ui.mouse.over != 0 {
                ui.out.push(Raw::Leave {
                    win: ui.mouse.over,
                    t: now(),
                });
            }
            ui.mouse = Mouse {
                free: ui.mouse.free,
                pos: ui.mouse.pos,
                ..Default::default()
            };
        }
        if caps & 2 != 0 && ui.keyboard == 0 {
            ui.keyboard = wl::listen(
                wl::make(
                    p,
                    wl_seat::Request::get_keyboard as u32,
                    wl::core("wl_keyboard"),
                    &[0u32.into()],
                ),
                on_keyboard,
                0,
            );
        } else if caps & 2 == 0 && ui.keyboard != 0 {
            ui.leave_keyboard();
            wl::destroy(ui.keyboard, wl_keyboard::Request::release as u32);
            ui.keyboard = 0;
        }
    });
}

fn stamp(ms: u64) -> f64 {
    let n = now();
    let time = (ms as u32 as f64 + 1.0) / 1000.0;
    if time > n || n - time > 5.0 {
        n
    } else {
        time
    }
}

unsafe fn on_pointer(_: usize, _: usize, op: u32, a: &[u64; 20]) {
    use wl_pointer::Event;
    let e = |k: Event| k as u32 == op;
    let i = |k: usize| a[k] as u32 as i32;
    with(|ui| {
        if e(Event::enter) {
            ui.mouse.serial = a[0] as u32;
            let s = a[1] as usize;
            let (key, scale) = ui
                .wins
                .iter()
                .find(|w| w.area.surface == s)
                .map_or((0, RenderScale::NATIVE), |w| (w.key, w.render_scale));
            ui.enter(key, fixed(a[2]) * scale.0, fixed(a[3]) * scale.0, now());
        } else if e(Event::leave) {
            ui.leave(now());
        } else if e(Event::motion) {
            let scale = ui
                .wins
                .iter()
                .find(|w| w.key == ui.mouse.over)
                .map_or(RenderScale::NATIVE, |w| w.render_scale);
            ui.motion(fixed(a[1]) * scale.0, fixed(a[2]) * scale.0, stamp(a[0]));
        } else if e(Event::button) {
            ui.serial = a[0] as u32;
            ui.button(a[2] as u32, a[3] == 1, stamp(a[1]));
        } else if e(Event::axis) {
            ui.mouse.axis[a[1] as usize & 1] += fixed(a[2]);
        } else if e(Event::axis_source) {
            let s = a[0] as u32;
            ui.mouse.finger = s == 1 || s == 2;
            ui.mouse.wheel = s == 0 || s == 3;
        } else if e(Event::axis_stop) {
            ui.mouse.stop = true;
        } else if e(Event::axis_discrete) {
            ui.mouse.notches[a[0] as usize & 1] += i(1) * 120;
        } else if e(Event::axis_value120) {
            ui.mouse.notches[a[0] as usize & 1] += i(1);
        } else if e(Event::frame) {
            ui.scroll(now());
        }
        if ui.mouse.proxy != 0 && wl::version(ui.mouse.proxy) < 5 && e(Event::axis) {
            ui.scroll(now());
        }
    });
}

unsafe fn on_relative(_: usize, _: usize, _: u32, a: &[u64; 20]) {
    let us = a[0] << 32 | a[1] & 0xffff_ffff;
    let n = now();
    let time = us as f64 / 1e6;
    let t = if us % 1000 == 0 {
        stamp(us / 1000)
    } else if time > n || n - time > 5.0 {
        n
    } else {
        time
    };
    with(|ui| {
        if ui.mouse.locked {
            ui.relative(fixed(a[4]), fixed(a[5]), t);
        }
    })
}

unsafe fn on_lock(_: usize, _: usize, op: u32, _: &[u64; 20]) {
    with(|u| u.mouse.locked = op == zwp_locked_pointer_v1::Event::locked as u32)
}

impl Ui {
    fn seat_extras(&mut self) {
        let globals = &self.globals;
        if globals.seat == 0 {
            return;
        }
        if globals.data != 0 {
            self.clip.dev = wl::listen(
                wl::make(
                    globals.data,
                    wl_data_device_manager::Request::get_data_device as u32,
                    wl::core("wl_data_device"),
                    &[0u32.into(), globals.seat.into()],
                ),
                on_data,
                0,
            );
        }
        if globals.text != 0 {
            self.ime.proxy = wl::listen(
                wl::make(
                    globals.text,
                    zwp_text_input_manager_v3::Request::get_text_input as u32,
                    &zwp_text_input_v3::I as *const _ as usize,
                    &[0u32.into(), globals.seat.into()],
                ),
                on_ime,
                0,
            );
        }
    }

    pub fn enter(&mut self, win: usize, x: f64, y: f64, time: f64) {
        let mouse = &mut self.mouse;
        mouse.over = win;
        mouse.real = (x, y);
        mouse.shown = None;
        if mouse.free {
            mouse.pos = (x, y);
        }
        let (x, y) = mouse.pos;
        self.place();
        self.update_lock();
        self.update_cursor();
        if win != 0 {
            self.out.push(Raw::Enter { win, x, y, t: time });
        }
    }

    pub fn leave(&mut self, time: f64) {
        let win = self.mouse.over;
        self.unlock();
        self.mouse.over = 0;
        if win != 0 {
            self.out.push(Raw::Leave { win, t: time });
        }
    }

    fn place(&mut self) {
        let position = self.mouse.pos;
        if let Some(w) = self.wins.iter().find(|w| w.key == self.mouse.over) {
            self.global = (w.x as f64 + position.0, w.y as f64 + position.1);
        }
    }

    pub fn motion(&mut self, x: f64, y: f64, time: f64) {
        let mouse = &mut self.mouse;
        let d = (x - mouse.real.0, y - mouse.real.1);
        mouse.real = (x, y);
        if mouse.locked && mouse.lock != 0 {
            return;
        }
        if mouse.free {
            mouse.pos = (x, y);
            self.place();
        }
        self.moved(d, time);
    }

    pub fn relative(&mut self, dx: f64, dy: f64, t: f64) {
        self.moved((dx, dy), t);
    }

    fn moved(&mut self, d: (f64, f64), time: f64) {
        let mouse = &mut self.mouse;
        let mut d = (d.0 + mouse.rest.0, d.1 + mouse.rest.1);
        if let Some((x, y, after)) = mouse.jump {
            if time > after {
                d = (d.0 + x, d.1 + y);
                mouse.jump = None;
            }
        }
        let (dx, dy) = (d.0.trunc(), d.1.trunc());
        mouse.rest = (d.0 - dx, d.1 - dy);
        if mouse.over == 0 || !mouse.free && dx == 0.0 && dy == 0.0 {
            return;
        }
        let (x, y) = mouse.pos;
        let win = mouse.over;

        if let Some(Raw::Motion {
            win: w,
            x: ox,
            y: oy,
            dx: a,
            dy: b,
            t: ot,
        }) = self.out.last_mut()
        {
            if *w == win {
                (*ox, *oy, *ot) = (x, y, time);
                *a += dx;
                *b += dy;
                return;
            }
        }
        self.out.push(Raw::Motion {
            win,
            x,
            y,
            dx,
            dy,
            t: time,
        });
    }

    pub fn button(&mut self, code: u32, down: bool, time: f64) {
        let mouse = &mut self.mouse;
        if down {
            mouse.down.push(code);
        } else {
            mouse.down.retain(|c| *c != code);
        }
        let n = match code {
            0x110 => 0,
            0x111 => 1,
            0x112 => 2,
            0x113 | 0x116 => 3,
            0x114 | 0x115 => 4,
            c => (c as usize).wrapping_sub(0x110) & 31,
        };
        if mouse.over != 0 {
            let (x, y) = mouse.pos;
            self.out.push(Raw::Button {
                win: mouse.over,
                n,
                down,
                x,
                y,
                t: time,
            });
        }
    }

    pub fn scroll(&mut self, time: f64) {
        let mouse = &mut self.mouse;
        let (a, n, stop) = (
            std::mem::take(&mut mouse.axis),
            std::mem::take(&mut mouse.notches),
            std::mem::take(&mut mouse.stop),
        );
        let (win, (x, y)) = (mouse.over, mouse.pos);
        if win == 0 || a == [0.0; 2] && n == [0; 2] && !stop {
            return;
        }

        if mouse.finger {
            let phase = if stop {
                mouse.gliding = false;
                8
            } else if !std::mem::replace(&mut mouse.gliding, true) {
                1
            } else {
                4
            };
            self.out.push(Raw::Scroll {
                win,
                x,
                y,
                dx: 0.0 - a[1],
                dy: 0.0 - a[0],
                precise: true,
                phase,
                t: time,
            });
            return;
        }
        let l = |index: usize| {
            if n[index] != 0 {
                -n[index] as f64 / 120.0
            } else {
                0.0 - a[index] / 10.0
            }
        };
        let (dx, dy) = (l(1), l(0));
        if dx != 0.0 || dy != 0.0 {
            self.out.push(Raw::Scroll {
                win,
                x,
                y,
                dx,
                dy,
                precise: false,
                phase: 0,
                t: time,
            });
        }
    }

    pub fn wheel(&mut self, dy: i32, dx: i32) {
        self.mouse.finger = false;
        self.mouse.notches = [dy, dx];
    }

    pub fn associate(&mut self, on: bool) {
        if self.mouse.free == on {
            return;
        }
        self.mouse.free = on;
        self.mouse.rest = (0.0, 0.0);
        let had = self.mouse.lock != 0;
        if on {
            self.unlock();
            if !had {
                self.mouse.pos = self.mouse.real;
                self.place();
            }
        } else {
            self.update_lock();
        }
        wl::flush();
    }

    pub fn is_free(&self) -> bool {
        self.mouse.free
    }

    fn update_lock(&mut self) {
        let mouse = &mut self.mouse;
        if let Some(desk) = x11::on() {
            if mouse.free || mouse.lock != 0 || mouse.over == 0 || mouse.over != self.focus {
                return;
            }
            if let Some(w) = self.wins.iter().find(|w| w.key == mouse.over) {
                mouse.locked = desk.hold_mouse(w.area.surface);
                mouse.lock = mouse.locked as usize;
            }
            return;
        }
        if mouse.free
            || mouse.lock != 0
            || mouse.over == 0
            || mouse.over != self.focus
            || mouse.proxy == 0
            || self.globals.constraints == 0
            || self.globals.relative == 0
        {
            return;
        }
        let Some(w) = self.wins.iter().find(|w| w.key == mouse.over) else {
            return;
        };
        mouse.rel = wl::listen(
            wl::make(
                self.globals.relative,
                zwp_relative_pointer_manager_v1::Request::get_relative_pointer as u32,
                &zwp_relative_pointer_v1::I as *const _ as usize,
                &[0u32.into(), mouse.proxy.into()],
            ),
            on_relative,
            0,
        );
        mouse.lock = wl::listen(
            wl::make(
                self.globals.constraints,
                zwp_pointer_constraints_v1::Request::lock_pointer as u32,
                &zwp_locked_pointer_v1::I as *const _ as usize,
                &[
                    0u32.into(),
                    w.area.surface.into(),
                    mouse.proxy.into(),
                    0u32.into(),
                    2u32.into(),
                ],
            ),
            on_lock,
            0,
        );
    }

    fn unlock(&mut self) {
        let mouse = &mut self.mouse;
        if mouse.lock == 0 {
            return;
        }
        let window = self.wins.iter().find(|w| w.key == mouse.over);
        if let Some(desk) = x11::on() {
            if let Some(w) = window {
                desk.free_mouse(w.area.surface, mouse.pos);
            }
            mouse.real = mouse.pos;
            (mouse.lock, mouse.locked) = (0, false);
            return;
        }
        let scale = window.map_or(RenderScale::NATIVE, |w| w.render_scale);
        wl_req!(
            mouse.lock,
            zwp_locked_pointer_v1.set_cursor_position_hint,
            mouse.pos.0 / scale.0,
            mouse.pos.1 / scale.0
        );
        if let Some(w) = window.filter(|w| !w.taken()) {
            wl_req!(w.area.surface, wl_surface.commit);
        }
        mouse.real = mouse.pos;
        wl::destroy(mouse.lock, 0);
        wl::destroy(mouse.rel, 0);
        (mouse.lock, mouse.rel, mouse.locked) = (0, 0, false);
    }

    pub fn warp(&mut self, x: f64, y: f64) {
        let old = self.global;
        self.global = (x, y);
        let mouse = &mut self.mouse;
        let Some(w) = self.wins.iter().find(|w| w.key == mouse.over) else {
            return;
        };
        let to = (x - w.x as f64, y - w.y as f64);
        mouse.pos = to;

        let d = (x - old.0, y - old.1);
        if d != (0.0, 0.0) {
            let j = mouse.jump.unwrap_or_default();
            mouse.jump = Some((j.0 + d.0, j.1 + d.1, now()));
        }
        if let Some(desk) = x11::on() {
            if mouse.lock == 0 {
                desk.warp(w.area.surface, to);
                mouse.real = to;
            }
        } else if mouse.lock != 0 {
            wl_req!(
                mouse.lock,
                zwp_locked_pointer_v1.set_cursor_position_hint,
                to.0 / w.render_scale.0,
                to.1 / w.render_scale.0
            );
        } else if self.globals.warp != 0 {
            wl_req!(
                self.globals.warp,
                wp_pointer_warp_v1.warp_pointer,
                w.area.surface,
                mouse.proxy,
                to.0 / w.render_scale.0,
                to.1 / w.render_scale.0,
                mouse.serial
            );
            mouse.real = to;
        } else if mouse.free && d != (0.0, 0.0) {
            mouse.free = false;
            self.update_lock();
            self.mouse.free = true;
            self.unlock();
        }
        wl::flush();
    }

    pub fn mouse_down(&self) -> usize {
        self.mouse.down.iter().fold(0, |a, c| {
            a | match c {
                0x110 => 1,
                0x111 => 2,
                0x112 => 4,
                0x113 => 8,
                _ => 16,
            }
        })
    }

    pub fn mouse_in(&self, key: usize) -> Option<(f64, f64)> {
        (self.mouse.over == key).then_some(self.mouse.pos)
    }

    pub fn over(&self) -> usize {
        self.mouse.over
    }

    pub fn update_cursor(&mut self) {
        let want = if self.hides > 0 {
            Cursor::Hidden
        } else {
            self.cursor.clone()
        };
        let mouse = &mut self.mouse;
        if let Some(desk) = x11::on() {
            let window = self.wins.iter().find(|w| w.key == mouse.over);
            if let (Some(w), true) = (window, mouse.shown.as_ref() != Some(&want)) {
                desk.show_cursor(w.area.surface, &want);
                mouse.shown = Some(want);
            }
            return;
        }
        if mouse.proxy == 0 || mouse.over == 0 || mouse.shown.as_ref() == Some(&want) {
            return;
        }
        let shape = |n: u32| {
            wl_req!(
                mouse.shape,
                wp_cursor_shape_device_v1.set_shape,
                mouse.serial,
                n
            )
        };
        match &want {
            Cursor::Hidden => wl_req!(mouse.proxy, wl_pointer.set_cursor, mouse.serial, 0u32, 0, 0),
            Cursor::Arrow => shape(1),
            Cursor::Shape(n) => shape(*n),
            Cursor::Image(i) => {
                let (p, (w, h), size, hot) = &**i;
                if mouse.image == 0 {
                    mouse.image = wl::make(
                        self.globals.compositor,
                        wl_compositor::Request::create_surface as u32,
                        wl::core("wl_surface"),
                        &[0u32.into()],
                    );
                    mouse.image_view = wl::make(
                        self.globals.viewporter,
                        wp_viewporter::Request::get_viewport as u32,
                        &wp_viewport::I as *const _ as usize,
                        &[0u32.into(), mouse.image.into()],
                    );
                }
                let Some(mut buffer) = Buffer::new(self.globals.shm, *w, *h, 0) else {
                    return;
                };
                buffer.fill(p);
                wl_req!(
                    mouse.proxy,
                    wl_pointer.set_cursor,
                    mouse.serial,
                    mouse.image,
                    hot.0,
                    hot.1
                );
                wl_req!(
                    mouse.image_view,
                    wp_viewport.set_destination,
                    size.0,
                    size.1
                );
                wl_req!(mouse.image, wl_surface.attach, buffer.id, 0, 0);
                wl_req!(mouse.image, wl_surface.damage_buffer, 0, 0, *w, *h);
                wl_req!(mouse.image, wl_surface.commit);
                mouse.image_buf = Some(buffer);
            }
        }
        mouse.shown = Some(want);
        wl::flush();
    }

    pub fn start_move(&mut self, key: usize) {
        let (s, n) = (self.globals.seat, self.serial);
        if let (Some(desk), Some(w)) = (x11::on(), self.win(key)) {
            return desk.start_move(w.area.surface);
        }
        if let Some(w) = self.win(key) {
            wl_req!(w.top, xdg_toplevel.move_, s, n);
        }
        wl::flush();
    }
}

unsafe fn on_keyboard(_: usize, _: usize, op: u32, a: &[u64; 20]) {
    use wl_keyboard::Event;
    let e = |k: Event| k as u32 == op;
    let i = |k: usize| a[k] as u32;
    with(|ui| {
        if e(Event::keymap) {
            let (fd, n) = (a[1] as i32, a[2] as usize);
            if i(0) == 1 {
                ui.keys.load(fd, n);
            }
            unsafe {
                close(fd);
            }
        } else if e(Event::enter) {
            ui.serial = i(0);
            let s = a[1] as usize;
            let held: Vec<u32> = wl::array(a[2]);
            let k = ui
                .wins
                .iter()
                .find(|w| w.area.surface == s)
                .map_or(0, |w| w.key);
            ui.enter_keyboard(k, &held);
        } else if e(Event::leave) {
            ui.leave_keyboard();
        } else if e(Event::key) {
            ui.serial = i(0);
            let t = stamp(a[1]);
            ui.key(i(2), i(3) == 1, t);
        } else if e(Event::modifiers) {
            ui.modifiers(i(1), i(2), i(3), i(4));
        } else if e(Event::repeat_info) {
            ui.keys.rate = (a[0] as i32, a[1] as i32);
        }
    });
}

impl Ui {
    pub fn enter_keyboard(&mut self, k: usize, held: &[u32]) {
        self.focus = k;
        self.keys.held(held);
        self.update_lock();
        wl::flush();
        if k != 0 {
            self.out.push(Raw::Focus { win: k, on: true });
        }
        self.update_idle();
    }

    pub fn leave_keyboard(&mut self) {
        let (win, time) = (self.focus, now());
        self.focus = 0;
        self.unlock();
        wl::flush();
        let up = self.keys.release_all();
        if win != 0 {
            for (code, flag) in up {
                self.out.push(if flag {
                    Raw::Flags {
                        win,
                        code,
                        flags: self.keys.flags(),
                        t: time,
                    }
                } else {
                    Raw::Key {
                        win,
                        code,
                        down: false,
                        again: false,
                        flags: 0,
                        text: String::new(),
                        plain: String::new(),
                        t: time,
                    }
                });
            }
            self.out.push(Raw::Focus { win, on: false });
        }
        self.update_idle();
    }

    pub fn key(&mut self, code: u32, down: bool, time: f64) {
        let win = self.focus;
        let mac = keys::code(code);
        if self.keys.modifier(code, down) {
            if win != 0 && code != 58 {
                self.out.push(Raw::Flags {
                    win,
                    code: mac,
                    flags: self.keys.flags(),
                    t: time,
                });
            }
            return;
        }
        let (text, plain) = self.keys.press(code, down);
        if win != 0 {
            self.out.push(Raw::Key {
                win,
                code: mac,
                down,
                again: false,
                flags: self.keys.flags() | keys::extra(mac),
                text,
                plain,
                t: time,
            });
        }
    }

    pub fn repeat(&mut self) {
        let win = self.focus;
        if let Some((code, text, plain)) = self.keys.repeat() {
            if win != 0 {
                let mac = keys::code(code);
                self.out.push(Raw::Key {
                    win,
                    code: mac,
                    down: true,
                    again: true,
                    flags: self.keys.flags() | keys::extra(mac),
                    text,
                    plain,
                    t: now(),
                });
            }
        }
    }

    pub fn modifiers(&mut self, dep: u32, lat: u32, lock: u32, group: u32) {
        let win = self.focus;
        if self.keys.update(dep, lat, lock, group) && win != 0 {
            self.out.push(Raw::Flags {
                win,
                code: 0x39,
                flags: self.keys.flags(),
                t: now(),
            });
        }
    }

    pub fn no_layout(&mut self) {
        self.keys.load(-1, 0);
    }

    pub fn flags(&self) -> usize {
        self.keys.flags()
    }

    pub fn repeat_fd(&mut self) -> i32 {
        self.keys.timer()
    }

    pub fn is_down(&self, mac: u16) -> bool {
        self.keys.is_down(mac)
    }

    pub fn key_text(&mut self, mac: u16, shift: bool, alt: bool) -> String {
        self.keys.at_level(mac, shift, alt)
    }
}

unsafe fn on_data(_: usize, _: usize, op: u32, a: &[u64; 20]) {
    use wl_data_device::Event;
    if op == Event::data_offer as u32 {
        let o = a[0] as usize;
        wl::listen(
            o,
            |_, p, op, a| {
                if op == 0 {
                    let text = crate::util::astr(a[0] as *const u8);
                    with(|ui| {
                        if let Some(v) = ui.clip.offers.get_mut(&p) {
                            v.push(text)
                        }
                    })
                }
            },
            0,
        );
        with(|u| {
            u.clip.offers.insert(o, vec![]);
        });
    } else if op == Event::selection as u32 {
        with(|ui| {
            let clip = &mut ui.clip;
            clip.now = a[0] as usize;
            clip.count += 1;
            let now = clip.now;
            for o in clip
                .offers
                .keys()
                .copied()
                .filter(|o| *o != now)
                .collect::<Vec<_>>()
            {
                clip.offers.remove(&o);
                wl::destroy(o, wl_data_offer::Request::destroy as u32);
            }
            ui.out.push(Raw::Clipboard);
        });
    }
}

const TEXT: [&str; 5] = [
    "text/plain;charset=utf-8",
    "UTF8_STRING",
    "text/plain",
    "TEXT",
    "STRING",
];

unsafe fn on_source(_: usize, p: usize, op: u32, a: &[u64; 20]) {
    use wl_data_source::Event;
    if op == Event::send as u32 {
        let fd = a[1] as i32;
        let text = with(|u| u.clip.text.clone());
        std::thread::spawn(move || {
            use std::io::Write;
            use std::os::fd::FromRawFd;
            unsafe {
                let _ = std::fs::File::from_raw_fd(fd).write_all(text.as_bytes());
            }
        });
    } else if op == Event::cancelled as u32 {
        with(|ui| {
            if ui.clip.mine == p {
                ui.clip.mine = 0;
            }
        });
        wl::destroy(p, wl_data_source::Request::destroy as u32);
    }
}

// When host access is disabled, keep copy/paste local to this process.
static LOCAL_CLIPBOARD: Mutex<(String, usize)> = Mutex::new((String::new(), 0));

fn host_clipboard_allowed() -> bool {
    std::env::var_os("YX_ALLOW_CLIPBOARD").as_deref() != Some(std::ffi::OsStr::new("0"))
}

pub fn set_clipboard(text: String) {
    if !host_clipboard_allowed() {
        let mut local = LOCAL_CLIPBOARD.lock().unwrap();
        local.0 = text;
        local.1 = local.1.wrapping_add(1);
        return;
    }
    if !start() {
        return;
    }
    with(|ui| {
        ui.clip.text = text;
        ui.clip.count += 1;
        if let Some(desk) = x11::on() {
            ui.clip.mine = desk.offer(ui.serial);
            return;
        }
        let listen = wl::listen(
            wl::make(
                ui.globals.data,
                wl_data_device_manager::Request::create_data_source as u32,
                wl::core("wl_data_source"),
                &[0u32.into()],
            ),
            on_source,
            0,
        );
        for m in TEXT {
            wl_req!(listen, wl_data_source.offer, &CString::new(m).unwrap());
        }
        wl_req!(ui.clip.dev, wl_data_device.set_selection, listen, ui.serial);
        ui.clip.mine = listen;
    });
    wl::flush();
}

pub fn clear_local_clipboard() {
    if !host_clipboard_allowed() {
        set_clipboard(String::new());
    }
}

pub fn has_text() -> bool {
    if !host_clipboard_allowed() {
        return !LOCAL_CLIPBOARD.lock().unwrap().0.is_empty();
    }
    with(|ui| {
        ui.clip.mine != 0
            || x11::on().is_some_and(|desk| desk.has_text())
            || ui
                .clip
                .offers
                .get(&ui.clip.now)
                .is_some_and(|l| TEXT.iter().any(|t| l.iter().any(|x| x == t)))
    })
}

pub fn clipboard_count() -> usize {
    if !host_clipboard_allowed() {
        return LOCAL_CLIPBOARD.lock().unwrap().1;
    }
    with(|u| u.clip.count)
}

pub fn clipboard() -> Option<String> {
    if !host_clipboard_allowed() {
        return Some(LOCAL_CLIPBOARD.lock().unwrap().0.clone());
    }
    if !start() {
        return None;
    }
    let fd = with(|ui| {
        let clip = &ui.clip;
        if clip.mine != 0 {
            return Err(Some(clip.text.clone()));
        }
        if let Some(desk) = x11::on() {
            return Err(desk.paste(ui.serial));
        }
        let Some(offers) = clip
            .offers
            .get(&clip.now)
            .and_then(|l| TEXT.iter().find(|t| l.iter().any(|x| x == *t)))
        else {
            return Err(None);
        };
        let mut p = [0i32; 2];
        unsafe {
            pipe2(p.as_mut_ptr(), 0o2000000);
        }
        wl_req!(
            clip.now,
            wl_data_offer.receive,
            &CString::new(*offers).unwrap(),
            p[1]
        );
        wl::flush();
        unsafe {
            close(p[1]);
        }
        Ok(p[0])
    });
    let fd = match fd {
        Ok(f) => f,
        Err(t) => return t,
    };
    let mut bytes = vec![];
    let mut b = [0u8; 16384];
    loop {
        let mut p = [fd as u64 | 1 << 32];
        if unsafe { poll(p.as_mut_ptr() as usize, 1, 1000) } <= 0 {
            break;
        }
        let n = unsafe { read(fd, b.as_mut_ptr() as *mut c_void, b.len()) };
        if n <= 0 {
            break;
        }
        bytes.extend_from_slice(&b[..n as usize]);
    }
    unsafe {
        close(fd);
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

extern "C" {
    fn pipe2(p: *mut i32, f: i32) -> i32;
    pub fn poll(p: usize, n: u64, ms: i32) -> i32;
}

unsafe fn on_ime(_: usize, p: usize, op: u32, a: &[u64; 20]) {
    use zwp_text_input_v3::Event;
    let e = |k: Event| k as u32 == op;
    let s = |pointer: u64| {
        if pointer == 0 {
            String::new()
        } else {
            crate::util::astr(pointer as *const u8)
        }
    };
    with(|ui| {
        let ime = &mut ui.ime;
        if e(Event::enter) {
            ime.inside = true;
            if ime.on {
                wl_req!(p, zwp_text_input_v3.enable);
                wl_req!(p, zwp_text_input_v3.commit);
                ime.serial += 1;
            }
        } else if e(Event::leave) {
            ime.inside = false;
            wl_req!(p, zwp_text_input_v3.disable);
            wl_req!(p, zwp_text_input_v3.commit);
            ime.serial += 1;
        } else if e(Event::preedit_string) {
            ime.marked = (a[0] != 0).then(|| (s(a[0]), a[1] as i32, a[2] as i32));
        } else if e(Event::commit_string) {
            ime.commit = s(a[0]);
        } else if e(Event::delete_surrounding_text) {
            ime.del = (a[0] as u32, a[1] as u32);
        } else if e(Event::done) {
            let (marked, commit, (before, after)) = (
                ime.marked.take(),
                std::mem::take(&mut ime.commit),
                std::mem::take(&mut ime.del),
            );
            if marked.is_some() || ime.had || !commit.is_empty() || before + after > 0 {
                ime.had = marked.is_some();
                ui.out.push(Raw::Ime {
                    before,
                    after,
                    commit,
                    marked,
                });
            }
        }
    });
}

impl Ui {
    pub fn text_entry(&mut self, on: bool, at: (i32, i32, i32, i32)) {
        let scale = self
            .wins
            .iter()
            .find(|w| w.key == self.focus)
            .map_or(RenderScale::NATIVE, |w| w.render_scale);
        let ime = &mut self.ime;
        if ime.proxy == 0 || !on && !ime.on {
            return;
        }
        let new = ime.on != on;
        ime.on = on;
        if !ime.inside {
            return;
        }
        if new {
            if on {
                wl_req!(ime.proxy, zwp_text_input_v3.enable);
                wl_req!(ime.proxy, zwp_text_input_v3.set_content_type, 0u32, 0u32);
            } else {
                wl_req!(ime.proxy, zwp_text_input_v3.disable);
            }
        }
        if on {
            wl_req!(
                ime.proxy,
                zwp_text_input_v3.set_cursor_rectangle,
                scale.to_host(at.0),
                scale.to_host(at.1),
                scale.to_host(at.2),
                scale.to_host(at.3)
            );
        }
        wl_req!(ime.proxy, zwp_text_input_v3.commit);
        ime.serial += 1;
        wl::flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore]
    fn demo() {
        let mut pic = vec![];
        let draw = |pic: &mut Vec<u32>, (w, h): (u32, u32)| {
            pic.clear();
            pic.extend((0..w * h).map(|i| {
                let (x, y) = (i % w, i / w);
                if x < 4 || y < 4 || x + 4 >= w || y + 4 >= h {
                    0xffff_ffff
                } else {
                    0xff00_0000 | (x * 255 / w) << 16 | (y * 255 / h) << 8 | 0x40
                }
            }));
        };
        assert!(open(Wish {
            key: 1,
            title: "Demo ü",
            w: 800,
            h: 600,
            min: (300, 200),
            max: (0, 0),
            parent: 0,
            full: false,
            borderless: false
        }));
        let end = now()
            + std::env::var("DEMO")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(1.0);
        let mut waits = 0;
        while now() < end {
            for e in with(|u| std::mem::take(&mut u.out)) {
                let a = with(|u| u.win(1).map(|w| w.area.clone()));
                println!(
                    "{e:?} {:?}",
                    a.as_ref()
                        .map(|a| (a.size(), a.scale(), a.refresh(), a.resizes()))
                );
                match e {
                    Raw::Draw { .. } => {
                        let s = a.unwrap().size();
                        draw(&mut pic, s);
                        show(1, &pic, s.0 as i32, s.1 as i32);
                    }
                    Raw::Key {
                        code: 0x67,
                        down: true,
                        ..
                    } => with(|u| {
                        let w = u.win(1).unwrap();
                        w.fullscreen(!w.full)
                    }),
                    Raw::Key {
                        code: 0x25,
                        down: true,
                        ..
                    } => with(|u| {
                        u.associate(false);
                        u.hides = 1;
                        u.update_cursor();
                        u.warp(960.0, 540.0)
                    }),
                    Raw::Key {
                        code: 0x20,
                        down: true,
                        ..
                    } => with(|u| {
                        u.associate(true);
                        u.hides = 0;
                        u.update_cursor()
                    }),
                    Raw::Key {
                        code: 0x23,
                        down: true,
                        ..
                    } => println!("clipboard {:?}", clipboard()),
                    Raw::Key {
                        code: 0x08,
                        down: true,
                        ..
                    } => set_clipboard("own text ü".into()),
                    _ => {}
                }
            }
            if !wl::before_sleep() {
                continue;
            }
            let mut p = [
                wl::connection_fd() as u64 | 1 << 32,
                with(|u| u.repeat_fd()) as u64 | 1 << 32,
            ];
            unsafe {
                poll(
                    p.as_mut_ptr() as usize,
                    2,
                    ((end - now()).max(0.0) * 1000.0) as i32 + 1,
                );
            }
            waits += 1;
            wl::after_sleep(p[0] >> 48 != 0);
            if p[1] >> 48 != 0 {
                with(|u| u.repeat());
            }
        }
        println!("slept {waits} times");
    }
}
