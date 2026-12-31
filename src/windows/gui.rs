use std::collections::{HashMap, VecDeque};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::apis;
use crate::sys::gettid;
use crate::util::*;
use crate::windows::thread::set_error;
use crate::windows::wayland::Arg::*;
use crate::windows::wayland::{self, Globals, Reader, Surface, Wire};

type Proc = extern "win64" fn(Handle, u32, usize, isize) -> isize;

#[derive(Clone, Copy, Default)]
struct Msg {
    w: Handle,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
}

struct Class {
    name: String,
    atom: u16,
    wproc: usize,
    brush: usize,
}

struct Window {
    proc_: usize,
    tid: u32,
    title: String,
    width: i32,
    height: i32,
    pixels: Vec<u32>,
    dirty: bool,
    erase: bool,
    visible: bool,
    brush: usize,
    style: u32,
    ex_style: u32,
    id: usize,
    parent: Handle,
    longs: HashMap<i32, isize>,
    surface: Surface,
}

#[derive(Default)]
struct Queue {
    messages: VecDeque<Msg>,
    quit: Option<i32>,
    timers: Vec<(Handle, usize, Duration, Instant, usize)>,
}

enum Gdi {
    Brush(u32),
    Bitmap {
        w: i32,
        h: i32,
        px: *mut u32,
        own: Vec<u32>,
    },
    Dc {
        win: Handle,
        bmp: usize,
        brush: usize,
        bk: u32,
        fg: u32,
    },
    Other,
}

unsafe impl Send for Gdi {}

#[derive(Default)]
struct Gui {
    classes: Vec<Class>,
    wins: HashMap<Handle, Window>,
    queues: HashMap<u32, Queue>,
    gdi: HashMap<usize, Gdi>,
    next: usize,
    wire: Option<Wire>,
    globals: Globals,
    tried: bool,
    over: Handle,
    focus: Handle,
    capture: Handle,
    mouse: (i32, i32),
    serial: u32,
    keys: Vec<u8>,
    hidden: bool,
    clip: bool,
    locked: u32,
    frac: (i32, i32),
    raw: bool,
    rfrac: (i32, i32),
    props: HashMap<(Handle, String), usize>,
    screen: (i32, i32, i32),
}

static G: Mutex<Option<Gui>> = Mutex::new(None);
static WAKE: Condvar = Condvar::new();

fn with<T>(f: impl FnOnce(&mut Gui) -> T) -> T {
    let mut g = G.lock().unwrap();
    f(g.get_or_insert_with(|| Gui {
        next: 0x10100,
        keys: vec![0; 256],
        screen: (1920, 1080, 60),
        ..Default::default()
    }))
}

fn ticks() -> u32 {
    unsafe { crate::windows::kernel::GetTickCount() }
}

pub fn thread_gone(tid: u32) {
    if let Ok(mut g) = G.lock() {
        if let Some(g) = g.as_mut() {
            g.queues.remove(&tid);
        }
    }
}

impl Gui {
    fn handle(&mut self) -> usize {
        self.next += 4;
        self.next
    }

    fn post(&mut self, w: Handle, m: u32, wp: usize, lp: isize) {
        if let Some(t) = self.wins.get(&w).map(|w| w.tid) {
            let messages = &mut self.queues.entry(t).or_default().messages;
            if m == 0x200
                && messages
                    .back()
                    .is_some_and(|b| b.message == 0x200 && b.w == w)
            {
                messages.pop_back();
            }
            messages.push_back(Msg {
                w,
                message: m,
                wparam: wp,
                lparam: lp,
                time: ticks(),
            });
            WAKE.notify_all();
        }
    }

    fn resize(&mut self, h: Handle, w: i32, ht: i32) -> bool {
        let Some(x) = self.wins.get_mut(&h) else {
            return false;
        };
        if (x.width, x.height) == (w, ht) || w <= 0 || ht <= 0 {
            return false;
        }
        x.width = w;
        x.height = ht;
        x.pixels = vec![0xff00_0000; (w * ht) as usize];
        x.dirty = true;
        x.erase = true;
        true
    }

    fn show(&mut self, h: Handle) {
        if let (Some(w), Some(x)) = (self.wire.as_mut(), self.wins.get_mut(&h)) {
            w.show(&self.globals, &mut x.surface, &x.pixels, x.width, x.height);
        }
    }

    fn connect(&mut self) {
        if self.tried {
            return;
        }
        self.tried = true;
        let Ok(mut w) = Wire::connect() else {
            eprintln!("yx: no Wayland screen found, windows stay invisible");
            return;
        };
        let mut reader = Reader::new(w.socket_fd());
        let reg = w.new_id();
        w.req(1, 1, &[U(reg)]);
        let cb = w.new_id();
        w.req(1, 0, &[U(cb)]);
        w.flush();
        let mut globals = Globals::default();
        while let Some((o, op, a)) = reader.next() {
            if o == cb {
                break;
            }
            if o != reg || op != 0 {
                continue;
            }
            let (number, i, value) = (a[0], wayland::text(&a[1..]), *a.last().unwrap());
            match i.as_str() {
                "wl_compositor" => globals.compositor = w.bind(reg, number, &i, value.min(4)),
                "wl_shm" => globals.shm = w.bind(reg, number, &i, 1),
                "wl_seat" => globals.seat = w.bind(reg, number, &i, value.min(4)),
                "xdg_wm_base" => globals.window_manager = w.bind(reg, number, &i, 1),
                "zxdg_decoration_manager_v1" => globals.deco = w.bind(reg, number, &i, 1),
                "wl_output" if globals.output == 0 => globals.output = w.bind(reg, number, &i, 1),
                "zwp_pointer_constraints_v1" => globals.locks = w.bind(reg, number, &i, 1),
                "zwp_relative_pointer_manager_v1" => globals.rels = w.bind(reg, number, &i, 1),
                "wp_cursor_shape_manager_v1" => globals.shapes = w.bind(reg, number, &i, 1),
                _ => {}
            }
        }
        if globals.compositor == 0 || globals.shm == 0 || globals.window_manager == 0 {
            eprintln!("yx: this Wayland screen is missing something, windows stay invisible");
            return;
        }
        let cb = w.new_id();
        w.req(1, 0, &[U(cb)]);
        w.flush();
        let mut early = vec![];
        while let Some((o, op, a)) = reader.next() {
            if o == cb {
                break;
            }
            if o == globals.output && op == 1 && a[0] & 1 != 0 {
                self.screen = (a[1] as i32, a[2] as i32, (a[3] as i32 + 500) / 1000);
            } else {
                early.push((o, op, a));
            }
        }
        self.wire = Some(w);
        self.globals = globals;
        for (o, op, a) in early {
            self.event(o, op, &a);
        }
        std::thread::spawn(move || {
            while let Some((o, op, a)) = reader.next() {
                with(|g| g.event(o, op, &a));
            }
            eprintln!("yx: the screen connection ended");
            crate::windows::crt::flush_all();
            unsafe { crate::sys::_exit(1) }
        });
    }

    fn mouse_param(&self) -> isize {
        ((self.mouse.1 as isize & 0xffff) << 16) | (self.mouse.0 as isize & 0xffff)
    }

    fn buttons(&self) -> usize {
        let k = |v: usize, b: usize| if self.keys[v] & 0x80 != 0 { b } else { 0 };
        k(1, 1) | k(2, 2) | k(0x10, 4) | k(0x11, 8) | k(4, 0x10)
    }

    fn press(&mut self, vk: usize, down: bool) {
        if down {
            self.keys[vk] ^= 1;
            self.keys[vk] |= 0x80;
        } else {
            self.keys[vk] &= 1;
        }
    }

