use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CString};
use std::path::PathBuf;
use std::sync::atomic::Ordering::*;
use std::sync::atomic::{AtomicI32, AtomicUsize};
use std::sync::{Mutex, OnceLock};

use crate::mac::net::data_dir;
use crate::thread::set_error;
use crate::util::*;
use crate::{apis, gui};

extern "C" {
    fn dlopen(n: *const c_char, f: c_int) -> *mut c_void;
    fn dlsym(h: *mut c_void, n: *const c_char) -> *mut c_void;
}

fn open_library(file: &str) -> usize {
    let file = CString::new(file).unwrap();
    unsafe { dlopen(file.as_ptr(), 2) as usize }
}

pub fn own_libraries() -> PathBuf {
    data_dir().join("lib")
}

pub fn library(name: &str) -> usize {
    match open_library(name) {
        0 => open_library(&own_libraries().join(name).to_string_lossy()),
        found => found,
    }
}

pub fn symbol(l: usize, name: &str) -> usize {
    let n = CString::new(name).unwrap();
    if l == 0 {
        0
    } else {
        unsafe { dlsym(l as *mut c_void, n.as_ptr()) as usize }
    }
}

macro_rules! c {
    ($f:expr, ($($t:ty),*) -> $r:ty, $($a:expr),*) => {
        std::mem::transmute::<usize, extern "C" fn($($t),*) -> $r>($f)($($a),*)
    };
}

pub(crate) use c;

pub const ON_WAYLAND: u32 = 0x31D8;
pub const ON_X11: u32 = 0x31D5;

#[derive(Clone)]
pub struct Egl {
    lib: usize,
    pub dpy: usize,
    pub cfg: usize,
    pub visual: Option<i32>,
}

pub fn egl() -> Option<&'static Egl> {
    static E: OnceLock<Option<Egl>> = OnceLock::new();
    E.get_or_init(|| unsafe {
        let q = egl_symbol("eglQueryDevicesEXT");
        if q == 0 {
            return None;
        }
        let mut devs = [0usize; 16];
        let mut count = 0i32;
        c!(
            q,
            (i32, *mut usize, *mut i32) -> u32,
            16,
            devs.as_mut_ptr(),
            &mut count
        );
        devs[..count.max(0) as usize]
            .iter()
            .find_map(|d| Egl::start(0x313F, *d))
    })
    .as_ref()
}

pub unsafe fn egl_symbol(name: &str) -> usize {
    let lib = library("libEGL.so.1");
    let s = symbol(lib, name);
    if s != 0 {
        return s;
    }
    let get = symbol(lib, "eglGetProcAddress");
    if get == 0 {
        return 0;
    }
    let n = CString::new(name).unwrap();
    c!(get, (*const c_char) -> usize, n.as_ptr())
}

impl Egl {
    pub unsafe fn start(platform: u32, native: usize) -> Option<Egl> {
        let d = egl_symbol("eglGetPlatformDisplayEXT");
        if d == 0 {
            return None;
        }
        let dpy = c!(d, (u32, usize, usize) -> usize, platform, native, 0);
        if dpy == 0
            || c!(
                egl_symbol("eglInitialize"),
                (usize, usize, usize) -> u32,
                dpy,
                0,
                0
            ) == 0
        {
            return None;
        }
        c!(egl_symbol("eglBindAPI"), (u32) -> u32, 0x30A2);
        let mut egl = Egl {
            lib: library("libEGL.so.1"),
            dpy,
            cfg: 0,
            visual: None,
        };
        egl.cfg = egl.choose(&[
            0x3033,
            if matches!(platform, ON_WAYLAND | ON_X11) {
                4
            } else {
                1
            },
            0x3040,
            8,
            0x3024,
            8,
            0x3023,
            8,
            0x3022,
            8,
            0x3021,
            8,
            0x3025,
            24,
            0x3026,
            8,
            0x3038,
        ])?;
        Some(egl)
    }

    pub unsafe fn choose(&self, a: &[i32]) -> Option<usize> {
        if let Some(visual) = self.visual {
            return self.choose_for(a, visual);
        }
        let (mut cfg, mut k) = (0usize, 0i32);
        (c!(
            self.function("eglChooseConfig"),
            (usize, *const i32, *mut usize, i32, *mut i32) -> u32,
            self.dpy,
            a.as_ptr(),
            &mut cfg,
            1,
            &mut k
        ) != 0
            && k > 0)
            .then_some(cfg)
    }

