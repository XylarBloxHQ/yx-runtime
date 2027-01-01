use crate::order::*;
use std::collections::HashMap;
use std::ffi::{c_int, CString};
use std::fs::File;
use std::mem::ManuallyDrop;
use std::os::fd::FromRawFd;
use std::sync::atomic::AtomicUsize;
use std::sync::{Mutex, OnceLock};

use super::kq;
use crate::mac;
use crate::mac::host::{self, Direct, Disk, Mount, Passwd, Terminal, EMPTY_PASSWD};
use crate::mac::system::{self, fail, folder_fd, put_stat};
use crate::sys;
use crate::util::*;

mod c {
    use std::ffi::c_int;

    use crate::mac::host::Passwd;

    extern "C" {
        pub fn fchmodat(d: c_int, p: *const u8, m: u32, f: c_int) -> c_int;
        pub fn fchownat(d: c_int, p: *const u8, u: u32, g: u32, f: c_int) -> c_int;
        pub fn mkdirat(d: c_int, p: *const u8, m: u32) -> c_int;
        pub fn faccessat(d: c_int, p: *const u8, m: c_int, f: c_int) -> c_int;
        pub fn readlinkat(d: c_int, p: *const u8, b: usize, n: usize) -> isize;
        pub fn utimes(p: *const u8, t: *const [i64; 4]) -> c_int;
        pub fn lutimes(p: *const u8, t: *const [i64; 4]) -> c_int;
        pub fn futimes(f: c_int, t: *const [i64; 4]) -> c_int;
        pub fn ioctl(f: c_int, r: usize, a: usize) -> c_int;
        pub fn getrlimit(r: c_int, l: *mut [u64; 2]) -> c_int;
        pub fn setrlimit(r: c_int, l: *const [u64; 2]) -> c_int;
        pub fn getenv(n: *const u8) -> usize;
        pub fn getuid() -> u32;
        pub fn getpwuid_r(u: u32, p: *mut Passwd, b: usize, n: usize, r: *mut usize) -> c_int;

        pub fn getpwnam_r(u: *const u8, p: *mut Passwd, b: usize, n: usize, r: *mut usize)
            -> c_int;

        pub fn msync(a: usize, n: usize, f: c_int) -> c_int;
        pub fn mlock(a: usize, n: usize) -> c_int;
        pub fn sem_open(n: *const u8, f: c_int, m: u32, v: u32) -> usize;
        pub fn pathconf(p: *const u8, n: c_int) -> i64;
        pub fn shm_open(n: *const u8, f: c_int, m: u32) -> c_int;
        pub fn shm_unlink(n: *const u8) -> c_int;
        pub fn gettimeofday(t: *mut [i64; 2], z: usize) -> c_int;
    }
}

unsafe fn times(t: *const [i64; 4]) -> Option<[i64; 4]> {
    t.as_ref()
        .map(|t| [t[0], t[1] as i32 as i64, t[2], t[3] as i32 as i64])
}

fn ptr<T>(o: &Option<T>) -> *const T {
    o.as_ref().map_or(std::ptr::null(), |t| t)
}

unsafe fn put_passwd(entry: &Passwd, o: usize) {
    const USER: usize = 2;
    const HOME: usize = 6;
    let mut entry = host::passwd(entry);
    if entry[USER] as u32 == c::getuid() {
        entry[HOME] = home();
    }
    write_at(o, entry);
}

fn home() -> usize {
    static H: std::sync::OnceLock<CString> = std::sync::OnceLock::new();
    H.get_or_init(|| CString::new(crate::mac::foundation::home()).unwrap_or_default())
        .as_ptr() as usize
}

