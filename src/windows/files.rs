use std::ffi::{c_void, CString};
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use crate::apis;
use crate::sys::*;
use crate::util::*;
use crate::windows::objects::{self, Kind, Obj};
use crate::windows::thread::set_error;

pub fn drive_c() -> &'static Path {
    static C: OnceLock<PathBuf> = OnceLock::new();
    C.get_or_init(|| {
        let path = std::env::var_os("YX_PREFIX")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").unwrap_or("/tmp".into()))
                    .join(".local/share/yx")
            })
            .join("drive_c");
        for text in [
            "windows/system32",
            "users/player/Temp",
            "users/player/AppData/Local",
            "users/player/AppData/Roaming",
        ] {
            let _ = fs::create_dir_all(path.join(text));
        }
        path
    })
}

pub fn nocase(path: &Path) -> PathBuf {
    if path.symlink_metadata().is_ok() {
        return path.into();
    }
    let mut out = PathBuf::new();
    for component in path.components() {
        let n = out.join(component);
        if matches!(component, Component::Normal(_)) && n.symlink_metadata().is_err() {
            let want = component.as_os_str().to_string_lossy().to_lowercase();
            if let Some(entry) = fs::read_dir(if out.as_os_str().is_empty() {
                Path::new(".")
            } else {
                &out
            })
            .ok()
            .and_then(|d| {
                d.flatten()
                    .find(|e| e.file_name().to_string_lossy().to_lowercase() == want)
            }) {
                out.push(entry.file_name());
                continue;
            }
        }
        out = n;
    }
    out
}

pub fn host(name: &str) -> PathBuf {
    let n = name
        .strip_prefix("\\\\?\\")
        .or(name.strip_prefix("\\\\.\\"))
        .or(name.strip_prefix("\\??\\"))
        .unwrap_or(name);
    match n.to_ascii_uppercase().as_str() {
        "NUL" => return "/dev/null".into(),
        "CONOUT$" | "CONIN$" => return "/dev/tty".into(),
        _ => {}
    }
    let text = n.replace('\\', "/");
    let bytes = text.as_bytes();
    let path = if bytes.len() >= 2 && bytes[1] == b':' {
        let rest = text[2..].trim_start_matches('/');
        if bytes[0].eq_ignore_ascii_case(&b'z') {
            Path::new("/").join(rest)
        } else {
            drive_c().join(rest)
        }
    } else if text.starts_with('/') {
        drive_c().join(text.trim_start_matches('/'))
    } else {
        PathBuf::from(if text.is_empty() { "." } else { &text })
    };
    nocase(&path)
}

pub fn win_path(path: &Path) -> String {
    match path.strip_prefix(drive_c()) {
        Ok(r) => format!("C:\\{}", r.to_string_lossy().replace('/', "\\")),
        _ => format!("Z:{}", path.to_string_lossy().replace('/', "\\")),
    }
}

pub fn full(name: &str) -> String {
    if name.starts_with("\\\\?\\") {
        return name.into();
    }
    let n = name.replace('/', "\\");
    let bytes = n.as_bytes();
    let whole = if bytes.len() >= 2 && bytes[1] == b':' {
        n
    } else if n.starts_with('\\') {
        format!("C:{n}")
    } else {
        format!(
            "{}\\{n}",
            win_path(&std::env::current_dir().unwrap_or("/".into())).trim_end_matches('\\')
        )
    };
    let mut out: Vec<&str> = vec![];
    let slash = whole.ends_with('\\');
    for (i, c) in whole.split('\\').enumerate() {
        match c {
            "" | "." => {}
            ".." => {
                if out.len() > 1 {
                    out.pop();
                }
            }
            c => {
                let _ = i;
                out.push(c)
            }
        }
    }
    let mut text = out.join("\\");
    if out.len() == 1 || slash {
        text.push('\\');
    }
    text
}

pub fn win_error(e: i32) -> u32 {
    match e {
        2 => 2,
        20 => 3,
        1 | 13 | 21 | 30 => 5,
        9 => 6,
        12 => 8,
        17 => 80,
        18 => 17,
        22 => 87,
        24 => 4,
        28 => 112,
        32 => 109,
        36 => 206,
        39 => 145,
        40 => 1921,
        _ => 31,
    }
}

