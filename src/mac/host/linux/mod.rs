use std::ffi::{c_char, c_int, CString};

use super::{translated, About, Direct, Disk, End, Lock, Mount, Terminal};
use crate::mac::cpu::linux::{owner, DIRECTORY, NO_FOLLOW};
use crate::mac::ext;
use crate::mac::system::fail;
use crate::sys;
use crate::util::*;

pub mod links;
mod net;
pub mod processor;
mod signals;
pub use net::*;
pub use signals::*;

extern "C" {
    static stdin: usize;
    static stdout: usize;
    static stderr: usize;
    static environ: *const usize;

    fn __errno_location() -> *mut c_int;
    fn __register_atfork(before: usize, parent: usize, child: usize, library: usize) -> c_int;
    fn pthread_getattr_np(thread: usize, facts: *mut [u64; 8]) -> c_int;
    fn pthread_attr_getstack(facts: *const [u64; 8], start: *mut usize, size: *mut usize) -> c_int;
    fn __xpg_strerror_r(error: c_int, to: *mut u8, room: usize) -> c_int;
    fn fcntl(file: c_int, what: c_int, ...) -> c_int;
    fn fallocate(file: c_int, how: c_int, from: i64, size: i64) -> c_int;
    fn renameat2(a: c_int, from: *const u8, b: c_int, to: *const u8, how: u32) -> c_int;
    fn statfs(path: *const u8, to: *mut [i64; 15]) -> c_int;
    fn fstatfs(file: c_int, to: *mut [i64; 15]) -> c_int;
    fn tcgetattr(file: c_int, to: *mut [u32; 16]) -> c_int;
    fn tcsetattr(file: c_int, when: c_int, from: *const [u32; 16]) -> c_int;
    fn getxattr(path: *const u8, name: *const c_char, to: usize, size: usize) -> isize;
    fn lgetxattr(path: *const u8, name: *const c_char, to: usize, size: usize) -> isize;
    fn fgetxattr(file: c_int, name: *const c_char, to: usize, size: usize) -> isize;
    fn setxattr(path: *const u8, name: *const c_char, v: usize, size: usize, how: c_int) -> c_int;
    fn lsetxattr(path: *const u8, name: *const c_char, v: usize, size: usize, how: c_int) -> c_int;
    fn fsetxattr(file: c_int, name: *const c_char, v: usize, size: usize, how: c_int) -> c_int;
    fn removexattr(path: *const u8, name: *const c_char) -> c_int;
    fn lremovexattr(path: *const u8, name: *const c_char) -> c_int;
    fn fremovexattr(file: c_int, name: *const c_char) -> c_int;
    fn listxattr(path: *const u8, to: *mut u8, size: usize) -> isize;
    fn llistxattr(path: *const u8, to: *mut u8, size: usize) -> isize;
    fn flistxattr(file: c_int, to: *mut u8, size: usize) -> isize;
}

const ERRORS: &[(i32, i32)] = &[
    (11, 35),
    (35, 11),
    (36, 63),
    (37, 77),
    (38, 78),
    (39, 66),
    (40, 62),
    (42, 91),
    (43, 90),
    (60, 99),
    (61, 96),
    (62, 101),
    (63, 98),
    (66, 71),
    (67, 97),
    (71, 100),
    (72, 95),
    (74, 94),
    (75, 84),
    (84, 92),
    (87, 68),
    (88, 38),
    (89, 39),
    (90, 40),
    (91, 41),
    (92, 42),
    (93, 43),
    (94, 44),
    (95, 102),
    (96, 46),
    (97, 47),
    (98, 48),
    (99, 49),
    (100, 50),
    (101, 51),
    (102, 52),
    (103, 53),
    (104, 54),
    (105, 55),
    (106, 56),
    (107, 57),
    (108, 58),
    (109, 59),
    (110, 60),
    (111, 61),
    (112, 64),
    (113, 65),
    (114, 37),
    (115, 36),
    (116, 70),
    (122, 69),
    (125, 89),
    (130, 105),
    (131, 104),
];

pub fn error_to_mac(error: i32) -> i32 {
    super::second(error, ERRORS).unwrap_or(error)
}

