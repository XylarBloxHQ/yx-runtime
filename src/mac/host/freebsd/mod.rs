use std::ffi::{c_char, c_int, CString};

use super::{translated, About, Direct, Disk, End, Lock, Mount, Terminal};
use crate::mac::ext;
use crate::mac::system::fail;
use crate::util::*;

mod functions;
pub mod links;
mod net;
pub mod processor;
mod signals;
pub use functions::{at_the_end_of_the_thread, own_functions};
pub use net::*;
pub use signals::*;

extern "C" {
    static __stdinp: usize;
    static __stdoutp: usize;
    static __stderrp: usize;
    static environ: *const usize;

    fn __error() -> *mut c_int;
    fn strerror_r(error: c_int, to: *mut u8, room: usize) -> c_int;
    fn fcntl(file: c_int, what: c_int, ...) -> c_int;
    fn faccessat(folder: c_int, path: *const u8, right: c_int, how: c_int) -> c_int;
    fn linkat(a: c_int, from: *const u8, b: c_int, to: *const u8, how: c_int) -> c_int;
    fn unlinkat(folder: c_int, path: *const u8, how: c_int) -> c_int;
    fn renameat(a: c_int, from: *const u8, b: c_int, to: *const u8) -> c_int;
    fn statfs(path: *const u8, to: *mut Facts) -> c_int;
    fn fstatfs(file: c_int, to: *mut Facts) -> c_int;
    fn tcgetattr(file: c_int, to: *mut Settings) -> c_int;
    fn tcsetattr(file: c_int, when: c_int, from: *const Settings) -> c_int;
    fn pthread_attr_init(facts: *mut usize) -> c_int;
    fn pthread_attr_get_np(thread: usize, facts: *mut usize) -> c_int;
    fn pthread_attr_getstack(facts: *const usize, start: *mut usize, size: *mut usize) -> c_int;
    fn pthread_attr_destroy(facts: *mut usize) -> c_int;
    fn extattr_get_fd(a: c_int, s: c_int, name: *const c_char, to: usize, size: usize) -> isize;
    fn extattr_get_file(
        path: *const u8,
        space: c_int,
        name: *const c_char,
        to: usize,
        size: usize,
    ) -> isize;
    fn extattr_get_link(
        path: *const u8,
        space: c_int,
        name: *const c_char,
        to: usize,
        size: usize,
    ) -> isize;
    fn extattr_set_fd(a: c_int, s: c_int, name: *const c_char, from: usize, size: usize) -> isize;
    fn extattr_set_file(
        path: *const u8,
        space: c_int,
        name: *const c_char,
        from: usize,
        size: usize,
    ) -> isize;
    fn extattr_set_link(
        path: *const u8,
        space: c_int,
        name: *const c_char,
        from: usize,
        size: usize,
    ) -> isize;
    fn extattr_delete_fd(file: c_int, space: c_int, name: *const c_char) -> c_int;
    fn extattr_delete_file(path: *const u8, space: c_int, name: *const c_char) -> c_int;
    fn extattr_delete_link(path: *const u8, space: c_int, name: *const c_char) -> c_int;
    fn extattr_list_fd(file: c_int, space: c_int, to: usize, size: usize) -> isize;
    fn extattr_list_file(path: *const u8, space: c_int, to: usize, size: usize) -> isize;
    fn extattr_list_link(path: *const u8, space: c_int, to: usize, size: usize) -> isize;
}

const NO_ACCESS: i32 = 1;
const EXISTS: i32 = 17;
const NOT_VALID: i32 = 22;
const TOO_BIG: i32 = 34;
const NOT_SUPPORTED: i32 = 45;
const NO_ATTRIBUTE: i32 = 93;

pub fn place_of_the_error() -> *mut c_int {
    unsafe { __error() }
}

const ERRORS: &[(i32, i32)] = &[
    (82, 90),
    (83, 91),
    (85, 89),
    (86, 92),
    (87, 93),
    (89, 94),
    (90, 95),
    (91, 97),
    (92, 100),
    (95, 104),
    (96, 105),
    (45, 102),
];

const ERRORS_WITHOUT_A_NUMBER: &[(i32, i32)] =
    &[(88, NOT_VALID), (93, NO_ACCESS), (94, NO_ACCESS), (97, 5)];

pub fn error_to_mac(error: i32) -> i32 {
    super::second(error, ERRORS)
        .or_else(|| super::second(error, ERRORS_WITHOUT_A_NUMBER))
        .unwrap_or(error)
}

pub fn error_from_mac(error: i32) -> i32 {
    super::first(error, ERRORS).unwrap_or(error)
}

pub unsafe fn describe_error(error: i32, to: *mut u8, room: usize) -> i32 {
    strerror_r(error, to, room)
}

