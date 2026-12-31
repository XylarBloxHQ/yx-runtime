mod ff;
mod gc;
mod hid;
pub mod pads;

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use super::objc::{cell, cfstr, class, objc_release, objc_retain, string, text, Id};
use crate::msg;
use crate::util::*;
use pads::{all, Pad};

macro_rules! sys {
    ($n:literal, ($($t:ty),*) -> $r:ty $(, $a:expr)*) => {{
        static F: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        let f = *F.get_or_init(|| crate::mac::api(concat!("_", $n)).unwrap_or(0));
        if f == 0 {
            std::mem::zeroed::<$r>()
        } else {
            std::mem::transmute::<usize, unsafe extern "C" fn($($t),*) -> $r>(f)($($a),*)
        }
    }};
}

use sys;

pub unsafe fn num(v: i64) -> Id {
    msg!(class("NSNumber"), "numberWithLongLong:", (i64) -> Id, v)
}

pub unsafe fn array(list: &[Id]) -> Id {
    msg!(
        class("NSArray"),
        "arrayWithObjects:count:",
        (*const Id, usize) -> Id,
        list.as_ptr(),
        list.len()
    )
}

pub unsafe fn dict() -> Id {
    msg!(class("NSMutableDictionary"), "dictionary", () -> Id)
}

pub unsafe fn put(object: Id, key: &str, value: Id) {
    if value != 0 {
        msg!(object, "setObject:forKey:", (Id, Id) -> (), value, cfstr(key));
    }
}

pub unsafe fn lookup(d: Id, k: &str) -> Id {
    msg!(d, "objectForKey:", (Id) -> Id, cfstr(k))
}

const NO_DEVICE: i32 = 0xe00002c0u32 as i32;
const BAD_ARGUMENT: i32 = 0xe00002c2u32 as i32;

#[derive(Clone)]
pub enum Entry {
    Computer,
    Screen,
    Pad(Arc<Pad>, u8),
    Iter(Arc<Mutex<Vec<Entry>>>),
}

struct Table {
    next: u32,
    map: Option<HashMap<u32, (Entry, u32)>>,
}

static TABLE: Mutex<Table> = Mutex::new(Table {
    next: 0x0b00_0003,
    map: None,
});

fn handle(entry: Entry) -> u32 {
    let mut table = TABLE.lock().unwrap();
    let n = table.next;
    table.next += 4;
    table.map.get_or_insert_default().insert(n, (entry, 1));
    n
}

pub fn entry(h: u32) -> Option<Entry> {
    TABLE
        .lock()
        .unwrap()
        .map
        .as_ref()?
        .get(&h)
        .map(|e| e.0.clone())
}

pub fn pad_handle(p: &Arc<Pad>) -> u32 {
    handle(Entry::Pad(p.clone(), 0))
}

#[allow(dead_code)]
pub fn screen() -> u32 {
    static S: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *S.get_or_init(|| handle(Entry::Screen))
}

impl Entry {
    fn registry_id(&self) -> u64 {
        match self {
            Entry::Computer => 0x1_0000_0100,
            Entry::Screen => 0x1_0000_0200,
            Entry::Pad(p, l) => 0x1_0001_0000 + p.id as u64 * 16 + *l as u64,
            Entry::Iter(_) => 0,
        }
    }

    unsafe fn props(&self) -> Id {
        match self {
            Entry::Computer => {
                let d = dict();
                put(d, "IOProviderClass", cfstr("IOPlatformExpertDevice"));
                d
            }
            Entry::Screen => {
                let d = dict();
                if let Some(v) = video_memory() {
                    put(d, "IOFBMemorySize", num(v as i64));
                }
                d
            }
            Entry::Pad(p, 0) => hid::props(p),
            Entry::Pad(pad, l) => {
                let d = dict();
                if pad.bus == 3 {
                    for (key, value) in [
                        ("idVendor", pad.vid),
                        ("idProduct", pad.pid),
                        ("bcdDevice", pad.ver),
                    ] {
                        put(d, key, num(value as i64));
                    }
                    put(d, "USB Product Name", string(&pad.name));
                    if !pad.maker.is_empty() {
                        put(d, "USB Vendor Name", string(&pad.maker));
                    }
                    let i = pad
                        .hid
                        .as_deref()
                        .map(|h| h.join("../bInterfaceNumber"))
                        .and_then(|f| std::fs::read_to_string(f).ok())
                        .and_then(|s| i64::from_str_radix(s.trim(), 16).ok());
                    if let (1, Some(i)) = (*l, i) {
                        put(d, "bInterfaceNumber", num(i));
                    }
                }
                d
            }
            Entry::Iter(_) => 0,
        }
    }

