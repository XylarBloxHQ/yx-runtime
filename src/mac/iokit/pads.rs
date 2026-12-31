use crate::order::*;
use std::collections::HashMap;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64};
use std::sync::{Arc, Mutex, Once, Weak};

use crate::host::queue::{self, Event};
use crate::mac::system::thread_start;
use crate::sys;

extern "C" {
    fn inotify_init1(f: i32) -> i32;
    fn inotify_add_watch(fd: i32, p: *const u8, mask: u32) -> i32;
    fn ioctl(fd: i32, r: usize, a: usize) -> i32;
}

pub const A: usize = 0;
pub const B: usize = 1;
pub const X: usize = 2;
pub const Y: usize = 3;
pub const LB: usize = 4;
pub const RB: usize = 5;
pub const LT: usize = 6;
pub const RT: usize = 7;
pub const MENU: usize = 8;
pub const OPTIONS: usize = 9;
pub const HOME: usize = 10;
pub const L3: usize = 11;
pub const R3: usize = 12;
pub const UP: usize = 13;
pub const DOWN: usize = 14;
pub const LEFT: usize = 15;
pub const RIGHT: usize = 16;
pub const LX: usize = 17;
pub const LY: usize = 18;
pub const RX: usize = 19;
pub const RY: usize = 20;
pub const TOUCH: usize = 21;
pub const SHARE: usize = 22;
pub const P1: usize = 23;
pub const COUNT: usize = 27;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Xbox,
    DualShock,
    DualSense,
    Switch,
    Other,
}

#[derive(Clone, Debug)]
pub struct Field {
    pub page: u32,
    pub usage: u32,
    pub min: i32,
    pub max: i32,
    pub bits: u32,
    pub report: u32,
    pub dir: u32,
    pub event: (u16, u16),
}

pub struct Pad {
    pub key: String,
    pub name: String,
    pub maker: String,
    pub bus: u32,
    pub vid: u32,
    pub pid: u32,
    pub ver: u32,
    pub kind: Kind,
    pub layout: bool,
    pub hid: Option<PathBuf>,
    pub desc: Vec<u8>,
    pub usage: (u32, u32),
    pub fields: Vec<Field>,
    pub report_ids: bool,
    pub id: u32,
    fd: i32,
    extra: Vec<i32>,
    pub alive: AtomicBool,
    range: HashMap<u16, [i32; 3]>,
    keys: Vec<u8>,
    pub rumbles: bool,
    pub raw: Mutex<HashMap<(u16, u16), i32>>,
    pub values: [AtomicU32; COUNT],
    pub watched: AtomicBool,
    pub is_worn: bool,
    rumble: AtomicI32,
}

impl Drop for Pad {
    fn drop(&mut self) {
        unsafe {
            sys::close(self.fd);
            for f in &self.extra {
                sys::close(*f);
            }
        }
    }
}

fn root() -> Option<PathBuf> {
    std::env::var_os("YX_INPUT").map(PathBuf::from)
}

fn dirs() -> (PathBuf, PathBuf) {
    match root() {
        Some(r) => (r.join("sys"), r.join("dev")),
        None => ("/sys/class/input".into(), "/dev/input".into()),
    }
}

