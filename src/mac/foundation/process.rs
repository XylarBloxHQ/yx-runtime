use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32};
use std::time::{Duration, SystemTime};

use super::*;
use crate::mac::cpu::clock;
use crate::mac::posix::info::VERSION;

pub const MACOS: [i64; 3] = [VERSION[0] as i64, VERSION[1] as i64, VERSION[2] as i64];
pub const BUILD: &str = "21H1320";

pub fn macos_text() -> String {
    if MACOS[2] == 0 {
        format!("{}.{}", MACOS[0], MACOS[1])
    } else {
        format!("{}.{}.{}", MACOS[0], MACOS[1], MACOS[2])
    }
}

fn arguments() -> Vec<String> {
    unsafe {
        crate::mac::system::ARGS.get().map_or(vec![], |a| {
            (0..a[0]).map(|i| astr(read_at(a[1] + i * 8))).collect()
        })
    }
}

fn cpus() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

fn memory() -> u64 {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|text| {
            text.lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())
        })
        .unwrap_or(0)
        * 1024
}

fn passwd() -> (String, String) {
    let id = std::os::unix::fs::MetadataExt::uid(&std::fs::metadata("/proc/self").unwrap());
    std::fs::read_to_string("/etc/passwd")
        .ok()
        .and_then(|text| {
            text.lines().find_map(|line| {
                let list: Vec<&str> = line.split(':').collect();
                (list.len() > 4 && list[2].parse() == Ok(id)).then(|| {
                    let name = list[4].split(',').next().unwrap();
                    (
                        list[0].to_string(),
                        if name.is_empty() {
                            list[0].into()
                        } else {
                            name.into()
                        },
                    )
                })
            })
        })
        .unwrap_or_default()
}

fn host() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .map_or("localhost".into(), |h| h.trim().to_string())
}

pub fn new_uuid() -> [u8; 16] {
    let mut b = [0u8; 16];
    unsafe {
        crate::sys::getrandom(b.as_mut_ptr() as *mut _, 16, 0);
    }
    b[6] = b[6] & 15 | 0x40;
    b[8] = b[8] & 63 | 0x80;
    b
}

