use std::ffi::c_int;

use super::super::{translated, translated_back};
use crate::sys;
use crate::util::*;

extern "C" {
    fn accept4(socket: c_int, address: usize, size: *mut u32, flags: c_int) -> c_int;
    fn connect(socket: c_int, address: usize, size: u32) -> c_int;
    fn fcntl(file: c_int, what: c_int, ...) -> c_int;
    fn sendfile(to: c_int, from: c_int, place: *mut i64, size: usize) -> isize;
    fn setsockopt(socket: c_int, level: c_int, option: c_int, from: usize, size: u32) -> c_int;
}

pub const INTERNET_6: i32 = 10;
pub const HARDWARE: i32 = 17;

pub fn family_from_mac(family: i32) -> i32 {
    match family {
        30 => INTERNET_6,
        0..=2 => family,
        _ => -1,
    }
}

pub fn family_to_mac(family: i32) -> i32 {
    match family {
        INTERNET_6 => 30,
        HARDWARE => 18,
        _ => family,
    }
}

pub unsafe fn family_of(address: usize) -> i32 {
    read_at::<u16>(address) as i32
}

pub unsafe fn put_family(address: usize, _size: u32, family: i32) {
    write_at(address, family as u16);
}

const MESSAGE_FLAGS: &[(i32, i32)] = &[
    (1, 1),
    (2, 2),
    (4, 4),
    (8, 0x80),
    (0x10, 0x20),
    (0x20, 8),
    (0x40, 0x100),
    (0x80, 0x40),
    (0x8_0000, 0x4000),
];

pub fn message_flags(flags: i32) -> i32 {
    translated(flags, MESSAGE_FLAGS)
}

pub fn message_flags_to_mac(flags: i32) -> i32 {
    translated_back(flags, MESSAGE_FLAGS)
}

pub const SOCKET_LEVEL: i32 = 1;
pub const KIND_OF_THE_SOCKET: i32 = 3;
pub const RECEIVE_BUFFER: i32 = 8;

pub enum Wanted {
    Option(i32, i32),
    Ignored,
}

pub fn socket_option(level: i32, option: i32) -> Option<Wanted> {
    const IGNORED: i32 = -2;
    const OF_THE_SOCKET: i32 = 1000;
    let (own_level, table): (i32, &[(i32, i32)]) = match level {
        0xffff => (
            SOCKET_LEVEL,
            &[
                (1, 1),
                (2, 30),
                (4, 2),
                (8, 9),
                (0x10, 5),
                (0x20, 6),
                (0x40, IGNORED),
                (0x80, 13),
                (0x1080, 13),
                (0x100, 10),
                (0x200, 15),
                (0x400, 29),
                (0x1001, 7),
                (0x1002, 8),
                (0x1003, 19),
                (0x1004, 18),
                (0x1005, 21),
                (0x1006, 20),
                (0x1007, 4),
                (0x1008, 3),
                (0x1022, IGNORED),
                (0x1082, IGNORED),
                (0x1104, IGNORED),
                (0x1116, IGNORED),
            ],
        ),
        0 => (
            0,
            &[
                (1, 4),
                (2, 3),
                (3, 1),
                (4, 2),
                (5, 6),
                (6, 7),
                (7, 8),
                (8, 7),
                (9, 32),
                (10, 33),
                (11, 34),
                (12, 35),
                (13, 36),
                (20, 8),
                (24, 12),
                (25, OF_THE_SOCKET + 62),
                (26, 8),
                (27, 13),
                (28, 10),
                (70, 39),
                (71, 40),
                (72, 38),
                (73, 37),
            ],
        ),
        41 => (
            41,
            &[
                (4, 16),
                (9, 17),
                (10, 18),
                (11, 19),
                (12, 20),
                (13, 21),
                (27, 26),
                (35, 66),
                (36, 67),
                (37, 51),
                (46, 50),
                (47, 52),
                (61, 49),
                (62, 62),
                (125, OF_THE_SOCKET + 62),
            ],
        ),
        6 => (
            6,
            &[
                (1, 1),
                (2, 2),
                (4, 3),
                (0x10, 4),
                (0x20, IGNORED),
                (0x101, 5),
                (0x102, 6),
                (0x103, IGNORED),
                (0x104, IGNORED),
                (0x105, 23),
                (0x201, 25),
            ],
        ),
        17 => (17, &[(1, 11)]),
        _ => return None,
    };
    let wanted = match super::super::second(option, table)? {
        IGNORED => Wanted::Ignored,
        own if own >= OF_THE_SOCKET => Wanted::Option(SOCKET_LEVEL, own - OF_THE_SOCKET),
        own => Wanted::Option(own_level, own),
    };
    let breaks = matches!(wanted, Wanted::Option(level, option) if breaks_receiving(level, option));
    (!breaks).then_some(wanted)
}