fn line(path: PathBuf) -> String {
    std::fs::read_to_string(path)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn hex(p: PathBuf) -> u32 {
    u32::from_str_radix(&line(p), 16).unwrap_or(0)
}

fn bits(path: PathBuf) -> Vec<u8> {
    line(path)
        .split_whitespace()
        .rev()
        .flat_map(|w| u64::from_str_radix(w, 16).unwrap_or(0).to_le_bytes())
        .collect()
}

fn has(b: &[u8], n: u16) -> bool {
    b.get(n as usize / 8).is_some_and(|v| v >> (n % 8) & 1 != 0)
}

fn describe(bytes: &[u8]) -> (Vec<Field>, (u32, u32), bool) {
    let (mut out, mut top, mut ids) = (vec![], (0, 0), false);
    let mut g = [0i64; 6];
    let mut stack = vec![];
    let (mut us, mut lo, mut hi): (Vec<u32>, u32, u32) = (vec![], 0, 0);
    let mut i = 0;
    let mut taken: Vec<(u16, u16)> = vec![];
    while i < bytes.len() {
        let h = bytes[i];
        i += 1;
        if h == 0xfe {
            i += 2 + bytes.get(i).copied().unwrap_or(0) as usize;
            continue;
        }
        let count = [0, 1, 2, 4][h as usize & 3];
        if i + count > bytes.len() {
            break;
        }
        let u = (0..count).fold(0u32, |a, k| a | (bytes[i + k] as u32) << (8 * k));
        let s = match count {
            1 => u as i8 as i64,
            2 => u as i16 as i64,
            _ => u as i32 as i64,
        };
        i += count;
        let full = |g: &[i64; 6]| {
            if count == 4 {
                u
            } else {
                (g[0] as u32) << 16 | u
            }
        };
        match h & 0xfc {
            0x04 => g[0] = u as i64,
            0x14 => g[1] = s,
            0x24 => g[2] = if g[1] >= 0 { u as i64 } else { s },
            0x74 => g[3] = u as i64,
            0x94 => g[4] = u as i64,
            0x84 => {
                g[5] = u as i64;
                ids = true;
            }
            0xa4 => stack.push(g),
            0xb4 => g = stack.pop().unwrap_or(g),
            0x08 => us.push(full(&g)),
            0x18 => lo = full(&g),
            0x28 => hi = full(&g),
            0xa0 => {
                if u == 1 && top == (0, 0) {
                    let t = us.last().copied().unwrap_or(lo);
                    top = (t >> 16, t & 0xffff);
                }
                (us, lo, hi) = (vec![], 0, 0);
            }
            0xc0 => (us, lo, hi) = (vec![], 0, 0),
            t @ (0x80 | 0x90 | 0xb0) => {
                if us.is_empty() && hi >= lo && lo != 0 {
                    us = (lo..=hi.min(lo + 255)).collect();
                }
                let dir = match t {
                    0x80 => 1,
                    0x90 => 129,
                    _ => 257,
                };

                if u & 3 == 2 {
                    for k in 0..g[4].clamp(0, 256) as usize {
                        let Some(x) = us.get(k).or(us.last()) else {
                            break;
                        };
                        let (page, usage) = (x >> 16, x & 0xffff);
                        let ev = if dir == 1 {
                            event(top.1, page, usage, &mut taken)
                        } else {
                            (0, 0)
                        };
                        out.push(Field {
                            page,
                            usage,
                            min: g[1] as i32,
                            max: g[2] as i32,
                            bits: g[3] as u32,
                            report: g[5] as u32,
                            dir,
                            event: ev,
                        });
                    }
                }
                (us, lo, hi) = (vec![], 0, 0);
            }
            _ => {}
        }
    }
    (out, top, ids)
}

fn event(app: u32, page: u32, usage: u32, taken: &mut Vec<(u16, u16)>) -> (u16, u16) {
    let mut e = match (page, usage) {
        (9, 1..=16) => (1, if app == 4 { 0x120 } else { 0x130 } + usage as u16 - 1),
        (9, 17..=80) => (1, 0x2c0 + usage as u16 - 17),
        (1, 0x30..=0x38) => (3, usage as u16 & 15),
        (1, 0x39) => (3, 0x10),
        (2, 0xba) => (3, 7),
        (2, 0xbb) => (3, 6),
        (2, 0xc4) => (3, 9),
        (2, 0xc5) => (3, 10),
        (2, 0xc8) => (3, 8),
        (6, 0x20) => (3, 0x20),
        _ => return (0, 0),
    };
    while taken.contains(&e) && e.1 < 0x2ff {
        e.1 += if e == (3, 0x10) { 2 } else { 1 };
    }
    taken.push(e);
    e
}

static PADS: Mutex<Vec<Arc<Pad>>> = Mutex::new(Vec::new());

type Hear = fn(Option<&Arc<Pad>>);

static HEAR: Mutex<Vec<Hear>> = Mutex::new(Vec::new());

pub fn hear(f: Hear) {
    let mut h = HEAR.lock().unwrap();
    if !h.iter().any(|x| *x as usize == f as usize) {
        h.push(f);
    }
}

fn say(pad: Option<&Arc<Pad>>) {
    let h = HEAR.lock().unwrap().clone();
    for f in h {
        f(pad);
    }
}

static WORN: Mutex<Option<Arc<Pad>>> = Mutex::new(None);

pub fn worn() -> Option<Arc<Pad>> {
    WORN.lock().unwrap().clone()
}

pub fn wear(pad: Option<Arc<Pad>>) {
    let old = std::mem::replace(&mut *WORN.lock().unwrap(), pad);
    if let Some(old) = old {
        old.alive.store(false, Relaxed);
    }
    say(None);
}

pub fn moved(pad: &Arc<Pad>, values: &[f32; COUNT]) {
    let mut changed = false;
    for (kept, value) in pad.values.iter().zip(values) {
        changed |= kept.swap(value.to_bits(), Relaxed) != value.to_bits();
    }
    if changed && pad.watched.load(Relaxed) {
        say(Some(pad));
    }
}

static WATCH_QUEUE: AtomicI32 = AtomicI32::new(-1);

pub trait Reader: Send + Sync {
    fn ready(&self);
}

static READERS: Mutex<Vec<(u64, Weak<dyn Reader>)>> = Mutex::new(Vec::new());

pub fn read_with(fd: i32, reader: Weak<dyn Reader>) {
    static N: AtomicU64 = AtomicU64::new(1 << 40);
    let id = N.fetch_add(1, Relaxed);
    let mut readers = READERS.lock().unwrap();
    readers.retain(|x| x.1.strong_count() > 0);
    readers.push((id, reader));
    drop(readers);
    queue::update(
        WATCH_QUEUE.load(Relaxed),
        fd,
        Event {
            what: queue::READ,
            id,
        },
    );
}

pub fn all() -> Vec<Arc<Pad>> {
    static O: Once = Once::new();
    O.call_once(|| unsafe {
        let error = queue::create();
        WATCH_QUEUE.store(error, Relaxed);
        let n = inotify_init1(crate::sys::CLOSE_ON_START_AND_NEVER_WAIT);
        let d = CString::new(dirs().1.to_string_lossy().as_bytes()).unwrap();
        inotify_add_watch(n, d.as_ptr() as *const u8, 0x100 | 0x200 | 0x40 | 0x80 | 4);
        queue::update(
            error,
            n,
            Event {
                what: queue::READ,
                id: 0,
            },
        );
        scan();
        std::thread::Builder::new()
            .name("controllers".into())
            .stack_size(128 << 10)
            .spawn(move || run(error, n))
            .ok();
    });
    PADS.lock().unwrap().clone()
}

unsafe fn run(e: i32, inotify: i32) {
    thread_start();
    let mut events = [Event::default(); 8];
    let mut b = [0u8; 4096];
    loop {
        let count = queue::wait(e, &mut events, None);
        if count < 0 {
            if sys::errno() == 4 {
                continue;
            }
            return;
        }
        for x in &events[..count as usize] {
            let id = x.id;
            if id == 0 {
                while sys::read(inotify, b.as_mut_ptr() as _, 4096) > 0 {}
                std::thread::sleep(std::time::Duration::from_millis(50));
                while sys::read(inotify, b.as_mut_ptr() as _, 4096) > 0 {}
                if scan() {
                    say(None);
                }
                continue;
            }
            if id >= 1 << 40 {
                let readers = READERS
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|r| r.0 == id)
                    .and_then(|r| r.1.upgrade());
                if let Some(r) = readers {
                    r.ready();
                }
                continue;
            }
            let fd = id as u32 as i32;
            let Some(pads) = PADS
                .lock()
                .unwrap()
                .iter()
                .find(|p| p.fd == fd || p.extra.contains(&fd))
                .cloned()
            else {
                queue::remove(e, fd);
                continue;
            };
            let k = sys::read(fd, b.as_mut_ptr() as _, 4080);
            if k <= 0 {
                if k == 0 || sys::errno() != 11 {
                    queue::remove(e, fd);
                }
                continue;
            }
            if pads.take(&b[..k as usize], fd == pads.fd) && pads.watched.load(Relaxed) {
                say(Some(&pads));
            }
        }
    }
}

