use std::cell::RefCell;
use std::ffi::c_char;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, io};

use super::*;

fn when(t: io::Result<SystemTime>) -> Id {
    t.map_or(0, |time| {
        date(
            match time.duration_since(UNIX_EPOCH) {
                Ok(d) => d.as_secs_f64(),
                Err(e) => -e.duration().as_secs_f64(),
            } - EPOCH_2001,
        )
    })
}

unsafe fn full_path(object: Id) -> String {
    if object == 0 {
        String::new()
    } else {
        expand(&path_of(object))
    }
}

unsafe fn done(r: io::Result<()>, path: &str, write: bool, e: usize) -> bool {
    match r {
        Ok(_) => true,
        Err(x) => {
            put_error(e, || file_error(&x, path, write));
            false
        }
    }
}

fn folders(kind: usize, mask: usize) -> Vec<String> {
    let mut list = vec![];
    if mask & 1 != 0 {
        let rest = match kind {
            1 => "Applications",
            5 => "Library",
            8 => "Library/Documentation",
            9 => "Documents",
            11 => "Library/Autosave Information",
            12 => "Desktop",
            13 => "Library/Caches",
            14 => "Library/Application Support",
            15 => "Downloads",
            16 => "Library/Input Methods",
            17 => "Movies",
            18 => "Music",
            19 => "Pictures",
            21 => "Public",
            22 => "Library/PreferencePanes",
            23 => "Library/Application Scripts",
            100 => "Applications",
            101 => "Library",
            102 => ".Trash",
            _ => "",
        };
        if !rest.is_empty() {
            let d = format!("{}/{rest}", home());
            if matches!(kind, 5 | 13 | 14 | 101) {
                let _ = fs::create_dir_all(&d);
            }
            list.push(d);
        }
    }
    if mask & 2 != 0 {
        let rest = match kind {
            1 | 100 => "/Applications",
            5 | 101 => "/Library",
            7 => "/Users",
            8 => "/Library/Documentation",
            13 => "/Library/Caches",
            14 => "/Library/Application Support",
            22 => "/Library/PreferencePanes",
            _ => "",
        };
        if !rest.is_empty() {
            list.push(rest.into());
        }
    }
    if mask & 8 != 0 {
        let rest = match kind {
            1 | 100 => "/System/Applications",
            5 | 101 => "/System/Library",
            10 => "/System/Library/CoreServices",
            _ => "",
        };
        if !rest.is_empty() {
            list.push(rest.into());
        }
    }
    list
}

pub fn temporary() -> String {
    let text = std::env::var("TMPDIR")
        .ok()
        .filter(|t| t.starts_with('/'))
        .unwrap_or("/tmp".into());
    format!("{}/", text.trim_end_matches('/'))
}

fn kind(info: &fs::Metadata) -> &'static str {
    let file_type = info.file_type();
    use std::os::unix::fs::FileTypeExt;
    if file_type.is_dir() {
        "NSFileTypeDirectory"
    } else if file_type.is_symlink() {
        "NSFileTypeSymbolicLink"
    } else if file_type.is_socket() {
        "NSFileTypeSocket"
    } else if file_type.is_char_device() {
        "NSFileTypeCharacterSpecial"
    } else if file_type.is_block_device() {
        "NSFileTypeBlockSpecial"
    } else if file_type.is_file() {
        "NSFileTypeRegular"
    } else {
        "NSFileTypeUnknown"
    }
}

fn account(file: &str, id: u32) -> String {
    fs::read_to_string(file)
        .ok()
        .and_then(|text| {
            text.lines().find_map(|l| {
                let v: Vec<&str> = l.split(':').collect();
                (v.len() > 2 && v[2].parse() == Ok(id)).then(|| v[0].to_string())
            })
        })
        .unwrap_or_default()
}

unsafe fn attributes(info: &fs::Metadata) -> Id {
    let mut list = vec![
        (cfstr("NSFileSize"), unsigned(info.len())),
        (cfstr("NSFileType"), cfstr(kind(info))),
        (
            cfstr("NSFilePosixPermissions"),
            integer((info.mode() & 0o7777) as i64),
        ),
        (cfstr("NSFileOwnerAccountID"), integer(info.uid() as i64)),
        (
            cfstr("NSFileGroupOwnerAccountID"),
            integer(info.gid() as i64),
        ),
        (
            cfstr("NSFileOwnerAccountName"),
            string(&account("/etc/passwd", info.uid())),
        ),
        (
            cfstr("NSFileGroupOwnerAccountName"),
            string(&account("/etc/group", info.gid())),
        ),
        (cfstr("NSFileReferenceCount"), integer(info.nlink() as i64)),
        (cfstr("NSFileSystemNumber"), integer(info.dev() as i64)),
        (cfstr("NSFileSystemFileNumber"), unsigned(info.ino())),
        (cfstr("NSFileExtensionHidden"), boolean(false)),
    ];
    for (key, t) in [
        ("NSFileModificationDate", when(info.modified())),
        (
            "NSFileCreationDate",
            when(info.created().or(info.modified())),
        ),
    ] {
        if t != 0 {
            list.push((cfstr(key), t));
        }
    }
    dict(&list)
}