    fn event(&mut self, object: u32, op: u32, a: &[u32]) {
        let globals = &self.globals;
        let w = self.wire.as_mut().unwrap();
        let top = |s: &HashMap<Handle, Window>, f: &dyn Fn(&Surface) -> bool| {
            s.iter().find(|x| f(&x.1.surface)).map(|x| *x.0)
        };
        if object == 1 {
            if op == 0 {
                eprintln!("yx: screen error: {}", wayland::text(&a[2..]));
            } else {
                w.freed(a[0]);
            }
        } else if object == globals.window_manager {
            w.req(object, 3, &[U(a[0])]);
            w.flush();
        } else if object == globals.seat && op == 0 {
            if a[0] & 1 != 0 && globals.pointer == 0 {
                let p = w.new_id();
                w.req(object, 0, &[U(p)]);
                let mut d = 0;
                if globals.shapes != 0 {
                    d = w.new_id();
                    w.req(globals.shapes, 1, &[U(d), U(p)]);
                }
                let mut r = 0;
                if globals.rels != 0 {
                    r = w.new_id();
                    w.req(globals.rels, 1, &[U(r), U(p)]);
                }
                self.globals.pointer = p;
                self.globals.shape_dev = d;
                self.globals.rel = r;
            }
            if a[0] & 2 != 0 && self.globals.keyboard == 0 {
                let k = w.new_id();
                w.req(object, 1, &[U(k)]);
                self.globals.keyboard = k;
            }
            w.flush();
        } else if object == globals.pointer {
            let px = |v: u32| (v as i32) >> 8;
            match op {
                0 => {
                    self.over = top(&self.wins, &|s| s.surface == a[1]).unwrap_or(0);
                    self.serial = a[0];
                    self.cursor();
                    if self.hidden && self.clip {
                        return;
                    }
                    self.mouse = (px(a[2]), px(a[3]));
                    let l = self.mouse_param();
                    self.post(self.over, 0x200, self.buttons(), l);
                }
                1 => {
                    let h = self.over;
                    self.over = 0;
                    self.post(h, 0x2a3, 0, 0);
                }
                2 => {
                    if self.hidden && self.clip {
                        return;
                    }
                    self.mouse = (px(a[1]), px(a[2]));
                    let l = self.mouse_param();
                    self.post(self.target(), 0x200, self.buttons(), l);
                }
                3 => {
                    let (vk, m) = match a[2] {
                        0x110 => (1, 0x201),
                        0x111 => (2, 0x204),
                        0x112 => (4, 0x207),
                        _ => return,
                    };
                    let d = a[3] == 1;
                    self.press(vk, d);
                    let l = self.mouse_param();
                    self.post(self.target(), if d { m } else { m + 1 }, self.buttons(), l);
                }
                4 => {
                    let d = -((a[2] as i32) >> 8) * 12;
                    let position = self.mouse_param();
                    let buttons = self.buttons();
                    self.post(
                        self.target(),
                        if a[1] == 0 { 0x20a } else { 0x20e },
                        ((d as i16 as u16 as usize) << 16) | buttons,
                        position,
                    );
                }
                _ => {}
            }
        } else if object == globals.rel && object != 0 {
            if self.raw && op == 0 {
                self.rfrac.0 += a[4] as i32;
                self.rfrac.1 += a[5] as i32;
                let (x, y) = (self.rfrac.0 >> 8, self.rfrac.1 >> 8);
                self.rfrac.0 -= x << 8;
                self.rfrac.1 -= y << 8;
                if (x, y) != (0, 0) {
                    self.post(
                        self.target(),
                        0xff,
                        0,
                        1 << 40 | (x as i16 as u16 as isize) << 16 | y as i16 as u16 as isize,
                    );
                }
            }
            if self.locked != 0 && op == 0 {
                self.frac.0 += a[2] as i32;
                self.frac.1 += a[3] as i32;
                let (x, y) = (self.frac.0 >> 8, self.frac.1 >> 8);
                self.frac.0 -= x << 8;
                self.frac.1 -= y << 8;
                if (x, y) != (0, 0) {
                    self.mouse.0 += x;
                    self.mouse.1 += y;
                    let (l, b) = (self.mouse_param(), self.buttons());
                    self.post(self.target(), 0x200, b, l);
                }
            }
        } else if object == globals.keyboard {
            match op {
                1 | 2 => {
                    let h = top(&self.wins, &|s| s.surface == a[1]).unwrap_or(0);
                    if op == 1 {
                        self.focus = h;
                        self.post(h, 6, 1, 0);
                        self.post(h, 7, 0, 0);
                    } else {
                        self.focus = 0;
                        self.keys.iter_mut().for_each(|k| *k &= 1);
                        self.post(h, 6, 0, 0);
                        self.post(h, 8, 0, 0);
                    }
                }
                3 => {
                    let Some(vk) = virtual_key(a[2]) else { return };
                    let d = a[3] == 1;
                    self.press(vk as usize, d);
                    let l = 1 | scan(a[2]) << 16 | if d { 0 } else { 3 << 30 };
                    let sys = self.keys[0x12] & 0x80 != 0;
                    self.post(
                        self.focus,
                        (if d { 0x100 } else { 0x101 }) + if sys { 4 } else { 0 },
                        vk as usize,
                        l,
                    );
                }
                _ => {}
            }
        } else if let Some(h) = top(&self.wins, &|s| s.xdg == object) {
            w.req(object, 4, &[U(a[0])]);
            let x = self.wins.get_mut(&h).unwrap();
            x.surface.ready = true;
            if x.surface.pending {
                self.show(h);
            } else {
                w.flush();
            }
        } else if let Some(h) = top(&self.wins, &|s| s.top == object) {
            if op == 1 {
                self.post(h, 0x10, 0, 0);
            } else if op == 0 {
                let (wd, ht) = (a[0] as i32, a[1] as i32);
                if self.resize(h, wd, ht) {
                    self.post(h, 5, 0, ((ht as isize) << 16) | wd as isize);
                    self.wins.get_mut(&h).unwrap().surface.pending = true;
                }
            }
        } else if let Some(h) = top(&self.wins, &|s| s.frame == object && object != 0) {
            self.wins.get_mut(&h).unwrap().surface.frame = 0;
            WAKE.notify_all();
        } else {
            let handles: Vec<Handle> = self.wins.keys().copied().collect();
            for h in handles {
                let x = self.wins.get_mut(&h).unwrap();
                if x.surface.release(object) {
                    if x.surface.pending {
                        self.show(h);
                    }
                    break;
                }
            }
        }
    }

    fn target(&self) -> Handle {
        if self.capture != 0 {
            self.capture
        } else {
            self.over
        }
    }

    fn grab(&mut self) {
        let want = self.hidden && self.clip && self.over != 0;
        let (globals, sf) = (
            &self.globals,
            self.wins.get(&self.over).map_or(0, |w| w.surface.surface),
        );
        let Some(w) = self.wire.as_mut() else { return };
        if want && self.locked == 0 && globals.locks != 0 && globals.pointer != 0 {
            let i = w.new_id();
            w.req(
                globals.locks,
                1,
                &[U(i), U(sf), U(globals.pointer), U(0), U(2)],
            );
            w.flush();
            self.locked = i;
        } else if !want && self.locked != 0 {
            w.req(self.locked, 0, &[]);
            w.flush();
            self.locked = 0;
        }
    }

    fn cursor(&mut self) {
        let (globals, s, hid) = (&self.globals, self.serial, self.hidden);
        if let Some(w) = self.wire.as_mut() {
            if hid {
                w.req(globals.pointer, 0, &[U(s), U(0), U(0), U(0)]);
            } else if globals.shape_dev != 0 {
                w.req(globals.shape_dev, 1, &[U(s), U(1)]);
            }
            w.flush();
        }
        self.grab();
    }

    fn color(&self, b: usize) -> u32 {
        if (1..32).contains(&b) {
            return 0xffff_ffff;
        }
        if let Some(Gdi::Brush(c)) = self.gdi.get(&b) {
            *c
        } else {
            0xffff_ffff
        }
    }

    fn canvas<T>(&mut self, dc: usize, f: impl FnOnce(&mut [u32], i32, i32) -> T) -> Option<T> {
        let Some(Gdi::Dc { win, bmp, .. }) = self.gdi.get(&dc) else {
            return None;
        };
        let (win, bmp) = (*win, *bmp);
        if win != 0 {
            let w = self.wins.get_mut(&win)?;
            return Some(f(&mut w.pixels, w.width, w.height));
        }
        if let Some(Gdi::Bitmap { w, h, px, .. }) = self.gdi.get(&bmp) {
            Some(f(
                unsafe { std::slice::from_raw_parts_mut(*px, (*w * *h) as usize) },
                *w,
                *h,
            ))
        } else {
            None
        }
    }