fn breaks_receiving(level: i32, option: i32) -> bool {
    const TIME_TO_LIVE: (i32, i32) = (0, 12);
    const PACKET_INFO_6: (i32, i32) = (41, 49);
    const HOP_LIMIT_6: (i32, i32) = (41, 51);
    [TIME_TO_LIVE, PACKET_INFO_6, HOP_LIMIT_6].contains(&(level, option))
        && sys::freebsd_below().is_some()
}

pub fn doubles_buffers() -> bool {
    sys::freebsd_below().is_none()
}

pub const NEVER_CUT: i32 = 2;

pub fn source_membership([group, source, interface]: [u32; 3]) -> [u32; 3] {
    [group, interface, source]
}

pub unsafe fn mark_as_urgent(socket: i32, is_internet_6: bool) {
    const SERVICE: i32 = 1;
    const SERVICE_6: i32 = 67;
    let urgent = 0x80i32;
    let from = &raw const urgent as usize;
    setsockopt(socket, 0, SERVICE, from, 4);
    if is_internet_6 {
        setsockopt(socket, 41, SERVICE_6, from, 4);
    }
}

const WAITS_NEVER: i32 = 0x800;

pub unsafe fn accept(socket: i32, address: usize, size: *mut u32) -> i32 {
    const FLAGS_OF: i32 = 3;
    accept4(socket, address, size, fcntl(socket, FLAGS_OF) & WAITS_NEVER)
}

pub unsafe fn disconnect(socket: i32) -> i32 {
    let nothing = [0u64; 2];
    connect(socket, nothing.as_ptr() as usize, 16)
}

type Attached = ((i32, i32), (i32, i32));

const ATTACHED: &[Attached] = &[
    ((0xffff, 1), (1, 1)),
    ((0xffff, 2), (1, 29)),
    ((0, 27), (0, 1)),
    ((0, 3), (0, 1)),
    ((0, 24), (0, 2)),
    ((0, 4), (0, 2)),
    ((41, 46), (41, 50)),
    ((41, 47), (41, 52)),
    ((41, 36), (41, 67)),
];

pub fn attached_from_mac(kind: (i32, i32)) -> (i32, i32) {
    let found = ATTACHED.iter().find(|pair| pair.0 == kind);
    found.map_or(kind, |pair| pair.1)
}

pub fn attached_to_mac(kind: (i32, i32)) -> (i32, i32) {
    let found = ATTACHED.iter().find(|pair| pair.1 == kind);
    found.map_or(kind, |pair| pair.0)
}

const PACKET_INFO: (i32, i32) = (0, 8);

pub unsafe fn packet_info(kind: (i32, i32), place: usize) -> Option<[u32; 3]> {
    (kind == PACKET_INFO).then(|| read_at(place))
}

pub fn packet_info_to_send(info: [u32; 3]) -> ((i32, i32), Vec<u32>) {
    (PACKET_INFO, info.to_vec())
}

const KIND_PLACE: usize = 8;

pub unsafe fn put_head(place: usize, size: usize, kind: (i32, i32)) {
    write_at(place, size);
    write_at(place + KIND_PLACE, kind);
}

pub unsafe fn head(place: usize) -> (usize, (i32, i32)) {
    (read_at(place), read_at(place + KIND_PLACE))
}

pub const LOOK_UP_FLAGS: &[(i32, i32)] = &[
    (1, 1),
    (2, 2),
    (4, 4),
    (0x100, 0x10),
    (0x400, 0x20),
    (0x200, 8),
    (0x800, 8),
    (0x1000, 0x400),
];

