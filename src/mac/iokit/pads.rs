use crate::order::*;
use std::collections::HashMap;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64};
use std::sync::{Arc, Mutex, Once, Weak};

use crate::mac::system::thread_start;
use crate::sys::{self, Event};

#[cfg_attr(target_os = "freebsd", path = "pads/freebsd.rs")]
#[cfg_attr(target_os = "linux", path = "pads/linux.rs")]
mod nodes;

extern "C" {
    fn ioctl(fd: i32, r: usize, a: usize) -> i32;
}

pub struct Node {
    key: String,
    file: PathBuf,
    keys: Vec<u8>,
    axes: Vec<u8>,
}

pub struct Details {
    name: String,
    maker: String,
    ids: [u32; 4],
    hid: Option<PathBuf>,
    description: Vec<u8>,
    is_xbox: bool,
    has_usual_names: bool,
    only_numbers: bool,
    rumbles: bool,
    touchpads: Vec<PathBuf>,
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
    only_numbers: bool,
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

static QUEUE: AtomicI32 = AtomicI32::new(-1);

fn watch(file: i32, id: u64) {
    let what = sys::CAN_READ;
    sys::watch(QUEUE.load(Relaxed), file, Event { what, id });
}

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
    watch(fd, id);
}

pub fn all() -> Vec<Arc<Pad>> {
    static O: Once = Once::new();
    O.call_once(|| unsafe {
        let queue = sys::new_queue();
        QUEUE.store(queue, Relaxed);
        let news = nodes::news();
        if news >= 0 {
            watch(news, 0);
        }
        scan();
        std::thread::Builder::new()
            .name("controllers".into())
            .stack_size(128 << 10)
            .spawn(move || run(queue, news))
            .ok();
    });
    PADS.lock().unwrap().clone()
}

unsafe fn read_the_news(file: i32) -> bool {
    let mut bytes = [0u8; 4096];
    let mut has_news = false;
    loop {
        let size = sys::read(file, bytes.as_mut_ptr() as _, bytes.len());
        if size <= 0 {
            return has_news;
        }
        has_news |= nodes::is_news(&bytes[..size as usize]);
    }
}

fn look_again() {
    if scan() {
        say(None);
    }
}