    fn fill(&mut self, dc: usize, r: [i32; 4], c: u32) {
        self.canvas(dc, |p, w, h| {
            let (x0, x1) = (r[0].clamp(0, w) as usize, r[2].clamp(0, w) as usize);
            for y in r[1].clamp(0, h)..r[3].clamp(0, h) {
                if x0 < x1 {
                    let o = (y * w) as usize;
                    p[o + x0..o + x1].fill(c);
                }
            }
        });
    }
}

pub fn dc_window(dc: usize) -> Option<(Handle, i32, i32)> {
    with(|gui| {
        if let Some(Gdi::Dc { win, .. }) = gui.gdi.get(&dc) {
            gui.wins.get(win).map(|w| (*win, w.width, w.height))
        } else {
            None
        }
    })
}

pub fn present(h: Handle, px: &[u32], w: i32, ht: i32, sync: bool) {
    let mut l = G.lock().unwrap();
    let end = Instant::now() + Duration::from_millis(100);
    while sync
        && l.as_ref()
            .unwrap()
            .wins
            .get(&h)
            .is_some_and(|w| w.surface.frame != 0)
    {
        let now = Instant::now();
        if now >= end {
            break;
        }
        l = WAKE.wait_timeout(l, end - now).unwrap().0;
    }
    let gui = l.as_mut().unwrap();
    let Some(x) = gui.wins.get_mut(&h) else {
        return;
    };
    if (x.width, x.height) != (w, ht) {
        return;
    }
    let n = w as usize;
    for (y, row) in x.pixels.chunks_exact_mut(n).enumerate() {
        let o = (ht as usize - 1 - y) * n;
        row.copy_from_slice(&px[o..o + n]);
    }
    x.dirty = false;
    if sync && x.surface.frame == 0 && x.surface.ready {
        if let Some(wire) = gui.wire.as_mut() {
            let i = wire.new_id();
            wire.req(x.surface.surface, 3, &[U(i)]);
            x.surface.frame = i;
        }
    }
    gui.show(h);
}

fn scan(k: u32) -> isize {
    (match k {
        96 => 0x11c,
        97 => 0x11d,
        98 => 0x135,
        100 => 0x138,
        102 => 0x147,
        103 => 0x148,
        104 => 0x149,
        105 => 0x14b,
        106 => 0x14d,
        107 => 0x14f,
        108 => 0x150,
        109 => 0x151,
        110 => 0x152,
        111 => 0x153,
        125 => 0x15b,
        k => k & 0xff,
    }) as isize
}

fn waiting(me: u32) -> bool {
    with(|gui| {
        let d = gui
            .wins
            .values()
            .any(|w| w.tid == me && w.dirty && w.visible);
        let queues = gui.queues.entry(me).or_default();
        d || !queues.messages.is_empty()
            || queues.quit.is_some()
            || queues.timers.iter().any(|t| t.3 <= Instant::now())
    })
}

fn rgb(c: u32) -> u32 {
    0xff00_0000 | (c & 0xff) << 16 | c & 0xff00 | c >> 16 & 0xff
}

fn virtual_key(k: u32) -> Option<u8> {
    const A: &[u8] = b"\x001234567890";
    const Q: &[u8] = b"QWERTYUIOP\xdb\xdd";
    const S: &[u8] = b"ASDFGHJKL\xba\xde\xc0";
    const Z: &[u8] = b"\xdcZXCVBNM\xbc\xbe\xbf";
    Some(match k {
        1 => 0x1b,
        2..=11 => A[k as usize - 1],
        12 => 0xbd,
        13 => 0xbb,
        14 => 8,
        15 => 9,
        16..=27 => Q[k as usize - 16],
        28 | 96 => 13,
        29 | 97 => 0x11,
        30..=41 => S[k as usize - 30],
        42 | 54 => 0x10,
        43..=53 => Z[k as usize - 43],
        55 => 0x6a,
        56 | 100 => 0x12,
        57 => 0x20,
        58 => 0x14,
        59..=68 => 0x70 + k as u8 - 59,
        87 => 0x7a,
        88 => 0x7b,
        71..=73 => 0x67 + k as u8 - 71,
        74 => 0x6d,
        75..=77 => 0x64 + k as u8 - 75,
        78 => 0x6b,
        79..=81 => 0x61 + k as u8 - 79,
        82 => 0x60,
        83 => 0x6e,
        98 => 0x6f,
        102 => 0x24,
        103 => 0x26,
        104 => 0x21,
        105 => 0x25,
        106 => 0x27,
        107 => 0x23,
        108 => 0x28,
        109 => 0x22,
        110 => 0x2d,
        111 => 0x2e,
        125 => 0x5b,
        _ => return None,
    })
}

fn typed(value: u8, shift: bool, caps: bool) -> Option<u16> {
    let letter = match value {
        8 | 9 | 13 | 27 | 32 => value,
        b'A'..=b'Z' => {
            if shift != caps {
                value
            } else {
                value + 32
            }
        }
        b'0'..=b'9' => {
            if shift {
                b")!@#$%^&*("[value as usize - 48]
            } else {
                value
            }
        }
        0x60..=0x69 => value - 0x30,
        _ => {
            let i = [
                0xba, 0xbb, 0xbc, 0xbd, 0xbe, 0xbf, 0xc0, 0xdb, 0xdc, 0xdd, 0xde,
            ]
            .iter()
            .position(|x| *x == value)?;
            if shift {
                b":+<_>?~{|}\""[i]
            } else {
                b";=,-./`[\\]'"[i]
            }
        }
    };
    Some(letter as u16)
}

fn call(h: Handle, m: u32, wp: usize, lp: isize) -> isize {
    let p = with(|g| g.wins.get(&h).map(|w| w.proc_));
    match p {
        Some(p) if p != 0 => unsafe { std::mem::transmute::<usize, Proc>(p)(h, m, wp, lp) },
        _ => 0,
    }
}

unsafe fn put_msg(o: usize, message: &Msg) {
    let p = with(|g| g.mouse);
    write_at(o, message.w);
    write_at(o + 8, message.message);
    write_at(o + 16, message.wparam);
    write_at(o + 24, message.lparam);
    write_at(o + 32, message.time);
    write_at(o + 36, p.0);
    write_at(o + 40, p.1);
}

fn next(remove: bool, wait: bool, range: (u32, u32), only: Handle) -> Option<Msg> {
    let me = gettid();
    let mut lock = G.lock().unwrap();
    loop {
        let gui = lock.get_or_insert_with(|| Gui {
            next: 0x10100,
            keys: vec![0; 256],
            screen: (1920, 1080, 60),
            ..Default::default()
        });
        let fits = |m: u32, w: Handle| {
            (range == (0, 0) || (range.0..=range.1).contains(&m)) && (only == 0 || only == w)
        };
        let queues = gui.queues.entry(me).or_default();
        if let Some(i) = queues.messages.iter().position(|m| fits(m.message, m.w)) {
            return if remove {
                queues.messages.remove(i)
            } else {
                Some(queues.messages[i])
            };
        }
        if let Some(quit) = queues.quit {
            if remove {
                queues.quit = None;
            }
            return Some(Msg {
                message: 0x12,
                wparam: quit as usize,
                ..Default::default()
            });
        }
        if let Some((h, _)) = gui
            .wins
            .iter()
            .find(|(h, w)| w.tid == me && w.dirty && w.visible && fits(15, **h))
        {
            return Some(Msg {
                w: *h,
                message: 15,
                time: ticks(),
                ..Default::default()
            });
        }
        let now = Instant::now();
        if let Some(timers) = queues
            .timers
            .iter_mut()
            .find(|t| t.3 <= now && fits(0x113, t.0))
        {
            if remove {
                timers.3 = (timers.3 + timers.2).max(now);
            }
            return Some(Msg {
                w: timers.0,
                message: 0x113,
                wparam: timers.1,
                lparam: timers.4 as isize,
                time: ticks(),
            });
        }
        if !wait {
            return None;
        }
        let due = queues.timers.iter().map(|t| t.3).min();
        lock = match due {
            Some(start) => {
                WAKE.wait_timeout(lock, start.saturating_duration_since(now))
                    .unwrap()
                    .0
            }
            None => WAKE.wait(lock).unwrap(),
        };
    }
}

