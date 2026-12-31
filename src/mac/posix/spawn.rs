use std::ffi::{c_int, CString};
use std::path::Path;

use super::signal;
use crate::mac::system::{open_flags, to_mac};
use crate::sys;
use crate::util::*;

const NOT_SUPPORTED: c_int = 38;

mod c {
    use std::ffi::c_int;

    extern "C" {
        pub fn posix_spawn(
            p: *mut c_int,
            f: *const u8,
            a: usize,
            t: usize,
            v: *const usize,
            e: *const usize,
        ) -> c_int;

        pub fn execve(f: *const u8, v: *const usize, e: *const usize) -> c_int;
        pub fn execvp(f: *const u8, v: *const usize) -> c_int;
        pub fn posix_spawn_file_actions_init(a: usize) -> c_int;
        pub fn posix_spawn_file_actions_destroy(a: usize) -> c_int;

        pub fn posix_spawn_file_actions_addopen(
            a: usize,
            f: c_int,
            p: *const std::ffi::c_char,
            o: c_int,
            m: u32,
        ) -> c_int;

        pub fn posix_spawn_file_actions_addclose(a: usize, f: c_int) -> c_int;
        pub fn posix_spawn_file_actions_adddup2(a: usize, f: c_int, t: c_int) -> c_int;
        pub fn posix_spawnattr_init(a: usize) -> c_int;
        pub fn posix_spawnattr_destroy(a: usize) -> c_int;
        pub fn posix_spawnattr_setflags(a: usize, f: i16) -> c_int;
        pub fn posix_spawnattr_setpgroup(a: usize, p: c_int) -> c_int;
        pub fn posix_spawnattr_setsigdefault(a: usize, s: *const [u64; 16]) -> c_int;
        pub fn posix_spawnattr_setsigmask(a: usize, s: *const [u64; 16]) -> c_int;

        pub static environ: *const usize;
    }
}

enum Act {
    Open(i32, CString, i32, u32),
    Close(i32),
    Dup(i32, i32),
    Keep(i32),
    Chdir(CString),
}

#[derive(Default)]
struct Attr {
    flags: i32,
    group: i32,
    default: u32,
    mask: u32,
}

unsafe fn acts(a: usize) -> &'static mut Vec<Act> {
    &mut *read_at::<*mut Vec<Act>>(a)
}

unsafe fn attr(a: usize) -> &'static mut Attr {
    &mut *read_at::<*mut Attr>(a)
}

unsafe fn command(p: &str, v: *const usize) -> Option<(CString, Vec<usize>)> {
    if !crate::mac::is_mac(Path::new(p)) {
        return None;
    }
    let me = std::env::current_exe().ok()?.to_string_lossy().into_owned();

    let me = CString::new(
        me.strip_suffix(" (deleted)")
            .filter(|p| Path::new(p).exists())
            .unwrap_or(&me),
    )
    .ok()?;
    let path = CString::new(p).ok()?.into_raw() as usize;
    let mut list = vec![me.as_ptr() as usize, path];
    let mut i = 0;
    while !v.is_null() && *v.add(i) != 0 {
        if i > 0 {
            list.push(*v.add(i));
        }
        i += 1;
    }
    list.push(0);
    Some((me, list))
}

fn find(name: &str) -> String {
    if name.contains('/') {
        return name.into();
    }
    std::env::var("PATH")
        .unwrap_or_default()
        .split(':')
        .map(|d| format!("{d}/{name}"))
        .find(|p| Path::new(p).is_file())
        .unwrap_or(name.into())
}