pub fn standard_streams() -> [usize; 3] {
    unsafe { [__stdinp, __stdoutp, __stderrp] }
}

pub unsafe fn environment() -> *const usize {
    environ
}

pub fn place_of_the_environment() -> usize {
    &raw const environ as usize
}

pub fn open_flags(flags: i32) -> i32 {
    const SAME: i32 = 0xfff;
    const NEW: &[(i32, i32)] = &[
        (0x2_0000, 0x8000),
        (0x10_0000, 0x2_0000),
        (0x40_0000, 0x100_0000),
        (0x100_0000, 0x10_0000),
    ];
    flags & SAME | translated(flags, NEW)
}

pub unsafe fn open(folder: i32, path: *const c_char, flags: i32, mode: u32) -> i32 {
    const MAY_CREATE: i32 = 0x200;
    let file = ext::openat(folder, path, flags, mode);
    if file >= 0 && flags & MAY_CREATE != 0 {
        let error = *place_of_the_error();
        faccessat(folder, path as *const u8, 0, THE_LINK_ITSELF);
        *place_of_the_error() = error;
    }
    file
}

pub fn flags_of_an_open_file(flags: i32) -> i32 {
    flags & 15
}

pub const THIS_FOLDER: i32 = -100;
pub const THE_LINK_ITSELF: i32 = 0x200;
pub const A_FOLDER: i32 = 0x800;
pub const WITH_EFFECTIVE_RIGHTS: i32 = 0x100;

pub const MEMORY_IS_FREE: i32 = 5;
pub const MEMORY_IS_SELDOM_USED: i32 = 4;

pub fn allow_large_pages(_address: usize, _size: usize) {}

pub fn make_large_pages(_address: usize, _size: usize) {}

pub const KEEP_THE_TIME: i64 = -2;
pub const COPY_FROM: i32 = 17;
pub const OWNER_OF: i32 = 5;
pub const SET_OWNER_OF: i32 = 6;

pub unsafe fn lock(file: i32, what: i32, lock: &mut Lock) -> i32 {
    const FIRST: i32 = 11;
    let mut words = [lock.start, lock.length, 0, 0];
    let place = words.as_mut_ptr() as usize;
    write_at(place + 16, lock.process);
    write_at(place + 20, [lock.kind, lock.from]);
    let result = fcntl(file, FIRST + what, place);
    let [kind, from]: [i16; 2] = read_at(place + 20);
    *lock = Lock {
        start: words[0],
        length: words[1],
        process: read_at(place + 16),
        kind,
        from,
    };
    result
}

pub unsafe fn reserve(_file: i32, _from: i64, _size: i64) -> i32 {
    fail(NOT_SUPPORTED)
}

pub fn map_flags(flags: i32) -> i32 {
    flags & 0x1013
}

pub fn sync_flags(flags: i32) -> i32 {
    flags & 3
}

pub const LIMITS_OF_THE_SYSTEM: &[(i32, i32)] = &[
    (1, 1),
    (2, 2),
    (3, 3),
    (4, 4),
    (5, 5),
    (26, 26),
    (27, 27),
    (29, 47),
    (56, 56),
    (57, 57),
    (58, 58),
    (70, 70),
    (71, 71),
    (72, 72),
    (85, 85),
    (86, 86),
    (93, 93),
    (200, 121),
];

pub fn path_limit(name: i32) -> i32 {
    name
}

pub const NO_LIMIT: u64 = i64::MAX as u64;

pub fn limit(name: i32) -> Option<i32> {
    [0, 1, 2, 3, 4, 10, 6, 7, 8]
        .get((name & 0xfff) as usize)
        .copied()
}

pub const CLOCK_WITH_SLEEP: i32 = 4;

pub fn clock(number: i32) -> i32 {
    match number {
        0 => 0,
        12 => 15,
        16 => 14,
        _ => 4,
    }
}

pub const LANGUAGE_OF_LETTERS: i32 = 2;

pub const AT_ONCE: i32 = 2;

pub unsafe fn stack_of(thread: usize) -> (usize, usize) {
    let (mut facts, mut start, mut size) = (0, 0, 0);
    pthread_attr_init(&mut facts);
    pthread_attr_get_np(thread, &mut facts);
    pthread_attr_getstack(&facts, &mut start, &mut size);
    pthread_attr_destroy(&mut facts);
    (start, size)
}

pub unsafe fn before_and_after_a_copy(before: usize, parent: usize, child: usize) -> i32 {
    extern "C" {
        fn pthread_atfork(before: usize, parent: usize, child: usize) -> c_int;
    }
    pthread_atfork(before, parent, child)
}