unsafe fn set_attributes(d: Id, path: &str) -> io::Result<()> {
    if d == 0 {
        return Ok(());
    }
    if let Some((n, _)) = num(get_str(d, "NSFilePosixPermissions")) {
        fs::set_permissions(path, fs::Permissions::from_mode(n.as_u64() as u32))?;
    }
    let t = get_str(d, "NSFileModificationDate");
    if t != 0 {
        let t = time_of(t) + EPOCH_2001;
        fs::File::open(path)?
            .set_modified(UNIX_EPOCH + std::time::Duration::from_secs_f64(t.max(0.0)))?;
    }
    Ok(())
}

fn space(path: &str) -> Option<[u64; 6]> {
    #[repr(C)]
    struct FileSystem {
        bsize: u64,
        frsize: u64,
        blocks: u64,
        bfree: u64,
        bavail: u64,
        files: u64,
        ffree: u64,
        rest: [u64; 16],
    }

    extern "C" {
        fn statvfs(path: *const c_char, s: *mut FileSystem) -> i32;
    }
    let mut q = PathBuf::from(path);
    while !q.exists() && q.pop() {}
    let c = std::ffi::CString::new(q.to_str()?).ok()?;
    unsafe {
        let mut file_system: FileSystem = std::mem::zeroed();
        (statvfs(c.as_ptr(), &mut file_system) == 0).then(|| {
            [
                file_system.frsize.max(1),
                file_system.blocks,
                file_system.bfree,
                file_system.bavail,
                file_system.files,
                file_system.ffree,
            ]
        })
    }
}

fn taken(path: &str) -> io::Result<()> {
    if fs::symlink_metadata(path).is_ok() {
        Err(io::Error::from_raw_os_error(17))
    } else {
        Ok(())
    }
}

fn copy_all(path: &Path, b: &Path) -> io::Result<()> {
    let info = fs::symlink_metadata(path)?;
    if info.is_symlink() {
        return std::os::unix::fs::symlink(fs::read_link(path)?, b);
    }
    if !info.is_dir() {
        fs::copy(path, b)?;
        if let (Ok(t), Ok(f)) = (info.modified(), fs::File::open(b)) {
            let _ = f.set_modified(t);
        }
        return Ok(());
    }
    fs::create_dir(b)?;
    for e in fs::read_dir(path)? {
        let e = e?;
        copy_all(&e.path(), &b.join(e.file_name()))?;
    }
    fs::set_permissions(b, info.permissions())
}

fn remove(path: &str) -> io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

fn move_to(a: &str, b: &str) -> io::Result<()> {
    taken(b)?;
    match fs::rename(a, b) {
        Err(error) if error.raw_os_error() == Some(18) => {
            copy_all(Path::new(a), Path::new(b))?;
            remove(a)
        }
        r => r,
    }
}

unsafe fn make_folder(path: &str, deep: bool, attrs: Id) -> io::Result<()> {
    if deep {
        fs::create_dir_all(path)?;
    } else {
        fs::create_dir(path)?;
    }
    set_attributes(attrs, path)
}

fn names(path: &str) -> io::Result<Vec<String>> {
    let mut list = vec![];
    for e in fs::read_dir(path)? {
        list.push(e?.file_name().to_string_lossy().into_owned());
    }
    list.sort();
    Ok(list)
}

fn below(root: &Path, at: &str, list: &mut Vec<String>) -> io::Result<()> {
    for name in names(&root.join(at).to_string_lossy())? {
        let q = if at.is_empty() {
            name
        } else {
            format!("{at}/{name}")
        };
        list.push(q.clone());
        if fs::symlink_metadata(root.join(&q)).is_ok_and(|m| m.is_dir()) {
            let _ = below(root, &q, list);
        }
    }
    Ok(())
}

fn same(a: &str, b: &str) -> bool {
    let (Ok(x), Ok(y)) = (fs::symlink_metadata(a), fs::symlink_metadata(b)) else {
        return false;
    };
    if x.is_dir() != y.is_dir() {
        return false;
    }
    if x.is_dir() {
        return match (names(a), names(b)) {
            (Ok(x), Ok(y)) => {
                x == y
                    && x.iter()
                        .all(|n| same(&format!("{a}/{n}"), &format!("{b}/{n}")))
            }
            _ => false,
        };
    }
    x.len() == y.len() && fs::read(a).ok() == fs::read(b).ok()
}

unsafe fn strings(v: &[String]) -> Id {
    array(&v.iter().map(|s| string(s)).collect::<Vec<_>>())
}

#[derive(Default)]
pub struct Walk(RefCell<WalkState>);

#[derive(Default)]
struct WalkState {
    root: PathBuf,
    stack: Vec<Vec<String>>,
    last: Option<String>,
    urls: bool,
    options: usize,
    skip: bool,
}