unsafe fn put_statfs((disk, mount): (Disk, Mount), pointer: usize) {
    const IN_THE_USUAL_WAY: u32 = 0x1000;
    let Disk {
        block, best_size, ..
    } = disk;
    std::ptr::write_bytes(pointer as *mut u8, 0, 2168);
    write_at(pointer, block);
    write_at(pointer + 4, best_size);
    write_at(pointer + 8, disk.blocks);
    write_at(pointer + 48, disk.id);
    write_at(pointer + 60, disk.kind);
    write_at(pointer + 64, IN_THE_USUAL_WAY | disk.read_only as u32);
    for (text, place, room) in [
        (&mount.kind, 72, 16),
        (&mount.folder, 88, 1024),
        (&mount.from, 1112, 1024),
    ] {
        put_ansi(text, (pointer + place) as *mut u8, room);
    }
}

unsafe fn put_disk(place: Direct, to: usize) -> c_int {
    match host::disk(place) {
        Some(found) => {
            put_statfs(found, to);
            0
        }
        None => -1,
    }
}

unsafe fn place_of(path: *const u8, flags: c_int) -> Direct {
    const NOT_THROUGH_LINKS: c_int = 1;
    if flags & NOT_THROUGH_LINKS != 0 {
        Direct::Link(path)
    } else {
        Direct::Path(path)
    }
}

unsafe fn put_names(names: Option<Vec<String>>, to: *mut u8, room: usize) -> isize {
    const TOO_BIG: i32 = 34;
    let Some(names) = names else { return -1 };
    let bytes: Vec<u8> = names
        .iter()
        .flat_map(|name| name.bytes().chain([0]))
        .collect();
    if to.is_null() || room == 0 {
        return bytes.len() as isize;
    }
    if room < bytes.len() {
        return fail(TOO_BIG) as isize;
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, bytes.len());
    bytes.len() as isize
}

unsafe extern "C" fn readdir_r(d: usize, e: usize, r: *mut usize) -> c_int {
    let x = system::mac_readdir(d);
    if x == 0 {
        *r = 0;
        return 0;
    }
    std::ptr::copy_nonoverlapping(
        x as *const u8,
        e as *mut u8,
        22 + read_at::<u16>(x + 18) as usize,
    );
    *r = e;
    0
}

unsafe extern "C" fn scandir(
    pointer: *const std::ffi::c_char,
    out: *mut usize,
    pick: usize,
    order: usize,
) -> c_int {
    extern "C" {
        fn opendir(pointer: *const std::ffi::c_char) -> usize;
        fn closedir(d: usize) -> c_int;
    }
    let d = opendir(pointer);
    if d == 0 {
        return -1;
    }
    let mut list = vec![];
    loop {
        let e = system::mac_readdir(d);
        if e == 0 {
            break;
        }
        if pick != 0 && std::mem::transmute::<usize, extern "C" fn(usize) -> c_int>(pick)(e) == 0 {
            continue;
        }
        let n = (22 + read_at::<u16>(e + 18) as usize + 3) & !3;
        let m = mac::malloc(n);
        std::ptr::copy_nonoverlapping(e as *const u8, m as *mut u8, n);
        write_at(m + 16, n as u16);
        list.push(m);
    }
    closedir(d);
    if order != 0 {
        let f =
            std::mem::transmute::<usize, extern "C" fn(*const usize, *const usize) -> c_int>(order);
        list.sort_by(|a, b| f(a, b).cmp(&0));
    }
    let l = mac::malloc((list.len() * 8).max(8));
    std::ptr::copy_nonoverlapping(list.as_ptr(), l as *mut usize, list.len());
    *out = l;
    list.len() as c_int
}

unsafe extern "C" fn alphasort(a: *const usize, b: *const usize) -> c_int {
    astr((*a + 21) as *const u8).cmp(&astr((*b + 21) as *const u8)) as c_int
}

unsafe extern "C" fn mac_statfs(p: *const u8, o: usize) -> c_int {
    put_disk(Direct::Path(p), o)
}

unsafe extern "C" fn mac_fstatfs(f: c_int, o: usize) -> c_int {
    put_disk(Direct::Handle(f), o)
}