    unsafe fn fits(&self, m: Id) -> bool {
        let c = lookup(m, "IOProviderClass");
        if c != 0 {
            let c = text(c);
            let mine: &[&str] = match self {
                Entry::Computer => &["IOPlatformExpertDevice", "IOPlatformDevice", "IOService"],
                Entry::Screen => &["IOFramebuffer", "IOService"],
                Entry::Pad(..) => &["IOHIDDevice", "IOService"],
                _ => &[],
            };
            if !mine.contains(&c.as_str()) {
                return false;
            }
        }
        let i = lookup(m, "IORegistryEntryID");
        if i != 0 && msg!(i, "longLongValue", () -> i64) as u64 != self.registry_id() {
            return false;
        }
        if c == 0 && i == 0 {
            return false;
        }
        match self {
            Entry::Pad(p, 0) => hid::fits(p, m),
            _ => true,
        }
    }
}

unsafe fn matching(m: Id) -> Vec<Entry> {
    if m == 0 {
        return vec![];
    }
    let c = lookup(m, "IOProviderClass");
    let mut entries = vec![Entry::Computer, Entry::Screen];
    if c == 0 || ["IOHIDDevice", "IOService"].contains(&text(c).as_str()) {
        entries.extend(all().into_iter().map(|p| Entry::Pad(p, 0)));
    }
    entries.retain(|e| e.fits(m));
    entries
}

fn video_memory() -> Option<u64> {
    let f = std::fs::read_dir("/sys/class/drm")
        .ok()?
        .flatten()
        .filter_map(|entry| {
            std::fs::read_to_string(entry.path().join("device/mem_info_vram_total"))
                .ok()?
                .trim()
                .parse()
                .ok()
        })
        .max();
    if f.is_some() {
        return f.map(crate::mac::video_memory_budget);
    }
    let mut kb = 0i32;
    unsafe {
        if sys!("CGLGetCurrentContext", () -> usize) != 0 {
            sys!("glGetIntegerv", (u32, *mut i32) -> (), 0x9047, &mut kb);
            sys!("glGetError", () -> u32);
        }
    }
    (kb > 0).then(|| crate::mac::video_memory_budget(kb as u64 * 1024))
}

#[derive(Clone, Copy)]
struct Port {
    port: u32,
}

struct Note {
    id: i32,
    port: usize,
    gone: bool,
    dict: Id,
    function: usize,
    ctx: usize,
    iter: Arc<Mutex<Vec<Entry>>>,
    handle: u32,
    known: Vec<Arc<Pad>>,
}

static NOTES: Mutex<Vec<Note>> = Mutex::new(Vec::new());

fn news(pad: Option<&Arc<Pad>>) {
    if pad.is_some() {
        return;
    }
    let now = all();
    let mut notes = NOTES.lock().unwrap();
    for note in notes.iter_mut() {
        let (pads, b) = if note.gone {
            (&note.known, &now)
        } else {
            (&now, &note.known)
        };
        let new: Vec<Entry> = pads
            .iter()
            .filter(|p| !b.iter().any(|q| Arc::ptr_eq(p, q)))
            .map(|p| Entry::Pad(p.clone(), 0))
            .filter(|e| super::objc::pooled(|| unsafe { e.fits(note.dict) }))
            .collect();
        note.known = now.clone();
        if new.is_empty() {
            continue;
        }
        note.iter.lock().unwrap().extend(new);
        let m = [
            20u32,
            24,
            unsafe { read_at::<Port>(note.port).port },
            0,
            0,
            note.id as u32,
        ];
        unsafe {
            sys!(
                "mach_msg",
                (*const u32, i32, u32, u32, u32, u32, u32) -> i32,
                m.as_ptr(),
                0x11,
                24,
                0,
                0,
                0,
                0
            );
        }
    }
}