pub fn error_from_mac(error: i32) -> i32 {
    const NOT_SUPPORTED: i32 = 45;
    const NO_ATTRIBUTE: i32 = 93;
    match error {
        NOT_SUPPORTED => 95,
        NO_ATTRIBUTE => 61,
        _ => super::first(error, ERRORS).unwrap_or(error),
    }
}

pub unsafe fn at_the_end_of_the_thread(function: usize, object: usize) {
    extern "C" {
        fn __cxa_thread_atexit_impl(function: usize, object: usize, library: usize) -> c_int;
    }
    static THIS_PROGRAM: u8 = 0;
    __cxa_thread_atexit_impl(function, object, &raw const THIS_PROGRAM as usize);
}

pub fn own_functions() -> Vec<(&'static str, usize)> {
    vec![]
}

pub fn place_of_the_error() -> *mut c_int {
    unsafe { __errno_location() }
}

pub fn standard_streams() -> [usize; 3] {
    unsafe { [stdin, stdout, stderr] }
}

pub unsafe fn environment() -> *const usize {
    environ
}

pub fn place_of_the_environment() -> usize {
    &raw const environ as usize
}

pub unsafe fn describe_error(error: i32, to: *mut u8, room: usize) -> i32 {
    __xpg_strerror_r(error, to, room)
}

const OPEN_FLAGS: &[(i32, i32)] = &[
    (4, 0x800),
    (8, 0x400),
    (0x80, 0x10_1000),
    (0x100, NO_FOLLOW),
    (0x200, 0x40),
    (0x400, 0x200),
    (0x800, 0x80),
    (0x2_0000, 0x100),
    (0x10_0000, DIRECTORY),
    (0x100_0000, 0x8_0000),
];

pub fn open_flags(flags: i32) -> i32 {
    flags & 3 | translated(flags, OPEN_FLAGS)
}

pub unsafe fn open(folder: i32, path: *const c_char, flags: i32, mode: u32) -> i32 {
    ext::openat(folder, path, flags, mode)
}

pub fn flags_of_an_open_file(flags: i32) -> i32 {
    const NEVER_WAIT: i32 = 0x800;
    const AT_THE_END: i32 = 0x400;
    flags & 3
        | if flags & NEVER_WAIT != 0 { 4 } else { 0 }
        | if flags & AT_THE_END != 0 { 8 } else { 0 }
}

pub const THIS_FOLDER: i32 = -100;
pub const THE_LINK_ITSELF: i32 = 0x100;
pub const A_FOLDER: i32 = 0x200;
pub const WITH_EFFECTIVE_RIGHTS: i32 = 0x200;

pub const MEMORY_IS_FREE: i32 = 4;
pub const MEMORY_IS_SELDOM_USED: i32 = 21;

pub fn allow_large_pages(address: usize, size: usize) {
    const LARGE_PAGES: i32 = 14;
    unsafe { ext::madvise(address, size, LARGE_PAGES) };
}

pub fn make_large_pages(address: usize, size: usize) {
    const COLLECT_NOW: i32 = 25;
    unsafe { ext::madvise(address, size, COLLECT_NOW) };
}

pub const KEEP_THE_TIME: i64 = 0x3fff_fffe;
pub const COPY_FROM: i32 = 1030;
pub const OWNER_OF: i32 = 9;
pub const SET_OWNER_OF: i32 = 8;

pub unsafe fn lock(file: i32, what: i32, lock: &mut Lock) -> i32 {
    const FIRST: i32 = 5;
    const KINDS: [i16; 4] = [0, 0, 2, 1];
    let mut words = [0i64; 4];
    let place = words.as_mut_ptr() as usize;
    write_at(place, [KINDS[lock.kind as usize & 3], lock.from]);
    write_at(place + 8, [lock.start, lock.length]);
    write_at(place + 24, lock.process);
    let result = fcntl(file, FIRST + what, place);
    let [kind, from]: [i16; 2] = read_at(place);
    *lock = Lock {
        start: words[1],
        length: words[2],
        process: read_at(place + 24),
        kind: [1, 3, 2][(kind as usize).min(2)],
        from,
    };
    result
}

pub unsafe fn reserve(file: i32, from: i64, size: i64) -> i32 {
    const KEEP_THE_SIZE: i32 = 1;
    fallocate(file, KEEP_THE_SIZE, from, size)
}

pub fn map_flags(flags: i32) -> i32 {
    flags & 0x13 | translated(flags, &[(0x1000, 0x20), (0x40, 0x4000)])
}