unsafe fn walk(root: &str, urls: bool, options: usize) -> Id {
    let o = create(cls!("NSDirectoryEnumerator"));
    let mut list = names(root).unwrap_or_default();
    list.reverse();
    *ivars::<Walk>(o).0.borrow_mut() = WalkState {
        root: root.into(),
        stack: vec![list],
        last: None,
        urls,
        options,
        skip: false,
    };
    auto(o)
}

fn package(name: &str) -> bool {
    [".app", ".bundle", ".framework", ".plugin", ".kext"]
        .iter()
        .any(|e| name.ends_with(e))
}

crate::classes! {
    class NSDirectoryEnumerator: NSEnumerator [Walk] {
        - "nextObject" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let r = {
                let mut w = ivars::<Walk>(me).0.borrow_mut();
                let last = w.last.take();
                let skip = std::mem::take(&mut w.skip);
                if let Some(line) = last {
                    if !skip
                        && w.options & 1 == 0
                        && !(w.options & 2 != 0 && package(&line))
                        && fs::symlink_metadata(w.root.join(&line)).is_ok_and(|m| m.is_dir())
                    {
                        let mut list: Vec<String> = names(&w.root.join(&line).to_string_lossy())
                            .unwrap_or_default()
                            .into_iter()
                            .map(|n| format!("{line}/{n}"))
                            .collect();
                        list.reverse();
                        w.stack.push(list);
                    }
                }
                loop {
                    let Some(list) = w.stack.last_mut() else {
                        break None;
                    };
                    let Some(name) = list.pop() else {
                        w.stack.pop();
                        continue;
                    };
                    if w.options & 4 != 0 && last_part(&name).starts_with('.') {
                        continue;
                    }
                    w.last = Some(name.clone());
                    break Some((w.urls, w.root.join(&name), name));
                }
            };
            match r {
                None => 0,
                Some((true, p, _)) => file_url(&p.to_string_lossy(), None),
                Some((_, _, n)) => string(&n),
            }
        }

        - "skipDescendants" "v@:"
        fn(me: Id, s: Sel) {
            ivars::<Walk>(me).0.borrow_mut().skip = true
        }

        - "skipDescendents" "v@:"
        fn(me: Id, s: Sel) {
            ivars::<Walk>(me).0.borrow_mut().skip = true
        }

        - "level" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            ivars::<Walk>(me).0.borrow().stack.len()
        }

        - "fileAttributes" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let path = {
                let w = ivars::<Walk>(me).0.borrow();
                w.last.as_ref().map(|l| w.root.join(l))
            };
            path.and_then(|q| fs::symlink_metadata(q).ok())
                .map_or(0, |m| attributes(&m))
        }

        - "directoryAttributes" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let q = ivars::<Walk>(me).0.borrow().root.clone();
            fs::symlink_metadata(q).map_or(0, |m| attributes(&m))
        }
    }

    class NSFileManager: NSObject [()] {
        + "defaultManager" "@@:"
        fn(me: Id, s: Sel) -> Id {
            static M: OnceLock<Id> = OnceLock::new();
            *M.get_or_init(|| create(cls!("NSFileManager")))
        }

        - "delegate" "@@:"
        fn(me: Id, s: Sel) -> Id {
            0
        }

        - "setDelegate:" "v@:@"
        fn(me: Id, s: Sel, d: Id) {
            if d != 0 {
                partly!("NSFileManager does not ask its delegate");
            }
        }

        - "fileExistsAtPath:" "c@:@"
        fn(me: Id, s: Sel, a: Id) -> bool {
            a != 0 && fs::metadata(full_path(a)).is_ok()
        }

        - "fileExistsAtPath:isDirectory:" "c@:@^c"
        fn(me: Id, s: Sel, a: Id, d: *mut u8) -> bool {
            let info = if a == 0 {
                None
            } else {
                fs::metadata(full_path(a)).ok()
            };
            if !d.is_null() {
                *d = info.as_ref().is_some_and(|m| m.is_dir()) as u8;
            }
            info.is_some()
        }

        - "isReadableFileAtPath:" "c@:@"
        fn(me: Id, s: Sel, a: Id) -> bool {
            access(&full_path(a), 4)
        }

        - "isWritableFileAtPath:" "c@:@"
        fn(me: Id, s: Sel, a: Id) -> bool {
            access(&full_path(a), 2)
        }

        - "isExecutableFileAtPath:" "c@:@"
        fn(me: Id, s: Sel, a: Id) -> bool {
            access(&full_path(a), 1)
        }

        - "isDeletableFileAtPath:" "c@:@"
        fn(me: Id, s: Sel, a: Id) -> bool {
            let q = full_path(a);
            access(&parent(&q), 2) && fs::symlink_metadata(&q).is_ok()
        }

        - "contentsAtPath:" "@@:@"
        fn(me: Id, s: Sel, a: Id) -> Id {
            fs::read(full_path(a)).map_or(0, own)
        }

        - "contentsEqualAtPath:andPath:" "c@:@@"
        fn(me: Id, s: Sel, a: Id, b: Id) -> bool {
            same(&full_path(a), &full_path(b))
        }

        - "createFileAtPath:contents:attributes:" "c@:@@@"
        fn(me: Id, s: Sel, a: Id, d: Id, t: Id) -> bool {
            let q = full_path(a);
            fs::write(&q, if d == 0 { &[] } else { bytes(d) }).is_ok()
                && set_attributes(t, &q).is_ok()
        }

        - "createDirectoryAtPath:withIntermediateDirectories:attributes:error:" "c@:@c@^@"
        fn(me: Id, s: Sel, a: Id, d: i8, t: Id, e: usize) -> bool {
            let q = full_path(a);
            done(make_folder(&q, d != 0, t), &q, true, e)
        }

        - "createDirectoryAtURL:withIntermediateDirectories:attributes:error:" "c@:@c@^@"
        fn(me: Id, s: Sel, a: Id, d: i8, t: Id, e: usize) -> bool {
            let q = full_path(a);
            done(make_folder(&q, d != 0, t), &q, true, e)
        }

        - "contentsOfDirectoryAtPath:error:" "@@:@^@"
        fn(me: Id, s: Sel, a: Id, e: usize) -> Id {
            let q = full_path(a);
            match names(&q) {
                Ok(v) => strings(&v),
                Err(x) => {
                    put_error(e, || file_error(&x, &q, false));
                    0
                }
            }
        }

        - "contentsOfDirectoryAtURL:includingPropertiesForKeys:options:error:" "@@:@@Q^@"
        fn(me: Id, s: Sel, a: Id, k: Id, o: usize, e: usize) -> Id {
            let q = full_path(a);
            match names(&q) {
                Ok(names) => array(
                    &names.iter()
                        .filter(|n| o & 4 == 0 || !n.starts_with('.'))
                        .map(|n| file_url(&format!("{q}/{n}"), None))
                        .collect::<Vec<_>>(),
                ),
                Err(x) => {
                    put_error(e, || file_error(&x, &q, false));
                    0
                }
            }
        }

        - "subpathsAtPath:" "@@:@"
        fn(me: Id, s: Sel, a: Id) -> Id {
            let mut list = vec![];
            if below(Path::new(&full_path(a)), "", &mut list).is_err() {
                return 0;
            }
            strings(&list)
        }

        - "subpathsOfDirectoryAtPath:error:" "@@:@^@"
        fn(me: Id, s: Sel, a: Id, e: usize) -> Id {
            let mut list = vec![];
            let q = full_path(a);
            if let Err(x) = below(Path::new(&q), "", &mut list) {
                put_error(e, || file_error(&x, &q, false));
                return 0;
            }
            strings(&list)
        }

        - "enumeratorAtPath:" "@@:@"
        fn(me: Id, s: Sel, a: Id) -> Id {
            let q = full_path(a);
            if fs::metadata(&q).is_ok_and(|m| m.is_dir()) {
                walk(&q, false, 0)
            } else {
                0
            }
        }

        - "enumeratorAtURL:includingPropertiesForKeys:options:errorHandler:" "@@:@@Q@?"
        fn(me: Id, s: Sel, a: Id, k: Id, o: usize, b: Id) -> Id {
            walk(&full_path(a), true, o)
        }

        - "removeItemAtPath:error:" "c@:@^@"
        fn(me: Id, s: Sel, a: Id, e: usize) -> bool {
            let q = full_path(a);
            done(remove(&q), &q, true, e)
        }

        - "removeItemAtURL:error:" "c@:@^@"
        fn(me: Id, s: Sel, a: Id, e: usize) -> bool {
            let q = full_path(a);
            done(remove(&q), &q, true, e)
        }

        - "moveItemAtPath:toPath:error:" "c@:@@^@"
        fn(me: Id, s: Sel, a: Id, b: Id, e: usize) -> bool {
            let (a, b) = (full_path(a), full_path(b));
            done(move_to(&a, &b), &b, true, e)
        }

        - "moveItemAtURL:toURL:error:" "c@:@@^@"
        fn(me: Id, s: Sel, a: Id, b: Id, e: usize) -> bool {
            let (a, b) = (full_path(a), full_path(b));
            done(move_to(&a, &b), &b, true, e)
        }

        - "copyItemAtPath:toPath:error:" "c@:@@^@"
        fn(me: Id, s: Sel, a: Id, b: Id, e: usize) -> bool {
            let (a, b) = (full_path(a), full_path(b));
            done(
                taken(&b).and_then(|_| copy_all(Path::new(&a), Path::new(&b))),
                &b,
                true,
                e,
            )
        }

        - "copyItemAtURL:toURL:error:" "c@:@@^@"
        fn(me: Id, s: Sel, a: Id, b: Id, e: usize) -> bool {
            let (a, b) = (full_path(a), full_path(b));
            done(
                taken(&b).and_then(|_| copy_all(Path::new(&a), Path::new(&b))),
                &b,
                true,
                e,
            )
        }

        - "linkItemAtPath:toPath:error:" "c@:@@^@"
        fn(me: Id, s: Sel, a: Id, b: Id, e: usize) -> bool {
            let (a, b) = (full_path(a), full_path(b));
            done(fs::hard_link(&a, &b), &b, true, e)
        }

        - "linkItemAtURL:toURL:error:" "c@:@@^@"
        fn(me: Id, s: Sel, a: Id, b: Id, e: usize) -> bool {
            let (a, b) = (full_path(a), full_path(b));
            done(fs::hard_link(&a, &b), &b, true, e)
        }

        - "createSymbolicLinkAtPath:withDestinationPath:error:" "c@:@@^@"
        fn(me: Id, s: Sel, a: Id, b: Id, e: usize) -> bool {
            let (a, b) = (full_path(a), text(b));
            done(std::os::unix::fs::symlink(b, &a), &a, true, e)
        }

        - "createSymbolicLinkAtURL:withDestinationURL:error:" "c@:@@^@"
        fn(me: Id, s: Sel, a: Id, b: Id, e: usize) -> bool {
            let (a, b) = (full_path(a), full_path(b));
            done(std::os::unix::fs::symlink(b, &a), &a, true, e)
        }

        - "destinationOfSymbolicLinkAtPath:error:" "@@:@^@"
        fn(me: Id, s: Sel, a: Id, e: usize) -> Id {
            let q = full_path(a);
            match fs::read_link(&q) {
                Ok(l) => string(&l.to_string_lossy()),
                Err(x) => {
                    put_error(e, || file_error(&x, &q, false));
                    0
                }
            }
        }

        - "replaceItemAtURL:withItemAtURL:backupItemName:options:resultingItemURL:error:" "c@:@@@Q^@^@"
        fn(me: Id, s: Sel, a: Id, b: Id, n: Id, o: usize, r: usize, e: usize) -> bool {
            let (x, y) = (full_path(a), full_path(b));
            if n != 0 && fs::metadata(&x).is_ok() {
                let _ = copy_all(Path::new(&x), &Path::new(&parent(&x)).join(text(n)));
            }
            if fs::metadata(&x).is_ok_and(|m| m.is_dir()) {
                let _ = fs::remove_dir_all(&x);
            }
            let ok = done(
                fs::rename(&y, &x)
                    .or_else(|_| copy_all(Path::new(&y), Path::new(&x)).and_then(|_| remove(&y))),
                &x,
                true,
                e,
            );
            if ok {
                put_error(r, || a);
            }
            ok
        }

        - "trashItemAtURL:resultingItemURL:error:" "c@:@^@^@"
        fn(me: Id, s: Sel, a: Id, r: usize, e: usize) -> bool {
            let q = full_path(a);
            let d = format!("{}/.Trash", home());
            let _ = fs::create_dir_all(&d);
            let name = last_part(&q);
            let mut to = format!("{d}/{name}");
            let mut i = 2;
            while fs::symlink_metadata(&to).is_ok() {
                to = format!("{d}/{name} {i}");
                i += 1;
            }
            let ok = done(move_to(&q, &to), &q, true, e);
            if ok {
                put_error(r, || file_url(&to, None));
            }
            ok
        }

        - "attributesOfItemAtPath:error:" "@@:@^@"
        fn(me: Id, s: Sel, a: Id, e: usize) -> Id {
            let q = full_path(a);
            match fs::symlink_metadata(&q) {
                Ok(m) => attributes(&m),
                Err(x) => {
                    put_error(e, || file_error(&x, &q, false));
                    0
                }
            }
        }

        - "fileAttributesAtPath:traverseLink:" "@@:@c"
        fn(me: Id, s: Sel, a: Id, l: i8) -> Id {
            let q = full_path(a);
            (if l != 0 {
                fs::metadata(&q)
            } else {
                fs::symlink_metadata(&q)
            })
            .map_or(0, |m| attributes(&m))
        }

        - "setAttributes:ofItemAtPath:error:" "c@:@@^@"
        fn(me: Id, s: Sel, d: Id, a: Id, e: usize) -> bool {
            let q = full_path(a);
            done(set_attributes(d, &q), &q, true, e)
        }

        - "attributesOfFileSystemForPath:error:" "@@:@^@"
        fn(me: Id, s: Sel, a: Id, e: usize) -> Id {
            let q = full_path(a);
            let Some(list) = space(&q) else {
                put_error(e, || {
                    error(
                        "NSCocoaErrorDomain",
                        260,
                        "The file system could not be read.",
                    )
                });
                return 0;
            };
            dict(&[
                (cfstr("NSFileSystemSize"), unsigned(list[0] * list[1])),
                (cfstr("NSFileSystemFreeSize"), unsigned(list[0] * list[3])),
                (cfstr("NSFileSystemNodes"), unsigned(list[4])),
                (cfstr("NSFileSystemFreeNodes"), unsigned(list[5])),
            ])
        }

        - "currentDirectoryPath" "@@:"
        fn(me: Id, s: Sel) -> Id {
            std::env::current_dir().map_or(0, |d| string(&d.to_string_lossy()))
        }

        - "changeCurrentDirectoryPath:" "c@:@"
        fn(me: Id, s: Sel, a: Id) -> bool {
            std::env::set_current_dir(full_path(a)).is_ok()
        }

        - "displayNameAtPath:" "@@:@"
        fn(me: Id, s: Sel, a: Id) -> Id {
            let q = full_path(a);
            let n = last_part(&q);
            string(n.strip_suffix(".app").unwrap_or(n))
        }

        - "componentsToDisplayForPath:" "@@:@"
        fn(me: Id, s: Sel, a: Id) -> Id {
            msg!(a, "pathComponents", () -> Id)
        }

        - "fileSystemRepresentationWithPath:" "r*@:@"
        fn(me: Id, s: Sel, a: Id) -> usize {
            msg!(string(&full_path(a)), "UTF8String", () -> usize)
        }

        - "stringWithFileSystemRepresentation:length:" "@@:r*Q"
        fn(me: Id, s: Sel, a: usize, n: usize) -> Id {
            string(&String::from_utf8_lossy(raw(a, n)))
        }

        - "URLsForDirectory:inDomains:" "@@:QQ"
        fn(me: Id, s: Sel, d: usize, m: usize) -> Id {
            array(
                &folders(d, m)
                    .iter()
                    .map(|p| file_url(p, Some(true)))
                    .collect::<Vec<_>>(),
            )
        }

        - "URLForDirectory:inDomain:appropriateForURL:create:error:" "@@:QQ@c^@"
        fn(me: Id, s: Sel, d: usize, m: usize, u: Id, c: i8, e: usize) -> Id {
            if d == 99 {
                let text = format!(
                    "{}yx-{}-{:x}",
                    temporary(),
                    crate::sys::getpid(),
                    crate::mac::system::uptime()
                );
                return if done(fs::create_dir_all(&text), &text, true, e) {
                    file_url(&text, Some(true))
                } else {
                    0
                };
            }
            let Some(q) = folders(d, m).into_iter().next() else {
                put_error(e, || {
                    error("NSCocoaErrorDomain", 260, "There is no such folder.")
                });
                return 0;
            };
            if c != 0 && !done(fs::create_dir_all(&q), &q, true, e) {
                return 0;
            }
            file_url(&q, Some(true))
        }

        - "containerURLForSecurityApplicationGroupIdentifier:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            let q = format!("{}/Library/Group Containers/{}", home(), text(n));
            let _ = fs::create_dir_all(&q);
            file_url(&q, Some(true))
        }

        - "temporaryDirectory" "@@:"
        fn(me: Id, s: Sel) -> Id {
            file_url(&temporary(), Some(true))
        }

        - "homeDirectoryForCurrentUser" "@@:"
        fn(me: Id, s: Sel) -> Id {
            file_url(&home(), Some(true))
        }

        - "mountedVolumeURLsIncludingResourceValuesForKeys:options:" "@@:@Q"
        fn(me: Id, s: Sel, k: Id, o: usize) -> Id {
            array(&[file_url("/", Some(true))])
        }

        - "ubiquityIdentityToken" "@@:"
        fn(me: Id, s: Sel) -> Id {
            0
        }

        - "URLForUbiquityContainerIdentifier:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            0
        }

        - "isUbiquitousItemAtURL:" "c@:@"
        fn(me: Id, s: Sel, u: Id) -> bool {
            false
        }
    }
}