pub fn name_for_all(name: &str) -> CString {
    let name = name.trim_start_matches('/').replace('/', "_");
    CString::new(format!("/{name}")).unwrap_or_default()
}

pub type Stat = [u64; 28];
pub const EMPTY_STAT: Stat = [0; 28];

pub fn about(stat: &Stat) -> About {
    let half = |place: usize| (stat[place / 8] >> (place % 8 * 8)) as u32;
    let time = |place: usize| [stat[place / 8] as i64, stat[place / 8 + 1] as i64];
    About {
        device: stat[0],
        inode: stat[1],
        links: stat[2] as u32,
        mode: half(24) & 0xffff,
        user: half(28),
        group: half(32),
        special: stat[5],
        read: time(48),
        written: time(64),
        changed: time(80),
        born: time(96),
        size: stat[14],
        blocks: stat[15],
        block_size: half(128),
        flags: half(132),
    }
}

pub const NAME_IN_A_FOLDER: usize = 24;

pub unsafe fn rename(from: (i32, *const u8), to: (i32, *const u8), how: u32) -> i32 {
    const SWAP: u32 = 2;
    const NEVER_REPLACE: u32 = 4;
    if how & SWAP != 0 {
        return fail(NOT_SUPPORTED);
    }
    if how & NEVER_REPLACE == 0 {
        return renameat(from.0, from.1, to.0, to.1);
    }
    if linkat(from.0, from.1, to.0, to.1, 0) == 0 {
        return unlinkat(from.0, from.1, 0);
    }
    if crate::sys::errno() == EXISTS {
        return -1;
    }
    if faccessat(to.0, to.1, 0, THE_LINK_ITSELF) == 0 {
        return fail(EXISTS);
    }
    renameat(from.0, from.1, to.0, to.1)
}

type Facts = [u64; 293];

unsafe fn facts_of(place: Direct) -> Option<Facts> {
    let mut facts = [0; 293];
    let result = match place {
        Direct::Handle(file) => fstatfs(file, &mut facts),
        Direct::Path(path) | Direct::Link(path) => statfs(path, &mut facts),
    };
    (result == 0).then_some(facts)
}

unsafe fn mount_in(facts: &Facts) -> Mount {
    let text = |place: usize| astr((facts.as_ptr() as usize + place) as *const u8);
    Mount {
        kind: text(280),
        from: text(296),
        folder: text(1320),
    }
}

pub unsafe fn disk(place: Direct) -> Option<(Disk, Mount)> {
    const READ_ONLY: u64 = 1;
    let facts = facts_of(place)?;
    let half = |place: usize| (facts[place / 8] >> (place % 8 * 8)) as u32;
    let disk = Disk {
        block: facts[2] as u32,
        best_size: facts[3] as i32,
        blocks: std::array::from_fn(|index| facts[4 + index] as i64),
        kind: half(4),
        id: facts[24],
        read_only: facts[1] & READ_ONLY != 0,
    };
    Some((disk, mount_in(&facts)))
}

type Settings = [u32; 11];
const KEYS: usize = 16;

const NEVER_OPENED: [u32; 11] = [
    0x6b02,
    0x3,
    0x4b00,
    0x5cb,
    0x7fff_ff04,
    0x0812_1517,
    0x191a_1c03,
    0x0f16_1311,
    0xff14_0001,
    9600,
    9600,
];

pub unsafe fn terminal(file: i32) -> Option<Terminal> {
    let mut words = [0u32; 11];
    if tcgetattr(file, &mut words) != 0 {
        return None;
    }
    if words == [0; 11] {
        words = NEVER_OPENED;
    }
    Some(Terminal {
        flags: std::array::from_fn(|kind| words[kind] as u64),
        keys: read_at(words.as_ptr() as usize + KEYS),
    })
}

pub unsafe fn set_terminal(file: i32, when: i32, terminal: &Terminal) -> i32 {
    let mut words = [0u32; 11];
    let result = tcgetattr(file, &mut words);
    if result != 0 {
        return result;
    }
    for (word, flags) in words.iter_mut().zip(terminal.flags) {
        *word = flags as u32;
    }
    write_at(words.as_mut_ptr() as usize + KEYS, terminal.keys);
    tcsetattr(file, when & 3, &words)
}

pub unsafe fn new_terminal(flags: i32) -> i32 {
    extern "C" {
        fn posix_openpt(flags: c_int) -> c_int;
    }
    posix_openpt(flags)
}

pub fn request(number: u32) -> Option<usize> {
    const KNOWN: [u32; 12] = [
        0x8004_667e,
        0x4004_667f,
        0x2000_6601,
        0x2000_6602,
        0x4004_7473,
        0x4008_7468,
        0x8008_7467,
        0x4004_7477,
        0x8004_7476,
        0x2000_7461,
        0x2000_7471,
        0x2000_745e,
    ];
    KNOWN.contains(&number).then_some(number as usize)
}