pub fn sync_flags(flags: i32) -> i32 {
    flags & 3 | translated(flags, &[(0x10, 4)])
}

pub const LIMITS_OF_THE_SYSTEM: &[(i32, i32)] = &[
    (1, 0),
    (2, 1),
    (3, 2),
    (4, 3),
    (5, 4),
    (26, 5),
    (27, 6),
    (29, 30),
    (56, 60),
    (57, 83),
    (58, 84),
    (70, 69),
    (71, 70),
    (72, 180),
    (85, 73),
    (86, 74),
    (93, 75),
    (200, 85),
];

pub fn path_limit(name: i32) -> i32 {
    name - 1
}

pub const NO_LIMIT: u64 = u64::MAX;

pub fn limit(name: i32) -> Option<i32> {
    [0, 1, 2, 3, 4, 9, 8, 6, 7]
        .get((name & 0xfff) as usize)
        .copied()
}

pub const CLOCK_WITH_SLEEP: i32 = 7;

pub fn clock(number: i32) -> i32 {
    match number {
        0 => 0,
        4 | 5 => 4,
        6 => CLOCK_WITH_SLEEP,
        12 => 2,
        16 => 3,
        _ => sys::STEADY_TIME,
    }
}

pub const LANGUAGE_OF_LETTERS: i32 = 0;

pub const AT_ONCE: i32 = 1;

pub unsafe fn stack_of(thread: usize) -> (usize, usize) {
    let (mut facts, mut start, mut size) = ([0; 8], 0, 0);
    pthread_getattr_np(thread, &mut facts);
    pthread_attr_getstack(&facts, &mut start, &mut size);
    (start, size)
}

pub unsafe fn before_and_after_a_copy(before: usize, parent: usize, child: usize) -> i32 {
    __register_atfork(before, parent, child, 0)
}

pub fn name_for_all(name: &str) -> CString {
    CString::new(name).unwrap_or_default()
}

pub type Stat = [u64; 18];
pub const EMPTY_STAT: Stat = [0; 18];

pub fn about(stat: &Stat) -> About {
    let owner = owner(stat);
    let time = |place: usize| [stat[place] as i64, stat[place + 1] as i64];
    About {
        device: stat[0],
        inode: stat[1],
        mode: owner.mode,
        links: owner.links,
        user: owner.user,
        group: owner.group,
        special: owner.device,
        read: time(9),
        written: time(11),
        changed: time(13),
        born: time(13),
        size: stat[6],
        blocks: stat[8],
        block_size: stat[7] as u32,
        flags: 0,
    }
}

pub const NAME_IN_A_FOLDER: usize = 19;

pub unsafe fn rename(from: (i32, *const u8), to: (i32, *const u8), how: u32) -> i32 {
    const SWAP: u32 = 2;
    const NEVER_REPLACE: u32 = 4;
    let how = if how & SWAP != 0 { 2 } else { 0 } | if how & NEVER_REPLACE != 0 { 1 } else { 0 };
    renameat2(from.0, from.1, to.0, to.1, how)
}

pub fn mount_of(path: &str) -> Mount {
    let real = std::fs::canonicalize(path).map_or(path.to_string(), |p| p.to_string_lossy().into());
    let text = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    let mut best = Mount {
        folder: "/".into(),
        kind: "unknown".into(),
        from: "none".into(),
    };
    for line in text.lines() {
        let Some((place, source)) = line.split_once(" - ") else {
            continue;
        };
        let Some(folder) = place.split(' ').nth(4) else {
            continue;
        };
        let folder = folder.replace("\\040", " ");
        let inside = folder == "/" || real == folder || real.starts_with(&format!("{folder}/"));
        if inside && folder.len() >= best.folder.len() {
            let mut parts = source.split(' ').map(String::from);
            best = Mount {
                folder,
                kind: parts.next().unwrap_or_default(),
                from: parts.next().unwrap_or_default(),
            };
        }
    }
    best
}