fn access(q: &str, how: i32) -> bool {
    extern "C" {
        fn access(p: *const c_char, m: i32) -> i32;
    }
    std::ffi::CString::new(q).is_ok_and(|c| unsafe { access(c.as_ptr(), how) == 0 })
}

unsafe fn property(u: Id, key: &str) -> Option<io::Result<Id>> {
    let path = path_of(u);
    let info = match fs::symlink_metadata(&path) {
        Ok(m) => m,
        Err(e) => return Some(Err(e)),
    };
    let yes = |v: bool| Some(Ok(boolean(v)));
    let vol = |i: usize| Some(Ok(space(&path).map_or(0, |v| unsigned(v[0] * v[i]))));
    let name = last_part(&path);
    match key {
        "NSURLIsDirectoryKey" => yes(info.is_dir()),
        "NSURLIsRegularFileKey" => yes(info.is_file()),
        "NSURLIsSymbolicLinkKey" => yes(info.is_symlink()),
        "NSURLIsHiddenKey" => yes(name.starts_with('.')),
        "NSURLIsPackageKey" => yes(info.is_dir() && package(&name)),
        "NSURLIsApplicationKey" => yes(name.ends_with(".app")),
        "NSURLIsVolumeKey" => yes(path == "/"),
        "NSURLIsAliasFileKey" => yes(info.is_symlink()),
        "NSURLIsReadableKey" => yes(access(&path, 4)),
        "NSURLIsWritableKey" => yes(access(&path, 2)),
        "NSURLIsExecutableKey" => yes(access(&path, 1)),
        "NSURLIsExcludedFromBackupKey" => yes(false),
        "NSURLHasHiddenExtensionKey" => yes(false),
        "NSURLNameKey" => Some(Ok(string(&name))),
        "NSURLLocalizedNameKey" => Some(Ok(string(name.strip_suffix(".app").unwrap_or(&name)))),
        "NSURLPathKey" => Some(Ok(string(&path))),
        "NSURLParentDirectoryURLKey" => Some(Ok(file_url(&parent(&path), Some(true)))),
        "NSURLLinkCountKey" => Some(Ok(integer(info.nlink() as i64))),
        "NSURLFileSizeKey" | "NSURLTotalFileSizeKey" => Some(Ok(if info.is_dir() {
            0
        } else {
            unsigned(info.len())
        })),
        "NSURLFileAllocatedSizeKey" | "NSURLTotalFileAllocatedSizeKey" => {
            Some(Ok(unsigned(info.blocks() * 512)))
        }
        "NSURLContentModificationDateKey" => Some(Ok(when(info.modified()))),
        "NSURLAttributeModificationDateKey" => Some(Ok(date(info.ctime() as f64 - EPOCH_2001))),
        "NSURLContentAccessDateKey" => Some(Ok(when(info.accessed()))),
        "NSURLCreationDateKey" | "NSURLAddedToDirectoryDateKey" => {
            Some(Ok(when(info.created().or(info.modified()))))
        }
        "NSURLFileResourceTypeKey" => Some(Ok(cfstr(
            &kind(&info).replace("NSFileType", "NSURLFileResourceType"),
        ))),
        "NSURLFileResourceIdentifierKey" => Some(Ok(data(
            &[info.dev().to_le_bytes(), info.ino().to_le_bytes()].concat(),
        ))),
        "NSURLContentTypeKey" => {
            let object = class_named("UTType")?;
            if info.is_dir() {
                return Some(Ok(msg!(
                    object,
                    "typeWithIdentifier:",
                    (Id) -> Id,
                    cfstr("public.folder")
                )));
            }
            let e = extension(&path);
            let t = msg!(object, "typeWithFilenameExtension:", (Id) -> Id, string(&e));
            Some(Ok(if t != 0 {
                t
            } else {
                msg!(object, "typeWithIdentifier:", (Id) -> Id, cfstr("public.data"))
            }))
        }
        "NSURLVolumeAvailableCapacityKey"
        | "NSURLVolumeAvailableCapacityForImportantUsageKey"
        | "NSURLVolumeAvailableCapacityForOpportunisticUsageKey" => vol(3),
        "NSURLVolumeTotalCapacityKey" => vol(1),
        "NSURLVolumeURLKey" => Some(Ok(file_url("/", Some(true)))),
        "NSURLVolumeIsLocalKey" | "NSURLVolumeIsInternalKey" => yes(true),
        "NSURLVolumeIsReadOnlyKey" => yes(!access(&path, 2)),
        "NSURLVolumeSupportsCaseSensitiveNamesKey" => yes(true),
        "NSURLVolumeNameKey" | "NSURLVolumeLocalizedNameKey" => Some(Ok(cfstr("Linux"))),
        _ => None,
    }
}