unsafe fn batteries() -> Vec<Id> {
    let r = |path: &Path, f: &str| {
        std::fs::read_to_string(path.join(f))
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };
    std::fs::read_dir("/sys/class/power_supply")
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| r(p, "type") == "Battery" && r(p, "scope") != "Device")
        .map(|path| {
            let d = dict();
            let text = r(&path, "status");
            put(d, "Name", cfstr("InternalBattery-0"));
            put(d, "Type", cfstr("InternalBattery"));
            put(d, "Transport Type", cfstr("Internal"));
            put(
                d,
                "Power Source State",
                cfstr(if text == "Discharging" {
                    "Battery Power"
                } else {
                    "AC Power"
                }),
            );
            put(
                d,
                "Is Charging",
                msg!(
                    class("NSNumber"),
                    "numberWithBool:",
                    (bool) -> Id,
                    text == "Charging"
                ),
            );
            put(
                d,
                "Is Present",
                msg!(class("NSNumber"), "numberWithBool:", (bool) -> Id, true),
            );
            if let Ok(c) = r(&path, "capacity").parse() {
                put(d, "Current Capacity", num(c));
            }
            put(d, "Max Capacity", num(100));
            d
        })
        .collect()
}

unsafe extern "C" fn nothing(_: usize) {}

mod api {
    use super::*;