unsafe fn start(
    pid: *mut c_int,
    p: *const u8,
    a: usize,
    t: usize,
    v: *const usize,
    e: *const usize,
    search: bool,
) -> c_int {
    let name = if search { find(&astr(p)) } else { astr(p) };
    let e = if e.is_null() { c::environ } else { e };
    let mac = command(&name, v);
    let file = CString::new(name).unwrap();
    let (file, v) = mac.as_ref().map_or((&file, v), |m| (&m.0, m.1.as_ptr()));
    let at_ = if t != 0 {
        attr(t)
    } else {
        &mut Attr::default()
    };
    let list: &[Act] = if a != 0 { acts(a) } else { &[] };
    let (mut fa, mut ta) = ([0u64; 16], [0u64; 64]);
    let (fa, ta) = (fa.as_mut_ptr() as usize, ta.as_mut_ptr() as usize);
    c::posix_spawn_file_actions_init(fa);
    c::posix_spawnattr_init(ta);
    if at_.flags & 0x4000 != 0 {
        let used: Vec<i32> = list
            .iter()
            .flat_map(|x| match x {
                Act::Open(f, ..) | Act::Close(f) | Act::Keep(f) => vec![*f],
                Act::Dup(f, t) => vec![*f, *t],
                _ => vec![],
            })
            .collect();
        for handle in sys::open_handles() {
            if !used.contains(&handle) && crate::mac::ext::fcntl(handle, 1) & 1 == 0 {
                c::posix_spawn_file_actions_addclose(fa, handle);
            }
        }
    }
    for x in list {
        match x {
            Act::Open(f, p, o, m) => {
                c::posix_spawn_file_actions_addopen(fa, *f, p.as_ptr(), *o, *m)
            }
            Act::Close(f) => c::posix_spawn_file_actions_addclose(fa, *f),
            Act::Dup(f, t) => c::posix_spawn_file_actions_adddup2(fa, *f, *t),
            Act::Keep(f) => c::posix_spawn_file_actions_adddup2(fa, *f, *f),
            Act::Chdir(p) => {
                let change = crate::mac::native("posix_spawn_file_actions_addchdir_np");
                if change == 0 {
                    c::posix_spawn_file_actions_destroy(fa);
                    c::posix_spawnattr_destroy(ta);
                    return to_mac(NOT_SUPPORTED);
                }
                crate::library::c!(change, (usize, *const std::ffi::c_char) -> c_int, fa, p.as_ptr())
            }
        };
    }
    if at_.flags & 0x4000 != 0 {
        for x in list {
            if let Act::Dup(f, _) = x {
                if *f > 2
                    && !list.iter().any(|y| {
                        matches!(y, Act::Dup(_, t) if t == f)
                            || matches!(y, Act::Keep(k) if k == f)
                            || matches!(y, Act::Close(k) if k == f)
                    })
                {
                    c::posix_spawn_file_actions_addclose(fa, *f);
                }
            }
        }
    }
    if at_.flags & 0x80 != 0 {
        crate::placeholder!("starting a program in stopped state is not possible, it runs at once");
    }
    let flags = at_.flags;
    #[cfg(target_os = "linux")]
    let native_flags = flags & 15 | if flags & 0x400 != 0 { 0x80 } else { 0 };
    #[cfg(target_os = "freebsd")]
    let native_flags = [
        (1, libc::POSIX_SPAWN_RESETIDS),
        (2, libc::POSIX_SPAWN_SETPGROUP),
        (4, libc::POSIX_SPAWN_SETSIGDEF),
        (8, libc::POSIX_SPAWN_SETSIGMASK),
    ]
    .iter()
    .filter(|(mac, _)| flags & mac != 0)
    .fold(0, |acc, (_, native)| acc | native);
    c::posix_spawnattr_setflags(ta, native_flags as i16);
    c::posix_spawnattr_setpgroup(ta, at_.group);
    let set = |m: u32| {
        let mut s = [0u64; 16];
        #[cfg(target_os = "linux")]
        {
            s[0] = signal::set_to_linux(m);
        }
        #[cfg(target_os = "freebsd")]
        {
            // The BSD and Darwin signal numbering agree for this mask.
            s[0] = m as u64;
        }
        s
    };
    c::posix_spawnattr_setsigdefault(ta, &set(at_.default));
    c::posix_spawnattr_setsigmask(ta, &set(at_.mask));
    let mut number = 0;
    let result = if flags & 0x40 != 0 {
        c::execve(file.as_ptr() as *const u8, v, e);
        sys::errno()
    } else {
        c::posix_spawn(&mut number, file.as_ptr() as *const u8, fa, ta, v, e)
    };
    c::posix_spawn_file_actions_destroy(fa);
    c::posix_spawnattr_destroy(ta);
    if result == 0 && !pid.is_null() {
        *pid = number;
    }
    to_mac(result)
}

fn hex(bytes: &[u8], up: bool) -> String {
    bytes
        .iter()
        .enumerate()
        .map(|(i, x)| {
            format!(
                "{}{}",
                if matches!(i, 4 | 6 | 8 | 10) { "-" } else { "" },
                if up {
                    format!("{x:02X}")
                } else {
                    format!("{x:02x}")
                }
            )
        })
        .collect()
}