pub unsafe fn disk(place: Direct) -> Option<(Disk, Mount)> {
    let mut facts = [0; 15];
    let (result, path) = match place {
        Direct::Handle(file) => (fstatfs(file, &mut facts), sys::path_of(file)),
        Direct::Path(path) | Direct::Link(path) => (statfs(path, &mut facts), astr(path)),
    };
    (result == 0).then(|| {
        let disk = Disk {
            block: facts[1] as u32,
            best_size: facts[1] as i32,
            blocks: [facts[2], facts[3], facts[4], facts[5], facts[6]],
            kind: facts[0] as u32,
            id: facts[7] as u64,
            read_only: facts[10] & 1 != 0,
        };
        (disk, mount_of(&path))
    })
}

type Bits = &'static [(u64, u64)];

const INPUT: Bits = &[
    (1, 1),
    (2, 2),
    (4, 4),
    (8, 8),
    (0x10, 0x10),
    (0x20, 0x20),
    (0x40, 0x40),
    (0x80, 0x80),
    (0x100, 0x100),
    (0x200, 0x400),
    (0x400, 0x1000),
    (0x800, 0x800),
    (0x2000, 0x2000),
    (0x4000, 0x4000),
];

const OUTPUT: Bits = &[
    (1, 1),
    (2, 4),
    (4, 0x1800),
    (0x10, 8),
    (0x20, 0x10),
    (0x40, 0x20),
];

const CONTROL: Bits = &[
    (0x100, 0x10),
    (0x200, 0x20),
    (0x400, 0x40),
    (0x800, 0x80),
    (0x1000, 0x100),
    (0x2000, 0x200),
    (0x4000, 0x400),
    (0x8000, 0x800),
    (0x30000, 0x8000_0000),
];

const LOCAL: Bits = &[
    (1, 0x800),
    (2, 0x10),
    (4, 0x20),
    (8, 8),
    (0x10, 0x40),
    (0x20, 0x400),
    (0x40, 0x200),
    (0x80, 1),
    (0x100, 2),
    (0x400, 0x8000),
    (0x40_0000, 0x100),
    (0x80_0000, 0x1000),
    (0x2000_0000, 0x4000),
    (0x8000_0000, 0x80),
];

const KEYS: &[(usize, usize)] = &[
    (0, 4),
    (1, 11),
    (2, 16),
    (3, 2),
    (4, 14),
    (5, 3),
    (6, 12),
    (8, 0),
    (9, 1),
    (10, 10),
    (12, 8),
    (13, 9),
    (14, 15),
    (15, 13),
    (16, 6),
    (17, 5),
];

const TERMINAL_FLAGS: [Bits; 4] = [INPUT, OUTPUT, CONTROL, LOCAL];
const FIRST_KEY: usize = 17;

fn moved(value: u64, table: Bits, back: bool) -> u64 {
    table
        .iter()
        .map(|(mac, linux)| if back { (linux, mac) } else { (mac, linux) })
        .filter(|(from, _)| value & **from == **from)
        .map(|(_, to)| *to)
        .sum()
}

pub unsafe fn terminal(file: i32) -> Option<Terminal> {
    const NOT_SET: u8 = 0xff;
    let mut words = [0u32; 16];
    if tcgetattr(file, &mut words) != 0 {
        return None;
    }
    let mut terminal = Terminal {
        flags: std::array::from_fn(|kind| moved(words[kind] as u64, TERMINAL_FLAGS[kind], true)),
        keys: [NOT_SET; 20],
    };
    for (mac, linux) in KEYS {
        terminal.keys[*mac] = read_at(words.as_ptr() as usize + FIRST_KEY + linux);
    }
    Some(terminal)
}

pub unsafe fn set_terminal(file: i32, when: i32, terminal: &Terminal) -> i32 {
    let mut words = [0u32; 16];
    let result = tcgetattr(file, &mut words);
    if result != 0 {
        return result;
    }
    for (kind, table) in TERMINAL_FLAGS.iter().enumerate() {
        let known = table.iter().fold(0, |all, (_, linux)| all | linux) as u32;
        let new = moved(terminal.flags[kind], table, false) as u32;
        words[kind] = words[kind] & !known | new;
    }
    for (mac, linux) in KEYS {
        write_at(
            words.as_mut_ptr() as usize + FIRST_KEY + linux,
            terminal.keys[*mac],
        );
    }
    tcsetattr(file, when & 3, &words)
}

pub unsafe fn new_terminal(flags: i32) -> i32 {
    sys::open(c"/dev/ptmx".as_ptr(), flags)
}