unsafe fn class_key(count: *const u16) -> String {
    if (count as usize) < 0x10000 {
        format!("#{}", count as usize)
    } else {
        wstr(count).to_lowercase()
    }
}

unsafe fn z16(pointer: usize) -> Vec<u16> {
    if pointer < 0x10000 {
        vec![0]
    } else {
        wide(&astr(pointer as *const u8))
            .into_iter()
            .chain([0])
            .collect()
    }
}

fn text(pointer: usize, w: &[u16]) -> *const u16 {
    if pointer < 0x10000 {
        pointer as *const u16
    } else {
        w.as_ptr()
    }
}

unsafe fn register(count: *const u16, p: usize, brush: usize) -> u16 {
    let key = class_key(count);
    with(|gui| {
        if gui.classes.iter().any(|c| c.name == key) {
            set_error(1410);
            return 0;
        }
        let atom = 0xc000 + gui.classes.len() as u16;
        gui.classes.push(Class {
            name: key,
            atom,
            wproc: p,
            brush,
        });
        atom
    })
}

unsafe fn blit(dc: usize, d: [i32; 4], s: [i32; 4], get: impl Fn(i32, i32) -> u32) {
    with(|gui| {
        gui.canvas(dc, |p, w, h| {
            for y in 0..d[3] {
                let ty = d[1] + y;
                if ty < 0 || ty >= h {
                    continue;
                }
                let sy = s[1] + (y as i64 * s[3] as i64 / d[3] as i64) as i32;
                for x in 0..d[2] {
                    let tx = d[0] + x;
                    if tx < 0 || tx >= w {
                        continue;
                    }
                    p[(ty * w + tx) as usize] =
                        0xff00_0000 | get(s[0] + (x as i64 * s[2] as i64 / d[2] as i64) as i32, sy);
                }
            }
        })
    });
}

unsafe fn dib(dc: usize, d: [i32; 4], s: [i32; 4], bits: usize, bi: usize) -> i32 {
    let (w, h, bpp, comp) = (
        read_at::<i32>(bi + 4),
        read_at::<i32>(bi + 8),
        read_at::<u16>(bi + 14) as usize,
        read_at::<u32>(bi + 16),
    );
    if !matches!(bpp, 24 | 32) || !matches!(comp, 0 | 3) || d[2] <= 0 || d[3] <= 0 || bits == 0 {
        return 0;
    }
    let (stride, up, ah) = ((w as usize * bpp / 8 + 3) & !3, h > 0, h.abs());
    let sy0 = if up { ah - s[1] - s[3] } else { s[1] };
    blit(dc, d, [s[0], sy0, s[2], s[3]], |x, y| {
        if x < 0 || y < 0 || x >= w || y >= ah {
            0
        } else {
            let r = if up { ah - 1 - y } else { y } as usize;
            let p = bits + r * stride + x as usize * bpp / 8;
            if bpp == 32 {
                read_at::<u32>(p) & 0xff_ffff
            } else {
                read_at::<u16>(p) as u32 | (read_at::<u8>(p + 2) as u32) << 16
            }
        }
    });
    s[3]
}

fn new_dc(gui: &mut Gui, win: Handle) -> usize {
    let h = gui.handle();
    gui.gdi.insert(
        h,
        Gdi::Dc {
            win,
            bmp: 0,
            brush: 0,
            bk: 0xffff_ffff,
            fg: 0xff00_0000,
        },
    );
    h
}

fn screen() -> (i32, i32, i32) {
    with(|g| {
        g.connect();
        g.screen
    })
}

unsafe fn devmode(o: usize) {
    let s = screen();
    write_at(o + 72, 0x5c_0000u32);
    write_at(o + 168, 32u32);
    write_at(o + 172, s.0);
    write_at(o + 176, s.1);
    write_at(o + 184, s.2);
}