const INVALID: i32 = 22;
const NOT_SUPPORTED: i32 = 45;

crate::apis_c! {
    fn close(f: c_int) -> c_int {
        kq::closed(f);
        sys::close(f)
    }

    fn fchmodat(d: c_int, p: *const u8, m: u32, f: c_int) -> c_int {
        c::fchmodat(folder_fd(d), p, m, if f & 0x20 != 0 { host::THE_LINK_ITSELF } else { 0 })
    }

    fn fchownat(d: c_int, p: *const u8, u: u32, g: u32, f: c_int) -> c_int {
        c::fchownat(folder_fd(d), p, u, g, if f & 0x20 != 0 { host::THE_LINK_ITSELF } else { 0 })
    }

    fn fclonefileat(from: c_int, folder: c_int, to: *const u8, how: u32) -> c_int {
        fail(NOT_SUPPORTED)
    }

    fn clonefileat(
        folder: c_int,
        from: *const u8,
        folder_of_the_new: c_int,
        to: *const u8,
        how: u32,
    ) -> c_int {
        fail(NOT_SUPPORTED)
    }

    fn clonefile(from: *const u8, to: *const u8, how: u32) -> c_int {
        fail(NOT_SUPPORTED)
    }

    fn copyfile_state_alloc() -> *mut u64 {
        mac::malloc(size_of::<u64>()) as *mut u64
    }

    fn copyfile_state_free(copied: *mut u64) -> c_int {
        mac::free(copied as usize);
        0
    }

    fn copyfile_state_get(copied: *const u64, what: u32, to: *mut u64) -> c_int {
        const COPIED: u32 = 8;
        if what != COPIED || copied.is_null() {
            return fail(INVALID);
        }
        *to = *copied;
        0
    }

    fn fcopyfile(from: c_int, to: c_int, copied: *mut u64, what: u32) -> c_int {
        const RIGHTS: u32 = 2;
        const CONTENT: u32 = 8;
        let from = ManuallyDrop::new(File::from_raw_fd(from));
        let to = ManuallyDrop::new(File::from_raw_fd(to));
        let copy = || {
            if what & RIGHTS != 0 {
                to.set_permissions(from.metadata()?.permissions())?;
            }
            if what & CONTENT == 0 {
                return Ok(0);
            }
            std::io::copy(&mut &*from, &mut &*to)
        };
        match copy() {
            Ok(count) => {
                if !copied.is_null() {
                    *copied = count;
                }
                0
            }
            Err(_) => -1,
        }
    }

    fn mkdirat(d: c_int, p: *const u8, m: u32) -> c_int {
        c::mkdirat(folder_fd(d), p, m)
    }

    fn readlinkat(d: c_int, p: *const u8, b: usize, n: usize) -> isize {
        c::readlinkat(folder_fd(d), p, b, n)
    }

    fn renameat(d: c_int, p: *const u8, e: c_int, q: *const u8) -> c_int {
        host::rename((folder_fd(d), p), (folder_fd(e), q), 0)
    }

    fn renamex_np(p: *const u8, q: *const u8, f: u32) -> c_int {
        host::rename((host::THIS_FOLDER, p), (host::THIS_FOLDER, q), f)
    }

    fn faccessat(d: c_int, p: *const u8, m: c_int, f: c_int) -> c_int {
        c::faccessat(folder_fd(d), p, m, if f & 0x10 != 0 { host::WITH_EFFECTIVE_RIGHTS } else { 0 })
    }

    fn utimes(p: *const u8, t: *const [i64; 4]) -> c_int {
        c::utimes(p, ptr(&times(t)))
    }

    fn lutimes(p: *const u8, t: *const [i64; 4]) -> c_int {
        c::lutimes(p, ptr(&times(t)))
    }

    fn futimes(f: c_int, t: *const [i64; 4]) -> c_int {
        c::futimes(f, ptr(&times(t)))
    }

    fn fsctl(p: usize, r: usize, d: usize, o: u32) -> c_int {
        fail(45)
    }

    fn pathconf(p: *const u8, n: c_int) -> i64 {
        match n {
            1..=9 if n != 5 => c::pathconf(p, host::path_limit(n)),
            5 => 1024,
            10 => 255,
            11 | 12 => 1,
            18 => 64,
            24 => 1023,
            26 => 18,
            _ => fail(22) as i64,
        }
    }

    fn ioctl(f: c_int, r: usize, a: usize) -> c_int {
        const FLAGS_OF_AN_ADDRESS: u32 = 0xc120_6949;
        if r as u32 == FLAGS_OF_AN_ADDRESS {
            return super::net::address_flags(a);
        }
        match host::request(r as u32) {
            Some(request) => c::ioctl(f, request, a),
            None => {
                crate::placeholder!("ioctl {:#x} is not written yet", r as u32);
                fail(25)
            }
        }
    }

    fn tcgetattr(f: c_int, o: usize) -> c_int {
        let Some(terminal) = host::terminal(f) else { return -1 };
        std::ptr::write_bytes(o as *mut u8, 0, 72);
        write_at(o, terminal.flags);
        write_at(o + 32, terminal.keys);
        write_at(o + 56, [38400u64; 2]);
        0
    }

    fn tcsetattr(f: c_int, w: c_int, o: usize) -> c_int {
        let terminal = Terminal {
            flags: read_at(o),
            keys: read_at(o + 32),
        };
        host::set_terminal(f, w, &terminal)
    }

    fn cfmakeraw(o: usize) {
        let and = |k: usize, m: u64, s: u64| write_at(o + k * 8, read_at::<u64>(o + k * 8) & !m | s);
        and(0, 0x7ff | 0x2000, 1);
        and(1, 1, 0);
        and(3, 0x8000_0000 | 0x5fb, 0);
        and(2, 0x1300, 0xb00);
        write_at(o + 48, [1u8, 0]);
    }

    fn cfsetspeed(o: usize, s: u64) -> c_int {
        write_at(o + 56, [s; 2]);
        0
    }

    fn cfgetispeed(o: usize) -> u64 {
        read_at(o + 56)
    }

    fn cfgetospeed(o: usize) -> u64 {
        read_at(o + 64)
    }

    fn getrlimit(r: c_int, o: *mut [u64; 2]) -> c_int {
        let Some(l) = host::limit(r) else { return fail(22) };
        let error = c::getrlimit(l, o);
        if error == 0 {
            for v in &mut *o {
                *v = (*v).min(i64::MAX as u64);
            }
        }
        error
    }

    fn setrlimit(r: c_int, o: *const [u64; 2]) -> c_int {
        let Some(l) = host::limit(r) else { return fail(22) };
        let v = (*o).map(|v| if v >= i64::MAX as u64 { host::NO_LIMIT } else { v });
        c::setrlimit(l, &v)
    }

    fn getenv(n: *const u8) -> usize {
        if std::ffi::CStr::from_ptr(n as *const _) == c"HOME" {
            home()
        } else {
            c::getenv(n)
        }
    }

    fn getpwuid_r(u: u32, p: usize, b: usize, n: usize, r: *mut usize) -> c_int {
        let (mut list, mut q) = (EMPTY_PASSWD, 0);
        let error = c::getpwuid_r(u, &mut list, b, n, &mut q);
        *r = 0;
        if error == 0 && q != 0 {
            put_passwd(&list, p);
            *r = p;
        }
        system::to_mac(error)
    }

    fn getpwnam_r(u: *const u8, p: usize, b: usize, n: usize, r: *mut usize) -> c_int {
        let (mut list, mut q) = (EMPTY_PASSWD, 0);
        let error = c::getpwnam_r(u, &mut list, b, n, &mut q);
        *r = 0;
        if error == 0 && q != 0 {
            put_passwd(&list, p);
            *r = p;
        }
        system::to_mac(error)
    }

    fn getpwuid(u: u32) -> usize {
        let b = passwd_buffer();
        let mut r = 0;
        getpwuid_r(u, b, b + 80, 4000, &mut r);
        r
    }

    fn getpwnam(u: *const u8) -> usize {
        let b = passwd_buffer();
        let mut r = 0;
        getpwnam_r(u, b, b + 80, 4000, &mut r);
        r
    }

    fn getxattr(p: *const u8, n: *const u8, v: usize, s: usize, o: u32, f: c_int) -> isize {
        host::attribute(place_of(p, f), &astr(n), v, s)
    }

    fn fgetxattr(p: c_int, n: *const u8, v: usize, s: usize, o: u32, f: c_int) -> isize {
        host::attribute(Direct::Handle(p), &astr(n), v, s)
    }

    fn setxattr(p: *const u8, n: *const u8, v: usize, s: usize, o: u32, f: c_int) -> c_int {
        host::set_attribute(place_of(p, f), &astr(n), v, s, f)
    }

    fn fsetxattr(d: c_int, n: *const u8, v: usize, s: usize, o: u32, f: c_int) -> c_int {
        host::set_attribute(Direct::Handle(d), &astr(n), v, s, f)
    }

    fn removexattr(p: *const u8, n: *const u8, f: c_int) -> c_int {
        host::remove_attribute(place_of(p, f), &astr(n))
    }

    fn fremovexattr(d: c_int, n: *const u8, f: c_int) -> c_int {
        host::remove_attribute(Direct::Handle(d), &astr(n))
    }

    fn listxattr(p: *const u8, b: *mut u8, n: usize, f: c_int) -> isize {
        put_names(host::attribute_names(place_of(p, f)), b, n)
    }

    fn flistxattr(d: c_int, b: *mut u8, n: usize, f: c_int) -> isize {
        put_names(host::attribute_names(Direct::Handle(d)), b, n)
    }

    fn msync(a: usize, n: usize, f: c_int) -> c_int {
        c::msync(a, n, host::sync_flags(f))
    }

    fn mlock(a: usize, n: usize) -> c_int {
        c::mlock(a, n)
    }

    fn sem_open(n: *const u8, f: c_int, m: u32, v: u32) -> usize {
        let name = host::name_for_all(&astr(n));
        let r = c::sem_open(name.as_ptr() as *const u8, system::open_flags(f & 0xa00), m, v);
        if r == 0 {
            usize::MAX
        } else {
            r
        }
    }

    fn shm_open(n: *const u8, f: c_int, m: u32) -> c_int {
        let name = host::name_for_all(&astr(n));
        c::shm_open(name.as_ptr() as *const u8, system::open_flags(f), m)
    }

    fn shm_unlink(n: *const u8) -> c_int {
        let name = host::name_for_all(&astr(n));
        c::shm_unlink(name.as_ptr() as *const u8)
    }

    fn gettimeofday(t: *mut [i64; 2], z: usize) -> c_int {
        if t.is_null() {
            return 0;
        }
        c::gettimeofday(t, z)
    }

    fn sys_icache_invalidate(a: usize, n: usize) {
        mac::cpu::code_changed(a, n)
    }

    fn sys_dcache_flush(a: usize, n: usize) {}

    fn __darwin_check_fd_set_overflow(n: c_int, s: usize, any: c_int) -> c_int {
        (n >= 0 && (n < 1024 || any != 0)) as c_int
    }

    fn posix_openpt(f: c_int) -> c_int {
        host::new_terminal(system::open_flags(f))
    }

    fn malloc_default_zone() -> usize {
        let z = zone();
        ZONES.lock().unwrap().first().copied().unwrap_or(z)
    }

    fn malloc_default_purgeable_zone() -> usize {
        zone()
    }

    fn malloc_create_zone(n: usize, f: u32) -> usize {
        zone()
    }

    fn malloc_destroy_zone(z: usize) {}

    fn malloc_zone_register(z: usize) {
        ZONES.lock().unwrap().push(z);
    }

    fn malloc_zone_unregister(z: usize) {
        let mut zones = ZONES.lock().unwrap();
        if let Some(k) = zones.iter().position(|x| *x == z) {
            zones.swap_remove(k);
        }
    }

    fn malloc_get_all_zones(t: u32, r: usize, o: *mut usize, n: *mut u32) -> c_int {
        static L: AtomicUsize = AtomicUsize::new(0);
        let zones = ZONES.lock().unwrap().clone();
        *n = zones.len() as u32;
        let p = zones.leak().as_ptr() as usize;
        L.store(p, Relaxed);
        *o = p;
        0
    }

    fn malloc_zone_malloc(z: usize, n: usize) -> usize {
        mac::malloc(n)
    }

    fn malloc_zone_calloc(z: usize, n: usize, m: usize) -> usize {
        let Some(k) = n.checked_mul(m) else { return 0 };
        let pointer = mac::malloc(k);
        if pointer != 0 {
            std::ptr::write_bytes(pointer as *mut u8, 0, k);
        }
        pointer
    }

    fn malloc_zone_valloc(z: usize, n: usize) -> usize {
        mac::aligned(sys::page_size(), n)
    }

    fn malloc_zone_memalign(z: usize, a: usize, n: usize) -> usize {
        mac::aligned(a, n)
    }

    fn malloc_zone_realloc(z: usize, p: usize, n: usize) -> usize {
        mac::realloc(p, n)
    }

    fn malloc_zone_free(z: usize, p: usize) {
        mac::free(p)
    }

    fn malloc_zone_batch_malloc(z: usize, s: usize, o: *mut usize, n: u32) -> u32 {
        for i in 0..n {
            *o.add(i as usize) = mac::malloc(s);
        }
        n
    }

    fn malloc_zone_batch_free(z: usize, o: *mut usize, n: u32) {
        for i in 0..n {
            mac::free(*o.add(i as usize));
        }
    }

    fn malloc_zone_from_ptr(p: usize) -> usize {
        if p == 0 {
            0
        } else {
            malloc_default_zone()
        }
    }

    fn malloc_zone_check(z: usize) -> bool {
        true
    }

    fn malloc_zone_print(z: usize, v: bool) {}

    fn malloc_zone_print_ptr_info(p: usize) {}

    fn malloc_zone_log(z: usize, a: usize) {}

    fn malloc_zone_pressure_relief(z: usize, n: usize) -> usize {
        0
    }

    fn malloc_get_zone_name(z: usize) -> usize {
        if z == 0 {
            0
        } else {
            read_at(z + 72)
        }
    }

    fn malloc_set_zone_name(z: usize, n: *const u8) {
        if z != 0 {
            write_at(z + 72, CString::new(astr(n)).unwrap().into_raw() as usize);
        }
    }

    fn malloc_size(p: usize) -> usize {
        if p == 0 {
            0
        } else {
            sys::malloc_usable_size(p as *mut _)
        }
    }

    fn malloc_good_size(n: usize) -> usize {
        (n.max(1) + 15) & !15
    }

    fn malloc_jumpstart(n: usize) {}

    fn malloc_printf(f: usize) {}

    fn _malloc_fork_prepare() {}

    fn _malloc_fork_parent() {}

    fn _malloc_fork_child() {}

    fn aligned_alloc(a: usize, n: usize) -> usize {
        sys::aligned_alloc(a.max(16), (n + a.max(16) - 1) & !(a.max(16) - 1)) as usize
    }

    fn valloc(n: usize) -> usize {
        sys::aligned_alloc(sys::page_size(), sys::whole_pages(n)) as usize
    }

    fn vfree(p: usize) {
        sys::free(p as *mut _)
    }

    fn reallocf(p: usize, n: usize) -> usize {
        let r = mac::realloc(p, n);
        if r == 0 && n != 0 {
            mac::free(p);
        }
        r
    }
}