pub fn request(number: u32) -> Option<usize> {
    Some(match number {
        0x8004_667e => 0x5421,
        0x4004_667f => 0x541b,
        0x2000_6601 => 0x5451,
        0x2000_6602 => 0x5450,
        0x4004_7473 => 0x5411,
        0x4008_7468 => 0x5413,
        0x8008_7467 => 0x5414,
        0x4004_7477 => 0x540f,
        0x8004_7476 => 0x5410,
        0x2000_7461 => 0x540e,
        0x2000_7471 => 0x5422,
        _ => return None,
    })
}

pub type Passwd = [usize; 6];
pub const EMPTY_PASSWD: Passwd = [0; 6];

pub fn passwd(entry: &Passwd) -> [usize; 10] {
    let [name, word, numbers, about, home, shell] = *entry;
    let no_class = c"".as_ptr() as usize;
    [name, word, numbers, 0, no_class, about, home, shell, 0, 0]
}

fn own_name(name: &str) -> CString {
    CString::new(format!("user.{name}")).unwrap_or_default()
}

fn checked(result: isize) -> isize {
    const NOT_THERE: i32 = 93;
    if result < 0 && sys::errno() == sys::NO_SUCH_ATTRIBUTE {
        return unsafe { fail(NOT_THERE) } as isize;
    }
    result
}

pub unsafe fn attribute(place: Direct, name: &str, to: usize, size: usize) -> isize {
    let name = own_name(name);
    let name = name.as_ptr();
    checked(match place {
        Direct::Handle(file) => fgetxattr(file, name, to, size),
        Direct::Path(path) => getxattr(path, name, to, size),
        Direct::Link(path) => lgetxattr(path, name, to, size),
    })
}

pub unsafe fn set_attribute(place: Direct, name: &str, from: usize, size: usize, how: i32) -> i32 {
    let name = own_name(name);
    let (name, how) = (name.as_ptr(), how >> 1 & 3);
    let result = match place {
        Direct::Handle(file) => fsetxattr(file, name, from, size, how),
        Direct::Path(path) => setxattr(path, name, from, size, how),
        Direct::Link(path) => lsetxattr(path, name, from, size, how),
    };
    checked(result as isize) as i32
}

pub unsafe fn remove_attribute(place: Direct, name: &str) -> i32 {
    let name = own_name(name);
    let name = name.as_ptr();
    let result = match place {
        Direct::Handle(file) => fremovexattr(file, name),
        Direct::Path(path) => removexattr(path, name),
        Direct::Link(path) => lremovexattr(path, name),
    };
    checked(result as isize) as i32
}

pub unsafe fn attribute_names(place: Direct) -> Option<Vec<String>> {
    let mut bytes = vec![0u8; 65536];
    let (to, size) = (bytes.as_mut_ptr(), bytes.len());
    let count = match place {
        Direct::Handle(file) => flistxattr(file, to, size),
        Direct::Path(path) => listxattr(path, to, size),
        Direct::Link(path) => llistxattr(path, to, size),
    };
    let names = bytes.get(..usize::try_from(count).ok()?)?;
    let names = names.split(|byte| *byte == 0);
    Some(
        names
            .filter_map(|name| name.strip_prefix(b"user."))
            .map(|name| String::from_utf8_lossy(name).into())
            .collect(),
    )
}

pub fn end_of(process: i32) -> End {
    extern "C" {
        fn waitid(kind: c_int, process: u32, facts: *mut [i32; 32], how: c_int) -> c_int;
    }
    const BY_NUMBER: c_int = 1;
    const HAS_ENDED: c_int = 4;
    const DO_NOT_WAIT: c_int = 1;
    const LEAVE_IT_FOR_THE_PROGRAM: c_int = 0x0100_0000;
    const WITH_A_CODE: i32 = 1;
    let how = HAS_ENDED | DO_NOT_WAIT | LEAVE_IT_FOR_THE_PROGRAM;
    let mut facts = [0; 32];
    unsafe { waitid(BY_NUMBER, process as u32, &mut facts, how) };
    match facts[2] {
        WITH_A_CODE => End::WithCode(facts[6]),
        _ => End::BySignal(facts[6]),
    }
}

pub fn spawn_flags(flags: i32) -> i16 {
    (flags & 15 | translated(flags, &[(0x400, 0x80)])) as i16
}
