use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::*;
use std::sync::{Mutex, Once};

use super::cookies::{dict, now};
use super::dbus::{self, text_value, var, Bus, Val};
use super::{data_dir, write_private};
use crate::mac::objc::*;
use crate::{msg, sys};

type Attrs = BTreeMap<String, String>;
type Fallible<T> = Result<T, i32>;

const PARAM: i32 = -50;
const NOT_READY: i32 = -25291;
const DUPLICATE: i32 = -25299;
const NOT_FOUND: i32 = -25300;
const NOT_WRITTEN: i32 = -4;
const IO: i32 = -36;
const REFUSED: i32 = -128;

struct Item {
    attrs: Attrs,
    at: Place,
}

#[derive(Clone)]
enum Place {
    File(usize),
    Service { path: String, locked: bool },
}

fn matches(a: &Attrs, q: &Attrs) -> bool {
    q.iter().all(|(k, v)| a.get(k) == Some(v))
}

fn key(attributes: &Attrs) -> Attrs {
    ["class", "acct", "svce"]
        .iter()
        .map(|k| {
            (
                k.to_string(),
                attributes.get(*k).cloned().unwrap_or_default(),
            )
        })
        .collect()
}

struct Lock(std::fs::File);

fn file() -> PathBuf {
    data_dir().join("keychain/passwords")
}

fn read_file() -> Vec<(Attrs, Vec<u8>)> {
    let Ok(bytes) = std::fs::read(file()) else {
        return vec![];
    };
    let mut p = 4;
    let mut list = vec![];
    if !bytes.starts_with(b"fbk1") {
        return list;
    }
    let mut part = || -> Option<Vec<u8>> {
        let n = u32::from_le_bytes(bytes.get(p..p + 4)?.try_into().ok()?) as usize;
        let r = bytes.get(p + 4..p + 4 + n)?.to_vec();
        p += 4 + n;
        Some(r)
    };
    while let Some(data) = part() {
        let mut map = Attrs::new();
        for _ in 0..data.first().copied().unwrap_or(0) {
            let (Some(k), Some(v)) = (part(), part()) else {
                return list;
            };
            map.insert(
                String::from_utf8_lossy(&k).into(),
                String::from_utf8_lossy(&v).into(),
            );
        }
        let Some(v) = part() else { return list };
        list.push((map, v));
    }
    list
}

fn write_file(list: &[(Attrs, Vec<u8>)]) -> Fallible<()> {
    let mut bytes = b"fbk1".to_vec();
    let mut part = |x: &[u8]| {
        bytes.extend((x.len() as u32).to_le_bytes());
        bytes.extend(x);
    };
    for (map, data) in list {
        part(&[map.len() as u8]);
        for (k, v) in map {
            part(k.as_bytes());
            part(v.as_bytes());
        }
        part(data);
    }
    write_private(&file(), &bytes, true).map_err(|e| {
        eprintln!("yx: the passwords could not be saved: {e}");
        IO
    })
}

fn hold() -> Option<Lock> {
    extern "C" {
        fn flock(f: i32, o: i32) -> i32;
    }

    use std::os::unix::fs::OpenOptionsExt;
    let path = data_dir().join("keychain");
    if !path.is_dir() {
        write_private(&path.join(".lock"), b"", false).ok()?;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(path.join(".lock"))
        .ok()?;
    unsafe {
        flock(std::os::fd::AsRawFd::as_raw_fd(&file), 2);
    }
    Some(Lock(file))
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = &self.0;
    }
}

struct Service {
    bus: Bus,
    session: String,
}

const NAME: &str = "org.freedesktop.secrets";
const ROOT: (&str, &str, &str) = (
    NAME,
    "/org/freedesktop/secrets",
    "org.freedesktop.Secret.Service",
);

const SCHEMA: &str = "org.fallblox.Keychain";

static SERVICE: Mutex<Option<Service>> = Mutex::new(None);
static SAID_NO: AtomicBool = AtomicBool::new(false);

fn fail(e: dbus::Error) -> i32 {
    eprintln!("yx: the password store answered: {} {}", e.name, e.text);
    NOT_READY
}