fn scan() -> bool {
    let (sys_dir, dev_dir) = dirs();
    let mut nodes: Vec<String> = std::fs::read_dir(&sys_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with("event") && dev_dir.join(n).exists())
        .collect();
    nodes.sort_by_key(|n| (n.len(), n.clone()));
    let dir_of =
        |n: &str| std::fs::canonicalize(sys_dir.join(n).join("device")).unwrap_or_default();
    let mut found: Vec<Arc<Pad>> = vec![];
    let known = PADS.lock().unwrap().clone();
    for node in &nodes {
        let dir = dir_of(node);
        let key = dir.to_string_lossy().into_owned();
        let keys = bits(dir.join("capabilities/key"));
        let abs = bits(dir.join("capabilities/abs"));
        if !(0x120..0x140).any(|k| has(&keys, k)) || !has(&abs, 0) {
            continue;
        }
        if let Some(p) = known.iter().find(|p| p.key == key) {
            found.push(p.clone());
            continue;
        }
        if let Some(p) = unsafe { open(node, &dir, key, keys, &nodes, &dir_of) } {
            found.push(p);
        }
    }
    let changed =
        found.len() != known.len() || found.iter().zip(&known).any(|(a, b)| !Arc::ptr_eq(a, b));
    for pad in &known {
        if !found.iter().any(|f| Arc::ptr_eq(f, pad)) {
            pad.alive.store(false, Relaxed);
        }
    }
    *PADS.lock().unwrap() = found;
    changed
}