apis! {
    fn RegisterClassW(c: usize) -> u16 {
        register(read_at(c + 64), read_at(c + 8), read_at(c + 48))
    }

    fn RegisterClassExW(c: usize) -> u16 {
        register(read_at(c + 64), read_at(c + 8), read_at(c + 48))
    }

    fn UnregisterClassW(n: *const u16, i: usize) -> i32 {
        let k = class_key(n);
        with(|g| g.classes.retain(|c| c.name != k));
        1
    }

    fn CreateWindowExW(
        ex: u32,
        cls: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Handle,
        menu: usize,
        inst: usize,
        param: usize,
    ) -> Handle {
        let (key, text) = (class_key(cls), wstr(title));
        let (w, h) = (
            if w == i32::MIN { 800 } else { w.max(0) },
            if h == i32::MIN { 600 } else { h.max(0) },
        );
        let id = with(|gui| {
            let classes = gui
                .classes
                .iter()
                .find(|c| c.name == key || key == format!("#{}", c.atom))?;
            let (p, b) = (classes.wproc, classes.brush);
            let id = gui.handle();
            gui.wins.insert(
                id,
                Window {
                    proc_: p,
                    tid: gettid(),
                    title: text,
                    width: w,
                    height: h,
                    pixels: vec![0xff00_0000; (w * h) as usize],
                    dirty: true,
                    erase: true,
                    visible: false,
                    brush: b,
                    style: style & !0x1000_0000,
                    ex_style: ex,
                    id: menu,
                    parent,
                    longs: HashMap::new(),
                    surface: Surface::default(),
                },
            );
            Some(id)
        });
        let Some(id) = id else {
            set_error(1407);
            return 0;
        };
        let cs = [
            param,
            inst,
            menu,
            parent,
            (h as u32 as usize) | (w as u32 as usize) << 32,
            0,
            style as usize,
            title as usize,
            cls as usize,
            ex as usize,
        ];
        if call(id, 0x81, 0, cs.as_ptr() as isize) == 0
            || call(id, 1, 0, cs.as_ptr() as isize) == -1
        {
            DestroyWindow(id);
            return 0;
        }
        call(id, 5, 0, ((h as isize) << 16) | w as isize);
        if style & 0x1000_0000 != 0 {
            ShowWindow(id, 5);
        }
        id
    }

    fn ShowWindow(h: Handle, c: i32) -> i32 {
        let was = with(|gui| {
            let w = gui.wins.get_mut(&h)?;
            let was = w.visible;
            w.visible = c != 0;
            if w.visible != was {
                if c != 0 {
                    w.dirty = true;
                    w.style |= 0x1000_0000;
                } else {
                    w.style &= !0x1000_0000;
                }
                if w.style & 0x4000_0000 == 0 {
                    if c != 0 {
                        gui.connect();
                        let w = gui.wins.get_mut(&h).unwrap();
                        if let Some(c) = gui.wire.as_mut() {
                            w.surface = c.open(&gui.globals, &w.title);
                        }
                    } else {
                        let surface = std::mem::take(&mut w.surface);
                        if let Some(c) = gui.wire.as_mut() {
                            c.close_window(&surface);
                        }
                    }
                }
                WAKE.notify_all();
            }
            Some(was)
        });
        let Some(was) = was else {
            set_error(1400);
            return 0;
        };
        if was != (c != 0) {
            call(h, 0x18, (c != 0) as usize, 0);
        }
        was as i32
    }

    fn UpdateWindow(h: Handle) -> i32 {
        if with(|g| g.wins.get(&h).is_some_and(|w| w.dirty && w.visible)) {
            call(h, 15, 0, 0);
        }
        1
    }

    fn DestroyWindow(h: Handle) -> i32 {
        if !with(|g| g.wins.contains_key(&h)) {
            set_error(1400);
            return 0;
        }
        let kids: Vec<Handle> = with(|gui| {
            gui.wins
                .iter()
                .filter(|w| w.1.parent == h && w.1.style & 0x4000_0000 != 0)
                .map(|w| *w.0)
                .collect()
        });
        call(h, 2, 0, 0);
        for k in kids {
            DestroyWindow(k);
        }
        call(h, 0x82, 0, 0);
        with(|gui| {
            if let Some(w) = gui.wins.remove(&h) {
                if let Some(c) = gui.wire.as_mut() {
                    c.close_window(&w.surface);
                }
                if let Some(q) = gui.queues.get_mut(&w.tid) {
                    q.timers.retain(|t| t.0 != h);
                    q.messages.retain(|m| m.w != h);
                }
            }
            if gui.over == h {
                gui.over = 0;
            }
            if gui.focus == h {
                gui.focus = 0;
            }
            if gui.capture == h {
                gui.capture = 0;
            }
        });
        1
    }

    fn DefWindowProcW(h: Handle, m: u32, wp: usize, lp: isize) -> isize {
        match m {
            0x81 => 1,
            0x10 => {
                DestroyWindow(h);
                0
            }
            15 => {
                let mut ps = [0u8; 72];
                BeginPaint(h, ps.as_mut_ptr() as usize);
                EndPaint(h, ps.as_ptr() as usize);
                0
            }
            0x14 => with(|gui| {
                let b = gui.wins.get(&h).map_or(0, |w| w.brush);
                if b == 0 {
                    return 0;
                }
                let c = gui.color(b);
                gui.fill(wp, [0, 0, i32::MAX, i32::MAX], c);
                1
            }),
            0x0c => {
                let text = wstr(lp as *const u16);
                with(|gui| {
                    if let Some(w) = gui.wins.get_mut(&h) {
                        if let (Some(c), true) = (gui.wire.as_mut(), w.surface.top != 0) {
                            c.req(w.surface.top, 2, &[S(&text)]);
                            c.flush();
                        }
                        w.title = text;
                    }
                });
                1
            }
            _ => 0,
        }
    }

    fn DefWindowProcA(h: Handle, m: u32, wp: usize, lp: isize) -> isize {
        if m == 12 {
            let t = z16(lp as usize);
            return DefWindowProcW(h, m, wp, t.as_ptr() as isize);
        }
        DefWindowProcW(h, m, wp, lp)
    }

    fn RegisterClassA(c: usize) -> u16 {
        let n = z16(read_at(c + 64));
        register(text(read_at(c + 64), &n), read_at(c + 8), read_at(c + 48))
    }

    fn RegisterClassExA(c: usize) -> u16 {
        RegisterClassA(c)
    }

    fn UnregisterClassA(n: usize, i: usize) -> i32 {
        let w = z16(n);
        UnregisterClassW(text(n, &w), i)
    }

    fn CreateWindowExA(
        ex: u32,
        cls: usize,
        title: usize,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Handle,
        menu: usize,
        inst: usize,
        param: usize,
    ) -> Handle {
        let (c, t) = (z16(cls), z16(title));
        CreateWindowExW(
            ex,
            text(cls, &c),
            text(title, &t),
            style,
            x,
            y,
            w,
            h,
            parent,
            menu,
            inst,
            param,
        )
    }

    fn GetMessageA(o: usize, h: Handle, a: u32, b: u32) -> i32 {
        GetMessageW(o, h, a, b)
    }

    fn PeekMessageA(o: usize, h: Handle, a: u32, b: u32, f: u32) -> i32 {
        PeekMessageW(o, h, a, b, f)
    }

    fn DispatchMessageA(o: usize) -> isize {
        DispatchMessageW(o)
    }

    fn PostMessageA(h: Handle, m: u32, wp: usize, lp: isize) -> i32 {
        PostMessageW(h, m, wp, lp)
    }

    fn PostThreadMessageA(t: u32, m: u32, wp: usize, lp: isize) -> i32 {
        PostThreadMessageW(t, m, wp, lp)
    }

    fn SendMessageA(h: Handle, m: u32, wp: usize, lp: isize) -> isize {
        SendMessageW(h, m, wp, lp)
    }

    fn SetWindowTextA(h: Handle, s: usize) -> i32 {
        let w = z16(s);
        SetWindowTextW(h, w.as_ptr()) as i32
    }

    fn LoadCursorA(i: usize, n: usize) -> usize {
        let w = z16(n);
        LoadCursorW(i, text(n, &w) as _)
    }

    fn LoadIconA(i: usize, n: usize) -> usize {
        let w = z16(n);
        LoadIconW(i, text(n, &w) as _)
    }

    fn GetWindowLongPtrA(h: Handle, i: i32) -> usize {
        GetWindowLongPtrW(h, i) as usize
    }

    fn SetWindowLongPtrA(h: Handle, i: i32, v: usize) -> usize {
        SetWindowLongPtrW(h, i, v as _) as usize
    }

    fn GetWindowLongA(h: Handle, i: i32) -> i32 {
        GetWindowLongW(h, i) as i32
    }

    fn SetWindowLongA(h: Handle, i: i32, v: i32) -> i32 {
        SetWindowLongW(h, i, v as _) as i32
    }

    fn GetMessageW(o: usize, h: Handle, a: u32, b: u32) -> i32 {
        let m = next(true, true, (a, b), h).unwrap();
        put_msg(o, &m);
        (m.message != 0x12) as i32
    }

    fn PeekMessageW(o: usize, h: Handle, a: u32, b: u32, f: u32) -> i32 {
        match next(f & 1 != 0, false, (a, b), h) {
            Some(next) => {
                put_msg(o, &next);
                1
            }
            None => 0,
        }
    }

    fn DispatchMessageW(o: usize) -> isize {
        let (h, m, wp, lp): (Handle, u32, usize, isize) = (read_at(o), read_at(o + 8), read_at(o + 16), read_at(o + 24));
        if m == 0x113 && lp != 0 {
            std::mem::transmute::<isize, extern "win64" fn(Handle, u32, usize, u32)>(lp)(
                h,
                m,
                wp,
                ticks(),
            );
            return 0;
        }
        call(h, m, wp, lp)
    }

    fn TranslateMessage(o: usize) -> i32 {
        let (h, m, wp): (Handle, u32, usize) = (read_at(o), read_at(o + 8), read_at(o + 16));
        if m != 0x100 {
            return 0;
        }
        with(|gui| {
            if gui.keys[0x11] & 0x80 != 0 {
                return;
            }
            if let Some(letter) = typed(wp as u8, gui.keys[0x10] & 0x80 != 0, gui.keys[0x14] & 1 != 0) {
                if let Some(queues) = gui.queues.get_mut(&gettid()) {
                    queues.messages.push_front(Msg {
                        w: h,
                        message: 0x102,
                        wparam: letter as usize,
                        lparam: read_at(o + 24),
                        time: ticks(),
                    });
                }
            }
        });
        1
    }

    fn PostMessageW(h: Handle, m: u32, wp: usize, lp: isize) -> i32 {
        with(|g| g.post(h, m, wp, lp));
        1
    }

    fn PostThreadMessageW(t: u32, m: u32, wp: usize, lp: isize) -> i32 {
        with(|gui| {
            gui.queues.entry(t).or_default().messages.push_back(Msg {
                w: 0,
                message: m,
                wparam: wp,
                lparam: lp,
                time: ticks(),
            })
        });
        WAKE.notify_all();
        1
    }

    fn SendMessageW(h: Handle, m: u32, wp: usize, lp: isize) -> isize {
        call(h, m, wp, lp)
    }

    fn PostQuitMessage(c: i32) {
        with(|g| g.queues.entry(gettid()).or_default().quit = Some(c))
    }

    fn SetTimer(h: Handle, id: usize, ms: u32, f: usize) -> usize {
        with(|gui| {
            let queues = gui.queues.entry(gettid()).or_default();
            let id = if h == 0 { queues.timers.len() + 1 } else { id };
            queues.timers.retain(|t| (t.0, t.1) != (h, id));
            let d = Duration::from_millis(ms.max(1) as u64);
            queues.timers.push((h, id, d, Instant::now() + d, f));
            id
        })
    }

    fn KillTimer(h: Handle, id: usize) -> i32 {
        with(|gui| {
            gui.queues
                .entry(gettid())
                .or_default()
                .timers
                .retain(|t| (t.0, t.1) != (h, id))
        });
        1
    }

    fn InvalidateRect(h: Handle, r: usize, e: i32) -> i32 {
        with(|gui| {
            if let Some(w) = gui.wins.get_mut(&h) {
                w.dirty = true;
                w.erase |= e != 0;
                WAKE.notify_all();
            }
        });
        1
    }

    fn ValidateRect(h: Handle, r: usize) -> i32 {
        with(|gui| {
            if let Some(w) = gui.wins.get_mut(&h) {
                w.dirty = false;
            }
        });
        1
    }

    fn BeginPaint(h: Handle, ps: usize) -> usize {
        let Some((dc, e, w, ht)) = with(|gui| {
            let dc = new_dc(gui, h);
            let w = gui.wins.get_mut(&h)?;
            w.dirty = false;
            Some((dc, std::mem::take(&mut w.erase), w.width, w.height))
        }) else {
            return 0;
        };
        let left = if e {
            (call(h, 0x14, dc, 0) == 0) as i32
        } else {
            0
        };
        std::ptr::write_bytes(ps as *mut u8, 0, 72);
        write_at(ps, dc);
        write_at(ps + 8, left);
        write_at(ps + 12, [0, 0, w, ht]);
        dc
    }

    fn EndPaint(h: Handle, ps: usize) -> i32 {
        with(|g| {
            g.gdi.remove(&read_at::<usize>(ps));
            g.show(h);
        });
        1
    }

    fn GetDC(h: Handle) -> usize {
        with(|g| new_dc(g, h))
    }

    fn ReleaseDC(h: Handle, dc: usize) -> i32 {
        with(|g| {
            g.gdi.remove(&dc);
            g.show(h);
        });
        1
    }

    fn GetClientRect(h: Handle, r: usize) -> i32 {
        with(|gui| match gui.wins.get(&h) {
            Some(w) => {
                write_at(r, [0, 0, w.width, w.height]);
                1
            }
            None => 0,
        })
    }

    fn GetWindowRect(h: Handle, r: usize) -> i32 {
        GetClientRect(h, r)
    }

    fn AdjustWindowRect(r: usize, s: u32, m: i32) -> i32 {
        1
    }

    fn AdjustWindowRectEx(r: usize, s: u32, m: i32, ex: u32) -> i32 {
        1
    }

    fn SetWindowPos(h: Handle, a: Handle, x: i32, y: i32, w: i32, ht: i32, f: u32) -> i32 {
        if f & 1 == 0 && with(|g| g.resize(h, w, ht)) {
            call(h, 5, 0, ((ht as isize) << 16) | w as isize);
        }
        if f & 0x40 != 0 {
            ShowWindow(h, 5);
        }
        if f & 0x80 != 0 {
            ShowWindow(h, 0);
        }
        1
    }

    fn MoveWindow(h: Handle, x: i32, y: i32, w: i32, ht: i32, r: i32) -> i32 {
        SetWindowPos(h, 0, x, y, w, ht, 0)
    }

    fn ClientToScreen(h: Handle, p: usize) -> i32 {
        1
    }

    fn ScreenToClient(h: Handle, p: usize) -> i32 {
        1
    }

    fn SetWindowTextW(h: Handle, t: *const u16) -> i32 {
        call(h, 0x0c, 0, t as isize);
        1
    }

    fn GetWindowLongPtrW(h: Handle, i: i32) -> isize {
        with(|gui| {
            gui.wins.get(&h).map_or(0, |w| match i {
                -4 => w.proc_ as isize,
                -16 => w.style as isize,
                -20 => w.ex_style as isize,
                -12 => w.id as isize,
                -8 => w.parent as isize,
                i => w.longs.get(&i).copied().unwrap_or(0),
            })
        })
    }

    fn SetWindowLongPtrW(h: Handle, i: i32, value: isize) -> isize {
        let old = GetWindowLongPtrW(h, i);
        with(|gui| {
            if let Some(w) = gui.wins.get_mut(&h) {
                match i {
                    -4 => w.proc_ = value as usize,
                    -16 => w.style = value as u32,
                    -20 => w.ex_style = value as u32,
                    i => {
                        w.longs.insert(i, value);
                    }
                }
            }
        });
        old
    }

    fn IsWindow(h: Handle) -> i32 {
        with(|g| g.wins.contains_key(&h)) as i32
    }

    fn IsWindowVisible(h: Handle) -> i32 {
        with(|g| g.wins.get(&h).is_some_and(|w| w.visible)) as i32
    }

    fn GetFocus() -> Handle {
        with(|g| g.focus)
    }

    fn SetFocus(h: Handle) -> Handle {
        with(|g| g.focus)
    }

    fn GetForegroundWindow() -> Handle {
        with(|g| g.focus)
    }

    fn SetForegroundWindow(h: Handle) -> i32 {
        1
    }

    fn SetCapture(h: Handle) -> Handle {
        with(|g| std::mem::replace(&mut g.capture, h))
    }

    fn ReleaseCapture() -> i32 {
        with(|g| g.capture = 0);
        1
    }

    fn GetCursorPos(p: usize) -> i32 {
        let m = with(|g| g.mouse);
        write_at(p, m.0);
        write_at(p + 4, m.1);
        1
    }

    fn GetKeyState(k: i32) -> i16 {
        with(|g| {
            let v = g.keys[k as usize & 255];
            (v & 1) as i16 | if v & 0x80 != 0 { i16::MIN } else { 0 }
        })
    }

    fn GetAsyncKeyState(k: i32) -> i16 {
        GetKeyState(k) & i16::MIN
    }

    fn LoadCursorW(i: usize, n: usize) -> usize {
        0x10001
    }

    fn LoadIconW(i: usize, n: usize) -> usize {
        0x10003
    }

    fn LoadImageW(i: usize, n: usize, k: u32, w: i32, h: i32, f: u32) -> usize {
        if k == 2 {
            0x10001
        } else {
            0x10003
        }
    }

    fn SetCursor(c: usize) -> usize {
        with(|gui| {
            let was = gui.hidden;
            if was != (c == 0) {
                gui.hidden = c == 0;
                if gui.over != 0 {
                    gui.cursor();
                }
            }
            if was {
                0
            } else {
                0x10001
            }
        })
    }

    fn ShowCursor(s: i32) -> i32 {
        SetCursor(s as usize);
        s - 1
    }

    fn GetSystemMetrics(i: i32) -> i32 {
        let s = screen();
        match i {
            0 | 16 | 78 => s.0,
            1 | 17 | 79 => s.1,
            11 | 12 | 13 | 14 => 32,
            49 | 50 => 16,
            43 => 3,
            19 | 75 | 80 => 1,
            _ => 0,
        }
    }

    fn GetSystemMetricsForDpi(i: i32, d: u32) -> i32 {
        GetSystemMetrics(i)
    }

    fn MessageBoxW(h: Handle, t: *const u16, c: *const u16, f: u32) -> i32 {
        eprintln!("[{}] {}", wstr(c), wstr(t));
        1
    }

    fn MessageBoxA(h: Handle, t: *const u8, c: *const u8, f: u32) -> i32 {
        eprintln!("[{}] {}", astr(c), astr(t));
        1
    }

    fn FillRect(dc: usize, r: usize, b: usize) -> i32 {
        with(|g| {
            let c = g.color(b);
            g.fill(dc, read_at(r), c);
        });
        1
    }

    fn CreateSolidBrush(c: u32) -> usize {
        with(|gui| {
            let h = gui.handle();
            gui.gdi.insert(h, Gdi::Brush(rgb(c)));
            h
        })
    }

    fn GetStockObject(i: i32) -> usize {
        with(|gui| {
            let h = 0x100 + i as usize;
            gui.gdi.entry(h).or_insert(match i {
                0 => Gdi::Brush(!0),
                1 => Gdi::Brush(0xffc0_c0c0),
                2 => Gdi::Brush(0xff80_8080),
                3 => Gdi::Brush(0xff40_4040),
                4 => Gdi::Brush(0xff00_0000),
                _ => Gdi::Other,
            });
            h
        })
    }

    fn DeleteObject(h: usize) -> i32 {
        with(|gui| {
            if h >= 0x10000 {
                gui.gdi.remove(&h);
            }
        });
        1
    }

    fn CreateCompatibleDC(dc: usize) -> usize {
        with(|g| new_dc(g, 0))
    }

    fn DeleteDC(dc: usize) -> i32 {
        with(|g| g.gdi.remove(&dc));
        1
    }

    fn CreateCompatibleBitmap(dc: usize, w: i32, h: i32) -> usize {
        with(|gui| {
            let mut own = vec![0u32; (w.max(1) * h.max(1)) as usize];
            let i = gui.handle();
            gui.gdi.insert(
                i,
                Gdi::Bitmap {
                    w,
                    h,
                    px: own.as_mut_ptr(),
                    own,
                },
            );
            i
        })
    }

    fn SelectObject(dc: usize, o: usize) -> usize {
        with(|gui| {
            let kind = match gui.gdi.get(&o) {
                Some(Gdi::Bitmap { own, .. }) => {
                    let _ = own.len();
                    1
                }
                Some(Gdi::Brush(_)) => 2,
                _ => 0,
            };
            if let Some(Gdi::Dc { bmp, brush, .. }) = gui.gdi.get_mut(&dc) {
                match kind {
                    1 => std::mem::replace(bmp, o),
                    2 => std::mem::replace(brush, o),
                    _ => 0,
                }
            } else {
                0
            }
        })
    }

    fn PatBlt(dc: usize, x: i32, y: i32, w: i32, h: i32, op: u32) -> i32 {
        with(|gui| {
            let b = if let Some(Gdi::Dc { brush, .. }) = gui.gdi.get(&dc) {
                *brush
            } else {
                0
            };
            let c = match op {
                0x42 => 0xff00_0000,
                0xff0062 => !0,
                _ => gui.color(b),
            };
            gui.fill(dc, [x, y, x + w, y + h], c);
        });
        1
    }

    fn BitBlt(
        dc: usize,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: usize,
        sx: i32,
        sy: i32,
        op: u32,
    ) -> i32 {
        if src == 0 {
            return PatBlt(dc, x, y, w, h, op);
        }
        StretchBlt(dc, x, y, w, h, src, sx, sy, w, h, op)
    }

    fn StretchBlt(
        dc: usize,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: usize,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
        op: u32,
    ) -> i32 {
        if w <= 0 || h <= 0 {
            return 0;
        }
        let Some((p, pw, ph)) = with(|g| g.canvas(src, |p, w, h| (p.to_vec(), w, h))) else {
            return 0;
        };
        blit(dc, [x, y, w, h], [sx, sy, sw, sh], |x, y| {
            if x < 0 || y < 0 || x >= pw || y >= ph {
                0
            } else {
                p[(y * pw + x) as usize]
            }
        });
        1
    }

    fn StretchDIBits(
        dc: usize,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
        bits: usize,
        bi: usize,
        use_: u32,
        op: u32,
    ) -> i32 {
        dib(dc, [x, y, w, h], [sx, sy, sw, sh], bits, bi)
    }

    fn SetBkColor(dc: usize, c: u32) -> u32 {
        with(|gui| {
            if let Some(Gdi::Dc { bk, .. }) = gui.gdi.get_mut(&dc) {
                std::mem::replace(bk, c)
            } else {
                !0
            }
        })
    }

    fn SetTextColor(dc: usize, c: u32) -> u32 {
        with(|gui| {
            if let Some(Gdi::Dc { fg, .. }) = gui.gdi.get_mut(&dc) {
                std::mem::replace(fg, c)
            } else {
                !0
            }
        })
    }

    fn EnumDisplayMonitors(dc: usize, r: usize, f: usize, p: isize) -> i32 {
        let s = screen();
        let r = [0, 0, s.0, s.1];
        std::mem::transmute::<usize, extern "win64" fn(usize, usize, *const i32, isize) -> i32>(f)(
            1,
            0,
            r.as_ptr(),
            p,
        );
        1
    }

    fn MonitorFromWindow(h: Handle, f: u32) -> usize {
        1
    }

    fn MonitorFromPoint(p: u64, f: u32) -> usize {
        1
    }

    fn GetMonitorInfoW(m: usize, o: usize) -> i32 {
        let s = screen();
        write_at(o + 4, [0, 0, s.0, s.1, 0, 0, s.0, s.1]);
        write_at(o + 36, 1u32);
        if read_at::<u32>(o) >= 104 {
            put_wide("\\\\.\\DISPLAY1", (o + 40) as *mut u16, 32);
        }
        1
    }

    fn EnumDisplayDevicesW(n: *const u16, i: u32, o: usize, f: u32) -> i32 {
        if i > 0 {
            return 0;
        }
        std::ptr::write_bytes((o + 4) as *mut u8, 0, 836);
        put_wide(
            if n.is_null() {
                "\\\\.\\DISPLAY1"
            } else {
                "\\\\.\\DISPLAY1\\Monitor0"
            },
            (o + 4) as *mut u16,
            32,
        );
        put_wide("yx screen", (o + 68) as *mut u16, 128);
        write_at(o + 324, if n.is_null() { 5u32 } else { 1 });
        1
    }

    fn EnumDisplaySettingsW(n: *const u16, i: u32, o: usize) -> i32 {
        if i > 0 && i < 0xffff_fffe {
            return 0;
        }
        devmode(o);
        1
    }

    fn EnumDisplaySettingsExW(n: *const u16, i: u32, o: usize, f: u32) -> i32 {
        EnumDisplaySettingsW(n, i, o)
    }

    fn ChangeDisplaySettingsExW(n: *const u16, m: usize, h: Handle, f: u32, p: usize) -> i32 {
        0
    }

    fn GetDeviceCaps(dc: usize, i: i32) -> i32 {
        let s = screen();
        match i {
            4 => s.0 * 254 / 960,
            6 => s.1 * 254 / 960,
            8 | 118 => s.0,
            10 | 117 => s.1,
            12 => 32,
            14 => 1,
            88 | 90 => 96,
            116 => s.2,
            _ => 0,
        }
    }

    fn GetDeviceGammaRamp(dc: usize, p: usize) -> i32 {
        for c in 0..3 {
            for i in 0..256usize {
                write_at(p + (c * 256 + i) * 2, (i * 257) as u16);
            }
        }
        1
    }

    fn SetDeviceGammaRamp(dc: usize, p: usize) -> i32 {
        1
    }

    fn CreateDCW(a: usize, b: usize, c: usize, d: usize) -> usize {
        CreateCompatibleDC(0)
    }

    fn SetProcessDPIAware() -> i32 {
        1
    }

    fn SetProcessDpiAwarenessContext(c: usize) -> i32 {
        1
    }

    fn EnableNonClientDpiScaling(h: Handle) -> i32 {
        1
    }

    fn GetDpiForWindow(h: Handle) -> u32 {
        96
    }

    fn AdjustWindowRectExForDpi(r: usize, s: u32, m: i32, ex: u32, d: u32) -> i32 {
        1
    }

    fn GetWindowLongW(h: Handle, i: i32) -> i32 {
        GetWindowLongPtrW(h, i) as i32
    }

    fn SetWindowLongW(h: Handle, i: i32, v: i32) -> i32 {
        SetWindowLongPtrW(h, i, v as isize) as i32
    }

    fn GetClassLongPtrW(h: Handle, i: i32) -> usize {
        0
    }

    fn SetPropW(h: Handle, n: *const u16, v: usize) -> i32 {
        let k = class_key(n);
        with(|g| g.props.insert((h, k), v));
        1
    }

    fn GetPropW(h: Handle, n: *const u16) -> usize {
        let k = class_key(n);
        with(|g| g.props.get(&(h, k)).copied().unwrap_or(0))
    }

    fn RemovePropW(h: Handle, n: *const u16) -> usize {
        let k = class_key(n);
        with(|g| g.props.remove(&(h, k)).unwrap_or(0))
    }

    fn GetWindowPlacement(h: Handle, o: usize) -> i32 {
        let mut r = [0i32; 4];
        GetClientRect(h, r.as_mut_ptr() as usize);
        write_at(o + 4, 0u32);
        write_at(o + 8, 1u32);
        write_at(o + 12, [-1i32; 4]);
        write_at(o + 28, r);
        1
    }

    fn SetWindowPlacement(h: Handle, o: usize) -> i32 {
        let r: [i32; 4] = read_at(o + 28);
        SetWindowPos(h, 0, r[0], r[1], r[2] - r[0], r[3] - r[1], 0)
    }

    fn BringWindowToTop(h: Handle) -> i32 {
        1
    }

    fn FlashWindow(h: Handle, i: i32) -> i32 {
        1
    }

    fn GetActiveWindow() -> Handle {
        GetFocus()
    }

    fn IsIconic(h: Handle) -> i32 {
        0
    }

    fn IsZoomed(h: Handle) -> i32 {
        0
    }

    fn SetLayeredWindowAttributes(h: Handle, k: u32, a: u8, f: u32) -> i32 {
        1
    }

    fn GetLayeredWindowAttributes(h: Handle, k: usize, a: usize, f: usize) -> i32 {
        0
    }

    fn WindowFromPoint(p: u64) -> Handle {
        with(|g| g.over)
    }

    fn SystemParametersInfoW(a: u32, b: u32, p: usize, f: u32) -> i32 {
        1
    }

    fn SetRect(r: usize, a: i32, b: i32, c: i32, d: i32) -> i32 {
        write_at(r, [a, b, c, d]);
        1
    }

    fn OffsetRect(r: usize, x: i32, y: i32) -> i32 {
        let q: [i32; 4] = read_at(r);
        write_at(r, [q[0] + x, q[1] + y, q[2] + x, q[3] + y]);
        1
    }

    fn PtInRect(r: usize, p: u64) -> i32 {
        let q: [i32; 4] = read_at(r);
        let (x, y) = (p as i32, (p >> 32) as i32);
        (x >= q[0] && x < q[2] && y >= q[1] && y < q[3]) as i32
    }

    fn CreateRectRgn(a: i32, b: i32, c: i32, d: i32) -> usize {
        with(|gui| {
            let h = gui.handle();
            gui.gdi.insert(h, Gdi::Other);
            h
        })
    }

    fn CreateBitmap(w: i32, h: i32, p: u32, b: u32, bits: usize) -> usize {
        CreateCompatibleBitmap(0, w, h)
    }

    fn CreateDIBSection(
        dc: usize,
        bi: usize,
        u: u32,
        out: *mut usize,
        s: usize,
        off: u32,
    ) -> usize {
        let (w, h) = (read_at::<i32>(bi + 4), read_at::<i32>(bi + 8).abs());
        let i = CreateCompatibleBitmap(dc, w, h);
        with(|gui| {
            if let Some(Gdi::Bitmap { px, .. }) = gui.gdi.get(&i) {
                if !out.is_null() {
                    *out = *px as usize;
                }
            }
        });
        i
    }

    fn CreateIconIndirect(i: usize) -> usize {
        0x10003
    }

    fn DestroyIcon(i: usize) -> i32 {
        1
    }

    fn DestroyCursor(i: usize) -> i32 {
        1
    }

    fn ClipCursor(r: usize) -> i32 {
        with(|g| {
            g.clip = r != 0;
            g.grab();
        });
        1
    }

    fn SetCursorPos(x: i32, y: i32) -> i32 {
        with(|g| {
            g.mouse = (x, y);
            g.frac = (0, 0);
        });
        1
    }

    fn TrackMouseEvent(t: usize) -> i32 {
        1
    }

    fn RegisterRawInputDevices(d: usize, n: u32, s: u32) -> i32 {
        for i in 0..n as usize {
            let p = d + i * 16;
            if read_at::<u32>(p) == 0x2_0001 {
                with(|g| {
                    g.connect();
                    g.raw = read_at::<u32>(p + 4) & 1 == 0
                });
            }
        }
        1
    }

    fn GetRawInputData(h: usize, c: u32, d: usize, n: *mut u32, hs: u32) -> u32 {
        let len = if c == 0x1000_0005 { 24 } else { 48 };
        if d == 0 {
            *n = len;
            return 0;
        }
        if h >> 40 != 1 || *n < len {
            return !0;
        }
        std::ptr::write_bytes(d as *mut u8, 0, len as usize);
        write_at(d + 4, 48u32);
        write_at(d + 8, 1usize);
        if len == 48 {
            write_at(d + 36, (h >> 16) as i16 as i32);
            write_at(d + 40, h as i16 as i32);
        }
        len
    }

    fn GetRawInputDeviceList(d: usize, n: *mut u32, s: u32) -> u32 {
        *n = 0;
        0
    }

    fn GetRawInputDeviceInfoA(h: usize, c: u32, d: usize, n: usize) -> u32 {
        !0
    }

    fn RegisterDeviceNotificationW(h: usize, f: usize, n: u32) -> usize {
        1
    }

    fn UnregisterDeviceNotification(h: usize) -> i32 {
        1
    }

    fn ChangeWindowMessageFilterEx(h: Handle, m: u32, a: u32, p: usize) -> i32 {
        1
    }

    fn MapVirtualKeyW(c: u32, t: u32) -> u32 {
        match t {
            0 | 4 => (1..126)
                .find(|k| virtual_key(*k) == Some(c as u8))
                .map_or(0, |k| scan(k) as u32 & 0xff),
            1 | 3 => (1..126)
                .find(|k| scan(*k) as u32 & 0xff == c & 0xff)
                .and_then(virtual_key)
                .unwrap_or(0) as u32,
            2 => typed(c as u8, true, false).unwrap_or(0) as u32,
            _ => 0,
        }
    }

    fn ToUnicode(v: u32, s: u32, k: *const u8, o: *mut u16, n: i32, f: u32) -> i32 {
        match typed(v as u8, !k.is_null() && *k.add(0x10) & 0x80 != 0, false) {
            Some(letter) if n > 0 && letter >= 32 => {
                *o = letter;
                if n > 1 {
                    *o.add(1) = 0;
                }
                1
            }
            _ => 0,
        }
    }

    fn GetMessageTime() -> i32 {
        ticks() as i32
    }

    fn WaitMessage() -> i32 {
        MsgWaitForMultipleObjects(0, std::ptr::null(), 0, u32::MAX, 0);
        1
    }

    fn MsgWaitForMultipleObjects(n: u32, h: *const usize, all: i32, ms: u32, mask: u32) -> u32 {
        let (me, end) = (
            gettid(),
            Instant::now() + Duration::from_millis(ms.min(1 << 30) as u64),
        );
        loop {
            if waiting(me) {
                return n;
            }
            if n > 0 {
                let r = crate::windows::kernel::WaitForMultipleObjects(n, h, all, 0);
                if r != 258 {
                    return r;
                }
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return 258;
            }
            let l = G.lock().unwrap();
            let _g = WAKE
                .wait_timeout(
                    l,
                    left.min(Duration::from_millis(if n > 0 { 1 } else { 10 })),
                )
                .unwrap();
        }
    }

    fn OpenClipboard(h: Handle) -> i32 {
        1
    }

    fn CloseClipboard() -> i32 {
        1
    }

    fn EmptyClipboard() -> i32 {
        1
    }

    fn GetClipboardData(f: u32) -> usize {
        0
    }

    fn SetClipboardData(f: u32, h: usize) -> usize {
        h
    }

    fn DragAcceptFiles(h: Handle, a: i32) {}

    fn DragQueryFileW(d: usize, i: u32, b: usize, n: u32) -> u32 {
        0
    }

    fn DragQueryPoint(d: usize, p: usize) -> i32 {
        0
    }

    fn DragFinish(d: usize) {}
}