fn io_error(e: &std::io::Error) -> u32 {
    win_error(e.raw_os_error().unwrap_or(5))
}

fn done(r: std::io::Result<()>) -> i32 {
    match r {
        Ok(()) => 1,
        Err(error) => {
            set_error(io_error(&error));
            0
        }
    }
}

fn no_file(path: &Path, e: u32) -> u32 {
    if e == 2
        && !path
            .parent()
            .is_none_or(|d| d.as_os_str().is_empty() || d.exists())
    {
        3
    } else {
        e
    }
}

fn attrs(info: &fs::Metadata) -> u32 {
    (if info.is_dir() { 0x10 } else { 0x20 })
        | (info.mode() & 0o200 == 0) as u32
        | if info.file_type().is_symlink() {
            0x400
        } else {
            0
        }
}

pub fn filetime(s: i64, ns: i64) -> i64 {
    (s + 11_644_473_600) * 10_000_000 + ns / 100
}

fn times(info: &fs::Metadata) -> [i64; 3] {
    [
        filetime(info.ctime(), info.ctime_nsec()),
        filetime(info.atime(), info.atime_nsec()),
        filetime(info.mtime(), info.mtime_nsec()),
    ]
}

fn open_file(path: PathBuf, access: u32, how: u32, flags: u32) -> Result<(usize, bool), u32> {
    let (r, w, ap) = (
        access & 0x9000_0001 != 0,
        access & 0x5000_0002 != 0,
        access & 0x5000_0006 == 4,
    );
    let there = path.symlink_metadata().is_ok();
    let is_dir = path.is_dir();
    if is_dir && flags & 0x0200_0000 == 0 {
        return Err(5);
    }
    let mut f = 0x80000
        | match (r, w || ap) {
            (true, true) => 2,
            (false, true) => 1,
            _ => 0,
        };
    if is_dir {
        f = 0x80000;
    } else if ap {
        f |= 0x400;
    }
    f |= match how {
        1 => 0xc0,
        2 => 0x240,
        4 => 0x40,
        5 => 0x200,
        _ => 0,
    };
    if flags & 0x20_0000 != 0 && !r && !w && !ap {
        f = 0x22_0000 | 0x80000;
    }
    let c = CString::new(path.as_os_str().as_bytes()).map_err(|_| 123u32)?;
    let mut fd = unsafe { open(c.as_ptr(), f, 0o644) };
    if fd < 0 && errno() == 13 && !r && !w && !ap {
        fd = unsafe { open(c.as_ptr(), 0x28_0000) };
    }
    if fd < 0 {
        return Err(no_file(&path, win_error(errno())));
    }
    let p = path
        .canonicalize()
        .ok()
        .filter(|_| f & 0x2_0000 == 0)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default().join(&path));
    Ok((
        objects::add(Obj::new(Kind::File {
            fd,
            path: p,
            delete: flags & 0x400_0000 != 0,
            dir: Mutex::new(None),
        })),
        there,
    ))
}

pub fn fd_of(h: usize) -> Option<(i32, Arc<Obj>)> {
    let object = objects::get(h)?;
    if let Kind::File { fd, .. } = &object.kind {
        Some((*fd, object.clone()))
    } else {
        None
    }
}

fn path_of(h: usize) -> Option<PathBuf> {
    if let Kind::File { path, .. } = &objects::get(h)?.kind {
        Some(path.clone())
    } else {
        None
    }
}

fn meta(h: usize) -> Option<fs::Metadata> {
    let (fd, _k) = fd_of(h)?;
    fs::metadata(format!("/proc/self/fd/{fd}")).ok()
}

fn names(path: &Path) -> std::io::Result<std::vec::IntoIter<String>> {
    let mut list = vec![".".to_string(), "..".into()];
    list.extend(
        fs::read_dir(path)?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned()),
    );
    Ok(list.into_iter())
}