unsafe fn open(
    node: &str,
    path: &Path,
    key: String,
    keys: Vec<u8>,
    nodes: &[String],
    dir_of: &dyn Fn(&str) -> PathBuf,
) -> Option<Arc<Pad>> {
    let dev_dir = dirs().1;
    let file = |n: &str, f: i32| {
        let c = CString::new(dev_dir.join(n).to_string_lossy().as_bytes()).unwrap();
        sys::open(c.as_ptr(), f | 0x80800)
    };
    let real = std::fs::canonicalize(path.join("device")).ok();
    let hid = real
        .clone()
        .filter(|h| h.join("report_descriptor").exists());
    let desc = hid
        .as_ref()
        .and_then(|h| std::fs::read(h.join("report_descriptor")).ok())
        .unwrap_or_default();
    let (fields, usage, report_ids) = describe(&desc);
    if hid.is_some() && !(usage.0 == 1 && matches!(usage.1, 4 | 5 | 8)) {
        return None;
    }

    let mut fd = file(node, 2);
    if fd < 0 {
        fd = file(node, 0);
    }
    if fd < 0 {
        return None;
    }
    let id = |f: &str| hex(path.join("id").join(f));
    let (vid, pid) = (id("vendor"), id("product"));
    let driver = real
        .as_ref()
        .and_then(|r| std::fs::read_link(r.join("driver")).ok())
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let name = line(path.join("name"));
    let kind = match (vid, pid) {
        (0x54c, 0xce6 | 0xdf2) => Kind::DualSense,
        (0x54c, _) => Kind::DualShock,
        (0x57e, _) => Kind::Switch,
        (0x45e, _) => Kind::Xbox,
        _ if driver == "xpad" || name.contains("X-Box") || name.contains("Xbox") => Kind::Xbox,
        _ => Kind::Other,
    };

    let layout = has(&keys, 0x130)
        && has(&bits(path.join("capabilities/abs")), 1)
        && (driver != "hid-generic" || vid == 0x45e);
    let mut extra = vec![];
    if kind == Kind::DualShock || kind == Kind::DualSense {
        for n in nodes {
            let dir = dir_of(n);
            if n != node
                && real.is_some()
                && std::fs::canonicalize(dir.join("device")).ok() == real
                && line(dir.join("name")).contains("Touchpad")
            {
                let f = file(n, 0);
                if f >= 0 {
                    extra.push(f);
                }
            }
        }
    }
    let mut range = HashMap::new();
    let mut raw = HashMap::new();
    let fake: HashMap<u16, [i32; 6]> = if root().is_some() {
        line(path.join("absinfo"))
            .lines()
            .filter_map(|line| {
                let w: Vec<i32> = line
                    .split_whitespace()
                    .filter_map(|w| w.parse().ok())
                    .collect();
                Some((*w.first()? as u16, w.get(1..7)?.try_into().ok()?))
            })
            .collect()
    } else {
        HashMap::new()
    };
    let abs = bits(path.join("capabilities/abs"));

    for a in (0..0x40).filter(|a| has(&abs, *a)) {
        let mut i = [0i32; 6];
        if ioctl(fd, 0x80184540 + a as usize, i.as_mut_ptr() as usize) < 0 {
            match fake.get(&a) {
                Some(f) => i = *f,
                None => continue,
            }
        }
        range.insert(a, [i[1], i[2], i[4]]);
        raw.insert((3, a), i[0]);
    }
    let mut down = [0u8; 96];
    if ioctl(fd, 0x80604518, down.as_mut_ptr() as usize) >= 0 {
        for k in (0..0x300).filter(|k| has(&down, *k)) {
            raw.insert((1, k), 1);
        }
    }

    static ID: AtomicU32 = AtomicU32::new(1);
    let maker = line(hid.as_deref().unwrap_or(path).join("../../manufacturer"));
    let ff = has(&bits(path.join("capabilities/ff")), 0x50);
    let pad = Arc::new(Pad {
        key,
        name,
        maker,
        bus: id("bustype"),
        vid,
        pid,
        ver: id("version"),
        kind,
        layout,
        hid,
        desc,
        usage,
        fields,
        report_ids,
        id: ID.fetch_add(1, Relaxed),
        fd,
        extra,
        alive: AtomicBool::new(true),
        range,
        keys,
        rumbles: ff,
        raw: Mutex::new(raw),
        values: [const { AtomicU32::new(0) }; COUNT],
        watched: AtomicBool::new(false),
        is_worn: false,
        rumble: AtomicI32::new(-1),
    });
    pad.settle();
    for f in std::iter::once(fd).chain(pad.extra.iter().copied()) {
        queue::update(
            WATCH_QUEUE.load(Relaxed),
            f,
            Event {
                what: queue::READ,
                id: f as u32 as u64,
            },
        );
    }
    Some(pad)
}