    unsafe fn choose_for(&self, wishes: &[i32], visual: i32) -> Option<usize> {
        const ALPHA: i32 = 0x3021;
        const VISUAL: i32 = 0x302E;
        const MOST: usize = 256;
        let mut without_alpha = wishes.to_vec();
        for wish in without_alpha.chunks_exact_mut(2) {
            if wish[0] == ALPHA {
                wish[1] = 0;
            }
        }
        [wishes.to_vec(), without_alpha].iter().find_map(|wishes| {
            let (mut configs, mut count) = ([0usize; MOST], 0i32);
            c!(
                self.function("eglChooseConfig"),
                (usize, *const i32, *mut usize, i32, *mut i32) -> u32,
                self.dpy,
                wishes.as_ptr(),
                configs.as_mut_ptr(),
                MOST as i32,
                &mut count
            );
            let found = &configs[..count.max(0) as usize];
            found.iter().copied().find(|config| {
                let mut value = 0;
                c!(
                    self.function("eglGetConfigAttrib"),
                    (usize, usize, i32, *mut i32) -> u32,
                    self.dpy,
                    *config,
                    VISUAL,
                    &mut value
                );
                value == visual
            })
        })
    }

    pub fn function(&self, n: &str) -> usize {
        symbol(self.lib, n)
    }
}

pub fn driver(name: &str) -> usize {
    if egl().is_none() {
        return 0;
    }
    unsafe { egl_symbol(name) }
}

fn driver_or_die(name: &str) -> usize {
    let p = driver(name);
    if p == 0 {
        crate::crt::flush_all();
        eprintln!("yx: the graphics driver has no {name}");
        unsafe { crate::sys::_exit(127) }
    }
    p
}

macro_rules! glfns {
    ($($n:ident($($a:ident: $t:ty),*) -> $r:ty;)*) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        #[repr(usize)]
        enum Index { $($n,)* Count }

        static PTR: [AtomicUsize; Index::Count as usize] = [
            const { AtomicUsize::new(0) }; Index::Count as usize
        ];

        #[allow(non_snake_case, clippy::too_many_arguments)]
        pub mod fns {
            use super::*;
            $(
                pub unsafe extern "win64" fn $n($($a: $t),*) -> $r {
                    let s = &PTR[Index::$n as usize];
                    let mut p = s.load(Relaxed);
                    if p == 0 {
                        p = driver_or_die(stringify!($n));
                        s.store(p, Relaxed);
                    }
                    std::mem::transmute::<usize, extern "C" fn($($t),*) -> $r>(p)($($a),*)
                }
            )*
        }

        pub fn known(n: &str) -> bool { [$(stringify!($n)),*].contains(&n) }

        fn gl_table(v: &mut HashMap<&'static str, usize>) {
            $(v.insert(stringify!($n), fns::$n as *const () as usize);)*
        }
    };
}
include!("gl_list.rs");
pub use fns::*;

static SURFACES: Mutex<Vec<(Handle, usize, i32, i32)>> = Mutex::new(Vec::new());
static INTERVAL: AtomicI32 = AtomicI32::new(1);

