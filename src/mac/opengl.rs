use crate::order::*;
use std::cell::RefCell;
use std::ffi::c_int;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use super::appkit::{self, base::Own, ui::x11};
use super::objc::{self, ivars, Id, Sel};
use super::system::uptime;
use super::{boost, metal};
use crate::gl::{self, Egl};
use crate::library::{self, c, library};
use crate::msg;
use crate::util::*;

pub fn symbol(name: &str) -> Option<usize> {
    if !name.starts_with("gl") || !name.as_bytes().get(2).is_some_and(u8::is_ascii_uppercase) {
        return None;
    }
    if name == "glCompileShader" {
        return Some(compile as *const () as usize);
    }
    if gl::known(name) {
        return Some(driver(name)).filter(|a| *a != 0);
    }

    static L: OnceLock<usize> = OnceLock::new();
    Some(library::symbol(
        *L.get_or_init(|| library("libOpenGL.so.0")),
        name,
    ))
    .filter(|a| *a != 0)
}

unsafe extern "C" fn compile(shader: u32) {
    static F: OnceLock<([usize; 4], bool)> = OnceLock::new();
    let (f, other) = F.get_or_init(|| {
        let f = [
            "glCompileShader",
            "glGetShaderiv",
            "glGetShaderSource",
            "glShaderSource",
        ]
        .map(driver);
        let v = c!(driver("glGetString"), (u32) -> *const u8, 0x1F00);
        (f, v.is_null() || !astr(v).starts_with("NVIDIA"))
    });
    let go = || c!(f[0], (u32) -> (), shader);
    go();
    if !other {
        return;
    }
    let get = |k: u32| {
        let mut v = 0i32;
        c!(f[1], (u32, u32, *mut i32) -> (), shader, k, &mut v);
        v
    };
    if get(0x8B81) != 0 {
        return;
    }
    let mut old = vec![0u8; get(0x8B88).max(1) as usize];
    c!(
        f[2],
        (u32, i32, usize, *mut u8) -> (),
        shader,
        old.len() as i32,
        0,
        old.as_mut_ptr()
    );
    old.pop();
    let set = |bytes: &[u8]| {
        c!(
            f[3],
            (u32, i32, *const *const u8, *const i32) -> (),
            shader,
            1,
            &bytes.as_ptr(),
            &(bytes.len() as i32)
        )
    };
    let Some(at) = old
        .windows(8)
        .position(|w| w == b"#version")
        .and_then(|v| Some(v + old[v..].iter().position(|c| *c == b'\n')? + 1))
    else {
        return;
    };
    let new = [
        &old[..at],
        b"#extension GL_ARB_gpu_shader5 : enable\n#line 2\n",
        &old[at..],
    ]
    .concat();
    set(&new);
    go();
    let good = get(0x8B81) != 0;
    if !good {
        set(&old);
        go();
    }
}

fn driver(name: &str) -> usize {
    static L: OnceLock<usize> = OnceLock::new();
    let symbol = library::symbol(*L.get_or_init(|| library("libOpenGL.so.0")), name);
    if symbol != 0 {
        symbol
    } else {
        unsafe { gl::egl_symbol(name) }
    }
}

struct Screen {
    egl: Egl,
    window: bool,
    no_config: bool,
    opaque: bool,
    bind_api: usize,
    current_context: usize,
    current_surface: usize,
    make: usize,
    swap: usize,
    set_swap_interval: usize,
}

fn screen() -> Option<&'static Screen> {
    static S: OnceLock<Option<Screen>> = OnceLock::new();
    S.get_or_init(|| unsafe {
        if std::env::var_os("__GL_IGNORE_GLSL_EXT_REQS").is_none() {
            std::env::set_var("__GL_IGNORE_GLSL_EXT_REQS", "1");
        }
        let desktop = connection();
        let on = if let Some(desk) = x11::on() {
            Egl::start(gl::ON_X11, desktop).map(|mut egl| {
                egl.visual = Some(desk.visual_number());
                egl
            })
        } else if desktop != 0 {
            Egl::start(gl::ON_WAYLAND, desktop)
        } else {
            None
        };
        let window = on.is_some();
        let Some(egl) = on.or_else(|| gl::egl().cloned()) else {
            eprintln!("yx: no graphics driver with OpenGL found");
            return None;
        };
        let x = astr(c!(
            egl.function("eglQueryString"),
            (usize, i32) -> *const u8,
            egl.dpy,
            0x3055
        ));
        let has = |n: &str| x.split(' ').any(|k| k == n);
        Some(Screen {
            window,
            no_config: has("EGL_KHR_no_config_context"),
            opaque: has("EGL_EXT_present_opaque"),
            bind_api: egl.function("eglBindAPI"),
            current_context: egl.function("eglGetCurrentContext"),
            current_surface: egl.function("eglGetCurrentSurface"),
            make: egl.function("eglMakeCurrent"),
            swap: egl.function("eglSwapBuffers"),
            set_swap_interval: egl.function("eglSwapInterval"),
            egl: egl,
        })
    })
    .as_ref()
}