impl Pad {
    pub fn worn(name: &str) -> Pad {
        Pad {
            key: String::new(),
            name: name.into(),
            maker: String::new(),
            bus: 0,
            vid: 0,
            pid: 0,
            ver: 0,
            kind: Kind::Other,
            layout: true,
            hid: None,
            desc: vec![],
            usage: (0, 0),
            fields: vec![],
            report_ids: false,
            id: 0,
            fd: -1,
            extra: vec![],
            alive: AtomicBool::new(true),
            range: HashMap::new(),
            keys: vec![],
            rumbles: true,
            raw: Mutex::default(),
            values: [const { AtomicU32::new(0) }; COUNT],
            watched: AtomicBool::new(false),
            is_worn: true,
            rumble: AtomicI32::new(-1),
        }
    }

    pub fn get(&self, i: usize) -> f32 {
        f32::from_bits(self.values[i].load(Relaxed))
    }

    pub fn has(&self, i: usize) -> bool {
        let k = |c| has(&self.keys, c);
        match i {
            HOME => k(0x13c),
            OPTIONS => k(0x13a),
            SHARE => self.kind == Kind::Xbox && k(0xa7),
            P1..=26 => k(0x2c4 + (i - P1) as u16),
            TOUCH => !self.extra.is_empty(),
            _ => true,
        }
    }