thread_local! {
    static CURRENT: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

unsafe fn surface(egl: &Egl, win: Handle, w: i32, h: i32) -> (usize, usize) {
    let mut surfaces = SURFACES.lock().unwrap();
    let mut old = 0;
    if let Some(i) = surfaces.iter().position(|x| x.0 == win) {
        if (surfaces[i].2, surfaces[i].3) == (w, h) {
            return (surfaces[i].1, 0);
        }
        old = surfaces.remove(i).1;
    }
    let a = [0x3057i32, w.max(1), 0x3056, h.max(1), 0x3038];
    let n = c!(
        egl.function("eglCreatePbufferSurface"),
        (usize, usize, *const i32) -> usize,
        egl.dpy,
        egl.cfg,
        a.as_ptr()
    );
    surfaces.push((win, n, w, h));
    (n, old)
}

unsafe fn bind(dc: usize, ctx: usize) -> bool {
    let Some(e) = egl() else { return false };
    let mk = |s: usize, c: usize| {
        c!(
            e.function("eglMakeCurrent"),
            (usize, usize, usize, usize) -> u32,
            e.dpy,
            s,
            s,
            c
        ) != 0
    };
    c!(e.function("eglBindAPI"), (u32) -> u32, 0x30A2);
    if ctx == 0 {
        CURRENT.set((0, 0));
        return mk(0, 0);
    }
    let Some((win, w, h)) = gui::dc_window(dc) else {
        set_error(6);
        return false;
    };
    let (s, old) = surface(e, win, w, h);
    let ok = mk(s, ctx);
    if old != 0 {
        c!(e.function("eglDestroySurface"), (usize, usize) -> u32, e.dpy, old);
    }
    if ok {
        CURRENT.set((dc, ctx));
    }
    ok
}

unsafe fn create(attr: &[i32], share: usize) -> usize {
    let Some(e) = egl() else {
        eprintln!("yx: no 3D graphics driver found");
        return 0;
    };
    c!(e.function("eglBindAPI"), (u32) -> u32, 0x30A2);
    let r = c!(
        e.function("eglCreateContext"),
        (usize, usize, usize, *const i32) -> usize,
        e.dpy,
        e.cfg,
        share,
        attr.as_ptr()
    );
    if r == 0 {
        set_error(0xC007_2095);
    }
    r
}

unsafe fn swap(dc: usize) -> i32 {
    let (cur, ctx) = CURRENT.get();
    let Some((win, w, h)) = gui::dc_window(dc) else {
        return 0;
    };
    if ctx == 0 || gui::dc_window(cur).map(|x| x.0) != Some(win) {
        return 0;
    }
    let Some(surfaces) = SURFACES
        .lock()
        .unwrap()
        .iter()
        .find(|x| x.0 == win)
        .map(|x| (x.2, x.3))
    else {
        return 0;
    };
    if surfaces.0 > 0 && surfaces.1 > 0 {
        let g = |n: u32| {
            let mut v = 0i32;
            glGetIntegerv(n, &mut v as *mut i32 as usize);
            v
        };
        let (fb, pb, al, rl, sr, sp) = (
            g(0x8CAA),
            g(0x88ED),
            g(0x0D05),
            g(0x0D02),
            g(0x0D04),
            g(0x0D03),
        );
        glBindFramebuffer(0x8CA8, 0);
        if pb != 0 {
            glBindBuffer(0x88EB, 0);
        }
        let rb = g(0x0C02);
        if rb != 0x405 {
            glReadBuffer(0x405);
        }
        for (number, value, want) in [
            (0x0D05, al, 4),
            (0x0D02, rl, 0),
            (0x0D04, sr, 0),
            (0x0D03, sp, 0),
        ] {
            if value != want {
                glPixelStorei(number, want);
            }
        }
        let mut px = vec![0u32; (surfaces.0 * surfaces.1) as usize];
        glReadPixels(
            0,
            0,
            surfaces.0,
            surfaces.1,
            0x80E1,
            0x8367,
            px.as_mut_ptr() as usize,
        );
        for (number, value, want) in [
            (0x0D05, al, 4),
            (0x0D02, rl, 0),
            (0x0D04, sr, 0),
            (0x0D03, sp, 0),
        ] {
            if value != want {
                glPixelStorei(number, value);
            }
        }
        if rb != 0x405 {
            glReadBuffer(rb as u32);
        }
        if pb != 0 {
            glBindBuffer(0x88EB, pb as u32);
        }
        if fb != 0 {
            glBindFramebuffer(0x8CA8, fb as u32);
        }
        gui::present(
            win,
            &px,
            surfaces.0,
            surfaces.1,
            INTERVAL.load(Relaxed) != 0,
        );
    }
    if (w, h) != surfaces {
        bind(dc, ctx);
    }
    1
}

const EXT: &std::ffi::CStr = c"WGL_ARB_extensions_string WGL_EXT_extensions_string \
                               WGL_ARB_pixel_format WGL_ARB_create_context \
                               WGL_ARB_create_context_profile WGL_EXT_swap_control";
unsafe fn describe(a: u32) -> i32 {
    match a {
        0x2000 | 0x2001 | 0x2010 | 0x2011 => 1,
        0x2003 => 0x2027,
        0x2013 => 0x202B,
        0x2014 => 32,
        0x2015 | 0x2017 | 0x2019 | 0x201B => 8,
        0x2016 => 16,
        0x2018 => 8,
        0x201C => 24,
        0x2022 => 24,
        0x2023 => 8,
        _ => 0,
    }
}

mod plain {
    use super::*;

    apis! {
        fn ChoosePixelFormat(dc: usize, p: usize) -> i32 {
            1
        }

        fn SetPixelFormat(dc: usize, f: i32, p: usize) -> i32 {
            1
        }

        fn GetPixelFormat(dc: usize) -> i32 {
            1
        }

        fn DescribePixelFormat(dc: usize, f: i32, n: u32, p: usize) -> i32 {
            if p != 0 {
                std::ptr::write_bytes(p as *mut u8, 0, 40);
                write_at(p, 40u16);
                write_at(p + 2, 1u16);
                write_at(p + 4, 0x25u32);
                write_at(p + 9, [32u8, 8, 16, 8, 8, 8, 0, 8, 24]);
                write_at(p + 23, [24u8, 8]);
            }
            1
        }

        fn SwapBuffers(dc: usize) -> i32 {
            swap(dc)
        }

        fn wglSwapBuffers(dc: usize) -> i32 {
            swap(dc)
        }

        fn wglCreateContext(dc: usize) -> usize {
            create(&[0x3038], 0)
        }

        fn wglCreateContextAttribsARB(dc: usize, share: usize, a: *const i32) -> usize {
            let (mut o, mut maj, mut fwd) = (vec![], 1, false);
            let mut i = 0;
            if !a.is_null() {
                while *a.add(i) != 0 {
                    let value = *a.add(i + 1);
                    match *a.add(i) {
                        0x2091 => {
                            maj = value;
                            o.extend([0x3098, value])
                        }
                        0x2092 => o.extend([0x30FB, value]),
                        0x9126 => o.extend([0x30FD, value & 3]),
                        0x2094 => {
                            fwd = value & 2 != 0;
                            if value & 1 != 0 {
                                o.extend([0x31B0, 1])
                            }
                        }
                        _ => {}
                    }
                    i += 2;
                }
            }
            if fwd && maj >= 3 {
                o.extend([0x31B1, 1]);
            }
            o.push(0x3038);
            create(&o, share)
        }

        fn wglDeleteContext(c: usize) -> i32 {
            let Some(e) = egl() else { return 0 };
            if CURRENT.get().1 == c {
                bind(0, 0);
            }
            c!(e.function("eglDestroyContext"), (usize, usize) -> u32, e.dpy, c) as i32
        }

        fn wglMakeCurrent(dc: usize, c: usize) -> i32 {
            bind(dc, c) as i32
        }

        fn wglGetCurrentContext() -> usize {
            CURRENT.get().1
        }

        fn wglGetCurrentDC() -> usize {
            CURRENT.get().0
        }

        fn wglShareLists(a: usize, b: usize) -> i32 {
            0
        }

        fn wglGetProcAddress(n: *const u8) -> usize {
            let text = astr(n);
            let own = crate::pe::api(&text).unwrap_or(0);
            if own == 0 || (text.starts_with("gl") && driver(&text) == 0) {
                set_error(127);
                0
            } else {
                own
            }
        }

        fn wglGetExtensionsStringARB(dc: usize) -> usize {
            EXT.as_ptr() as usize
        }

        fn wglGetExtensionsStringEXT() -> usize {
            EXT.as_ptr() as usize
        }

        fn wglSwapIntervalEXT(i: i32) -> i32 {
            INTERVAL.store(i, Relaxed);
            1
        }

        fn wglGetSwapIntervalEXT() -> i32 {
            INTERVAL.load(Relaxed)
        }

        fn wglChoosePixelFormatARB(
            dc: usize,
            i: usize,
            f: usize,
            max: u32,
            out: *mut i32,
            n: *mut u32,
        ) -> i32 {
            if max > 0 {
                *out = 1;
            }
            *n = 1;
            1
        }

        fn wglGetPixelFormatAttribivARB(
            dc: usize,
            f: i32,
            l: i32,
            n: u32,
            a: *const u32,
            o: *mut i32,
        ) -> i32 {
            for i in 0..n as usize {
                *o.add(i) = describe(*a.add(i));
            }
            1
        }
    }
}

pub fn table(v: &mut HashMap<&'static str, usize>) {
    gl_table(v);
    plain::table(v);
}

pub unsafe fn hidden(share: usize) -> usize {
    let c = create(&[0x3098, 4, 0x30FB, 6, 0x30FD, 1, 0x3038], share);
    if c != 0 && !make_hidden(c) {
        return 0;
    }
    c
}

pub unsafe fn make_hidden(c: usize) -> bool {
    let Some(e) = egl() else { return false };
    c!(e.function("eglBindAPI"), (u32) -> u32, 0x30A2);
    c!(
        e.function("eglMakeCurrent"),
        (usize, usize, usize, usize) -> u32,
        e.dpy,
        0,
        0,
        c
    ) != 0
}
