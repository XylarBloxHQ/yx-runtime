use std::ffi::{c_char, c_int, CString};

use crate::sys;
use crate::util::*;

extern "C" {
    fn socket(family: c_int, kind: c_int, protocol: c_int) -> c_int;
    #[link_name = "accept"]
    fn take(socket: c_int, address: usize, size: *mut u32) -> c_int;
    #[link_name = "connect"]
    fn tie(socket: c_int, address: usize, size: u32) -> c_int;
    fn setsockopt(socket: c_int, level: c_int, option: c_int, from: usize, size: u32) -> c_int;
    fn if_nametoindex(name: *const c_char) -> u32;
    fn sendfile(
        from: c_int,
        to: c_int,
        place: i64,
        size: usize,
        around: usize,
        sent: *mut i64,
        how: c_int,
    ) -> c_int;
}

pub const INTERNET_6: i32 = 28;
pub const HARDWARE: i32 = 18;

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
        _ => family,
    }
}

pub unsafe fn family_of(address: usize) -> i32 {
    read_at::<u8>(address + 1) as i32
}

pub unsafe fn put_family(address: usize, size: u32, family: i32) {
    write_at(address, [size as u8, family as u8]);
}

const SEND_WITHOUT_A_SIGNAL: i32 = 0x8_0000;

pub fn message_flags(flags: i32) -> i32 {
    let quiet = flags & SEND_WITHOUT_A_SIGNAL != 0;
    flags & 0xff | if quiet { sys::WITHOUT_A_SIGNAL } else { 0 }
}

pub fn message_flags_to_mac(flags: i32) -> i32 {
    flags & 0xff
}

pub const SOCKET_LEVEL: i32 = 0xffff;
pub const KIND_OF_THE_SOCKET: i32 = 0x1008;
pub const RECEIVE_BUFFER: i32 = 0x1002;

pub enum Wanted {
    Option(i32, i32),
    Ignored,
}

pub fn socket_option(level: i32, option: i32) -> Option<Wanted> {
    const IGNORED: i32 = -2;
    let table: &[(i32, i32)] = match level {
        SOCKET_LEVEL => &[
            (1, 1),
            (2, 2),
            (4, 4),
            (8, 8),
            (0x10, 0x10),
            (0x20, 0x20),
            (0x40, 0x40),
            (0x80, 0x80),
            (0x1080, 0x80),
            (0x100, 0x100),
            (0x200, 0x200),
            (0x400, 0x400),
            (0x1001, 0x1001),
            (0x1002, 0x1002),
            (0x1003, 0x1003),
            (0x1004, 0x1004),
            (0x1005, 0x1005),
            (0x1006, 0x1006),
            (0x1007, 0x1007),
            (0x1008, 0x1008),
            (0x1022, 0x800),
            (0x1082, IGNORED),
            (0x1104, IGNORED),
            (0x1116, IGNORED),
        ],
        0 => &[
            (1, 1),
            (2, 2),
            (3, 3),
            (4, 4),
            (5, 5),
            (6, 6),
            (7, 7),
            (8, 8),
            (9, 9),
            (10, 10),
            (11, 11),
            (12, 12),
            (13, 13),
            (20, 20),
            (24, 65),
            (25, IGNORED),
            (26, 7),
            (27, 68),
            (28, 67),
            (70, 70),
            (71, 71),
            (72, 72),
            (73, 73),
        ],
        41 => &[
            (4, 4),
            (9, 9),
            (10, 10),
            (11, 11),
            (12, 12),
            (13, 13),
            (27, 27),
            (35, 57),
            (36, 61),
            (37, 37),
            (46, 46),
            (47, 47),
            (61, 36),
            (62, 62),
            (125, IGNORED),
        ],
        6 => &[
            (1, 1),
            (2, 2),
            (4, 4),
            (0x10, 0x100),
            (0x20, 0x80),
            (0x101, 0x200),
            (0x102, 0x400),
            (0x103, IGNORED),
            (0x104, IGNORED),
            (0x105, 0x401),
            (0x201, IGNORED),
        ],
        17 => &[(1, IGNORED)],
        _ => return None,
    };
    Some(match super::super::second(option, table)? {
        IGNORED => Wanted::Ignored,
        own => Wanted::Option(level, own),
    })
}

pub fn doubles_buffers() -> bool {
    false
}

pub const NEVER_CUT: i32 = 1;

pub fn source_membership(places: [u32; 3]) -> [u32; 3] {
    places
}

pub unsafe fn mark_as_urgent(socket: i32, is_internet_6: bool) {
    const SERVICE: i32 = 3;
    const SERVICE_6: i32 = 61;
    let urgent = 0x80i32;
    let from = &raw const urgent as usize;
    setsockopt(socket, 0, SERVICE, from, 4);
    if is_internet_6 {
        setsockopt(socket, 41, SERVICE_6, from, 4);
    }
}

pub unsafe fn accept(socket: i32, address: usize, size: *mut u32) -> i32 {
    take(socket, address, size)
}