fn connection() -> usize {
    let there = ["WAYLAND_DISPLAY", "DISPLAY"]
        .iter()
        .any(|name| std::env::var_os(name).is_some());
    if !there || !appkit::ui::start() {
        return 0;
    }
    appkit::ui::display().unwrap_or(0)
}

#[derive(Clone, Default)]
pub struct Format {
    attributes: Vec<(i32, i32)>,
    config: usize,
}

impl Format {
    const VALUED: [i32; 12] = [7, 8, 11, 12, 13, 14, 55, 56, 70, 84, 99, 128];

    unsafe fn read(mut p: *const i32) -> Option<Format> {
        let mut a = vec![];
        while !p.is_null() && *p != 0 {
            let k = *p;
            p = p.add(1);
            if Self::VALUED.contains(&k) {
                a.push((k, *p));
                p = p.add(1);
            } else {
                a.push((k, 1));
            }
        }
        let mut format = Format {
            attributes: a,
            config: 0,
        };
        if !matches!(format.version(), 0x1000 | 0x3200 | 0x4100) {
            return None;
        }
        let s = screen()?;
        let number = if format.get(55) != 0 {
            format.get(56)
        } else {
            0
        };
        format.config = s.egl.choose(&[
            0x3033,
            if s.window { 4 } else { 1 },
            0x3040,
            8,
            0x3024,
            8,
            0x3023,
            8,
            0x3022,
            8,
            0x3021,
            format.get(11),
            0x3025,
            format.get(12),
            0x3026,
            format.get(13),
            0x3032,
            (number > 0) as i32,
            0x3031,
            number,
            0x3038,
        ])?;
        Some(format)
    }

    fn get(&self, k: i32) -> i32 {
        self.attributes.iter().find(|x| x.0 == k).map_or(0, |x| x.1)
    }

    fn version(&self) -> i32 {
        match self.get(99) {
            0 => 0x1000,
            v => v,
        }
    }

    unsafe fn describe(&self, k: i32) -> i32 {
        let real = |number: i32| {
            let mut value = 0;
            if let Some(s) = screen() {
                c!(
                    s.egl.function("eglGetConfigAttrib"),
                    (usize, usize, i32, *mut i32) -> u32,
                    s.egl.dpy,
                    self.config,
                    number,
                    &mut value
                );
            }
            value
        };
        match k {
            8 => real(0x3024) + real(0x3023) + real(0x3022),
            11 => real(0x3021),
            12 => real(0x3025),
            13 => real(0x3026),
            55 => (real(0x3031) > 0) as i32,
            56 => real(0x3031),
            99 => self.version(),
            5 | 72 | 73 | 83 | 128 => 1,
            84 => !0,
            _ => self.get(k),
        }
    }
}

#[derive(Default)]
struct Drawable {
    surface: usize,
    native: usize,
    w: i32,
    h: i32,
    opaque: bool,
    pace: Option<Pace>,
    on: Option<appkit::Surface>,
}

type Shared = Arc<Mutex<Drawable>>;

fn hold_back_what_nobody_needs() {
    static DUE: Mutex<f64> = Mutex::new(0.0);
    let Some(enough) = boost::enough_pictures() else {
        return;
    };
    let time = appkit::ui::now();
    let at = {
        let mut due = DUE.lock().unwrap();
        let at = due.max(time);
        *due = at + 1.0 / enough;
        at
    };
    std::thread::sleep(std::time::Duration::from_secs_f64((at - time).min(0.1)));
}

static DRAWABLES: Mutex<Vec<(Id, Weak<Mutex<Drawable>>)>> = Mutex::new(Vec::new());

fn drawable(view: Id) -> Shared {
    let mut drawables = DRAWABLES.lock().unwrap();
    drawables.retain(|x| x.1.strong_count() > 0);
    if let Some(d) = drawables
        .iter()
        .find(|x| x.0 == view)
        .and_then(|x| x.1.upgrade())
    {
        return d;
    }
    let d = Shared::default();
    drawables.push((view, Arc::downgrade(&d)));
    d
}