fn attributes(attributes: &Attrs) -> Val {
    let mut l = vec![dbus::pair("xdg:schema", text_value(SCHEMA))];
    l.extend(attributes.iter().map(|(k, v)| dbus::pair(k, text_value(v))));
    Val::List("{ss}".into(), l)
}

impl Service {
    fn open() -> Option<Service> {
        let mut bus = Bus::session().ok()?;
        if !bus.running(NAME) {
            return None;
        }
        let values = bus
            .call(
                ROOT,
                "OpenSession",
                &[text_value("plain"), var(text_value(""))],
            )
            .ok()?;
        let mut me = Service {
            bus,
            session: values.get(1)?.text().into(),
        };
        me.home()?;
        Some(me)
    }

    fn home(&mut self) -> Option<String> {
        let values = self
            .bus
            .call(ROOT, "ReadAlias", &[text_value("default")])
            .ok()?;
        Some(values.first()?.text().to_string()).filter(|p| p.len() > 1)
    }

    fn prompt(&mut self, path: &str) -> Fallible<()> {
        if path.len() < 2 {
            return Ok(());
        }
        if SAID_NO.load(Relaxed) {
            return Err(REFUSED);
        }
        self.bus
            .listen("type='signal',interface='org.freedesktop.Secret.Prompt',member='Completed'")
            .map_err(fail)?;
        self.bus
            .call(
                (NAME, path, "org.freedesktop.Secret.Prompt"),
                "Prompt",
                &[text_value("")],
            )
            .map_err(fail)?;
        loop {
            let signal = self.bus.signal(None).map_err(fail)?;
            if signal.member == "Completed" && signal.path == path {
                if signal.body.first().is_none_or(Val::flag) {
                    SAID_NO.store(true, Relaxed);
                    return Err(REFUSED);
                }
                return Ok(());
            }
        }
    }

    fn unlock(&mut self, path: &str) -> Fallible<()> {
        let values = self
            .bus
            .call(
                ROOT,
                "Unlock",
                &[Val::List("o".into(), vec![Val::Path(path.into())])],
            )
            .map_err(fail)?;
        let p = values.get(1).map_or("", |v| v.text()).to_string();
        self.prompt(&p)
    }

    fn find(&mut self, q: &Attrs) -> Fallible<Vec<Item>> {
        let values = self
            .bus
            .call(ROOT, "SearchItems", &[attributes(q)])
            .map_err(fail)?;
        let mut items = vec![];
        for (i, locked) in [(0, false), (1, true)] {
            for value in values.get(i).map_or(&[][..], |v| v.list()) {
                items.push(Item {
                    attrs: q.clone(),
                    at: Place::Service {
                        path: value.text().into(),
                        locked,
                    },
                });
            }
        }
        Ok(items)
    }

    fn read(&mut self, path: &str, locked: bool) -> Fallible<(Attrs, Vec<u8>)> {
        if locked {
            self.unlock(path)?;
        }
        let values = self
            .bus
            .call(
                (NAME, path, "org.freedesktop.Secret.Item"),
                "GetSecret",
                &[Val::Path(self.session.clone())],
            )
            .map_err(fail)?;
        let bytes = match values.first().map(|v| v.list()) {
            Some([_, _, Val::Bytes(b), _]) => b.clone(),
            _ => return Err(NOT_READY),
        };
        let a = self
            .bus
            .call(
                (NAME, path, "org.freedesktop.DBus.Properties"),
                "Get",
                &[
                    text_value("org.freedesktop.Secret.Item"),
                    text_value("Attributes"),
                ],
            )
            .map_err(fail)?;
        Ok((
            a.first()
                .map_or(&[][..], |v| v.list())
                .iter()
                .filter_map(|value| match value {
                    Val::Pair(p) if p.0.text() != "xdg:schema" => {
                        Some((p.0.text().to_string(), p.1.text().to_string()))
                    }
                    _ => None,
                })
                .collect(),
            bytes,
        ))
    }

