use std::ffi::{c_char, CString};
use std::sync::OnceLock;

use crate::library::{c, library, symbol};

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

fn egl_library() -> usize {
    static LIBRARY: OnceLock<usize> = OnceLock::new();
    *LIBRARY.get_or_init(|| library("libEGL.so.1"))
}

pub unsafe fn egl_symbol(name: &str) -> usize {
    let lib = egl_library();
    let s = symbol(lib, name);
    if s != 0 {
        return s;
    }
    static GET_PROC: OnceLock<usize> = OnceLock::new();
    let get = *GET_PROC.get_or_init(|| symbol(lib, "eglGetProcAddress"));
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
            lib: egl_library(),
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

macro_rules! glfns {
    ($($name:ident($($letter:ident: $kind:ty),*) -> $result:ty;)*) => {
        pub fn known(name: &str) -> bool {
            [$(stringify!($name)),*].contains(&name)
        }
    };
}
include!("gl_list.rs");