fn glob(letter: &[char], s: &[char]) -> bool {
    match letter.first() {
        None => s.is_empty(),
        Some('*') => (0..=s.len()).any(|i| glob(&letter[1..], &s[i..])),
        Some('?') => !s.is_empty() && glob(&letter[1..], &s[1..]),
        Some(c) => s.first() == Some(c) && glob(&letter[1..], &s[1..]),
    }
}

unsafe fn find_data(dir: &Path, name: &str, out: usize) {
    std::ptr::write_bytes(out as *mut u8, 0, 592);
    if let Ok(info) = dir.join(name).symlink_metadata() {
        write_at(out, attrs(&info));
        for (i, t) in times(&info).iter().enumerate() {
            write_at(out + 4 + i * 8, *t);
        }
        write_at(out + 28, (info.len() >> 32) as u32);
        write_at(out + 32, info.len() as u32);
    }
    put_wide(name, (out + 44) as *mut u16, 260);
}

unsafe fn transfer(
    h: usize,
    pointer: *mut u8,
    count: u32,
    at: Option<i64>,
    write_it: bool,
) -> Result<u32, u32> {
    let (fd, _k) = fd_of(h).ok_or(6u32)?;
    let (b, n) = (pointer as *mut c_void, count as usize);
    if fd == 1 && write_it {
        crate::windows::crt::flush_all();
    }
    let result = match (write_it, at) {
        (true, None) => write(fd, b, n),
        (true, Some(o)) => pwrite(fd, b, n, o),
        (false, None) => read(fd, b, n),
        (false, Some(o)) => pread(fd, b, n, o),
    };
    if result < 0 {
        Err(win_error(errno()))
    } else {
        Ok(result as u32)
    }
}

fn delete(path: &Path) -> std::io::Result<()> {
    if path.symlink_metadata()?.is_dir() {
        fs::remove_dir(path)
    } else {
        fs::remove_file(path)
    }
}

