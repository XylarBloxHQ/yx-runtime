use std::ffi::{c_char, c_void, CString};
use std::sync::OnceLock;

use crate::library::{c, library, symbol};
use crate::sys::*;

const CODES: [u8; 194] = {
    let mut t = [0xffu8; 194];
    let list: &[(usize, &[u8])] = &[
        (
            1,
            &[
                0x35, 0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1a, 0x1c, 0x19, 0x1d, 0x1b, 0x18, 0x33,
                0x30, 0x0c, 0x0d, 0x0e, 0x0f, 0x11, 0x10, 0x20, 0x22, 0x1f, 0x23, 0x21, 0x1e, 0x24,
                0x3b, 0x00, 0x01, 0x02, 0x03, 0x05, 0x04, 0x26, 0x28, 0x25, 0x29, 0x27, 0x32, 0x38,
                0x2a, 0x06, 0x07, 0x08, 0x09, 0x0b, 0x2d, 0x2e, 0x2b, 0x2f, 0x2c, 0x3c, 0x43, 0x3a,
                0x31, 0x39, 0x7a, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6d, 0x47, 0x6b,
                0x59, 0x5b, 0x5c, 0x4e, 0x56, 0x57, 0x58, 0x45, 0x53, 0x54, 0x55, 0x52, 0x41,
            ],
        ),
        (86, &[0x0a, 0x67, 0x6f]),
        (96, &[0x4c, 0x3e, 0x4b, 0x69, 0x3d]),
        (
            102,
            &[0x73, 0x7e, 0x74, 0x7b, 0x7c, 0x77, 0x7d, 0x79, 0x72, 0x75],
        ),
        (113, &[0x4a, 0x49, 0x48]),
        (117, &[0x51]),
        (119, &[0x71]),
        (125, &[0x37, 0x36, 0x6e]),
        (183, &[0x69, 0x6b, 0x71, 0x6a, 0x40, 0x4f, 0x50, 0x5a]),
    ];
    let mut i = 0;
    while i < list.len() {
        let mut k = 0;
        while k < list[i].1.len() {
            t[list[i].0 + k] = list[i].1[k];
            k += 1;
        }
        i += 1;
    }
    t
};

pub fn code(linux: u32) -> u16 {
    CODES.get(linux as usize).map_or(0xff, |c| *c as u16)
}

fn linux(mac: u16) -> Option<u32> {
    CODES
        .iter()
        .position(|c| *c as u16 == mac)
        .map(|i| i as u32)
}

pub const CAPS: usize = 1 << 16;
pub const SHIFT: usize = 1 << 17;
pub const CTRL: usize = 1 << 18;
pub const ALT: usize = 1 << 19;
pub const CMD: usize = 1 << 20;
const PAD: usize = 1 << 21;
const FUNC: usize = 1 << 23;

const MODS: [(u32, usize, usize); 8] = [
    (42, SHIFT, 2),
    (54, SHIFT, 4),
    (29, CTRL, 1),
    (97, CTRL, 0x2000),
    (56, ALT, 0x20),
    (100, ALT, 0x40),
    (125, CMD, 8),
    (126, CMD, 0x10),
];

pub fn extra(mac: u16) -> usize {
    match mac {
        0x7b..=0x7e => PAD | FUNC,
        0x41 | 0x43 | 0x45 | 0x47 | 0x4b | 0x4c | 0x4e | 0x51..=0x59 | 0x5b | 0x5c => PAD,
        0x60..=0x7a | 0x40 | 0x4f | 0x50 | 0x5a => FUNC,
        _ => 0,
    }
}

fn fixed_text(mac: u16, shift: bool) -> Option<u32> {
    Some(match mac {
        0x24 => 13,
        0x4c => 3,
        0x33 => 127,
        0x30 => {
            if shift {
                25
            } else {
                9
            }
        }
        0x35 => 27,
        0x7e => 0xf700,
        0x7d => 0xf701,
        0x7b => 0xf702,
        0x7c => 0xf703,
        0x75 => 0xf728,
        0x73 => 0xf729,
        0x77 => 0xf72b,
        0x74 => 0xf72c,
        0x79 => 0xf72d,
        0x72 => 0xf746,
        0x6e => 0xf735,
        0x47 => 0xf739,
        m => {
            0xf704
                + [
                    0x7a, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6d, 0x67, 0x6f, 0x69,
                    0x6b, 0x71, 0x6a, 0x40, 0x4f, 0x50, 0x5a,
                ]
                .iter()
                .position(|c| *c == m)? as u32
        }
    })
}