pub const LOOK_UP_ERRORS: &[(i32, i32)] = &[
    (1, -9),
    (2, -3),
    (3, -1),
    (4, -4),
    (5, -6),
    (6, -10),
    (7, -5),
    (8, -2),
    (9, -8),
    (10, -7),
    (11, -11),
    (14, -12),
];

pub const NAME_FLAGS: &[(i32, i32)] = &[(1, 4), (2, 1), (4, 8), (8, 2), (16, 16)];

#[repr(C)]
pub struct LookUp {
    pub flags: c_int,
    pub family: c_int,
    pub kind: c_int,
    pub protocol: c_int,
    pub size: u32,
    pub address: usize,
    pub name: usize,
    pub next: *mut LookUp,
}

pub unsafe fn send_part(to: i32, from: i32, place: &mut i64, size: i64) -> isize {
    const ALL: usize = 1 << 30;
    let size = if size == 0 { ALL } else { size as usize };
    sendfile(to, from, place, size)
}

const POLL_FLAGS: &[(i32, i32)] = &[(0x100, 0x200)];

pub fn poll_flags(wanted: i16) -> i16 {
    const WRITE_NOW: i16 = 0x100;
    let own = translated(wanted as i32, POLL_FLAGS) as i16;
    wanted & !WRITE_NOW | own
}

pub fn poll_flags_to_mac(seen: i16) -> i16 {
    const WRITE_NOW: i16 = 0x100;
    const WRITE_BAND: i16 = 0x200;
    seen & !(WRITE_NOW | WRITE_BAND)
        | if seen & WRITE_BAND != 0 { 0x100 } else { 0 }
        | if seen & WRITE_NOW != 0 { 4 } else { 0 }
}

pub unsafe fn flags_of_address(name: &str, address: u128) -> Option<u32> {
    const DESTINATION: u32 = 0x80;
    let list = std::fs::read_to_string("/proc/net/if_inet6").ok()?;
    let flags = list.lines().find_map(|line| {
        let words: Vec<&str> = line.split_whitespace().collect();
        let is_wanted = words.len() == 6
            && words[5] == name
            && u128::from_str_radix(words[0], 16) == Ok(address);
        is_wanted.then(|| u32::from_str_radix(words[4], 16).unwrap_or(0))
    })?;
    let table = [(1, 0x80), (0x40, 2), (8, 4), (0x20, 0x10)];
    let is_automatic = flags & DESTINATION == 0;
    Some(translated(flags as i32, &table) as u32 | if is_automatic { 0x40 } else { 0 })
}

pub struct Card {
    pub kind: u8,
    pub index: u16,
    pub address: Vec<u8>,
    pub largest_packet: u32,
    pub bits_a_second: u32,
    pub counts: [u32; 8],
}

pub unsafe fn card(name: &str, address: usize, data: usize) -> Card {
    const ETHERNET: u16 = 1;
    const THIS_PC: u16 = 772;
    let number = |file: &str| {
        let text = std::fs::read_to_string(format!("/sys/class/net/{name}/{file}"));
        let text = text.unwrap_or_default();
        text.trim().parse::<u32>().unwrap_or(0)
    };
    let size = (read_at::<u8>(address + 11) as usize).min(8);
    let counts = if data == 0 {
        [0; 8]
    } else {
        let all: [u32; 10] = read_at(data);
        [0, 4, 1, 5, 9, 2, 3, 8].map(|place: usize| all[place])
    };
    Card {
        kind: match read_at::<u16>(address + 8) {
            ETHERNET => 6,
            THIS_PC => 24,
            _ => 1,
        },
        index: read_at::<i32>(address + 4) as u16,
        address: std::slice::from_raw_parts((address + 12) as *const u8, size).to_vec(),
        largest_packet: number("mtu"),
        bits_a_second: number("speed").min(4000) * 1_000_000,
        counts,
    }
}

pub fn card_flags(flags: u32) -> u32 {
    const MANY: u32 = 0x1000;
    flags & 0x3ff | if flags & MANY != 0 { 0x8000 } else { 0 }
}