apis! {
    fn CreateFileW(
        n: *const u16,
        access: u32,
        share: u32,
        sa: usize,
        how: u32,
        flags: u32,
        tpl: usize,
    ) -> usize {
        match open_file(host(&wstr(n)), access, how, flags) {
            Ok((h, there)) => {
                set_error(if there && (how == 2 || how == 4) {
                    183
                } else {
                    0
                });
                h
            }
            Err(error) => {
                set_error(error);
                !0
            }
        }
    }

    fn CreateFileA(
        n: *const u8,
        access: u32,
        share: u32,
        sa: usize,
        how: u32,
        flags: u32,
        tpl: usize,
    ) -> usize {
        let mut w = wide(&astr(n));
        w.push(0);
        CreateFileW(w.as_ptr(), access, share, sa, how, flags, tpl)
    }

    fn NtOpenFile(out: *mut usize, access: u32, oa: usize, io: usize, share: u32, opt: u32) -> u32 {
        let us: usize = read_at(oa + 16);
        let name = wstrn(read_at(us + 8), read_at::<u16>(us) as usize / 2);
        let root: usize = read_at(oa + 8);
        let path = if root != 0 {
            let Some(r) = path_of(root) else {
                return 0xC000_0008;
            };
            if name.is_empty() {
                r
            } else {
                nocase(&r.join(name.replace('\\', "/")))
            }
        } else {
            host(&name)
        };
        match open_file(
            path,
            access & !0x4000_0000 | (access >> 30 & 1) << 1,
            3,
            0x0200_0000 | opt & 0x20_0000,
        ) {
            Ok((h, _)) => {
                *out = h;
                write_at(io, 0usize);
                0
            }
            Err(2) => 0xC000_0034,
            Err(3) => 0xC000_003A,
            Err(5) => 0xC000_0022,
            Err(_) => 0xC000_0001,
        }
    }

    fn NtReadFile(
        h: usize,
        ev: usize,
        apc: usize,
        ctx: usize,
        io: usize,
        b: *mut u8,
        n: u32,
        at: *const i64,
        key: usize,
    ) -> u32 {
        let r = transfer(h, b, n, at.as_ref().copied(), false);
        let s = match r {
            Ok(0) if n > 0 => 0xC000_0011,
            Ok(_) => 0,
            Err(6) => 0xC000_0008,
            Err(5) => 0xC000_0022,
            Err(_) => 0xC000_0001,
        };
        write_at(io, s as usize);
        write_at(io + 8, r.unwrap_or(0) as usize);
        s
    }

    fn NtWriteFile(
        h: usize,
        ev: usize,
        apc: usize,
        ctx: usize,
        io: usize,
        b: *mut u8,
        n: u32,
        at: *const i64,
        key: usize,
    ) -> u32 {
        let r = transfer(h, b, n, at.as_ref().copied().filter(|o| *o >= 0), true);
        let s = match r {
            Ok(_) => 0,
            Err(6) => 0xC000_0008,
            Err(109) => 0xC000_014B,
            Err(112) => 0xC000_007F,
            Err(5) => 0xC000_0022,
            Err(_) => 0xC000_0001,
        };
        write_at(io, s as usize);
        write_at(io + 8, r.unwrap_or(0) as usize);
        s
    }

    fn RtlNtStatusToDosError(s: u32) -> u32 {
        match s {
            0 => 0,
            0xC000_0034 => 2,
            0xC000_003A => 3,
            0xC000_0022 => 5,
            0xC000_0008 => 6,
            0xC000_0011 => 38,
            0xC000_014B => 109,
            0xC000_007F => 112,
            0xC000_000D => 87,
            _ => 317,
        }
    }

    fn ReadFile(h: usize, b: *mut u8, n: u32, got: *mut u32, ov: usize) -> i32 {
        let r = transfer(h, b, n, (ov != 0).then(|| read_at(ov + 16)), false);
        if !got.is_null() {
            *got = *r.as_ref().unwrap_or(&0);
        }
        match r {
            Ok(0) if ov != 0 && n > 0 => {
                set_error(38);
                0
            }
            Ok(_) => 1,
            Err(error) => {
                set_error(error);
                0
            }
        }
    }

    fn WriteFile(h: usize, b: *mut u8, n: u32, got: *mut u32, ov: usize) -> i32 {
        let r = transfer(h, b, n, (ov != 0).then(|| read_at(ov + 16)), true);
        if !got.is_null() {
            *got = *r.as_ref().unwrap_or(&0);
        }
        match r {
            Ok(_) => 1,
            Err(error) => {
                set_error(error);
                0
            }
        }
    }

    fn SetFilePointerEx(h: usize, d: i64, out: *mut i64, how: u32) -> i32 {
        let Some((fd, _k)) = fd_of(h) else {
            set_error(6);
            return 0;
        };
        let result = lseek(fd, d, how as i32);
        if result < 0 {
            set_error(if errno() == 22 {
                131
            } else {
                win_error(errno())
            });
            return 0;
        }
        if !out.is_null() {
            *out = result;
        }
        1
    }

    fn SetFilePointer(h: usize, lo: i32, hi: *mut i32, how: u32) -> u32 {
        let d = if hi.is_null() {
            lo as i64
        } else {
            (*hi as i64) << 32 | lo as u32 as i64
        };
        let mut o = 0;
        if SetFilePointerEx(h, d, &mut o, how) == 0 {
            return !0;
        }
        if !hi.is_null() {
            *hi = (o >> 32) as i32;
        }
        set_error(0);
        o as u32
    }

    fn SetEndOfFile(h: usize) -> i32 {
        let Some((fd, _k)) = fd_of(h) else {
            set_error(6);
            return 0;
        };
        (ftruncate(fd, lseek(fd, 0, 1)) == 0) as i32
    }

    fn FlushFileBuffers(h: usize) -> i32 {
        let Some((fd, _k)) = fd_of(h) else {
            set_error(6);
            return 0;
        };
        fsync(fd);
        1
    }

    fn GetFileSizeEx(h: usize, out: *mut i64) -> i32 {
        let Some(info) = meta(h) else {
            set_error(6);
            return 0;
        };
        *out = info.len() as i64;
        1
    }

    fn GetFileSize(h: usize, hi: *mut u32) -> u32 {
        let Some(info) = meta(h) else {
            set_error(6);
            return !0;
        };
        if !hi.is_null() {
            *hi = (info.len() >> 32) as u32;
        }
        info.len() as u32
    }

    fn GetFileType(h: usize) -> u32 {
        let Some(info) = meta(h) else {
            set_error(6);
            return 0;
        };
        set_error(0);
        match info.mode() & 0o170000 {
            0o020000 => 2,
            0o010000 | 0o140000 => 3,
            _ => 1,
        }
    }

    fn GetFileInformationByHandle(h: usize, o: usize) -> i32 {
        let Some(info) = meta(h) else {
            set_error(6);
            return 0;
        };
        write_at(o, attrs(&info));
        for (i, t) in times(&info).iter().enumerate() {
            write_at(o + 4 + i * 8, *t);
        }
        for (i, value) in [
            info.dev() as u32,
            (info.len() >> 32) as u32,
            info.len() as u32,
            info.nlink() as u32,
            (info.ino() >> 32) as u32,
            info.ino() as u32,
        ]
        .iter()
        .enumerate()
        {
            write_at(o + 28 + i * 4, *value);
        }
        1
    }

    fn GetFileInformationByHandleEx(h: usize, class: u32, o: usize, n: u32) -> i32 {
        let Some(object) = objects::get(h) else {
            set_error(6);
            return 0;
        };
        let Kind::File { path, dir, .. } = &object.kind else {
            set_error(6);
            return 0;
        };
        let Some(info) = meta(h) else {
            set_error(6);
            return 0;
        };
        match class {
            0 => {
                let t = times(&info);
                write_at(o, t[0]);
                write_at(o + 8, t[1]);
                write_at(o + 16, t[2]);
                write_at(o + 24, t[2]);
                write_at(o + 32, attrs(&info));
                1
            }
            1 => {
                write_at(o, info.blocks() as i64 * 512);
                write_at(o + 8, info.len() as i64);
                write_at(o + 16, info.nlink() as u32);
                write_at(o + 20, 0u8);
                write_at(o + 21, info.is_dir() as u8);
                1
            }
            9 => {
                let m = path.symlink_metadata().unwrap_or(info);
                write_at(o, attrs(&m));
                write_at(
                    o + 4,
                    if m.file_type().is_symlink() {
                        0xA000_000Cu32
                    } else {
                        0
                    },
                );
                1
            }
            10 | 11 => {
                let mut it = dir.lock().unwrap();
                if class == 11 || it.is_none() {
                    *it = names(path).ok();
                }
                let Some(it) = it.as_mut() else {
                    set_error(5);
                    return 0;
                };
                let (mut at, mut last) = (o, 0);
                while let Some(nm) = it.as_slice().first() {
                    let w = wide(nm);
                    let len = (104 + w.len() * 2 + 7) & !7;
                    if at + len > o + n as usize {
                        break;
                    }
                    std::ptr::write_bytes(at as *mut u8, 0, 104);
                    if let Ok(m) = path.join(nm).symlink_metadata() {
                        let t = times(&m);
                        for (i, value) in [
                            t[0],
                            t[1],
                            t[2],
                            t[2],
                            m.len() as i64,
                            m.blocks() as i64 * 512,
                        ]
                        .iter()
                        .enumerate()
                        {
                            write_at(at + 8 + i * 8, *value);
                        }
                        write_at(at + 56, attrs(&m));
                        write_at(at + 96, m.ino());
                    }
                    write_at(at + 60, w.len() as u32 * 2);
                    for (i, c) in w.iter().enumerate() {
                        write_at(at + 104 + i * 2, *c);
                    }
                    if last != 0 {
                        write_at(last, (at - last) as u32);
                    }
                    last = at;
                    at += len;
                    it.next();
                }
                if last == 0 {
                    set_error(18);
                    0
                } else {
                    1
                }
            }
            18 => {
                write_at(o, info.dev());
                write_at(o + 8, info.ino() as u128);
                1
            }
            _ => {
                set_error(87);
                0
            }
        }
    }

    fn SetFileInformationByHandle(h: usize, class: u32, i: usize, n: u32) -> i32 {
        let Some(path) = path_of(h) else {
            set_error(6);
            return 0;
        };
        match class {
            0 | 5 => 1,
            3 | 22 => {
                let t = host(&wstrn(
                    (i + 20) as *const u16,
                    read_at::<u32>(i + 16) as usize / 2,
                ));
                if read_at::<u32>(i) & 1 == 0 && t.exists() {
                    set_error(183);
                    return 0;
                }
                done(fs::rename(path, t))
            }
            4 | 21 => {
                if read_at::<u8>(i) & 1 != 0 {
                    done(delete(&path))
                } else {
                    1
                }
            }
            6 => {
                let (fd, _k) = fd_of(h).unwrap();
                (ftruncate(fd, read_at(i)) == 0) as i32
            }
            _ => {
                set_error(87);
                0
            }
        }
    }

    fn SetFileTime(h: usize, c: *const i64, a: *const i64, w: *const i64) -> i32 {
        let Some((fd, _k)) = fd_of(h) else {
            set_error(6);
            return 0;
        };
        let f = |p: *const i64| {
            if p.is_null() {
                (0, 0x3fff_fffe)
            } else {
                let t = p.read_unaligned();
                (t / 10_000_000 - 11_644_473_600, t % 10_000_000 * 100)
            }
        };
        let (a, w) = (f(a), f(w));
        (futimens(fd, &[a.0, a.1, w.0, w.1]) == 0) as i32
    }

    fn GetFinalPathNameByHandleW(h: usize, b: *mut u16, n: u32, f: u32) -> u32 {
        let Some(path) = path_of(h) else {
            set_error(6);
            return 0;
        };
        put_wide(&format!("\\\\?\\{}", win_path(&path)), b, n)
    }

    fn GetFullPathNameA(n: *const u8, cap: u32, b: *mut u8, part: *mut *mut u8) -> u32 {
        let mut w = wide(&astr(n));
        w.push(0);
        let mut o = [0u16; 2048];
        let k = GetFullPathNameW(w.as_ptr(), 2048, o.as_mut_ptr(), std::ptr::null_mut());
        let text = wstrn(o.as_ptr(), k as usize);
        let r = put_ansi(&text, b, cap);
        if !part.is_null() && !b.is_null() {
            *part = b.add(text.rfind('\\').map_or(0, |i| i + 1));
        }
        r
    }

    fn GetFullPathNameW(n: *const u16, cap: u32, b: *mut u16, part: *mut *mut u16) -> u32 {
        let text = full(&wstr(n));
        let r = put_wide(&text, b, cap);
        if !part.is_null() {
            *part = match text.rfind('\\') {
                Some(i) if i + 1 < text.len() && r < cap => b.add(wide(&text[..=i]).len()),
                _ => std::ptr::null_mut(),
            };
        }
        r
    }

    fn CreateDirectoryW(n: *const u16, sa: usize) -> i32 {
        let path = host(&wstr(n));
        match fs::create_dir(&path) {
            Ok(()) => 1,
            Err(error) => {
                let c = io_error(&error);
                set_error(if c == 80 {
                    183
                } else if c == 2 {
                    3
                } else {
                    c
                });
                0
            }
        }
    }

    fn RemoveDirectoryW(n: *const u16) -> i32 {
        done(fs::remove_dir(host(&wstr(n))))
    }

    fn DeleteFileW(n: *const u16) -> i32 {
        done(fs::remove_file(host(&wstr(n))))
    }

    fn DeleteFileA(n: *const u8) -> i32 {
        done(fs::remove_file(host(&astr(n))))
    }

    fn MoveFileExW(a: *const u16, b: *const u16, f: u32) -> i32 {
        let path = host(&wstr(b));
        if f & 1 == 0 && path.exists() {
            set_error(183);
            return 0;
        }
        done(fs::rename(host(&wstr(a)), path))
    }

    fn CopyFileW(a: *const u16, b: *const u16, fail: i32) -> i32 {
        let path = host(&wstr(b));
        if fail != 0 && path.exists() {
            set_error(80);
            return 0;
        }
        done(fs::copy(host(&wstr(a)), path).map(|_| ()))
    }

    fn GetFileAttributesW(n: *const u16) -> u32 {
        let path = host(&wstr(n));
        match path.symlink_metadata() {
            Ok(m) => attrs(&m),
            Err(error) => {
                set_error(no_file(&path, io_error(&error)));
                !0
            }
        }
    }

    fn GetFileAttributesA(n: *const u8) -> u32 {
        let mut w = wide(&astr(n));
        w.push(0);
        GetFileAttributesW(w.as_ptr())
    }

    fn SetFileAttributesW(n: *const u16, a: u32) -> i32 {
        host(&wstr(n)).exists() as i32
    }

    fn GetFileAttributesExW(n: *const u16, l: u32, o: usize) -> i32 {
        let path = host(&wstr(n));
        match path.metadata() {
            Ok(info) => {
                write_at(o, attrs(&info));
                for (i, t) in times(&info).iter().enumerate() {
                    write_at(o + 4 + i * 8, *t);
                }
                write_at(o + 28, (info.len() >> 32) as u32);
                write_at(o + 32, info.len() as u32);
                1
            }
            Err(error) => {
                set_error(no_file(&path, io_error(&error)));
                0
            }
        }
    }

    fn FindFirstFileExW(n: *const u16, l: u32, o: usize, op: u32, f: usize, fl: u32) -> usize {
        let text = wstr(n).replace('/', "\\");
        let (d, pat) = text.rsplit_once('\\').unwrap_or((".", &text));
        let dir = host(&if d.ends_with(':') {
            format!("{d}\\")
        } else {
            d.to_string()
        });
        let pat: Vec<char> = if pat == "*.*" {
            vec!['*']
        } else {
            pat.to_lowercase().chars().collect()
        };
        let lines = match names(&dir) {
            Ok(l) => l,
            Err(_) => {
                set_error(3);
                return !0;
            }
        };
        let mut list = lines
            .filter(|x| glob(&pat, &x.to_lowercase().chars().collect::<Vec<_>>()))
            .collect::<Vec<_>>()
            .into_iter();
        let Some(first) = list.next() else {
            set_error(2);
            return !0;
        };
        find_data(&dir, &first, o);
        objects::add(Obj::new(Kind::Find {
            dir,
            rest: Mutex::new(list),
        }))
    }

    fn FindFirstFileW(n: *const u16, o: usize) -> usize {
        FindFirstFileExW(n, 0, o, 0, 0, 0)
    }

    fn FindNextFileW(h: usize, o: usize) -> i32 {
        let Some(object) = objects::get(h) else {
            set_error(6);
            return 0;
        };
        let Kind::Find { dir, rest } = &object.kind else {
            set_error(6);
            return 0;
        };
        let name = rest.lock().unwrap().next();
        match name {
            Some(n) => {
                find_data(dir, &n, o);
                1
            }
            None => {
                set_error(18);
                0
            }
        }
    }

    fn FindClose(h: usize) -> i32 {
        objects::close(h) as i32
    }

    fn GetCurrentDirectoryW(n: u32, b: *mut u16) -> u32 {
        put_wide(
            &win_path(&std::env::current_dir().unwrap_or("/".into())),
            b,
            n,
        )
    }

    fn SetCurrentDirectoryW(n: *const u16) -> i32 {
        done(std::env::set_current_dir(host(&wstr(n))))
    }

    fn GetTempPathW(n: u32, b: *mut u16) -> u32 {
        put_wide("C:\\users\\player\\Temp\\", b, n)
    }

    fn GetTempPathA(n: u32, b: *mut u8) -> u32 {
        put_ansi("C:\\users\\player\\Temp\\", b, n)
    }

    fn GetSystemDirectoryW(b: *mut u16, n: u32) -> u32 {
        put_wide("C:\\windows\\system32", b, n)
    }

    fn GetWindowsDirectoryW(b: *mut u16, n: u32) -> u32 {
        put_wide("C:\\windows", b, n)
    }

    fn GetDriveTypeW(n: *const u16) -> u32 {
        3
    }
}