    fn put(&mut self, a: &Attrs, bytes: &[u8]) -> Fallible<()> {
        let home = self.home().ok_or(NOT_READY)?;
        let label = a
            .get("labl")
            .or(a.get("svce"))
            .or(a.get("acct"))
            .filter(|l| !l.is_empty())
            .map_or("password".to_string(), |l| l.clone());
        let secret = Val::Struct(vec![
            Val::Path(self.session.clone()),
            Val::Bytes(vec![]),
            Val::Bytes(bytes.into()),
            text_value("application/octet-stream"),
        ]);
        let props = Val::List(
            "{sv}".into(),
            vec![
                dbus::pair(
                    "org.freedesktop.Secret.Item.Label",
                    var(text_value(&format!("yx: {label}"))),
                ),
                dbus::pair("org.freedesktop.Secret.Item.Attributes", var(attributes(a))),
            ],
        );
        self.unlock(&home)?;
        let values = self
            .bus
            .call(
                (NAME, &home, "org.freedesktop.Secret.Collection"),
                "CreateItem",
                &[props, secret, Val::Bool(true)],
            )
            .map_err(fail)?;
        let p = values.get(1).map_or("", |v| v.text()).to_string();
        self.prompt(&p)?;

        let new = values.first().map_or("", |v| v.text());
        if new.len() > 1 {
            for i in self.find(&key(a))? {
                if let Place::Service { path, .. } = &i.at {
                    if path != new {
                        self.delete(path)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn delete(&mut self, path: &str) -> Fallible<()> {
        let values = self
            .bus
            .call((NAME, path, "org.freedesktop.Secret.Item"), "Delete", &[])
            .map_err(fail)?;
        let p = values.first().map_or("", |v| v.text()).to_string();
        self.prompt(&p)
    }
}

fn service<T>(f: impl FnOnce(&mut Service) -> Fallible<T>) -> Option<Fallible<T>> {
    if std::env::var_os("YX_KEYCHAIN").is_some_and(|v| v == "file") {
        return None;
    }
    let mut service = SERVICE.lock().unwrap();
    if !service.as_mut().is_some_and(|s| s.bus.running(NAME)) {
        *service = Service::open();
    }
    service.as_mut().map(f)
}

fn find(attributes: &Attrs) -> Fallible<Vec<Item>> {
    let mut items = service(|s| s.find(attributes))
        .transpose()?
        .unwrap_or_default();
    items.extend(
        read_file()
            .into_iter()
            .enumerate()
            .filter(|(_, x)| matches(&x.0, attributes))
            .map(|(i, x)| Item {
                attrs: x.0,
                at: Place::File(i),
            }),
    );
    Ok(items)
}

fn read(i: &Item) -> Fallible<(Attrs, Vec<u8>)> {
    match &i.at {
        Place::File(n) => read_file()
            .into_iter()
            .nth(*n)
            .filter(|x| x.0 == i.attrs)
            .ok_or(NOT_FOUND),
        Place::Service { path, locked } => {
            service(|s| s.read(path, *locked)).unwrap_or(Err(NOT_READY))
        }
    }
}

fn put(attributes: &Attrs, bytes: &[u8]) -> Fallible<()> {
    let map = key(attributes);
    if let Some(r) = service(|s| s.put(attributes, bytes)) {
        r?;
        if read_file().iter().any(|x| key(&x.0) == map) {
            remove_from_file(&|x| key(x) == map)?;
        }
        return Ok(());
    }

    static SAY: Once = Once::new();
    SAY.call_once(|| {
        eprintln!(
            "yx: no password store is running, so logins are kept in {}, which only you can read",
            file().display()
        )
    });
    let _l = hold();
    let mut file = read_file();
    file.retain(|x| key(&x.0) != map);
    file.push((attributes.clone(), bytes.into()));
    write_file(&file)
}

fn remove_from_file(f: &dyn Fn(&Attrs) -> bool) -> Fallible<usize> {
    let _l = hold();
    let mut file = read_file();
    let n = file.len();
    file.retain(|x| !f(&x.0));
    let n = n - file.len();
    if n > 0 {
        write_file(&file)?;
    }
    Ok(n)
}

fn delete(attributes: &Attrs) -> Fallible<()> {
    let mut n = 0;
    if let Some(r) = service(|service| {
        let items = service.find(attributes)?;
        for i in &items {
            if let Place::Service { path, .. } = &i.at {
                service.delete(path)?;
            }
        }
        Ok(items.len())
    }) {
        n += r?;
    }
    if file().exists() {
        n += remove_from_file(&|a| matches(a, attributes))?;
    }
    if n == 0 {
        Err(NOT_FOUND)
    } else {
        Ok(())
    }
}

const KEPT: [&str; 12] = [
    "class", "acct", "svce", "labl", "desc", "icmt", "gena", "pdmn", "agrp", "sync", "crtr", "type",
];

unsafe fn get(d: Id, k: &str) -> Id {
    msg!(d, "objectForKey:", (Id) -> Id, cfstr(k))
}

unsafe fn yes(d: Id, k: &str) -> bool {
    let v = get(d, k);
    v != 0 && msg!(v, "boolValue", () -> bool)
}

unsafe fn bytes(object: Id) -> Vec<u8> {
    let n = msg!(object, "length", () -> usize);
    if n == 0 {
        return vec![];
    }
    std::slice::from_raw_parts(msg!(object, "bytes", () -> *const u8), n).to_vec()
}

unsafe fn plain(value: Id) -> String {
    if is_kind(value, "NSData") {
        "data:"
            .chars()
            .chain(
                bytes(value)
                    .iter()
                    .flat_map(|b| format!("{b:02x}").chars().collect::<Vec<_>>()),
            )
            .collect()
    } else if is_kind(value, "NSNumber") {
        text(msg!(value, "stringValue", () -> Id))
    } else {
        text(value)
    }
}

unsafe fn data(bytes: &[u8]) -> Id {
    msg!(
        class("NSData"),
        "dataWithBytes:length:",
        (*const u8, usize) -> Id,
        bytes.as_ptr(),
        bytes.len()
    )
}

unsafe fn object(key: &str, value: &str) -> Id {
    match value
        .strip_prefix("data:")
        .filter(|_| key != "acct" && key != "labl")
    {
        Some(h) => data(
            &(0..h.len() / 2)
                .filter_map(|i| u8::from_str_radix(h.get(i * 2..i * 2 + 2)?, 16).ok())
                .collect::<Vec<_>>(),
        ),
        None => string(value),
    }
}

unsafe fn query(d: Id) -> Fallible<Attrs> {
    if d == 0 {
        return Err(PARAM);
    }
    let kept: Attrs = KEPT
        .iter()
        .filter_map(|key| {
            let object = get(d, key);
            if object == 0 || (*key == "sync" && is_kind(object, "NSString")) {
                None
            } else {
                Some((key.to_string(), plain(object)))
            }
        })
        .collect();
    match kept.get("class").map(String::as_str) {
        Some("genp") => Ok(kept),
        None => Err(PARAM),
        Some(c) => {
            eprintln!("yx: the keychain only knows passwords (genp), not {c}");
            Err(NOT_WRITTEN)
        }
    }
}

unsafe fn answer(d: Id, attributes: &Attrs, bytes: &[u8]) -> Id {
    let (value, all) = (yes(d, "r_Data"), yes(d, "r_Attributes"));
    if !all {
        return if value { data(bytes) } else { 0 };
    }
    let mut list: Vec<(Id, Id)> = attributes
        .iter()
        .filter(|(k, v)| KEPT.contains(&k.as_str()) && !v.is_empty())
        .map(|(k, v)| (cfstr(k), object(k, v)))
        .collect();
    if value {
        list.push((cfstr("v_Data"), data(bytes)));
    }
    dict(list)
}

fn code(r: Fallible<()>) -> i32 {
    r.err().unwrap_or(0)
}

crate::apis_c! {
    fn SecItemAdd(d: Id, out: *mut Id) -> i32 {
        code((|| {
            let mut map = query(d)?;
            let object = get(d, "v_Data");
            if object != 0 && !is_kind(object, "NSData") {
                return Err(PARAM);
            }
            let data = if object == 0 { vec![] } else { bytes(object) };
            map.extend(key(&map));
            if !find(&key(&map))?.is_empty() {
                return Err(DUPLICATE);
            }
            map.entry("cdat".into()).or_insert_with(|| now().to_string());
            put(&map, &data)?;
            if !out.is_null() {
                *out = objc_retain(answer(d, &map, &data));
            }
            Ok(())
        })())
    }

    fn SecItemCopyMatching(d: Id, out: *mut Id) -> i32 {
        code((|| {
            if !out.is_null() {
                *out = 0;
            }
            let items = find(&query(d)?)?;
            if items.is_empty() {
                return Err(NOT_FOUND);
            }
            if out.is_null() || !yes(d, "r_Data") && !yes(d, "r_Attributes") {
                return Ok(());
            }
            let object = get(d, "m_Limit");
            let all = object != 0
                && (is_kind(object, "NSString") && text(object) == "m_LimitAll"
                    || is_kind(object, "NSNumber") && msg!(object, "integerValue", () -> isize) > 1);
            if !all {
                let (a, v) = read(&items[0])?;
                *out = objc_retain(answer(d, &a, &v));
                return Ok(());
            }
            let r = msg!(class("NSMutableArray"), "array", () -> Id);
            for i in &items {
                let (a, v) = read(i)?;
                msg!(r, "addObject:", (Id) -> (), answer(d, &a, &v));
            }
            *out = objc_retain(r);
            Ok(())
        })())
    }

    fn SecItemUpdate(d: Id, new: Id) -> i32 {
        code((|| {
            let items = find(&query(d)?)?;
            if items.is_empty() {
                return Err(NOT_FOUND);
            }
            if new == 0 {
                return Err(PARAM);
            }
            let v = get(new, "v_Data");
            let extra: Attrs = KEPT
                .iter()
                .filter(|k| **k != "class")
                .filter_map(|key| {
                    let v = get(new, key);
                    if v == 0 {
                        None
                    } else {
                        Some((key.to_string(), plain(v)))
                    }
                })
                .collect();
            for i in &items {
                let (mut map, mut data) = read(i)?;
                let old = key(&map);
                map.extend(extra.clone());
                if v != 0 {
                    data = bytes(v);
                }
                if key(&map) != old {
                    if !find(&key(&map))?.is_empty() {
                        return Err(DUPLICATE);
                    }
                    delete(&old)?;
                }
                put(&map, &data)?;
            }
            Ok(())
        })())
    }

    fn SecItemDelete(d: Id) -> i32 {
        code((|| delete(&query(d)?))())
    }

    fn SecCopyErrorMessageString(e: i32, r: usize) -> Id {
        objc_retain(string(&match e {
            0 => "No error.".into(),
            PARAM => "One or more parameters passed to a function were not valid.".into(),
            NOT_FOUND => "The specified item could not be found in the keychain.".into(),
            DUPLICATE => "The specified item already exists in the keychain.".into(),
            REFUSED => "User canceled the operation.".into(),
            NOT_READY => "No keychain is available.".into(),
            NOT_WRITTEN => "Function or operation not implemented.".into(),
            e => format!("OSStatus {e}"),
        }))
    }

    fn SecRandomCopyBytes(r: usize, n: usize, b: *mut std::ffi::c_void) -> i32 {
        let mut d = 0;
        while d < n {
            let k = sys::getrandom(b.byte_add(d), n - d, 0);
            if k <= 0 {
                return -1;
            }
            d += k as usize;
        }
        0
    }
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    string_constants(
        map,
        "kSecClass=class kSecClassGenericPassword=genp kSecClassInternetPassword=inet \
         kSecClassCertificate=cert kSecClassKey=keys kSecClassIdentity=idnt kSecAttrAccount=acct \
         kSecAttrService=svce kSecAttrLabel=labl kSecAttrDescription=desc kSecAttrComment=icmt \
         kSecAttrGeneric=gena kSecAttrAccessible=pdmn kSecAttrAccessGroup=agrp \
         kSecAttrSynchronizable=sync kSecAttrSynchronizableAny=syna kSecAttrCreator=crtr \
         kSecAttrType=type kSecAttrCreationDate=cdat kSecAttrModificationDate=mdat \
         kSecValueData=v_Data kSecValueRef=v_Ref kSecReturnData=r_Data \
         kSecReturnAttributes=r_Attributes kSecReturnRef=r_Ref \
         kSecReturnPersistentRef=r_PersistentRef kSecMatchLimit=m_Limit \
         kSecMatchLimitOne=m_LimitOne kSecMatchLimitAll=m_LimitAll \
         kSecUseDataProtectionKeychain=nleg kSecAttrAccessibleWhenUnlocked=ak \
         kSecAttrAccessibleAfterFirstUnlock=ck kSecAttrAccessibleAlways=dk \
         kSecAttrAccessibleWhenUnlockedThisDeviceOnly=aku \
         kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly=cku \
         kSecAttrAccessibleAlwaysThisDeviceOnly=dku",
    );
    map.insert("kSecRandomDefault", cell(0));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attrs(l: &[(&str, &str)]) -> Attrs {
        let mut a: Attrs = l.iter().map(|x| (x.0.into(), x.1.into())).collect();
        a.extend(key(&a));
        a
    }

    #[test]
    #[ignore = "run it with tests/mac/keychain.sh"]
    fn round_trip() {
        use std::os::unix::fs::PermissionsExt;
        let want = std::env::var("KEYCHAIN_TEST").expect("only from keychain.sh");
        let x = attrs(&[("class", "genp"), ("acct", "tester"), ("labl", "Test")]);
        let y = attrs(&[("class", "genp"), ("acct", "tester"), ("svce", "other")]);
        let v = [0u8, 1, 255, b'\n', 0, 7];
        assert_eq!(service(|_| Ok(())).is_some(), want == "service");
        assert!(find(&key(&x)).unwrap().is_empty());
        assert_eq!(delete(&x), Err(NOT_FOUND));
        put(&x, &v).unwrap();
        put(&y, b"second").unwrap();
        let l = find(&key(&x)).unwrap();
        assert_eq!(l.len(), 1);
        assert!(matches!(l[0].at, Place::Service { .. }) == (want == "service"));
        let (b, w) = read(&l[0]).unwrap();
        assert!(w == v && b.get("labl").unwrap() == "Test");
        assert_eq!(
            find(&[("class".to_string(), "genp".to_string())].into())
                .unwrap()
                .len(),
            2
        );
        let mut z = x.clone();
        z.insert("labl".into(), "New".into());
        put(&z, b"changed").unwrap();
        let l = find(&key(&x)).unwrap();
        assert_eq!(l.len(), 1);
        assert_eq!(read(&l[0]).unwrap().1, b"changed");
        assert_eq!(read(&find(&key(&y)).unwrap()[0]).unwrap().1, b"second");
        if want == "file" {
            let m = |p: PathBuf| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!((m(file()), m(data_dir().join("keychain"))), (0o600, 0o700));
            assert_eq!(
                std::fs::read_dir(data_dir().join("keychain"))
                    .unwrap()
                    .count(),
                2
            );
        } else {
            assert!(read_file().is_empty());
        }
        let big = vec![7u8; 300000];
        put(&x, &big).unwrap();
        assert_eq!(read(&find(&key(&x)).unwrap()[0]).unwrap().1, big);
        delete(&key(&x)).unwrap();
        assert!(find(&key(&x)).unwrap().is_empty());
        assert_eq!(find(&key(&y)).unwrap().len(), 1);
        delete(&y).unwrap();

        if want == "service" {
            write_file(&[(x.clone(), b"old".to_vec())]).unwrap();
            let l = find(&key(&x)).unwrap();
            assert_eq!(read(&l[0]).unwrap().1, b"old");
            put(&x, b"new").unwrap();
            assert!(read_file().is_empty());
            let l = find(&key(&x)).unwrap();
            assert_eq!((l.len(), read(&l[0]).unwrap().1), (1, b"new".to_vec()));
            delete(&key(&x)).unwrap();

            put(&x, b"locked").unwrap();
            service(|s| {
                let h = s.home().unwrap();
                s.bus
                    .call(ROOT, "Lock", &[Val::List("o".into(), vec![Val::Path(h)])])
                    .map_err(fail)
            })
            .unwrap()
            .unwrap();
            let l = find(&key(&x)).unwrap();
            assert!(matches!(l[0].at, Place::Service { locked: true, .. }));
            assert_eq!(read(&l[0]).err(), Some(REFUSED));
            assert!(SAID_NO.load(Relaxed));
            assert_eq!(put(&y, b"no"), Err(REFUSED));
            assert!(read_file().is_empty());
        }
    }
}