fn wayland_function(name: &str) -> usize {
    static CLIENT: OnceLock<usize> = OnceLock::new();
    static EGL: OnceLock<usize> = OnceLock::new();
    let symbol = library::symbol(
        *CLIENT.get_or_init(|| library("libwayland-client.so.0")),
        name,
    );
    if symbol != 0 {
        symbol
    } else {
        library::symbol(*EGL.get_or_init(|| library("libwayland-egl.so.1")), name)
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

unsafe fn size_of(view: Id) -> (i32, i32) {
    if !objc::responds(view, "bounds") {
        return (1, 1);
    }
    let rect = msg!(view, "bounds", () -> Rect);
    let object = if objc::responds(view, "layer") {
        msg!(view, "layer", () -> Id)
    } else {
        0
    };
    let s = if objc::responds(object, "contentsScale") {
        msg!(object, "contentsScale", () -> f64)
    } else {
        1.0
    };
    ((rect.w * s).max(1.0) as i32, (rect.h * s).max(1.0) as i32)
}

unsafe fn size_to_draw(view: Id, on_the_screen: (u32, u32)) -> (i32, i32) {
    let smaller = appkit::screen::render_percent() < 100;
    if smaller && x11::on().is_none() {
        return appkit::view::drawn_size(view);
    }
    if smaller {
        appkit::screen::change_render_percent(100);
    }
    let (wide, high) = on_the_screen;
    (wide.max(1) as i32, high.max(1) as i32)
}

unsafe fn destroy_native(native: usize) {
    if x11::on().is_none() {
        c!(wayland_function("wl_egl_window_destroy"), (usize) -> (), native);
    }
}

impl Drawable {
    unsafe fn fit(&mut self, view: Id, format: &Format, opaque: bool) -> bool {
        let Some(s) = screen() else { return false };

        if self.on.as_ref().is_some_and(|o| !o.alive()) {
            self.clear();
        }
        if s.window && self.on.is_none() {
            self.on = appkit::surface(view);
        }
        if let Some(surface) = &self.on {
            let (w, h) = size_to_draw(view, surface.size());
            if self.native != 0 && self.opaque == opaque {
                if (w, h) != (self.w, self.h) && x11::on().is_some() {
                    (self.w, self.h) = (w, h);
                } else if (w, h) != (self.w, self.h) {
                    c!(
                        wayland_function("wl_egl_window_resize"),
                        (usize, i32, i32, i32, i32) -> (),
                        self.native,
                        w,
                        h,
                        0,
                        0
                    );
                    (self.w, self.h) = (w, h);
                }
                return false;
            }
            let on = self.on.take();
            self.clear();
            let n = on.as_ref().unwrap();
            let native = if x11::on().is_some() {
                &raw const n.surface as usize
            } else {
                c!(
                    wayland_function("wl_egl_window_create"),
                    (usize, i32, i32) -> usize,
                    n.surface,
                    w,
                    h
                )
            };
            let a = [0x31DF, 1, 0x3038];
            let a = if s.opaque && opaque {
                a.as_ptr()
            } else {
                std::ptr::null()
            };
            let e = c!(
                gl::egl_symbol("eglCreatePlatformWindowSurfaceEXT"),
                (usize, usize, usize, *const i32) -> usize,
                s.egl.dpy,
                format.config,
                native,
                a
            );
            if e == 0 {
                eprintln!(
                    "yx: OpenGL cannot draw on this window (error {:#x})",
                    egl_error(s)
                );
                destroy_native(native);
                return false;
            }
            let pace = Pace::new(n.surface);
            *self = Drawable {
                surface: e,
                native,
                w,
                h,
                opaque,
                pace,
                on,
            };
            return true;
        }
        if self.native != 0 || s.window {
            return false;
        }
        let (w, h) = size_of(view);
        if self.surface != 0 && (w, h) == (self.w, self.h) {
            return false;
        }
        let n = c!(
            s.egl.function("eglCreatePbufferSurface"),
            (usize, usize, *const i32) -> usize,
            s.egl.dpy,
            format.config,
            [0x3057, w, 0x3056, h, 0x3038].as_ptr()
        );
        self.clear();
        (self.surface, self.w, self.h) = (n, w, h);
        true
    }

    unsafe fn let_go(&self, s: &Screen) {
        const DRAWN_ON: i32 = 0x3059;
        if c!(s.current_surface, (i32) -> usize, DRAWN_ON) == self.surface {
            let context = c!(s.current_context, () -> usize,);
            c!(
                s.make,
                (usize, usize, usize, usize) -> u32,
                s.egl.dpy,
                0,
                0,
                context
            );
        }
    }

    unsafe fn clear(&mut self) {
        let Some(s) = screen() else { return };
        self.pace = None;
        if self.surface != 0 {
            self.let_go(s);
            c!(
                s.egl.function("eglDestroySurface"),
                (usize, usize) -> u32,
                s.egl.dpy,
                self.surface
            );
        }
        if self.native != 0 {
            destroy_native(self.native);
        }
        (self.surface, self.native) = (0, 0);
        self.on = None;
    }
}

impl Drop for Drawable {
    fn drop(&mut self) {
        unsafe {
            self.clear();
        }
    }
}

struct Pace {
    display: usize,
    socket: i32,
    queue: usize,
    proxy: usize,
    due: Box<AtomicUsize>,
}

impl Pace {
    unsafe fn new(surface: usize) -> Option<Pace> {
        if x11::on().is_some() {
            return None;
        }
        let display = connection();
        if display == 0 {
            return None;
        }
        let socket = c!(wayland_function("wl_display_get_fd"), (usize) -> i32, display);
        if socket < 0 {
            return None;
        }
        let queue = c!(wayland_function("wl_display_create_queue"), (usize) -> usize, display);
        if queue == 0 {
            return None;
        }
        let proxy = c!(wayland_function("wl_proxy_create_wrapper"), (usize) -> usize, surface);
        if proxy == 0 {
            c!(wayland_function("wl_event_queue_destroy"), (usize) -> (), queue);
            return None;
        }
        c!(wayland_function("wl_proxy_set_queue"), (usize, usize) -> (), proxy, queue);
        Some(Pace {
            display,
            socket,
            queue,
            proxy,
            due: Default::default(),
        })
    }

    unsafe fn wait(&self) {
        extern "C" {
            fn poll(p: *mut [i32; 2], n: usize, ms: i32) -> i32;
        }

        if self.due.load(Relaxed) == 0 {
            return;
        }
        static F: OnceLock<[usize; 5]> = OnceLock::new();
        let [pending, prepare, flush, read, cancel] = *F.get_or_init(|| {
            [
                "wl_display_dispatch_queue_pending",
                "wl_display_prepare_read_queue",
                "wl_display_flush",
                "wl_display_read_events",
                "wl_display_cancel_read",
            ]
            .map(wayland_function)
        });
        let d = self.display;
        let end = uptime() + 100_000_000;
        let handle = || c!(pending, (usize, usize) -> i32, d, self.queue) >= 0;
        handle();
        while self.due.load(Relaxed) != 0 {
            if c!(prepare, (usize, usize) -> i32, d, self.queue) != 0 {
                if !handle() {
                    break;
                }
                continue;
            }
            c!(flush, (usize) -> i32, d);
            let left = end.saturating_sub(uptime()).div_ceil(1_000_000) as i32;
            let mut p = [self.socket, 1];
            if left == 0 || poll(&mut p, 1, left) <= 0 {
                c!(cancel, (usize) -> (), d);
                break;
            }
            if c!(read, (usize) -> i32, d) < 0 || !handle() {
                break;
            }
        }
    }

    unsafe fn ask(&self) {
        if self.due.load(Relaxed) != 0 {
            return;
        }

        unsafe extern "C" fn done(due: *const AtomicUsize, cb: usize, _: u32) {
            (*due).store(0, Relaxed);
            static DESTROY: OnceLock<usize> = OnceLock::new();
            let destroy = *DESTROY.get_or_init(|| wayland_function("wl_proxy_destroy"));
            c!(destroy, (usize) -> (), cb);
        }

        static F: OnceLock<[usize; 4]> = OnceLock::new();
        let [marshal, kind, listen, _] = F.get_or_init(|| {
            [
                wayland_function("wl_proxy_marshal_flags"),
                wayland_function("wl_callback_interface"),
                wayland_function("wl_proxy_add_listener"),
                done as *const () as usize,
            ]
        });
        let cb = std::mem::transmute::<
            usize,
            unsafe extern "C" fn(usize, u32, usize, u32, u32, ...) -> usize,
        >(*marshal)(self.proxy, 3, *kind, 1, 0, 0usize);
        if cb == 0 {
            return;
        }
        self.due.store(cb, Relaxed);
        c!(
            *listen,
            (usize, *const usize, *const AtomicUsize) -> i32,
            cb,
            &F.get().unwrap()[3],
            &*self.due
        );
    }
}

impl Drop for Pace {
    fn drop(&mut self) {
        unsafe {
            let due = self.due.load(Relaxed);
            if due != 0 {
                c!(wayland_function("wl_proxy_destroy"), (usize) -> (), due);
            }
            c!(wayland_function("wl_proxy_wrapper_destroy"), (usize) -> (), self.proxy);
            c!(wayland_function("wl_event_queue_destroy"), (usize) -> (), self.queue);
        }
    }
}

unsafe fn egl_error(s: &Screen) -> i32 {
    std::mem::transmute::<usize, extern "C" fn() -> i32>(s.egl.function("eglGetError"))()
}

fn sync_interval(requested: i32) -> i32 {
    static FORCE: std::sync::OnceLock<Option<i32>> = std::sync::OnceLock::new();
    FORCE
        .get_or_init(|| match std::env::var("YX_SYNC").as_deref() {
            Ok("off") => Some(0),
            Ok("on") => Some(1),
            _ => None,
        })
        .unwrap_or(requested)
}

pub struct Ctx {
    egl: usize,
    format: Format,
    target: Mutex<Option<Shared>>,
    view: Box<AtomicUsize>,
    interval: AtomicI32,
    applied_interval: AtomicI32,
    opaque: AtomicBool,
    moved: AtomicBool,
    bare: AtomicBool,
    lock: Box<[u64; 8]>,
}

thread_local! {
    static CURRENT: RefCell<(Option<Arc<Ctx>>, Own)> = RefCell::default();
}

fn current() -> *const Ctx {
    CURRENT
        .try_with(|c| c.borrow().0.as_ref().map_or(std::ptr::null(), Arc::as_ptr))
        .unwrap_or(std::ptr::null())
}

impl Ctx {
    unsafe fn new(format: &Format, share: Option<&Ctx>) -> Option<Arc<Ctx>> {
        let s = screen()?;
        let version = format.version();
        if version == 0x1000 && share.is_some_and(|s| s.format.version() != version) {
            return None;
        }
        let a: &[i32] = match version {
            0x1000 => &[0x3098, 2, 0x30FB, 1, 0x3038],
            _ => &[0x3098, 4, 0x30FB, 1, 0x30FD, 1, 0x31B1, 1, 0x3038],
        };
        c!(s.bind_api, (u32) -> u32, 0x30A2);
        let egl = c!(
            s.egl.function("eglCreateContext"),
            (usize, usize, usize, *const i32) -> usize,
            s.egl.dpy,
            if s.no_config { 0 } else { format.config },
            share.map_or(0, |s| s.egl),
            a.as_ptr()
        );
        if egl == 0 {
            eprintln!(
                "yx: the driver gave no OpenGL context (error {:#x})",
                egl_error(s)
            );
            return None;
        }
        let mut lock = Box::new([0u64; 8]);
        let a = [0u32, 2, 0, 0];
        super::system::pthread_mutex_init(lock.as_mut_ptr() as usize, a.as_ptr() as usize);
        Some(Arc::new(Ctx {
            egl,
            format: format.clone(),
            target: Mutex::new(None),
            view: Default::default(),
            interval: sync_interval(0).into(),
            applied_interval: (-1).into(),
            opaque: true.into(),
            moved: false.into(),
            bare: true.into(),
            lock,
        }))
    }

    fn view(&self) -> Id {
        unsafe { objc::objc_loadWeak(&*self.view as *const _ as usize) }
    }

    fn is_current(&self) -> bool {
        std::ptr::eq(current(), self)
    }

    unsafe fn set_view(&self, view: Id) {
        objc::objc_storeWeak(&*self.view as *const _ as usize, view);
        *self.target.lock().unwrap() = (view != 0).then(|| drawable(view));
        if self.is_current() {
            self.bind();
        } else {
            self.moved.store(true, Relaxed);
        }
    }

    unsafe fn bind(&self) -> bool {
        let Some(s) = screen() else { return false };
        let target = self.target.lock().unwrap().clone();
        let held = Own::default();
        if target.is_some() {
            held.adopt(objc::objc_loadWeakRetained(
                &*self.view as *const _ as usize,
            ));
        }
        let view = held.get();
        self.moved.store(false, Relaxed);
        let (n, w, h, window) = match &target {
            Some(drawable) if view != 0 => {
                let mut d = drawable.lock().unwrap();
                d.fit(view, &self.format, self.opaque.load(Relaxed));
                (d.surface, d.w, d.h, d.native != 0)
            }
            _ => (0, 0, 0, false),
        };
        let make = |n: usize| {
            c!(
                s.make,
                (usize, usize, usize, usize) -> u32,
                s.egl.dpy,
                n,
                n,
                self.egl
            ) != 0
        };
        const DRAW_SURFACE: i32 = 0x3059;
        const READ_SURFACE: i32 = 0x305A;
        let already_bound = c!(s.current_context, () -> usize,) == self.egl
            && c!(s.current_surface, (i32) -> usize, DRAW_SURFACE) == n
            && c!(s.current_surface, (i32) -> usize, READ_SURFACE) == n;
        let mut on = n != 0;
        if !already_bound {
            c!(s.bind_api, (u32) -> u32, 0x30A2);
            on = n != 0 && make(n);
            if n != 0 && !on {
                eprintln!(
                    "yx: OpenGL does not reach the window (error {:#x})",
                    egl_error(s)
                );
            }
            if !on && !make(0) {
                eprintln!(
                    "yx: the OpenGL context cannot be used in this thread (error {:#x})",
                    egl_error(s)
                );
                return false;
            }
        }
        if on {
            let interval = (x11::on().is_some() && self.interval.load(Relaxed) > 0) as i32;
            if !already_bound || self.applied_interval.load(Relaxed) != interval {
                let applied = c!(s.set_swap_interval, (usize, i32) -> u32, s.egl.dpy, interval);
                self.applied_interval
                    .store(if applied != 0 { interval } else { -1 }, Relaxed);
            }
        }

        if on && self.bare.load(Relaxed) && self.bare.swap(false, Relaxed) {
            let f = |n: &str| symbol(n).unwrap_or(0);
            let mut list = [0i32; 4];
            c!(
                f("glGetIntegerv"),
                (u32, *mut i32) -> (),
                0x0C01,
                list.as_mut_ptr()
            );
            let mut b = 0i32;
            c!(f("glGetIntegerv"), (u32, *mut i32) -> (), 0x8CA6, &mut b);
            if (list[0] == 0 || list[0] == 0x404 && window) && b == 0 {
                c!(f("glDrawBuffer"), (u32) -> (), 0x405);
                c!(f("glReadBuffer"), (u32) -> (), 0x405);
            }
            c!(
                f("glGetIntegerv"),
                (u32, *mut i32) -> (),
                0x0BA2,
                list.as_mut_ptr()
            );
            if list[2] == 0 {
                for n in ["glViewport", "glScissor"] {
                    c!(f(n), (i32, i32, i32, i32) -> (), 0, 0, w, h);
                }
            }
        }
        true
    }

    unsafe fn flush(&self) {
        let target = self.target.lock().unwrap().clone();
        let ours = self.is_current();
        if let (Some(drawable), Some(s), true) = (&target, screen(), ours) {
            let d = drawable.lock().unwrap();
            if d.native != 0 {
                if let (Some(p), true) = (&d.pace, self.interval.load(Relaxed) > 0) {
                    p.wait();
                    p.ask();
                }
                hold_back_what_nobody_needs();
                let shown = c!(s.swap, (usize, usize) -> u32, s.egl.dpy, d.surface) != 0;
                if shown && d.on.is_some() {
                    crate::mac::appkit::door::shown();
                    metal::drawn_size(d.w.max(0) as u32, d.h.max(0) as u32);
                    metal::picture_through_opengl(appkit::ui::now());
                }
                drop(d);
                if !shown {
                    self.start_over(s, drawable);
                } else if self.moved.load(Relaxed) {
                    self.bind();
                }
                return;
            }
        }

        static F: OnceLock<usize> = OnceLock::new();
        std::mem::transmute::<usize, extern "C" fn()>(
            *F.get_or_init(|| symbol("glFlush").unwrap_or(0)),
        )();

        if ours
            && target.is_some()
            && (self.moved.load(Relaxed) || screen().is_some_and(|s| s.window))
        {
            self.bind();
        }
    }

    unsafe fn start_over(&self, s: &Screen, drawable: &Shared) {
        const BAD_NATIVE_WINDOW: i32 = 0x300b;
        const BAD_SURFACE: i32 = 0x300d;
        let error = egl_error(s);
        eprintln!("yx: showing the picture failed (error {error:#x})");
        if matches!(error, BAD_NATIVE_WINDOW | BAD_SURFACE) {
            drawable.lock().unwrap().clear();
            self.bind();
        }
    }

    unsafe fn update(&self) {
        if self.is_current() {
            self.bind();
        } else {
            self.moved.store(true, Relaxed);
        }
    }

    fn set(&self, k: i32, value: i32) -> i32 {
        match k {
            222 => {
                self.interval.store(sync_interval(value), Relaxed);
                if x11::on().is_some() {
                    unsafe {
                        self.update();
                    }
                }
            }
            236 => {
                self.opaque.store(value != 0, Relaxed);
                unsafe {
                    self.update();
                }
            }
            _ => {}
        }
        0
    }

    fn get(&self, k: i32) -> i32 {
        match k {
            222 => self.interval.load(Relaxed),
            236 => self.opaque.load(Relaxed) as i32,
            309 => RENDERER,
            310 | 311 => 1,
            314 => self.target.lock().unwrap().is_some() as i32,
            _ => 0,
        }
    }

    fn lock_at(&self) -> usize {
        self.lock.as_ptr() as usize
    }
}

const RENDERER: i32 = 0x0002_2A00;

impl Drop for Ctx {
    fn drop(&mut self) {
        unsafe {
            objc::objc_storeWeak(&*self.view as *const _ as usize, 0);
            if let Some(s) = screen() {
                c!(
                    s.egl.function("eglDestroyContext"),
                    (usize, usize) -> u32,
                    s.egl.dpy,
                    self.egl
                );
            }
        }
    }
}

unsafe fn make_current(x: Option<Arc<Ctx>>, object: Id) -> bool {
    let Ok(empty) = CURRENT.try_with(|c| c.borrow().0.is_none()) else {
        return x.is_none();
    };
    if x.is_none() && empty {
        return true;
    }
    let ok = match &x {
        Some(x) => x.bind(),
        None => screen().is_some_and(|screen| {
            c!(
                screen.make,
                (usize, usize, usize, usize) -> u32,
                screen.egl.dpy,
                0,
                0,
                0
            ) != 0
        }),
    };
    if !ok {
        return false;
    }
    if let Some(ctx) = &x {
        let unchanged = CURRENT.with_borrow(|current| {
            current.1.get() == object && current.0.as_ref().is_some_and(|c| Arc::ptr_eq(c, ctx))
        });
        if unchanged {
            return true;
        }
    }
    let next = (x, Own::new(object));
    drop(CURRENT.replace(next));
    true
}

unsafe fn arc<T>(p: *const T) -> Option<Arc<T>> {
    if p.is_null() {
        return None;
    }
    Arc::increment_strong_count(p);
    Some(Arc::from_raw(p))
}

const BAD_FORMAT: c_int = 10002;
const BAD_CONTEXT: c_int = 10004;

crate::apis_c! {
    fn CGLGetCurrentContext() -> *const Ctx {
        current()
    }

    fn CGLSetCurrentContext(x: *const Ctx) -> c_int {
        if make_current(arc(x), 0) {
            0
        } else {
            BAD_CONTEXT
        }
    }

    fn CGLChoosePixelFormat(a: *const i32, out: *mut *const Format, n: *mut i32) -> c_int {
        let format = Format::read(a);
        if !n.is_null() {
            *n = format.is_some() as i32;
        }
        match format {
            Some(f) => {
                *out = Arc::into_raw(Arc::new(f));
                0
            }
            None => {
                *out = std::ptr::null();
                BAD_FORMAT
            }
        }
    }

    fn CGLDescribePixelFormat(f: *const Format, screen: i32, k: i32, v: *mut i32) -> c_int {
        match arc(f) {
            Some(arc) => {
                *v = arc.describe(k);
                0
            }
            None => BAD_FORMAT,
        }
    }

    fn CGLRetainPixelFormat(f: *const Format) -> *const Format {
        if !f.is_null() {
            Arc::increment_strong_count(f);
        }
        f
    }

    fn CGLReleasePixelFormat(f: *const Format) {
        if !f.is_null() {
            Arc::decrement_strong_count(f);
        }
    }

    fn CGLDestroyPixelFormat(f: *const Format) -> c_int {
        CGLReleasePixelFormat(f);
        0
    }

    fn CGLCreateContext(f: *const Format, share: *const Ctx, out: *mut *const Ctx) -> c_int {
        let Some(format) = arc(f) else { return BAD_FORMAT };
        match Ctx::new(&format, share.as_ref()) {
            Some(x) => {
                *out = Arc::into_raw(x);
                0
            }
            None => {
                *out = std::ptr::null();
                BAD_CONTEXT
            }
        }
    }

    fn CGLRetainContext(x: *const Ctx) -> *const Ctx {
        if !x.is_null() {
            Arc::increment_strong_count(x);
        }
        x
    }

    fn CGLReleaseContext(x: *const Ctx) {
        if !x.is_null() {
            Arc::decrement_strong_count(x);
        }
    }

    fn CGLDestroyContext(x: *const Ctx) -> c_int {
        CGLReleaseContext(x);
        0
    }

    fn CGLFlushDrawable(x: *const Ctx) -> c_int {
        match arc(x) {
            Some(x) => {
                x.flush();
                0
            }
            None => BAD_CONTEXT,
        }
    }

    fn CGLSetParameter(x: *const Ctx, k: i32, v: *const i32) -> c_int {
        match arc(x) {
            Some(x) => x.set(k, *v),
            None => BAD_CONTEXT,
        }
    }

    fn CGLGetParameter(x: *const Ctx, k: i32, v: *mut i32) -> c_int {
        match x.as_ref() {
            Some(x) => {
                *v = x.get(k);
                0
            }
            None => BAD_CONTEXT,
        }
    }

    fn CGLLockContext(x: *const Ctx) -> c_int {
        match x.as_ref() {
            Some(x) => {
                super::system::pthread_mutex_lock(x.lock_at());
                0
            }
            None => BAD_CONTEXT,
        }
    }

    fn CGLUnlockContext(x: *const Ctx) -> c_int {
        match x.as_ref() {
            Some(x) => {
                super::system::pthread_mutex_unlock(x.lock_at());
                0
            }
            None => BAD_CONTEXT,
        }
    }

    fn CGLErrorString(e: c_int) -> *const std::ffi::c_char {
        match e {
            0 => c"no error",
            10000 => c"invalid pixel format attribute",
            BAD_FORMAT => c"invalid pixel format",
            BAD_CONTEXT => c"invalid context",
            _ => c"error",
        }
        .as_ptr()
    }

    fn CGLGetVersion(major: *mut c_int, minor: *mut c_int) {
        *major = 1;
        *minor = 4;
    }
}

#[derive(Default)]
struct FormatObject(OnceLock<Arc<Format>>);

#[derive(Default)]
struct ContextObject(OnceLock<Arc<Ctx>>, AtomicUsize);

impl Drop for ContextObject {
    fn drop(&mut self) {
        unsafe {
            objc::objc_release(self.1.load(Relaxed));
        }
    }
}

unsafe fn ctx(o: Id) -> Option<&'static Arc<Ctx>> {
    ivars::<ContextObject>(o).0.get()
}

crate::classes! {
    class NSOpenGLPixelFormat: NSObject [FormatObject] {
        - "initWithAttributes:" "@@:^I"
        fn(me: Id, s: Sel, a: *const i32) -> Id {
            match Format::read(a) {
                Some(format) => {
                    ivars::<FormatObject>(me).0.set(Arc::new(format)).ok();
                    me
                }
                None => {
                    objc::objc_release(me);
                    0
                }
            }
        }

        - "initWithCGLPixelFormatObj:" "@@:^v"
        fn(me: Id, s: Sel, f: *const Format) -> Id {
            match arc(f) {
                Some(arc) => {
                    ivars::<FormatObject>(me).0.set(arc).ok();
                    me
                }
                None => {
                    objc::objc_release(me);
                    0
                }
            }
        }

        - "getValues:forAttribute:forVirtualScreen:" "v@:^iIi"
        fn(me: Id, s: Sel, v: *mut i32, k: i32, n: i32) {
            *v = ivars::<FormatObject>(me).0.get().map_or(0, |f| f.describe(k));
        }

        - "numberOfVirtualScreens" "i@:"
        fn(me: Id, s: Sel) -> i32 {
            1
        }

        - "CGLPixelFormatObj" "^v@:"
        fn(me: Id, s: Sel) -> *const Format {
            ivars::<FormatObject>(me)
                .0
                .get()
                .map_or(std::ptr::null(), Arc::as_ptr)
        }
    }

    class NSOpenGLContext: NSObject [ContextObject] {
        + "currentContext" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let o = CURRENT.try_with(|c| c.borrow().1.get()).unwrap_or(0);
            objc::objc_autorelease(objc::objc_retain(o))
        }

        + "clearCurrentContext" "v@:"
        fn(me: Id, s: Sel) {
            make_current(None, 0);
        }

        - "initWithFormat:shareContext:" "@@:@@"
        fn(me: Id, s: Sel, f: Id, share: Id) -> Id {
            let x = if f == 0 {
                None
            } else {
                ivars::<FormatObject>(f).0.get().and_then(|format| {
                    Ctx::new(
                        format,
                        if share == 0 {
                            None
                        } else {
                            ctx(share).map(|c| &**c)
                        },
                    )
                })
            };
            match x {
                Some(x) => {
                    let context_object = ivars::<ContextObject>(me);
                    context_object.0.set(x).ok();
                    context_object.1.store(objc::objc_retain(f), Relaxed);
                    me
                }
                None => {
                    objc::objc_release(me);
                    0
                }
            }
        }

        - "initWithCGLContextObj:" "@@:^v"
        fn(me: Id, s: Sel, x: *const Ctx) -> Id {
            match arc(x) {
                Some(x) => {
                    ivars::<ContextObject>(me).0.set(x).ok();
                    me
                }
                None => {
                    objc::objc_release(me);
                    0
                }
            }
        }

        - "makeCurrentContext" "v@:"
        fn(me: Id, s: Sel) {
            if let Some(x) = ctx(me) {
                make_current(Some(x.clone()), me);
            }
        }

        - "flushBuffer" "v@:"
        fn(me: Id, s: Sel) {
            if let Some(x) = ctx(me) {
                x.flush();
            }
        }

        - "update" "v@:"
        fn(me: Id, s: Sel) {
            if let Some(x) = ctx(me) {
                x.update();
            }
        }

        - "setView:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {
            if let Some(x) = ctx(me) {
                x.set_view(v);
            }
        }

        - "view" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ctx(me).map_or(0, |x| x.view())
        }

        - "clearDrawable" "v@:"
        fn(me: Id, s: Sel) {
            if let Some(x) = ctx(me) {
                x.set_view(0);
            }
        }

        - "setValues:forParameter:" "v@:^iq"
        fn(me: Id, s: Sel, v: *const i32, k: isize) {
            if let Some(x) = ctx(me) {
                x.set(k as i32, *v);
            }
        }

        - "getValues:forParameter:" "v@:^iq"
        fn(me: Id, s: Sel, v: *mut i32, k: isize) {
            if let Some(x) = ctx(me) {
                *v = x.get(k as i32);
            }
        }

        - "pixelFormat" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<ContextObject>(me).1.load(Relaxed)
        }

        - "currentVirtualScreen" "i@:"
        fn(me: Id, s: Sel) -> i32 {
            0
        }

        - "setCurrentVirtualScreen:" "v@:i"
        fn(me: Id, s: Sel, n: i32) {}

        - "CGLContextObj" "^v@:"
        fn(me: Id, s: Sel) -> *const Ctx {
            ctx(me).map_or(std::ptr::null(), Arc::as_ptr)
        }
    }
}