static ZONES: Mutex<Vec<usize>> = Mutex::new(Vec::new());

fn zone() -> usize {
    static Z: OnceLock<usize> = OnceLock::new();
    *Z.get_or_init(|| {
        unsafe extern "C" fn size(_: usize, p: usize) -> usize {
            malloc_size(p)
        }

        unsafe extern "C" fn zone_malloc(_: usize, n: usize) -> usize {
            sys::malloc(n) as usize
        }

        unsafe extern "C" fn zone_calloc(_: usize, n: usize, k: usize) -> usize {
            sys::calloc(n, k) as usize
        }

        unsafe extern "C" fn zone_valloc(_: usize, n: usize) -> usize {
            valloc(n)
        }

        unsafe extern "C" fn zone_free(_: usize, p: usize) {
            sys::free(p as *mut _)
        }

        unsafe extern "C" fn zone_realloc(_: usize, p: usize, n: usize) -> usize {
            sys::realloc(p as *mut _, n) as usize
        }

        unsafe extern "C" fn zone_aligned(_: usize, a: usize, n: usize) -> usize {
            aligned_alloc(a, n)
        }

        unsafe extern "C" fn zone_free_sized(_: usize, p: usize, _: usize) {
            sys::free(p as *mut _)
        }
        let z = Box::leak(Box::new([
            0,
            0,
            size as *const () as usize,
            zone_malloc as *const () as usize,
            zone_calloc as *const () as usize,
            zone_valloc as *const () as usize,
            zone_free as *const () as usize,
            zone_realloc as *const () as usize,
            malloc_destroy_zone as *const () as usize,
            c"DefaultMallocZone".as_ptr() as usize,
            malloc_zone_batch_malloc as *const () as usize,
            malloc_zone_batch_free as *const () as usize,
            0,
            8,
            zone_aligned as *const () as usize,
            zone_free_sized as *const () as usize,
            malloc_zone_pressure_relief as *const () as usize,
            0,
        ]))
        .as_ptr() as usize;
        ZONES.lock().unwrap().insert(0, z);
        z
    })
}