pub unsafe fn disconnect(socket: i32) -> i32 {
    const WRONG_FAMILY: i32 = 47;
    let nothing = [16u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    let result = tie(socket, nothing.as_ptr() as usize, 16);
    if result != 0 && sys::errno() == WRONG_FAMILY {
        return 0;
    }
    result
}

type Attached = ((i32, i32), (i32, i32));

const ATTACHED: &[Attached] = &[((0, 27), (0, 68)), ((0, 24), (0, 65)), ((41, 36), (41, 61))];

pub fn attached_from_mac(kind: (i32, i32)) -> (i32, i32) {
    let found = ATTACHED.iter().find(|pair| pair.0 == kind);
    found.map_or(kind, |pair| pair.1)
}

pub fn attached_to_mac(kind: (i32, i32)) -> (i32, i32) {
    let found = ATTACHED.iter().find(|pair| pair.1 == kind);
    found.map_or(kind, |pair| pair.0)
}

const OWN_ADDRESS: (i32, i32) = (0, 7);

pub unsafe fn packet_info(kind: (i32, i32), place: usize) -> Option<[u32; 3]> {
    let address: u32 = if kind == OWN_ADDRESS {
        read_at(place)
    } else {
        return None;
    };
    Some([0, address, address])
}

pub fn packet_info_to_send(info: [u32; 3]) -> ((i32, i32), Vec<u32>) {
    (OWN_ADDRESS, vec![info[1]])
}

const KIND_PLACE: usize = 4;

pub unsafe fn put_head(place: usize, size: usize, kind: (i32, i32)) {
    write_at(place, size as u32);
    write_at(place + KIND_PLACE, kind);
}

pub unsafe fn head(place: usize) -> (usize, (i32, i32)) {
    (read_at::<u32>(place) as usize, read_at(place + KIND_PLACE))
}

pub const LOOK_UP_FLAGS: &[(i32, i32)] = &[
    (1, 1),
    (2, 2),
    (4, 4),
    (0x100, 0x100),
    (0x400, 0x400),
    (0x200, 0x800),
    (0x800, 0x800),
    (0x1000, 8),
];

pub const LOOK_UP_ERRORS: &[(i32, i32)] = &[
    (1, 1),
    (2, 2),
    (3, 3),
    (4, 4),
    (5, 5),
    (6, 6),
    (7, 7),
    (8, 8),
    (9, 9),
    (10, 10),
    (11, 11),
    (12, 12),
    (13, 13),
    (14, 14),
];

pub const NAME_FLAGS: &[(i32, i32)] = &[(1, 1), (2, 2), (4, 4), (8, 8), (16, 16)];

#[repr(C)]
pub struct LookUp {
    pub flags: c_int,
    pub family: c_int,
    pub kind: c_int,
    pub protocol: c_int,
    pub size: u32,
    pub name: usize,
    pub address: usize,
    pub next: *mut LookUp,
}

pub unsafe fn send_part(to: i32, from: i32, place: &mut i64, size: i64) -> isize {
    const PART: i64 = 1 << 30;
    let size = if size == 0 { PART } else { size.min(PART) };
    let mut sent = 0;
    let result = sendfile(from, to, *place, size as usize, 0, &mut sent, 0);
    *place += sent;
    if result != 0 && sent == 0 {
        return -1;
    }
    sent as isize
}

pub fn poll_flags(wanted: i16) -> i16 {
    wanted
}

pub fn poll_flags_to_mac(seen: i16) -> i16 {
    seen
}

pub unsafe fn flags_of_address(name: &str, address: u128) -> Option<u32> {
    const FLAGS_OF_AN_ADDRESS: u64 = 0xc120_6949;
    const ONLY_THIS_LINK: u128 = 0xfe80 << 112;
    let own = CString::new(name).ok()?;
    let mut request = [0u32; 72];
    let place = request.as_mut_ptr() as usize;
    put_ansi(name, place as *mut u8, 16);
    put_family(place + 16, 28, INTERNET_6);
    write_at(place + 24, address.to_be_bytes());
    if address >> 118 == ONLY_THIS_LINK >> 118 {
        write_at(place + 40, if_nametoindex(own.as_ptr()));
    }
    let example = socket(INTERNET_6, 2 | sys::SOCKET_CLOSES_ON_START, 0);
    let result = sys::ioctl(example, FLAGS_OF_AN_ADDRESS, place);
    sys::close(example);
    (result == 0).then_some(request[4])
}

pub struct Card {
    pub kind: u8,
    pub index: u16,
    pub address: Vec<u8>,
    pub largest_packet: u32,
    pub bits_a_second: u32,
    pub counts: [u32; 8],
}

pub unsafe fn card(_name: &str, address: usize, data: usize) -> Card {
    let [kind, name_size, size]: [u8; 3] = read_at(address + 4);
    let start = address + 8 + name_size as usize;
    let size = (size as usize).min(8);
    let (largest_packet, speed, counts): (u32, u64, [u64; 8]) = if data == 0 {
        (0, 0, [0; 8])
    } else {
        (read_at(data + 8), read_at(data + 16), read_at(data + 24))
    };
    Card {
        kind,
        index: read_at(address + 2),
        address: std::slice::from_raw_parts(start as *const u8, size).to_vec(),
        largest_packet,
        bits_a_second: speed.min(4_000_000_000) as u32,
        counts: counts.map(|count| count as u32),
    }
}

pub fn card_flags(flags: u32) -> u32 {
    flags & 0xffff
}