    fn take(&self, bytes: &[u8], main: bool) -> bool {
        let mut done = false;
        let mut raw = self.raw.lock().unwrap();
        for data in bytes.chunks_exact(24) {
            let (t, letter, value) = (
                u16::from_ne_bytes([data[16], data[17]]),
                u16::from_ne_bytes([data[18], data[19]]),
                i32::from_ne_bytes([data[20], data[21], data[22], data[23]]),
            );
            match (t, main) {
                (0, _) => done = true,
                (1 | 3, true) => {
                    raw.insert((t, letter), value);
                }
                (1, false) if letter == 0x110 => {
                    raw.insert((0xff, 0), value);
                }
                _ => {}
            }
        }
        drop(raw);
        if done {
            self.settle();
        }
        done
    }

    fn settle(&self) {
        let raw = self.raw.lock().unwrap();
        let key = |c: u16| (raw.get(&(1, c)).copied().unwrap_or(0) != 0) as u32 as f32;
        let put = |i: usize, v: f32| self.values[i].store((v + 0.0).to_bits(), Relaxed);
        let stick = |letter: u16| {
            let (Some([lo, hi, flat]), Some(value)) =
                (self.range.get(&letter), raw.get(&(3, letter)))
            else {
                return 0.0;
            };
            let mid = (*lo as f32 + *hi as f32) / 2.0;
            let half = (*hi as f32 - *lo as f32) / 2.0;
            let d = *value as f32 - mid;
            if half <= 0.0 || d.abs() <= *flat as f32 {
                return 0.0;
            }
            ((d.abs() - *flat as f32) / (half - *flat as f32)).min(1.0) * d.signum()
        };
        let pull = |letter: u16, k: u16| match (self.range.get(&letter), raw.get(&(3, letter))) {
            (Some([lo, hi, _]), Some(v)) if hi > lo => {
                ((v - lo) as f32 / (hi - lo) as f32).clamp(0.0, 1.0)
            }
            _ => key(k),
        };

        let (x, y) = if matches!(self.kind, Kind::DualShock | Kind::DualSense | Kind::Switch) {
            (0x134, 0x133)
        } else {
            (0x133, 0x134)
        };
        let twin = self.range.contains_key(&3);
        let (rx, ry, lt, rt) = if twin { (3, 4, 2, 5) } else { (2, 5, 10, 9) };
        for (i, letter) in [
            (A, 0x130),
            (B, 0x131),
            (X, x),
            (Y, y),
            (LB, 0x136),
            (RB, 0x137),
            (MENU, 0x13b),
            (OPTIONS, 0x13a),
            (HOME, 0x13c),
            (L3, 0x13d),
            (R3, 0x13e),
            (SHARE, 0xa7),
            (P1, 0x2c4),
            (P1 + 1, 0x2c5),
            (P1 + 2, 0x2c6),
            (P1 + 3, 0x2c7),
        ] {
            put(i, key(letter));
        }
        put(LT, pull(lt, 0x138));
        put(RT, pull(rt, 0x139));
        put(LX, stick(0));
        put(LY, -stick(1));
        put(RX, stick(rx));
        put(RY, -stick(ry));
        let hat = |c: u16| raw.get(&(3, c)).copied().unwrap_or(0);
        let b = |v: bool| v as u32 as f32;
        put(LEFT, b(hat(16) < 0).max(key(0x222)));
        put(RIGHT, b(hat(16) > 0).max(key(0x223)));
        put(UP, b(hat(17) < 0).max(key(0x220)));
        put(DOWN, b(hat(17) > 0).max(key(0x221)));
        put(TOUCH, b(raw.get(&(0xff, 0)).copied().unwrap_or(0) != 0));
    }