    crate::apis_c! {
        fn IOObjectRetain(h: u32) -> i32 {
            match TABLE
                .lock()
                .unwrap()
                .map
                .get_or_insert_default()
                .get_mut(&h)
            {
                Some(map) => {
                    map.1 += 1;
                    0
                }
                None => BAD_ARGUMENT,
            }
        }

        fn IOObjectRelease(h: u32) -> i32 {
            let mut table = TABLE.lock().unwrap();
            let map = table.map.get_or_insert_default();
            let Some(e) = map.get_mut(&h) else {
                return BAD_ARGUMENT;
            };
            e.1 -= 1;
            let old = if e.1 == 0 { map.remove(&h) } else { None };
            drop(table);
            if let Some((Entry::Iter(_), _)) = old {
                NOTES.lock().unwrap().retain(|note| {
                    note.handle != h || {
                        objc_release(note.dict);
                        false
                    }
                });
            }
            0
        }

        fn IOObjectIsEqualTo(a: u32, b: u32) -> i32 {
            let same = || match (entry(a), entry(b)) {
                (Some(x), Some(y)) => x.registry_id() == y.registry_id() && x.registry_id() != 0,
                _ => false,
            };
            (a == b || same()) as i32
        }

        fn IOIteratorNext(i: u32) -> u32 {
            let Some(Entry::Iter(entries)) = entry(i) else {
                return 0;
            };
            let mut v = entries.lock().unwrap();
            if v.is_empty() {
                0
            } else {
                let e = v.remove(0);
                handle(e)
            }
        }

        fn IOIteratorIsValid(i: u32) -> i32 {
            matches!(entry(i), Some(Entry::Iter(_))) as i32
        }

        fn IOServiceMatching(n: *const u8) -> Id {
            let d = dict();
            put(d, "IOProviderClass", string(&astr(n)));
            objc_retain(d)
        }

        fn IORegistryEntryIDMatching(id: u64) -> Id {
            let d = dict();
            put(d, "IORegistryEntryID", num(id as i64));
            objc_retain(d)
        }

        fn IOServiceGetMatchingService(p: u32, m: Id) -> u32 {
            let v = matching(m);
            objc_release(m);
            v.into_iter().next().map_or(0, handle)
        }

        fn IOServiceGetMatchingServices(p: u32, m: Id, out: *mut u32) -> i32 {
            let entries = matching(m);
            objc_release(m);
            *out = handle(Entry::Iter(Arc::new(Mutex::new(entries))));
            0
        }

        fn IOServiceAddMatchingNotification(
            port: usize,
            kind: *const u8,
            m: Id,
            f: usize,
            ctx: usize,
            out: *mut u32,
        ) -> i32 {
            let gone = astr(kind) == "IOServiceTerminate";
            let known = all();
            let entries = if gone { vec![] } else { matching(m) };
            let iter = Arc::new(Mutex::new(entries));
            let handle = handle(Entry::Iter(iter.clone()));
            *out = handle;
            let mut notes = NOTES.lock().unwrap();
            let id = notes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
            notes.push(Note {
                id,
                port,
                gone,
                dict: m,
                function: f,
                ctx,
                iter,
                handle,
                known,
            });
            drop(notes);
            pads::hear(news);
            0
        }

        fn IONotificationPortCreate(p: u32) -> usize {
            let mut port = 0u32;
            if crate::mac::api("_mach_msg").is_none()
                || crate::mac::api("_mach_port_allocate").is_none()
            {
                return 0;
            }
            let me = sys!("mach_task_self", () -> u32);
            if sys!(
                "mach_port_allocate",
                (u32, u32, *mut u32) -> i32,
                me,
                1,
                &mut port
            ) != 0
                || port == 0
            {
                return 0;
            }
            Box::into_raw(Box::new(Port { port })) as usize
        }

        fn IONotificationPortDestroy(pointer: usize) {
            if pointer == 0 {
                return;
            }
            NOTES.lock().unwrap().retain(|note| {
                note.port != pointer || {
                    objc_release(note.dict);
                    false
                }
            });
            let port = Box::from_raw(pointer as *mut Port);
            let me = sys!("mach_task_self", () -> u32);
            sys!(
                "mach_port_mod_refs",
                (u32, u32, u32, i32) -> i32,
                me,
                port.port,
                1,
                -1
            );
        }

        fn IONotificationPortGetMachPort(p: usize) -> u32 {
            if p == 0 {
                0
            } else {
                read_at::<Port>(p).port
            }
        }

        fn IODispatchCalloutFromMessage(x: usize, m: *const i32, port: usize) {
            let id = *m.add(5);
            let notes = NOTES
                .lock()
                .unwrap()
                .iter()
                .find(|n| n.id == id && n.port == port)
                .map(|n| (n.function, n.ctx, n.handle));
            if let Some((f, ctx, i)) = notes {
                std::mem::transmute::<usize, unsafe extern "C" fn(usize, u32)>(f)(ctx, i);
            }
        }

        fn IORegistryEntryCreateCFProperty(h: u32, k: Id, a: usize, o: u32) -> Id {
            let Some(e) = entry(h) else { return 0 };
            let d = e.props();
            objc_retain(msg!(d, "objectForKey:", (Id) -> Id, k))
        }

        fn IORegistryEntryCreateCFProperties(h: u32, out: *mut Id, a: usize, o: u32) -> i32 {
            *out = 0;
            let Some(e) = entry(h) else {
                return BAD_ARGUMENT;
            };
            *out = objc_retain(e.props());
            if *out == 0 {
                NO_DEVICE
            } else {
                0
            }
        }

        fn IORegistryEntryFromPath(p: u32, path: *const u8) -> u32 {
            0
        }

        fn IORegistryEntryGetParentEntry(h: u32, plane: *const u8, out: *mut u32) -> i32 {
            *out = 0;
            match entry(h) {
                Some(Entry::Pad(pad, l)) if l < 2 => {
                    *out = handle(Entry::Pad(pad, l + 1));
                    0
                }
                _ => NO_DEVICE,
            }
        }

        fn IORegistryEntryGetRegistryEntryID(h: u32, out: *mut u64) -> i32 {
            match entry(h) {
                Some(entry) => {
                    *out = entry.registry_id();
                    0
                }
                None => BAD_ARGUMENT,
            }
        }

        fn IOPSCopyPowerSourcesInfo() -> Id {
            objc_retain(array(&batteries()))
        }

        fn IOPSCopyPowerSourcesList(i: Id) -> Id {
            objc_retain(i)
        }

        fn IOPSGetPowerSourceDescription(i: Id, s: Id) -> Id {
            s
        }

        fn IOPSNotificationCreateRunLoopSource(f: usize, ctx: usize) -> Id {
            if !batteries().is_empty() {
                eprintln!(
                    "yx: IOPSNotificationCreateRunLoopSource: changes of the battery are not \
                     reported yet"
                );
            }
            let c = [0, 0, 0, 0, 0, 0, 0, 0, 0, nothing as *const () as usize];
            sys!(
                "CFRunLoopSourceCreate",
                (usize, i64, *const usize) -> Id,
                0,
                0,
                c.as_ptr()
            )
        }
    }
}

pub fn list(map: &mut HashMap<&'static str, usize>) {
    api::list(map);
    map.insert("kIOMasterPortDefault", cell(0));
    hid::list(map);
    ff::list(map);
    gc::constants(map);
}

pub fn register() {
    hid::register();
    gc::register();
}