pub fn uuid_text(b: &[u8; 16]) -> String {
    let h: String = b.iter().map(|b| format!("{b:02X}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}

fn uuid_read(text: &str) -> Option<[u8; 16]> {
    let parts: Vec<&str> = text.split('-').collect();
    if parts.iter().map(|p| p.len()).collect::<Vec<_>>() != [8, 4, 4, 4, 12] {
        return None;
    }
    let h: String = parts.concat();
    let mut b = [0; 16];
    for i in 0..16 {
        b[i] = u8::from_str_radix(h.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(b)
}

#[derive(Default)]
pub struct Uuid(std::cell::Cell<[u8; 16]>);

unsafe fn uuid(o: Id, b: [u8; 16]) -> Id {
    ivars::<Uuid>(o).0.set(b);
    o
}

#[derive(Default)]
pub struct InfoVars {
    name: Mutex<Option<String>>,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Version(i64, i64, i64);

type Stamp = Option<(SystemTime, u64)>;

struct Domain {
    map: Id,
    read: Stamp,
    dirty: Vec<String>,
}

static DOMAINS: Mutex<Option<HashMap<String, Domain>>> = Mutex::new(None);

static REGISTERED: Mutex<Vec<(String, Id)>> = Mutex::new(Vec::new());

const GLOBAL: &str = "NSGlobalDomain";

fn file(name: &str) -> PathBuf {
    PathBuf::from(home())
        .join("Library/Preferences")
        .join(format!(
            "{}.plist",
            if name == GLOBAL {
                ".GlobalPreferences"
            } else {
                name
            }
        ))
}

fn app_name() -> String {
    static N: OnceLock<String> = OnceLock::new();
    N.get_or_init(|| unsafe {
        let i = msg!(main_bundle(), "bundleIdentifier", () -> Id);
        if i != 0 {
            text(i)
        } else {
            last_part(&program_path().to_string_lossy()).to_string()
        }
    })
    .clone()
}

unsafe fn domain<R>(name: &str, f: impl FnOnce(&mut Domain) -> R) -> R {
    let mut domains = DOMAINS.lock().unwrap();
    let domain = domains
        .get_or_insert_default()
        .entry(name.into())
        .or_insert_with(|| {
            let path = file(name);
            let read = stamp(&path);
            Domain {
                read,
                map: load(&path),
                dirty: vec![],
            }
        });
    f(domain)
}

fn stamp(p: &std::path::Path) -> Stamp {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, std::os::unix::fs::MetadataExt::ino(&m)))
}

unsafe fn load(path: &std::path::Path) -> Id {
    pooled(|| {
        objc_retain(mutable_dict(
            &std::fs::read(path)
                .ok()
                .and_then(|b| plist_read(&b))
                .filter(|o| is!(*o, "NSDictionary"))
                .map_or(vec![], |o| pairs(o)),
        ))
    })
}

unsafe fn look(n: &str, k: &str) -> Id {
    let o = domain(n, |d| objc_retain(get(d.map, string(k))));
    auto(o)
}

fn save() {
    unsafe {
        pooled(|| {
            let mut domains = DOMAINS.lock().unwrap();
            for (name, domain) in domains.iter_mut().flatten() {
                let keys = std::mem::take(&mut domain.dirty);
                if keys.is_empty() {
                    continue;
                }
                let path = file(name);
                if stamp(&path) != domain.read {
                    let object = load(&path);
                    for key in &keys {
                        let k = string(key);
                        let v = get(domain.map, k);
                        if v == 0 {
                            msg!(object, "removeObjectForKey:", (Id) -> (), k);
                        } else {
                            msg!(object, "setObject:forKey:", (Id, Id) -> (), v, k);
                        }
                    }
                    objc_release(std::mem::replace(&mut domain.map, object));
                }
                if let Some(bytes) = plist_binary(domain.map) {
                    if !write_file(&path.to_string_lossy(), &bytes, true, 0) {
                        eprintln!("yx: the settings in {} could not be saved", path.display());
                    }
                }
                domain.read = stamp(&path);
            }
        })
    }
}

static WAITING: AtomicBool = AtomicBool::new(false);

fn save_later() {
    extern "C" fn at_end() {
        if DOMAINS
            .lock()
            .is_ok_and(|t| t.iter().flatten().any(|(_, d)| !d.dirty.is_empty()))
        {
            let _ = std::thread::Builder::new()
                .spawn(|| {
                    unsafe {
                        crate::mac::system::thread_start();
                    }
                    save();
                })
                .map(|t| t.join());
        }
    }

    static O: std::sync::Once = std::sync::Once::new();
    O.call_once(|| crate::mac::system::at_end(at_end as *const () as usize, 0));
    if !WAITING.swap(true, AcqRel) {
        let _ = std::thread::Builder::new().stack_size(128 << 10).spawn(|| {
            std::thread::sleep(Duration::from_millis(500));
            WAITING.store(false, Release);
            unsafe {
                crate::mac::system::thread_start();
            }
            save();
        });
    }
}

unsafe fn settled(value: Id) -> Option<Id> {
    if value == 0 {
        return Some(0);
    }
    if is!(value, "NSString")
        || is!(value, "NSNumber")
        || is!(value, "NSDate")
        || is!(value, "NSData")
    {
        return Some(auto(copy(value)));
    }
    plist_binary(value).and_then(|b| plist_read(&b))
}

unsafe fn put(name: &str, key: &str, value: Id) {
    let old = domain(name, |domain| {
        let o = objc_retain(get(domain.map, string(key)));
        if value == 0 {
            msg!(domain.map, "removeObjectForKey:", (Id) -> (), string(key));
        } else {
            msg!(domain.map, "setObject:forKey:", (Id, Id) -> (), value, string(key));
        }
        if value != o && !domain.dirty.iter().any(|x| x == key) {
            domain.dirty.push(key.into());
        }
        o
    });
    objc_release(old);
    save_later();
}

unsafe fn sync() {
    save();
    let names: Vec<String> = {
        let domains = DOMAINS.lock().unwrap();
        domains
            .iter()
            .flatten()
            .filter(|(n, d)| stamp(&file(n)) != d.read)
            .map(|(n, _)| n.clone())
            .collect()
    };
    for name in names {
        let path = file(&name);
        let read = stamp(&path);
        let m = load(&path);
        let old = domain(&name, |d| {
            d.read = read;
            std::mem::replace(&mut d.map, m)
        });
        objc_release(old);
    }
}

fn argument(key: &str) -> Id {
    static A: OnceLock<Vec<(String, Id)>> = OnceLock::new();
    let list = A.get_or_init(|| {
        let args = arguments();
        let mut v = vec![];
        let mut i = 1;
        while i + 1 < args.len() {
            if args[i].starts_with('-') && args[i].len() > 1 && !args[i + 1].starts_with('-') {
                unsafe {
                    let o =
                        plist_read(args[i + 1].as_bytes()).unwrap_or_else(|| string(&args[i + 1]));
                    v.push((args[i][1..].to_string(), objc_retain(o)));
                }
                i += 1;
            }
            i += 1;
        }
        v
    });
    list.iter().find(|x| x.0 == key).map_or(0, |x| x.1)
}

unsafe fn built_in(key: &str) -> Id {
    match key {
        "AppleLanguages" => msg!(cls!("NSLocale"), "preferredLanguages", () -> Id),
        "AppleLocale" => msg!(
            msg!(cls!("NSLocale"), "currentLocale", () -> Id),
            "localeIdentifier",
            () -> Id
        ),
        _ => 0,
    }
}

#[derive(Default)]
pub struct Defaults {
    suite: OnceLock<String>,
    more: Mutex<Vec<String>>,
}

unsafe fn own_domain(me: Id) -> String {
    ivars::<Defaults>(me)
        .suite
        .get()
        .cloned()
        .unwrap_or_else(app_name)
}

unsafe fn find_setting(me: Id, key: &str) -> Id {
    let a = argument(key);
    if a != 0 {
        return a;
    }
    let own = own_domain(me);
    for name in std::iter::once(own)
        .chain(ivars::<Defaults>(me).more.lock().unwrap().clone())
        .chain([GLOBAL.to_string()])
    {
        let o = look(&name, key);
        if o != 0 {
            return o;
        }
    }
    let b = built_in(key);
    if b != 0 {
        return b;
    }
    let registered = REGISTERED
        .lock()
        .unwrap()
        .iter()
        .find(|x| x.0 == key)
        .map_or(0, |x| objc_retain(x.1));
    auto(registered)
}

unsafe fn standard_defaults() -> Id {
    static D: OnceLock<Id> = OnceLock::new();
    *D.get_or_init(|| create(class("NSUserDefaults")))
}

unsafe fn change(me: Id, key: Id, value: Id) {
    if key == 0 {
        return;
    }
    let Some(v) = settled(value) else {
        raise(
            "NSInvalidArgumentException",
            &format!(
                "Attempt to insert non-property list object {} for key {}",
                describe(value),
                text(key)
            ),
        )
    };
    let k = text(key);
    will_change(me, &k);
    put(&own_domain(me), &k, v);
    did_change(me, &k);
    post("NSUserDefaultsDidChangeNotification", me, 0);
}

unsafe fn all_of(name: &str) -> Vec<(Id, Id)> {
    let d = domain(name, |d| objc_retain(dict(&pairs(d.map))));
    auto(d);
    pairs(d)
}

unsafe fn to_number(object: Id) -> Option<Num> {
    num(object).map(|n| n.0).or_else(|| {
        is!(object, "NSString").then(|| {
            let t = text(object);
            let line = t.to_ascii_lowercase();
            if line.starts_with('y') || line.starts_with('t') {
                Num::I(1)
            } else {
                let d = parse_double(&t).0;
                if d.fract() == 0.0 && d.abs() < 9e15 {
                    Num::I(d as i64)
                } else {
                    Num::D(d)
                }
            }
        })
    })
}

crate::classes! {
    class NSProcessInfo: NSObject [InfoVars] {
        + "processInfo" "@@:"
        fn(me: Id, s: Sel) -> Id {
            static P: OnceLock<Id> = OnceLock::new();
            *P.get_or_init(|| create(cls!("NSProcessInfo")))
        }

        - "processName" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let n = ivars::<InfoVars>(me).name.lock().unwrap().clone();
            string(&n.unwrap_or_else(|| last_part(&program_path().to_string_lossy()).to_string()))
        }

        - "setProcessName:" "v@:@"
        fn(me: Id, s: Sel, n: Id) {
            let n = text(n);
            *ivars::<InfoVars>(me).name.lock().unwrap() = Some(n)
        }

        - "processIdentifier" "i@:"
        fn(me: Id, s: Sel) -> i32 {
            crate::sys::getpid()
        }

        - "arguments" "@@:"
        fn(me: Id, s: Sel) -> Id {
            array(&arguments().iter().map(|a| string(a)).collect::<Vec<_>>())
        }

        - "environment" "@@:"
        fn(me: Id, s: Sel) -> Id {
            dict(
                &std::env::vars_os()
                    .map(|(k, v)| (string(&k.to_string_lossy()), string(&v.to_string_lossy())))
                    .collect::<Vec<_>>(),
            )
        }

        - "hostName" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&host())
        }

        - "userName" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&passwd().0)
        }

        - "fullUserName" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&passwd().1)
        }

        - "globallyUniqueString" "@@:"
        fn(me: Id, s: Sel) -> Id {
            static N: AtomicI32 = AtomicI32::new(0);
            string(&format!(
                "{}-{}-{:016X}",
                uuid_text(&new_uuid()),
                crate::sys::getpid(),
                N.fetch_add(1, Relaxed)
            ))
        }

        - "operatingSystem" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            5
        }

        - "operatingSystemName" "@@:"
        fn(me: Id, s: Sel) -> Id {
            cfstr("NSMACHOperatingSystem")
        }

        - "operatingSystemVersion" "{?=qqq}@:"
        fn(me: Id, s: Sel) -> Version {
            Version(MACOS[0], MACOS[1], MACOS[2])
        }

        - "operatingSystemVersionString" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&format!("Version {} (Build {BUILD})", macos_text()))
        }

        - "isOperatingSystemAtLeastVersion:" "c@:{?=qqq}"
        fn(me: Id, s: Sel, v: Version) -> bool {
            MACOS >= [v.0, v.1, v.2]
        }

        - "processorCount" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            cpus()
        }

        - "activeProcessorCount" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            cpus()
        }

        - "physicalMemory" "Q@:"
        fn(me: Id, s: Sel) -> u64 {
            memory()
        }

        - "systemUptime" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            clock::mac_uptime() as f64 / 1e9
        }

        - "thermalState" "q@:"
        fn(me: Id, s: Sel) -> isize {
            0
        }

        - "isLowPowerModeEnabled" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "isMacCatalystApp" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "isiOSAppOnMac" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "beginActivityWithOptions:reason:" "@@:Q@"
        fn(me: Id, s: Sel, o: usize, r: Id) -> Id {
            auto(create(cls!("NSObject")))
        }

        - "endActivity:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {}

        - "performActivityWithOptions:reason:usingBlock:" "v@:Q@@?"
        fn(me: Id, s: Sel, o: usize, r: Id, b: Id) {
            crate::call_block!(b, () -> ())
        }

        - "performExpiringActivityWithReason:usingBlock:" "v@:@@?"
        fn(me: Id, s: Sel, r: Id, b: Id) {
            crate::call_block!(b, (i32) -> (), 0)
        }

        - "disableSuddenTermination" "v@:"
        fn(me: Id, s: Sel) {}

        - "enableSuddenTermination" "v@:"
        fn(me: Id, s: Sel) {}

        - "disableAutomaticTermination:" "v@:@"
        fn(me: Id, s: Sel, r: Id) {}

        - "enableAutomaticTermination:" "v@:@"
        fn(me: Id, s: Sel, r: Id) {}

        - "automaticTerminationSupportEnabled" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "setAutomaticTerminationSupportEnabled:" "v@:c"
        fn(me: Id, s: Sel, v: i8) {}
    }

    class NSUUID: NSObject [Uuid] {
        + "UUID" "@@:"
        fn(me: Id, s: Sel) -> Id {
            auto(uuid(create(me), new_uuid()))
        }

        - "init" "@@:"
        fn(me: Id, s: Sel) -> Id {
            uuid(me, new_uuid())
        }

        - "initWithUUIDString:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            match (t != 0).then(|| uuid_read(&text(t))).flatten() {
                Some(b) => uuid(me, b),
                None => {
                    objc_release(me);
                    0
                }
            }
        }

        - "initWithUUIDBytes:" "@@:r*"
        fn(me: Id, s: Sel, b: *const [u8; 16]) -> Id {
            uuid(me, *b)
        }

        - "UUIDString" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&uuid_text(&ivars::<Uuid>(me).0.get()))
        }

        - "getUUIDBytes:" "v@:*"
        fn(me: Id, s: Sel, b: *mut [u8; 16]) {
            *b = ivars::<Uuid>(me).0.get()
        }

        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            try_ivars::<Uuid>(o).is_some_and(|u| u.0.get() == ivars::<Uuid>(me).0.get())
        }

        - "compare:" "q@:@"
        fn(me: Id, s: Sel, o: Id) -> isize {
            ivars::<Uuid>(me).0.get().cmp(&ivars::<Uuid>(o).0.get()) as isize
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> u64 {
            let b = ivars::<Uuid>(me).0.get();
            u64::from_le_bytes(b[..8].try_into().unwrap())
                ^ u64::from_le_bytes(b[8..].try_into().unwrap())
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            objc_retain(me)
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&uuid_text(&ivars::<Uuid>(me).0.get()))
        }

        - "encodeWithCoder:" "v@:@"
        fn(me: Id, s: Sel, c: Id) {
            let b = ivars::<Uuid>(me).0.get();
            msg!(
                c,
                "encodeBytes:length:forKey:",
                (*const u8, usize, Id) -> (),
                b.as_ptr(),
                16,
                cfstr("NS.uuidbytes")
            )
        }

        - "initWithCoder:" "@@:@"
        fn(me: Id, s: Sel, c: Id) -> Id {
            let mut n = 0usize;
            let p = msg!(
                c,
                "decodeBytesForKey:returnedLength:",
                (Id, *mut usize) -> *const [u8; 16],
                cfstr("NS.uuidbytes"),
                &mut n
            );
            if n == 16 {
                uuid(me, *p)
            } else {
                objc_release(me);
                0
            }
        }

        + "supportsSecureCoding" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }
    }

    class NSUserDefaults: NSObject [Defaults] {
        + "standardUserDefaults" "@@:"
        fn(me: Id, s: Sel) -> Id {
            standard_defaults()
        }

        + "resetStandardUserDefaults" "v@:"
        fn(me: Id, s: Sel) {}

        - "initWithSuiteName:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            if n != 0 {
                let _ = ivars::<Defaults>(me).suite.set(text(n));
            }
            me
        }

        - "initWithUser:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            me
        }

        - "objectForKey:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            if k == 0 {
                0
            } else {
                find_setting(me, &text(k))
            }
        }

        - "valueForKey:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            find_setting(me, &text(k))
        }

        - "setObject:forKey:" "v@:@@"
        fn(me: Id, s: Sel, v: Id, k: Id) {
            change(me, k, v)
        }

        - "setValue:forKey:" "v@:@@"
        fn(me: Id, s: Sel, v: Id, k: Id) {
            change(me, k, v)
        }

        - "removeObjectForKey:" "v@:@"
        fn(me: Id, s: Sel, k: Id) {
            change(me, k, 0)
        }

        - "setInteger:forKey:" "v@:q@"
        fn(me: Id, s: Sel, v: i64, k: Id) {
            change(me, k, integer(v))
        }

        - "setBool:forKey:" "v@:c@"
        fn(me: Id, s: Sel, v: i8, k: Id) {
            change(me, k, boolean(v != 0))
        }

        - "setFloat:forKey:" "v@:f@"
        fn(me: Id, s: Sel, v: f32, k: Id) {
            change(me, k, number(v as f64))
        }

        - "setDouble:forKey:" "v@:d@"
        fn(me: Id, s: Sel, v: f64, k: Id) {
            change(me, k, number(v))
        }

        - "setURL:forKey:" "v@:@@"
        fn(me: Id, s: Sel, v: Id, k: Id) {
            change(me, k, if v == 0 { 0 } else { string(&url_text(v)) })
        }

        - "integerForKey:" "q@:@"
        fn(me: Id, s: Sel, k: Id) -> i64 {
            to_number(find_setting(me, &text(k))).map_or(0, |n| n.as_i64())
        }

        - "boolForKey:" "c@:@"
        fn(me: Id, s: Sel, k: Id) -> bool {
            to_number(find_setting(me, &text(k))).is_some_and(|n| n.as_f64() != 0.0)
        }

        - "floatForKey:" "f@:@"
        fn(me: Id, s: Sel, k: Id) -> f32 {
            to_number(find_setting(me, &text(k))).map_or(0.0, |n| n.as_f64() as f32)
        }

        - "doubleForKey:" "d@:@"
        fn(me: Id, s: Sel, k: Id) -> f64 {
            to_number(find_setting(me, &text(k))).map_or(0.0, |n| n.as_f64())
        }

        - "stringForKey:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            let object = find_setting(me, &text(k));
            if is!(object, "NSString") {
                object
            } else if num(object).is_some() {
                msg!(object, "stringValue", () -> Id)
            } else {
                0
            }
        }

        - "arrayForKey:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            let o = find_setting(me, &text(k));
            if is!(o, "NSArray") {
                o
            } else {
                0
            }
        }

        - "stringArrayForKey:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            let o = find_setting(me, &text(k));
            if is!(o, "NSArray") && items(o).iter().all(|x| is!(*x, "NSString")) {
                o
            } else {
                0
            }
        }

        - "dictionaryForKey:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            let o = find_setting(me, &text(k));
            if is!(o, "NSDictionary") {
                o
            } else {
                0
            }
        }

        - "dataForKey:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            let o = find_setting(me, &text(k));
            if is!(o, "NSData") {
                o
            } else {
                0
            }
        }

        - "URLForKey:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            let o = find_setting(me, &text(k));
            if !is!(o, "NSString") {
                return 0;
            }
            let t = text(o);
            if t.starts_with('/') || t.starts_with('~') {
                file_url(&t, None)
            } else {
                url(&t)
            }
        }

        - "registerDefaults:" "v@:@"
        fn(me: Id, s: Sel, d: Id) {
            let list: Vec<(String, Id)> = pairs(d)
                .into_iter()
                .map(|(k, v)| (text(k), copy(v)))
                .collect();
            let mut registered = REGISTERED.lock().unwrap();
            for (key, v) in list {
                match registered.iter_mut().find(|x| x.0 == key) {
                    Some(x) => x.1 = v,
                    None => registered.push((key, v)),
                }
            }
        }

        - "dictionaryRepresentation" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let registered: Vec<(String, Id)> = REGISTERED.lock().unwrap().clone();
            let mut list: Vec<(Id, Id)> = registered.into_iter().map(|(k, o)| (string(&k), o)).collect();
            list.extend(["AppleLanguages", "AppleLocale"].map(|k| (cfstr(k), built_in(k))));
            list.extend(all_of(GLOBAL));
            list.extend(all_of(&own_domain(me)));
            dict(&list)
        }

        - "synchronize" "c@:"
        fn(me: Id, s: Sel) -> bool {
            sync();
            true
        }

        - "addSuiteNamed:" "v@:@"
        fn(me: Id, s: Sel, n: Id) {
            let n = text(n);
            ivars::<Defaults>(me).more.lock().unwrap().push(n)
        }

        - "removeSuiteNamed:" "v@:@"
        fn(me: Id, s: Sel, n: Id) {
            let n = text(n);
            ivars::<Defaults>(me).more.lock().unwrap().retain(|x| *x != n)
        }

        - "persistentDomainForName:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            let list = all_of(&text(n));
            if list.is_empty() {
                0
            } else {
                dict(&list)
            }
        }

        - "setPersistentDomain:forName:" "v@:@@"
        fn(me: Id, s: Sel, d: Id, n: Id) {
            let name = text(n);
            for (k, _) in all_of(&name) {
                put(&name, &text(k), 0);
            }
            for (k, v) in pairs(d) {
                put(&name, &text(k), settled(v).unwrap_or(0));
            }
            post("NSUserDefaultsDidChangeNotification", me, 0)
        }

        - "removePersistentDomainForName:" "v@:@"
        fn(me: Id, s: Sel, n: Id) {
            let name = text(n);
            for (k, _) in all_of(&name) {
                put(&name, &text(k), 0);
            }
            post("NSUserDefaultsDidChangeNotification", me, 0)
        }

        - "persistentDomainNames" "@@:"
        fn(me: Id, s: Sel) -> Id {
            array(&[string(&app_name()), cfstr(GLOBAL)])
        }

        - "volatileDomainNames" "@@:"
        fn(me: Id, s: Sel) -> Id {
            array(&[cfstr("NSArgumentDomain"), cfstr("NSRegistrationDomain")])
        }

        - "volatileDomainForName:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            match &*text(n) {
                "NSRegistrationDomain" => {
                    let registered: Vec<(String, Id)> = REGISTERED.lock().unwrap().clone();
                    dict(
                        &registered.into_iter()
                            .map(|(k, o)| (string(&k), o))
                            .collect::<Vec<_>>(),
                    )
                }
                "NSArgumentDomain" => {
                    let args = arguments();
                    dict(
                        &args.iter()
                            .filter_map(|a| a.strip_prefix('-'))
                            .filter_map(|k| {
                                let o = argument(k);
                                (o != 0).then(|| (string(k), o))
                            })
                            .collect::<Vec<_>>(),
                    )
                }
                _ => dict(&[]),
            }
        }

        - "setVolatileDomain:forName:" "v@:@@"
        fn(me: Id, s: Sel, d: Id, n: Id) {
            if text(n) == "NSRegistrationDomain" {
                msg!(me, "registerDefaults:", (Id) -> (), d)
            }
        }

        - "objectIsForcedForKey:" "c@:@"
        fn(me: Id, s: Sel, k: Id) -> bool {
            false
        }

        - "objectIsForcedForKey:inDomain:" "c@:@@"
        fn(me: Id, s: Sel, k: Id, d: Id) -> bool {
            false
        }
    }
}