crate::extend! { register_more,
    NSURL {
        - "getResourceValue:forKey:error:" "c@:^@@^@"
        fn(me: Id, s: Sel, v: *mut Id, key: Id, e: usize) -> bool {
            if !v.is_null() {
                *v = 0;
            }
            match property(me, &text(key)) {
                Some(Ok(o)) => {
                    if !v.is_null() {
                        *v = o;
                    }
                    true
                }
                Some(Err(x)) => {
                    put_error(e, || file_error(&x, &path_of(me), false));
                    false
                }
                None => {
                    partly!("the file property {} is not known", text(key));
                    true
                }
            }
        }

        - "resourceValuesForKeys:error:" "@@:@^@"
        fn(me: Id, s: Sel, k: Id, e: usize) -> Id {
            let mut list = vec![];
            for k in items(k) {
                match property(me, &text(k)) {
                    Some(Ok(0)) | None => {}
                    Some(Ok(o)) => list.push((k, o)),
                    Some(Err(x)) => {
                        put_error(e, || file_error(&x, &path_of(me), false));
                        return 0;
                    }
                }
            }
            dict(&list)
        }

        - "setResourceValue:forKey:error:" "c@:@@^@"
        fn(me: Id, s: Sel, v: Id, k: Id, e: usize) -> bool {
            true
        }

        - "setResourceValues:error:" "c@:@^@"
        fn(me: Id, s: Sel, v: Id, e: usize) -> bool {
            true
        }

        - "removeAllCachedResourceValues" "v@:"
        fn(me: Id, s: Sel) {}

        - "checkResourceIsReachableAndReturnError:" "c@:^@"
        fn(me: Id, s: Sel, e: usize) -> bool {
            let q = path_of(me);
            done(fs::symlink_metadata(&q).map(|_| ()), &q, false, e)
        }
    }
    NSDictionary {
        - "fileSize" "Q@:"
        fn(me: Id, s: Sel) -> u64 {
            num(get_str(me, "NSFileSize")).map_or(0, |n| n.0.as_u64())
        }

        - "fileType" "@@:"
        fn(me: Id, s: Sel) -> Id {
            get_str(me, "NSFileType")
        }

        - "fileModificationDate" "@@:"
        fn(me: Id, s: Sel) -> Id {
            get_str(me, "NSFileModificationDate")
        }

        - "fileCreationDate" "@@:"
        fn(me: Id, s: Sel) -> Id {
            get_str(me, "NSFileCreationDate")
        }

        - "filePosixPermissions" "Q@:"
        fn(me: Id, s: Sel) -> u64 {
            num(get_str(me, "NSFilePosixPermissions")).map_or(0, |n| n.0.as_u64())
        }
    }
}