fn lib() -> usize {
    static L: OnceLock<usize> = OnceLock::new();
    *L.get_or_init(|| {
        let l = library("libxkbcommon.so.0");
        if l == 0 {
            eprintln!("yx: libxkbcommon.so.0 was not found, so keys have no letters");
        }
        l
    })
}

macro_rules! xkb {
    ($n:literal, ($($t:ty),*) -> $r:ty $(, $a:expr)*) => {{
        static F: OnceLock<usize> = OnceLock::new();
        c!(*F.get_or_init(|| symbol(lib(), $n)), ($($t),*) -> $r, $($a),*)
    }};
}

pub struct Keys {
    ctx: usize,
    map: usize,
    state: usize,
    compose: usize,
    held: Vec<u32>,
    flags: usize,
    pub rate: (i32, i32),
    timer: i32,
    again: Option<(u32, String, String)>,
}

impl Default for Keys {
    fn default() -> Keys {
        Keys {
            ctx: 0,
            map: 0,
            state: 0,
            compose: 0,
            held: vec![],
            flags: 0,
            rate: (25, 400),
            timer: -1,
            again: None,
        }
    }
}

const WITH_LAYOUT_FILES: i32 = 0;
const WITHOUT_LAYOUT_FILES: i32 = 1;

impl Keys {
    fn prepare(&mut self) {
        unsafe {
            if self.ctx == 0 {
                self.ctx = [WITH_LAYOUT_FILES, WITHOUT_LAYOUT_FILES]
                    .into_iter()
                    .map(|kind| xkb!("xkb_context_new", (i32) -> usize, kind))
                    .find(|context| *context != 0)
                    .unwrap_or(0);
                if self.ctx == 0 {
                    return;
                }
                let line = ["LC_ALL", "LC_CTYPE", "LANG"]
                    .iter()
                    .find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty()))
                    .unwrap_or("C".into());
                let l = CString::new(line).unwrap();
                let t = xkb!(
                    "xkb_compose_table_new_from_locale",
                    (usize, *const c_char, i32) -> usize,
                    self.ctx,
                    l.as_ptr(),
                    0
                );
                if t != 0 {
                    self.compose = xkb!("xkb_compose_state_new", (usize, i32) -> usize, t, 0);
                }
            }
        }
    }

    pub fn load(&mut self, fd: i32, count: usize) {
        if lib() == 0 {
            return;
        }
        self.prepare();
        if self.ctx == 0 {
            return;
        }
        unsafe {
            let map = if fd < 0 {
                xkb!(
                    "xkb_keymap_new_from_names",
                    (usize, usize, i32) -> usize,
                    self.ctx,
                    0,
                    0
                )
            } else {
                let pointer = mmap(std::ptr::null_mut(), count, 1, 2, fd, 0);
                if pointer == MAP_FAILED {
                    return;
                }
                let r = xkb!(
                    "xkb_keymap_new_from_string",
                    (usize, usize, i32, i32) -> usize,
                    self.ctx,
                    pointer as usize,
                    1,
                    0
                );
                munmap(pointer, count);
                r
            };
            self.adopt(map);
        }
    }

    pub fn load_for_x11(&mut self, connection: usize, names: &[CString]) {
        if lib() == 0 {
            return;
        }
        self.prepare();
        if self.ctx == 0 {
            return;
        }
        let helper = library("libxkbcommon-x11.so.0");
        let from = |name| symbol(helper, name);
        let mut map = 0;
        unsafe {
            if connection != 0 && helper != 0 {
                c!(
                    from("xkb_x11_setup_xkb_extension"),
                    (usize, u16, u16, i32, usize, usize, usize, usize) -> i32,
                    connection,
                    1,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0
                );
                let device = c!(
                    from("xkb_x11_get_core_keyboard_device_id"),
                    (usize) -> i32,
                    connection
                );
                if device >= 0 {
                    map = c!(
                        from("xkb_x11_keymap_new_from_device"),
                        (usize, usize, i32, i32) -> usize,
                        self.ctx,
                        connection,
                        device,
                        0
                    );
                }
            }
            if map == 0 {
                let names: [*const c_char; 5] = std::array::from_fn(|place| {
                    names.get(place).map_or(std::ptr::null(), |n| n.as_ptr())
                });
                map = xkb!(
                    "xkb_keymap_new_from_names",
                    (usize, *const *const c_char, i32) -> usize,
                    self.ctx,
                    names.as_ptr(),
                    0
                );
            }
            self.adopt(map);
        }
    }

    unsafe fn adopt(&mut self, map: usize) {
        unsafe {
            if map == 0 {
                return;
            }
            if self.map != 0 {
                xkb!("xkb_state_unref", (usize) -> (), self.state);
                xkb!("xkb_keymap_unref", (usize) -> (), self.map);
            }
            self.map = map;
            self.state = xkb!("xkb_state_new", (usize) -> usize, map);
        }
    }

    pub fn flags(&self) -> usize {
        self.flags | 0x100
    }

    fn recount(&mut self) {
        self.flags = self.flags & CAPS
            | MODS
                .iter()
                .filter(|m| self.held.contains(&m.0))
                .fold(0, |a, m| a | m.1 | m.2);
    }

    pub fn held(&mut self, l: &[u32]) {
        self.held = l.to_vec();
        self.recount();
    }

    pub fn holds(&self, code: u32) -> bool {
        self.held.contains(&code)
    }

    pub fn all_held(&self) -> Vec<u32> {
        self.held.clone()
    }

    pub fn is_down(&self, mac: u16) -> bool {
        linux(mac).is_some_and(|l| self.held.contains(&l))
    }

    pub fn modifier(&mut self, code: u32, down: bool) -> bool {
        self.held.retain(|c| *c != code);
        if down {
            self.held.push(code);
        }
        let m = code == 58 || MODS.iter().any(|m| m.0 == code);
        if m {
            self.recount();
            self.stop();
        }
        m
    }

    pub fn release_all(&mut self) -> Vec<(u16, bool)> {
        self.stop();
        let list = std::mem::take(&mut self.held);
        self.recount();
        let mut v: Vec<_> = list
            .iter()
            .filter(|c| **c != 58)
            .map(|c| (code(*c), MODS.iter().any(|m| m.0 == *c)))
            .collect();
        v.sort_by_key(|x| x.1);
        v
    }

    pub fn update(&mut self, dep: u32, lat: u32, lock: u32, group: u32) -> bool {
        if self.state == 0 {
            return false;
        }
        let on = unsafe {
            xkb!(
                "xkb_state_update_mask",
                (usize, u32, u32, u32, u32, u32, u32) -> u32,
                self.state,
                dep,
                lat,
                lock,
                0,
                0,
                group
            );
            xkb!(
                "xkb_state_mod_name_is_active",
                (usize, *const c_char, i32) -> i32,
                self.state,
                c"Lock".as_ptr(),
                8
            ) > 0
        };
        let old = self.flags;
        self.flags = old & !CAPS | if on { CAPS } else { 0 };
        old != self.flags
    }

    pub fn press(&mut self, code: u32, down: bool) -> (String, String) {
        let mac = self::code(code);
        let shift = self.flags & SHIFT != 0;
        let mut buf = [0u8; 64];
        let s = |b: &[u8]| {
            String::from_utf8_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())])
                .into_owned()
        };
        if let Some(c) = fixed_text(mac, shift) {
            let t = char::from_u32(c).unwrap().to_string();
            self.start(code, down, &t, &t);
            return (t.clone(), t);
        }
        if self.state == 0 {
            return Default::default();
        }
        let plain = self.level(code, shift as i32);
        let text = unsafe {
            let sym = xkb!(
                "xkb_state_key_get_one_sym",
                (usize, u32) -> u32,
                self.state,
                code + 8
            );
            let mut done = None;

            if down && self.compose != 0 && self.flags & (CTRL | CMD) == 0 {
                xkb!(
                    "xkb_compose_state_feed",
                    (usize, u32) -> i32,
                    self.compose,
                    sym
                );
                match xkb!("xkb_compose_state_get_status", (usize) -> i32, self.compose) {
                    1 => done = Some(String::new()),
                    2 => {
                        xkb!(
                            "xkb_compose_state_get_utf8",
                            (usize, *mut u8, usize) -> i32,
                            self.compose,
                            buf.as_mut_ptr(),
                            64
                        );
                        done = Some(s(&buf));
                    }
                    3 => done = Some(String::new()),
                    _ => {}
                }
            }
            done.unwrap_or_else(|| {
                if self.flags & CMD != 0 {
                    return plain.clone();
                }
                xkb!(
                    "xkb_state_key_get_utf8",
                    (usize, u32, *mut u8, usize) -> i32,
                    self.state,
                    code + 8,
                    buf.as_mut_ptr(),
                    64
                );
                s(&buf)
            })
        };
        self.start(code, down, &text, &plain);
        (text, plain)
    }

    fn level(&self, code: u32, level: i32) -> String {
        if self.map == 0 {
            return String::new();
        }
        unsafe {
            let mut p: *const u32 = std::ptr::null();
            let g = xkb!(
                "xkb_state_key_get_layout",
                (usize, u32) -> u32,
                self.state,
                code + 8
            );
            let mut number = 0;
            for l in [level, 0] {
                number = xkb!(
                    "xkb_keymap_key_get_syms_by_level",
                    (usize, u32, u32, i32, *mut *const u32) -> i32,
                    self.map,
                    code + 8,
                    g,
                    l,
                    &mut p
                );
                if number > 0 {
                    break;
                }
            }
            if number <= 0 {
                return String::new();
            }
            let c = xkb!("xkb_keysym_to_utf32", (u32) -> u32, *p);
            char::from_u32(c)
                .filter(|c| *c != '\0')
                .map_or(String::new(), |c| c.to_string())
        }
    }

    pub fn at_level(&mut self, mac: u16, shift: bool, alt: bool) -> String {
        if let Some(c) = fixed_text(mac, shift).filter(|c| *c < 0xf700) {
            return char::from_u32(c).unwrap().to_string();
        }
        if self.map == 0 {
            self.load(-1, 0);
        }
        linux(mac).map_or(String::new(), |l| {
            self.level(l, shift as i32 + 2 * alt as i32)
        })
    }

    pub fn timer(&mut self) -> i32 {
        if self.timer < 0 {
            self.timer = unsafe {
                timerfd_create(
                    crate::sys::CLOCK_MONOTONIC,
                    crate::sys::CLOSE_ON_START_AND_NEVER_WAIT,
                )
            };
        }
        self.timer
    }

    fn set(&mut self, first: i64, every: i64) {
        let timer = self.timer();
        unsafe {
            timerfd_settime(
                timer,
                0,
                &[0, every, first / 1_000_000_000, first % 1_000_000_000],
                std::ptr::null_mut(),
            );
        }
    }

    fn stop(&mut self) {
        if self.again.take().is_some() {
            self.set(0, 0);
        }
    }

    fn start(&mut self, code: u32, down: bool, text: &str, plain: &str) {
        if !down {
            if self.again.as_ref().is_some_and(|a| a.0 == code) {
                self.stop();
            }
            return;
        }
        if self.rate.0 <= 0
            || self.state != 0
                && unsafe {
                    xkb!(
                        "xkb_keymap_key_repeats",
                        (usize, u32) -> i32,
                        self.map,
                        code + 8
                    )
                } == 0
        {
            return;
        }
        self.again = Some((code, text.into(), plain.into()));
        self.set(
            self.rate.1.max(1) as i64 * 1_000_000,
            (1_000_000_000 / self.rate.0 as i64).min(999_999_999),
        );
    }

    pub fn repeat(&mut self) -> Option<(u32, String, String)> {
        let mut n = 0u64;
        let timer = self.timer();
        if unsafe { read(timer, &mut n as *mut _ as *mut c_void, 8) } != 8 {
            return None;
        }
        self.again.clone()
    }
}

extern "C" {
    fn timerfd_create(c: i32, f: i32) -> i32;
    fn timerfd_settime(t: i32, f: i32, n: *const [i64; 4], o: *mut [i64; 4]) -> i32;
}