unsafe fn app(n: Id) -> String {
    let name = text(n);
    match &*name {
        "kCFPreferencesCurrentApplication" | "" => app_name(),
        "kCFPreferencesAnyApplication" => GLOBAL.into(),
        _ => name,
    }
}

unsafe fn preference(key: Id, n: Id) -> Id {
    let (k, name) = (text(key), app(n));
    if name == app_name() {
        return find_setting(standard_defaults(), &k);
    }
    let o = look(&name, &k);
    if o != 0 {
        o
    } else {
        let o = look(GLOBAL, &k);
        if o != 0 {
            o
        } else {
            built_in(&k)
        }
    }
}

crate::apis_c! {
    fn CFPreferencesCopyAppValue(k: Id, n: Id) -> Id {
        objc_retain(preference(k, n))
    }

    fn CFPreferencesGetAppBooleanValue(k: Id, n: Id, ok: *mut u8) -> bool {
        let number = to_number(preference(k, n));
        if !ok.is_null() {
            *ok = number.is_some() as u8;
        }
        number.is_some_and(|n| n.as_f64() != 0.0)
    }

    fn CFPreferencesGetAppIntegerValue(k: Id, n: Id, ok: *mut u8) -> i64 {
        let number = to_number(preference(k, n));
        if !ok.is_null() {
            *ok = number.is_some() as u8;
        }
        number.map_or(0, |n| n.as_i64())
    }

    fn CFPreferencesSetAppValue(k: Id, v: Id, n: Id) {
        put(&app(n), &text(k), settled(v).unwrap_or(0))
    }

    fn CFPreferencesAppSynchronize(n: Id) -> bool {
        sync();
        true
    }

    fn CFPreferencesSynchronize(n: Id, u: Id, h: Id) -> bool {
        sync();
        true
    }

    fn CFPreferencesCopyValue(k: Id, n: Id, u: Id, h: Id) -> Id {
        objc_retain(look(&app(n), &text(k)))
    }

    fn CFPreferencesSetValue(k: Id, v: Id, n: Id, u: Id, h: Id) {
        put(&app(n), &text(k), settled(v).unwrap_or(0))
    }

    fn CFPreferencesCopyKeyList(n: Id, u: Id, h: Id) -> Id {
        let list: Vec<Id> = all_of(&app(n)).into_iter().map(|p| p.0).collect();
        if list.is_empty() {
            0
        } else {
            objc_retain(array(&list))
        }
    }

    fn CFPreferencesCopyMultiple(key: Id, n: Id, u: Id, h: Id) -> Id {
        let list = all_of(&app(n));
        let want: Vec<String> = items(key).into_iter().map(|k| text(k)).collect();
        objc_retain(dict(
            &list.into_iter()
                .filter(|(x, _)| key == 0 || want.contains(&text(*x)))
                .collect::<Vec<_>>(),
        ))
    }

    fn CFPreferencesAppValueIsForced(k: Id, n: Id) -> bool {
        false
    }

    fn _CFCopySystemVersionDictionary() -> Id {
        objc_retain(dict(&[
            (cfstr("ProductName"), cfstr("macOS")),
            (cfstr("ProductVersion"), string(&macos_text())),
            (cfstr("ProductUserVisibleVersion"), string(&macos_text())),
            (cfstr("ProductBuildVersion"), cfstr(BUILD)),
        ]))
    }

    fn CFUUIDCreate(a: Id) -> Id {
        uuid(create(cls!("NSUUID")), new_uuid())
    }

    fn CFUUIDCreateFromString(a: Id, t: Id) -> Id {
        uuid_read(&text(t)).map_or(0, |b| uuid(create(cls!("NSUUID")), b))
    }

    fn CFUUIDCreateFromUUIDBytes(a: Id, b: Pack) -> Id {
        uuid(create(cls!("NSUUID")), std::mem::transmute(b))
    }

    fn CFUUIDCreateString(a: Id, o: Id) -> Id {
        objc_retain(string(&uuid_text(&ivars::<Uuid>(o).0.get())))
    }

    fn CFUUIDGetUUIDBytes(o: Id) -> Pack {
        std::mem::transmute(ivars::<Uuid>(o).0.get())
    }

    fn CFUUIDGetConstantUUIDWithBytes(
        a: Id,
        b0: u8,
        b1: u8,
        b2: u8,
        b3: u8,
        b4: u8,
        b5: u8,
        b6: u8,
        b7: u8,
        b8: u8,
        b9: u8,
        b10: u8,
        b11: u8,
        b12: u8,
        b13: u8,
        b14: u8,
        b15: u8,
    ) -> Id {
        constant_uuid([
            b0, b1, b2, b3, b4, b5, b6, b7, b8, b9, b10, b11, b12, b13, b14, b15,
        ])
    }

    fn NSUserName() -> Id {
        string(&passwd().0)
    }

    fn NSFullUserName() -> Id {
        string(&passwd().1)
    }
}