pub type Passwd = [usize; 10];
pub const EMPTY_PASSWD: Passwd = [0; 10];

pub fn passwd(entry: &Passwd) -> [usize; 10] {
    let mut entry = *entry;
    entry[9] = 0;
    entry
}

const OF_THE_USER: c_int = 1;

unsafe fn read_attribute(place: &Direct, name: &CString, to: usize, size: usize) -> isize {
    let name = name.as_ptr();
    match *place {
        Direct::Handle(file) => extattr_get_fd(file, OF_THE_USER, name, to, size),
        Direct::Path(path) => extattr_get_file(path, OF_THE_USER, name, to, size),
        Direct::Link(path) => extattr_get_link(path, OF_THE_USER, name, to, size),
    }
}

pub unsafe fn attribute(place: Direct, name: &str, to: usize, size: usize) -> isize {
    let name = CString::new(name).unwrap_or_default();
    let needed = read_attribute(&place, &name, 0, 0);
    if needed < 0 || to == 0 || size == 0 {
        return needed;
    }
    if needed as usize > size {
        return fail(TOO_BIG) as isize;
    }
    read_attribute(&place, &name, to, size)
}

pub unsafe fn set_attribute(place: Direct, name: &str, from: usize, size: usize, how: i32) -> i32 {
    const ONLY_NEW: i32 = 2;
    const ONLY_OLD: i32 = 4;
    let name = CString::new(name).unwrap_or_default();
    if how & (ONLY_NEW | ONLY_OLD) != 0 {
        let exists = read_attribute(&place, &name, 0, 0) >= 0;
        if exists && how & ONLY_NEW != 0 {
            return fail(EXISTS);
        }
        if !exists && how & ONLY_OLD != 0 {
            return fail(NO_ATTRIBUTE);
        }
    }
    let name = name.as_ptr();
    let count = match place {
        Direct::Handle(file) => extattr_set_fd(file, OF_THE_USER, name, from, size),
        Direct::Path(path) => extattr_set_file(path, OF_THE_USER, name, from, size),
        Direct::Link(path) => extattr_set_link(path, OF_THE_USER, name, from, size),
    };
    count.min(0) as i32
}

pub unsafe fn remove_attribute(place: Direct, name: &str) -> i32 {
    let name = CString::new(name).unwrap_or_default();
    let name = name.as_ptr();
    match place {
        Direct::Handle(file) => extattr_delete_fd(file, OF_THE_USER, name),
        Direct::Path(path) => extattr_delete_file(path, OF_THE_USER, name),
        Direct::Link(path) => extattr_delete_link(path, OF_THE_USER, name),
    }
}

pub unsafe fn attribute_names(place: Direct) -> Option<Vec<String>> {
    let mut bytes = vec![0u8; 65536];
    let (to, size) = (bytes.as_mut_ptr() as usize, bytes.len());
    let count = match place {
        Direct::Handle(file) => extattr_list_fd(file, OF_THE_USER, to, size),
        Direct::Path(path) => extattr_list_file(path, OF_THE_USER, to, size),
        Direct::Link(path) => extattr_list_link(path, OF_THE_USER, to, size),
    };
    let mut rest = bytes.get(..usize::try_from(count).ok()?)?;
    let mut names = vec![];
    while let Some((size, more)) = rest.split_first() {
        let (name, more) = more.split_at((*size as usize).min(more.len()));
        names.push(String::from_utf8_lossy(name).into());
        rest = more;
    }
    Some(names)
}

pub fn end_of(process: i32) -> End {
    extern "C" {
        fn waitid(kind: c_int, process: i64, facts: *mut [i32; 20], how: c_int) -> c_int;
    }
    const BY_NUMBER: c_int = 0;
    const HAS_ENDED: c_int = 16;
    const DO_NOT_WAIT: c_int = 1;
    const LEAVE_IT_FOR_THE_PROGRAM: c_int = 8;
    const WITH_A_CODE: i32 = 1;
    let how = HAS_ENDED | DO_NOT_WAIT | LEAVE_IT_FOR_THE_PROGRAM;
    let mut facts = [0; 20];
    unsafe { waitid(BY_NUMBER, process as i64, &mut facts, how) };
    match facts[2] {
        WITH_A_CODE => End::WithCode(facts[5]),
        _ => End::BySignal(facts[5]),
    }
}

pub fn spawn_flags(flags: i32) -> i16 {
    const OWN_SESSION: i32 = 0x400;
    if flags & OWN_SESSION != 0 {
        crate::placeholder!("starting a program in its own session is not possible here");
    }
    (flags & 3 | (flags & 12) << 2) as i16
}