unsafe fn passwd_buffer() -> usize {
    thread_local! {
        static B: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }
    if B.get() == 0 {
        B.set(sys::calloc(1, 4096) as usize);
    }
    B.get()
}

unsafe fn unique(map: &mut HashMap<&'static str, usize>) {
    let names: Vec<&'static str> = map
        .keys()
        .copied()
        .filter(|name| {
            name.contains("malloc_")
                || matches!(
                    *name,
                    "aligned_alloc"
                        | "valloc"
                        | "vfree"
                        | "reallocf"
                        | "strdup"
                        | "strndup"
                        | "realpath"
                        | "realpath$DARWIN_EXTSN"
                )
        })
        .collect();
    let mut code = mac::cpu::Code::new();
    for name in names {
        let function = map[name];
        map.insert(name, code.add(mac::cpu::stubs::jump(function)));
    }
}

pub fn more(map: &mut HashMap<&'static str, usize>) {
    zone();
    unsafe {
        unique(map);
    }
    for (name, f) in [
        ("statfs$INODE64", mac_statfs as *const () as usize),
        ("fstatfs$INODE64", mac_fstatfs as *const () as usize),
        ("readdir_r$INODE64", readdir_r as *const () as usize),
        ("scandir$INODE64", scandir as *const () as usize),
        ("alphasort$INODE64", alphasort as *const () as usize),
        ("close$NOCANCEL", close as *const () as usize),
    ] {
        map.insert(name, f);
    }
    let _ = put_stat;
}