    pub fn field(&self, field: &Field) -> i32 {
        let raw = self.raw.lock().unwrap();
        let r = |c: (u16, u16)| raw.get(&c).copied().unwrap_or(0);
        if (field.page, field.usage) != (1, 0x39) {
            return r(field.event);
        }

        match (r(field.event).signum(), r((3, field.event.1 + 1)).signum()) {
            (0, -1) => field.min,
            (1, -1) => field.min + 1,
            (1, 0) => field.min + 2,
            (1, 1) => field.min + 3,
            (0, 1) => field.min + 4,
            (-1, 1) => field.min + 5,
            (-1, 0) => field.min + 6,
            (-1, -1) => field.min + 7,
            _ => field.max + 1,
        }
    }

    pub fn effect(&self, e: &mut [u8; 48]) -> i32 {
        unsafe {
            if self.alive.load(Relaxed) && ioctl(self.fd, 0x40304580, e.as_mut_ptr() as usize) >= 0
            {
                i16::from_ne_bytes([e[2], e[3]]) as i32
            } else {
                -1
            }
        }
    }

    pub fn forget(&self, id: i32) {
        unsafe {
            ioctl(self.fd, 0x40044581, id as usize);
        }
    }

    pub fn send(&self, code: u16, value: i32) -> bool {
        let mut e = [0u8; 24];
        e[16] = 0x15;
        e[18..20].copy_from_slice(&code.to_ne_bytes());
        e[20..].copy_from_slice(&value.to_ne_bytes());
        unsafe { sys::write(self.fd, e.as_ptr() as _, 24) == 24 }
    }

    pub fn shake(&self, strong: f32, weak: f32) -> bool {
        if self.is_worn {
            return crate::mac::vr::shake(strong, weak);
        }
        let id = self.rumble.load(Relaxed);
        if strong <= 0.0 && weak <= 0.0 {
            return id < 0 || self.send(id as u16, 0);
        }
        let mut e = [0u8; 48];
        e[0] = 0x50;
        e[2..4].copy_from_slice(&(id as i16).to_ne_bytes());
        for (i, v) in [strong, weak].iter().enumerate() {
            e[16 + i * 2..][..2]
                .copy_from_slice(&((v.clamp(0.0, 1.0) * 65535.0) as u16).to_ne_bytes());
        }
        let n = self.effect(&mut e);
        if n < 0 {
            return false;
        }
        self.rumble.store(n, Relaxed);
        self.send(n as u16, 1)
    }

    pub fn battery(&self) -> Option<(f32, i64)> {
        let path = std::fs::read_dir(self.hid.as_ref()?.join("power_supply"))
            .ok()?
            .flatten()
            .next()?
            .path();
        let c: f32 = line(path.join("capacity")).parse().ok()?;
        Some((
            c / 100.0,
            match line(path.join("status")).as_str() {
                "Charging" => 1,
                "Full" => 2,
                "Discharging" | "Not charging" => 0,
                _ => -1,
            },
        ))
    }

    pub fn open_raw(&self) -> Option<i32> {
        let h = std::fs::read_dir(self.hid.as_ref()?.join("hidraw"))
            .ok()?
            .flatten()
            .next()?
            .file_name();
        let dir = root().map_or("/dev".into(), |r| r.join("dev"));
        let c = CString::new(dir.join(h).to_string_lossy().as_bytes()).ok()?;
        let f = unsafe { sys::open(c.as_ptr(), 2 | 0x80800) };
        (f >= 0).then_some(f)
    }
}