pub unsafe fn constant_uuid(bytes: [u8; 16]) -> Id {
    static KNOWN: Mutex<Vec<([u8; 16], Id)>> = Mutex::new(Vec::new());
    let mut known = KNOWN.lock().unwrap();
    if let Some((_, object)) = known.iter().find(|uuid| uuid.0 == bytes) {
        return *object;
    }
    let object = uuid(create(cls!("NSUUID")), bytes);
    known.push((bytes, object));
    object
}

#[repr(C)]
pub struct Pack(u64, u64);

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    string_constants(
        map,
        "NSGlobalDomain NSArgumentDomain NSRegistrationDomain NSUserDefaultsDidChangeNotification \
         NSProcessInfoPowerStateDidChangeNotification \
         NSProcessInfoThermalStateDidChangeNotification kCFPreferencesCurrentApplication \
         kCFPreferencesAnyApplication kCFPreferencesCurrentUser kCFPreferencesAnyUser \
         kCFPreferencesCurrentHost kCFPreferencesAnyHost \
         _kCFSystemVersionProductNameKey=ProductName \
         _kCFSystemVersionProductVersionKey=ProductVersion \
         _kCFSystemVersionProductVersionExtraKey=ProductVersionExtra \
         _kCFSystemVersionBuildVersionKey=ProductBuildVersion \
         _kCFSystemVersionProductUserVisibleVersionKey=ProductUserVisibleVersion",
    );

    for (name, x) in [
        ("kCFCoreFoundationVersionNumber", 3423.0f64),
        ("NSFoundationVersionNumber", 3423.0),
    ] {
        map.insert(name, cell(x.to_bits() as usize));
    }
}