crate::apis_c! {
    fn NSSearchPathForDirectoriesInDomains(d: usize, m: usize, full: u8) -> Id {
        strings(
            &folders(d, m)
                .into_iter()
                .map(|path| {
                    if full == 0 {
                        path.replacen(&home(), "~", 1)
                    } else {
                        path
                    }
                })
                .collect::<Vec<_>>(),
        )
    }

    fn NSTemporaryDirectory() -> Id {
        string(&temporary())
    }

    fn NSHomeDirectory() -> Id {
        string(&home())
    }

    fn NSHomeDirectoryForUser(u: Id) -> Id {
        string(&home())
    }

    fn NSOpenStepRootDirectory() -> Id {
        cfstr("/")
    }

    fn NSHFSTypeOfFile(p: Id) -> Id {
        0
    }
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    string_constants(
        map,
        "NSFileSize NSFileType NSFileTypeDirectory NSFileTypeRegular NSFileTypeSymbolicLink \
         NSFileTypeSocket NSFileTypeCharacterSpecial NSFileTypeBlockSpecial NSFileTypeUnknown \
         NSFileModificationDate NSFileCreationDate NSFilePosixPermissions NSFileOwnerAccountID \
         NSFileGroupOwnerAccountID NSFileOwnerAccountName NSFileGroupOwnerAccountName \
         NSFileReferenceCount NSFileSystemNumber NSFileSystemFileNumber NSFileExtensionHidden \
         NSFileImmutable NSFileAppendOnly NSFileBusy NSFileHFSCreatorCode NSFileHFSTypeCode \
         NSFileProtectionKey NSFileProtectionNone NSFileProtectionComplete NSFileSystemSize \
         NSFileSystemFreeSize NSFileSystemNodes NSFileSystemFreeNodes",
    );
    string_constants(
        map,
        "NSURLIsDirectoryKey NSURLIsRegularFileKey NSURLIsSymbolicLinkKey NSURLIsHiddenKey \
         NSURLIsPackageKey NSURLIsApplicationKey NSURLIsVolumeKey NSURLIsAliasFileKey \
         NSURLIsReadableKey NSURLIsWritableKey NSURLIsExecutableKey NSURLIsExcludedFromBackupKey \
         NSURLHasHiddenExtensionKey NSURLNameKey NSURLLocalizedNameKey NSURLPathKey \
         NSURLParentDirectoryURLKey NSURLLinkCountKey NSURLFileSizeKey NSURLTotalFileSizeKey \
         NSURLFileAllocatedSizeKey NSURLTotalFileAllocatedSizeKey NSURLContentModificationDateKey \
         NSURLAttributeModificationDateKey NSURLContentAccessDateKey NSURLCreationDateKey \
         NSURLAddedToDirectoryDateKey NSURLFileResourceTypeKey NSURLFileResourceIdentifierKey \
         NSURLContentTypeKey NSURLTypeIdentifierKey NSURLVolumeAvailableCapacityKey \
         NSURLVolumeAvailableCapacityForImportantUsageKey \
         NSURLVolumeAvailableCapacityForOpportunisticUsageKey NSURLVolumeTotalCapacityKey \
         NSURLVolumeURLKey NSURLVolumeIsLocalKey NSURLVolumeIsInternalKey \
         NSURLVolumeIsReadOnlyKey NSURLVolumeNameKey NSURLVolumeLocalizedNameKey \
         NSURLVolumeUUIDStringKey NSURLEffectiveIconKey NSURLTagNamesKey NSURLFileScheme=file \
         NSURLFileResourceTypeDirectory NSURLFileResourceTypeRegular \
         NSURLFileResourceTypeSymbolicLink",
    );
}