crate::apis_c! {
    fn posix_spawn(
        p: *mut c_int,
        f: *const u8,
        a: usize,
        t: usize,
        v: *const usize,
        e: *const usize,
    ) -> c_int {
        start(p, f, a, t, v, e, false)
    }

    fn posix_spawnp(
        p: *mut c_int,
        f: *const u8,
        a: usize,
        t: usize,
        v: *const usize,
        e: *const usize,
    ) -> c_int {
        start(p, f, a, t, v, e, true)
    }

    fn posix_spawn_file_actions_init(a: usize) -> c_int {
        write_at(a, Box::into_raw(Box::new(Vec::<Act>::new())));
        0
    }

    fn posix_spawn_file_actions_destroy(a: usize) -> c_int {
        drop(Box::from_raw(read_at::<*mut Vec<Act>>(a)));
        0
    }

    fn posix_spawn_file_actions_addopen(
        a: usize,
        f: c_int,
        p: *const std::ffi::c_char,
        o: c_int,
        m: u32,
    ) -> c_int {
        acts(a).push(Act::Open(
            f,
            std::ffi::CStr::from_ptr(p).into(),
            open_flags(o),
            m,
        ));
        0
    }

    fn posix_spawn_file_actions_addclose(a: usize, f: c_int) -> c_int {
        acts(a).push(Act::Close(f));
        0
    }

    fn posix_spawn_file_actions_adddup2(a: usize, f: c_int, t: c_int) -> c_int {
        acts(a).push(Act::Dup(f, t));
        0
    }

    fn posix_spawn_file_actions_addinherit_np(a: usize, f: c_int) -> c_int {
        acts(a).push(Act::Keep(f));
        0
    }

    fn posix_spawn_file_actions_addchdir_np(a: usize, p: *const std::ffi::c_char) -> c_int {
        acts(a).push(Act::Chdir(std::ffi::CStr::from_ptr(p).into()));
        0
    }

    fn posix_spawnattr_init(a: usize) -> c_int {
        write_at(a, Box::into_raw(Box::<Attr>::default()));
        0
    }

    fn posix_spawnattr_destroy(a: usize) -> c_int {
        drop(Box::from_raw(read_at::<*mut Attr>(a)));
        0
    }

    fn posix_spawnattr_setflags(a: usize, f: i16) -> c_int {
        attr(a).flags = f as i32;
        0
    }

    fn posix_spawnattr_getflags(a: usize, f: *mut i16) -> c_int {
        *f = attr(a).flags as i16;
        0
    }

    fn posix_spawnattr_setpgroup(a: usize, p: c_int) -> c_int {
        attr(a).group = p;
        0
    }

    fn posix_spawnattr_setsigdefault(a: usize, s: *const u32) -> c_int {
        attr(a).default = *s;
        0
    }

    fn posix_spawnattr_setsigmask(a: usize, s: *const u32) -> c_int {
        attr(a).mask = *s;
        0
    }

    fn posix_spawnattr_setbinpref_np(a: usize, n: usize, t: usize, o: *mut usize) -> c_int {
        if !o.is_null() {
            *o = n;
        }
        0
    }

    fn execve(f: *const u8, v: *const usize, e: *const usize) -> c_int {
        match command(&astr(f), v) {
            Some((m, l)) => c::execve(m.as_ptr() as *const u8, l.as_ptr(), e),
            None => c::execve(f, v, e),
        }
    }

    fn execv(f: *const u8, v: *const usize) -> c_int {
        execve(f, v, c::environ)
    }

    fn execvp(f: *const u8, v: *const usize) -> c_int {
        match command(&find(&astr(f)), v) {
            Some((m, l)) => c::execve(m.as_ptr() as *const u8, l.as_ptr(), c::environ),
            None => c::execvp(f, v),
        }
    }

    fn uuid_generate_random(o: usize) {
        let mut b = [0u8; 16];
        sys::getrandom(b.as_mut_ptr() as *mut _, 16, 0);
        b[6] = b[6] & 15 | 0x40;
        b[8] = b[8] & 63 | 0x80;
        write_at(o, b);
    }

    fn uuid_generate(o: usize) {
        uuid_generate_random(o)
    }

    fn uuid_generate_time(o: usize) {
        uuid_generate_random(o)
    }

    fn uuid_clear(o: usize) {
        write_at(o, [0u8; 16]);
    }

    fn uuid_copy(o: usize, i: usize) {
        write_at(o, read_at::<[u8; 16]>(i));
    }

    fn uuid_compare(a: usize, b: usize) -> c_int {
        read_at::<[u8; 16]>(a).cmp(&read_at::<[u8; 16]>(b)) as c_int
    }

    fn uuid_is_null(a: usize) -> c_int {
        (read_at::<[u8; 16]>(a) == [0; 16]) as c_int
    }

    fn uuid_unparse(a: usize, o: *mut u8) {
        put_ansi(&hex(&read_at::<[u8; 16]>(a), true), o, 37);
    }

    fn uuid_unparse_upper(a: usize, o: *mut u8) {
        put_ansi(&hex(&read_at::<[u8; 16]>(a), true), o, 37);
    }

    fn uuid_unparse_lower(a: usize, o: *mut u8) {
        put_ansi(&hex(&read_at::<[u8; 16]>(a), false), o, 37);
    }

    fn uuid_parse(s: *const u8, o: usize) -> c_int {
        let text: String = astr(s).chars().filter(|c| *c != '-').collect();
        if text.len() != 32 {
            return -1;
        }
        let mut b = [0u8; 16];
        for i in 0..16 {
            let Some(h) = text
                .get(i * 2..i * 2 + 2)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
            else {
                return -1;
            };
            b[i] = h;
        }
        write_at(o, b);
        0
    }
}