unsafe fn run(queue: i32, news: i32) {
    const BETWEEN_LOOKS: u64 = 500_000_000;
    thread_start();
    let mut events = [Event::default(); 8];
    let mut b = [0u8; 4096];
    let usual_limit = nodes::LOOKS_WITHOUT_NEWS_EVERY.filter(|_| news < 0);
    let mut looks_left = 0;
    loop {
        let limit = if looks_left > 0 {
            Some(BETWEEN_LOOKS)
        } else {
            usual_limit
        };
        let count = sys::wait_for_events(queue, &mut events, limit);
        if count < 0 {
            if sys::errno() == sys::INTERRUPTED {
                continue;
            }
            return;
        }
        if count == 0 {
            looks_left = looks_left.max(1) - 1;
            look_again();
        }
        for x in &events[..count as usize] {
            let id = x.id;
            if id == 0 {
                if read_the_news(news) {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    read_the_news(news);
                    look_again();
                    looks_left = nodes::LOOKS_AFTER_NEWS - 1;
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
                sys::unwatch(queue, fd);
                continue;
            };
            let k = sys::read(fd, b.as_mut_ptr() as _, 4080);
            if k <= 0 {
                if k == 0 || sys::errno() != sys::TRY_AGAIN {
                    sys::unwatch(queue, fd);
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
    let nodes = nodes::nodes();
    let known = PADS.lock().unwrap().clone();
    let is_pad = |node: &&Node| {
        let has_buttons = (0x120..0x140).any(|key| has(&node.keys, key));
        has_buttons && has(&node.axes, 0)
    };
    let pad = |node: &Node| {
        let old = known.iter().find(|pad| pad.key == node.key);
        old.cloned().or_else(|| unsafe { open(node, &nodes) })
    };
    let found: Vec<Arc<Pad>> = nodes.iter().filter(is_pad).filter_map(pad).collect();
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

fn by_number(code: (u16, u16)) -> (u16, u16) {
    const KEY: u16 = 1;
    const AXIS: u16 = 3;
    const KEYS: [u16; 13] = [
        0x134, 0x130, 0x131, 0x133, 0x136, 0x137, 0x138, 0x139, 0x13a, 0x13b, 0x13d, 0x13e, 0x13c,
    ];
    match code {
        (KEY, number @ 0x120..0x12d) => (KEY, KEYS[number as usize - 0x120]),
        (AXIS, 2) => (AXIS, 3),
        (AXIS, 5) => (AXIS, 4),
        (AXIS, 3) => (AXIS, 2),
        (AXIS, 4) => (AXIS, 5),
        other => other,
    }
}

unsafe fn open(node: &Node, all: &[Node]) -> Option<Arc<Pad>> {
    const READ_AND_WRITE: i32 = 2;
    const READ: i32 = 0;
    let file = |path: &Path, way: i32| {
        let path = CString::new(path.to_string_lossy().as_bytes()).unwrap();
        sys::open(path.as_ptr(), way | sys::CLOSE_ON_START | sys::NEVER_WAIT)
    };
    let details = node.details(all)?;
    let (fields, usage, report_ids) = describe(&details.description);
    if details.hid.is_some() && !(usage.0 == 1 && matches!(usage.1, 4 | 5 | 8)) {
        return None;
    }

    let mut fd = file(&node.file, READ_AND_WRITE);
    if fd < 0 {
        fd = file(&node.file, READ);
    }
    if fd < 0 {
        return None;
    }
    let [bus, vid, pid, ver] = details.ids;
    let name = details.name;
    let kind = match (vid, pid) {
        (0x54c, 0xce6 | 0xdf2) => Kind::DualSense,
        (0x54c, _) => Kind::DualShock,
        (0x57e, _) => Kind::Switch,
        (0x45e, _) => Kind::Xbox,
        _ if details.is_xbox || name.contains("X-Box") || name.contains("Xbox") => Kind::Xbox,
        _ => Kind::Other,
    };
    let has_two_sticks_by_number = details.only_numbers && has(&node.axes, 2) && has(&node.axes, 3);
    let standard = |code: (u16, u16)| match code.0 {
        1 if details.only_numbers => by_number(code),
        3 if has_two_sticks_by_number => by_number(code),
        _ => code,
    };
    let mut keys = vec![0u8; node.keys.len().max(96)];
    for key in (0..0x300).filter(|key| has(&node.keys, *key)) {
        let (_, key) = standard((1, key));
        keys[key as usize / 8] |= 1 << (key % 8);
    }

    let layout = has(&keys, 0x130) && has(&node.axes, 1) && details.has_usual_names;
    let mut extra = vec![];
    if kind == Kind::DualShock || kind == Kind::DualSense {
        let files = details.touchpads.iter().map(|path| file(path, READ));
        extra.extend(files.filter(|file| *file >= 0));
    }
    let mut range = HashMap::new();
    let mut raw = HashMap::new();
    for axis in (0..0x40).filter(|axis| has(&node.axes, *axis)) {
        let mut facts = [0i32; 6];
        let question = nodes::AXIS + axis as usize;
        if ioctl(fd, question, facts.as_mut_ptr() as usize) < 0 {
            match node.axis_without_a_device(axis) {
                Some(other) => facts = other,
                None => continue,
            }
        }
        let code = standard((3, axis));
        range.insert(code.1, [facts[1], facts[2], facts[4]]);
        raw.insert(code, facts[0]);
    }
    let mut down = [0u8; 96];
    if ioctl(fd, nodes::KEYS_DOWN, down.as_mut_ptr() as usize) >= 0 {
        for key in (0..0x300).filter(|key| has(&down, *key)) {
            raw.insert(standard((1, key)), 1);
        }
    }

    static ID: AtomicU32 = AtomicU32::new(1);
    let pad = Arc::new(Pad {
        key: node.key.clone(),
        name,
        maker: details.maker,
        bus,
        vid,
        pid,
        ver,
        kind,
        layout,
        hid: details.hid,
        desc: details.description,
        usage,
        fields,
        report_ids,
        id: ID.fetch_add(1, Relaxed),
        fd,
        extra,
        only_numbers: details.only_numbers,
        alive: AtomicBool::new(true),
        range,
        keys,
        rumbles: details.rumbles,
        raw: Mutex::new(raw),
        values: [const { AtomicU32::new(0) }; COUNT],
        watched: AtomicBool::new(false),
        is_worn: false,
        rumble: AtomicI32::new(-1),
    });
    pad.settle();
    for f in std::iter::once(fd).chain(pad.extra.iter().copied()) {
        watch(f, f as u32 as u64);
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
            only_numbers: false,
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

    fn standard(&self, code: (u16, u16)) -> (u16, u16) {
        if self.only_numbers && (code.0 == 1 || self.has_two_sticks()) {
            by_number(code)
        } else {
            code
        }
    }

    fn has_two_sticks(&self) -> bool {
        self.range.contains_key(&3)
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
                    raw.insert(self.standard((t, letter)), value);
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

        let by_place = nodes::NAMES_FOLLOW_PLACES
            || matches!(self.kind, Kind::DualShock | Kind::DualSense | Kind::Switch);
        let (x, y) = if by_place {
            (0x134, 0x133)
        } else {
            (0x133, 0x134)
        };
        let (rx, ry, lt, rt) = if self.has_two_sticks() {
            (3, 4, 2, 5)
        } else {
            (2, 5, 10, 9)
        };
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
            if self.alive.load(Relaxed)
                && ioctl(self.fd, nodes::NEW_EFFECT, e.as_mut_ptr() as usize) >= 0
            {
                i16::from_ne_bytes([e[2], e[3]]) as i32
            } else {
                -1
            }
        }
    }

    pub fn forget(&self, id: i32) {
        unsafe {
            ioctl(self.fd, nodes::FORGET_EFFECT, id as usize);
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
        nodes::battery(self.hid.as_ref()?)
    }

    pub fn open_raw(&self) -> Option<i32> {
        const READ_AND_WRITE: i32 = 2;
        let path = nodes::raw_file(self.hid.as_ref()?)?;
        let path = CString::new(path.to_string_lossy().as_bytes()).ok()?;
        let way = READ_AND_WRITE | sys::CLOSE_ON_START | sys::NEVER_WAIT;
        let file = unsafe { sys::open(path.as_ptr(), way) };
        (file >= 0).then_some(file)
    }
}

#[cfg(test)]
#[test]
fn buttons_that_only_have_numbers() {
    assert_eq!(by_number((1, 0x121)), (1, 0x130));
    assert_eq!(by_number((1, 0x12c)), (1, 0x13c));
    assert_eq!(by_number((1, 0x12d)), (1, 0x12d));
    assert_eq!(by_number((3, 2)), (3, 3));
    assert_eq!(by_number((3, 16)), (3, 16));
}

#[cfg(test)]
#[test]
#[ignore = "needs a gamepad that is moved"]
fn a_real_gamepad() {
    let begun = std::time::Instant::now();
    let mut before = String::new();
    while begun.elapsed().as_secs() < 8 {
        let tell = |pad: &Arc<Pad>| {
            let values: Vec<_> = (0..COUNT)
                .filter(|place| pad.get(*place) != 0.0)
                .map(|place| (place, pad.get(place)))
                .collect();
            format!("{} {:?} {} {values:?}", pad.name, pad.kind, pad.layout)
        };
        let now = all().iter().map(tell).collect::<Vec<_>>().join("; ");
        if now != before {
            println!("{:.1} s: {now}", begun.elapsed().as_secs_f64());
            before = now;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}
