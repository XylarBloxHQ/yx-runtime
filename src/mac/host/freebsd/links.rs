use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

use super::net::{family_of, put_family, HARDWARE, INTERNET_6};
use crate::mac::net::links::{Kind, Link};
use crate::sys;
use crate::util::*;

extern "C" {
    fn socket(family: i32, kind: i32, protocol: i32) -> i32;
    fn recv(file: i32, to: usize, size: usize, how: i32) -> isize;
    fn getifaddrs(first: *mut usize) -> i32;
    fn freeifaddrs(first: usize);
}

const INTERNET: i32 = 2;
const HEAD: usize = 152;

fn new_road_socket() -> Option<OwnedFd> {
    const ROADS: i32 = 17;
    const RAW: i32 = 3;
    let file = unsafe { socket(ROADS, RAW | sys::SOCKET_CLOSES_ON_START, 0) };
    (file >= 0).then(|| unsafe { OwnedFd::from_raw_fd(file) })
}

pub struct Road {
    pub link: u32,
    pub through: Option<IpAddr>,
    pub is_local: bool,
}

unsafe fn address(place: usize) -> Option<IpAddr> {
    match family_of(place) {
        INTERNET => Some(Ipv4Addr::from(read_at::<[u8; 4]>(place + 4)).into()),
        INTERNET_6 => {
            let mut bytes: [u8; 16] = read_at(place + 8);
            if bytes[0] == 0xfe && bytes[1] & 0xc0 == 0x80 {
                bytes[2..4].fill(0);
            }
            Some(Ipv6Addr::from(bytes).into())
        }
        _ => None,
    }
}

pub fn road_to(to: IpAddr) -> Option<Road> {
    const VERSION: u8 = 5;
    const FIND: u8 = 4;
    const DESTINATION: u32 = 1;
    const GATEWAY: u32 = 2;
    const THROUGH_A_GATEWAY: u32 = 2;
    const LOCAL: u32 = 0x20_0000;
    const OUR_NUMBER: u32 = 1;

    let file = new_road_socket()?;
    let mut words = [0u64; 256];
    let place = words.as_mut_ptr() as usize;
    unsafe {
        let size = match to {
            IpAddr::V4(to) => {
                put_family(place + HEAD, 16, INTERNET);
                write_at(place + HEAD + 4, to.octets());
                HEAD + 16
            }
            IpAddr::V6(to) => {
                put_family(place + HEAD, 28, INTERNET_6);
                write_at(place + HEAD + 8, to.octets());
                HEAD + 32
            }
        };
        write_at(place, size as u16);
        write_at(place + 2, [VERSION, FIND]);
        write_at(place + 12, DESTINATION);
        write_at(place + 20, OUR_NUMBER);
        if sys::write(file.as_raw_fd(), place as *const _, size) != size as isize {
            return None;
        }
        loop {
            let count = recv(file.as_raw_fd(), place, size_of_val(&words), 0);
            if count < HEAD as isize {
                return None;
            }
            let [process, number]: [u32; 2] = read_at(place + 16);
            if process == sys::getpid() as u32 && number == OUR_NUMBER {
                break;
            }
        }
        let [flags, parts]: [u32; 2] = read_at(place + 8);
        let mut next = place + HEAD;
        if parts & DESTINATION != 0 {
            next += room_of(next);
        }
        let through = (parts & GATEWAY != 0 && flags & THROUGH_A_GATEWAY != 0)
            .then(|| address(next))
            .flatten();
        Some(Road {
            link: read_at::<u16>(place + 4) as u32,
            through,
            is_local: flags & LOCAL != 0,
        })
    }
}

unsafe fn room_of(address: usize) -> usize {
    (read_at::<u8>(address) as usize).max(1).next_multiple_of(8)
}

fn kind(name: &str, hardware: u8) -> Kind {
    const ETHERNET: u8 = 6;
    const THIS_PC: u8 = 24;
    const MADE_BY_SOFTWARE: [&str; 6] = ["bridge", "tap", "epair", "vether", "vlan", "vm-"];
    match hardware {
        THIS_PC => Kind::Loop,
        ETHERNET if name.starts_with("wlan") => Kind::Wifi,
        ETHERNET if MADE_BY_SOFTWARE.iter().any(|own| name.starts_with(own)) => Kind::Other,
        ETHERNET => Kind::Cable,
        _ => Kind::Other,
    }
}

pub fn all() -> Vec<Link> {
    const IS_ON: u32 = 0x41;
    const NOT_CONNECTED: u8 = 1;
    let (mut found, mut first) = (vec![], 0);
    unsafe {
        if getifaddrs(&mut first) != 0 {
            return found;
        }
        let mut next = first;
        while next != 0 {
            let [name, address]: [usize; 2] = [read_at(next + 8), read_at(next + 24)];
            let (flags, data): (u32, usize) = (read_at(next + 16), read_at(next + 48));
            if address != 0 && family_of(address) == HARDWARE {
                let name = astr(name as *const u8);
                let state: u8 = if data == 0 { 0 } else { read_at(data + 4) };
                found.push(Link {
                    index: read_at::<u16>(address + 2) as u32,
                    kind: kind(&name, read_at(address + 4)),
                    name,
                    up: flags & IS_ON == IS_ON && state != NOT_CONNECTED,
                });
            }
            next = read_at(next);
        }
        freeifaddrs(first);
    }
    found
}

pub struct News(OwnedFd);

impl News {
    pub fn open() -> Option<News> {
        new_road_socket().map(News)
    }

    fn take(&self, how: i32) -> isize {
        let mut words = [0u64; 512];
        let size = size_of_val(&words);
        unsafe { recv(self.0.as_raw_fd(), words.as_mut_ptr() as usize, size, how) }
    }

    pub fn wait(&self) -> bool {
        const TOO_MANY_AT_ONCE: i32 = 55;
        self.take(0) >= 0 || [sys::INTERRUPTED, TOO_MANY_AT_ONCE].contains(&sys::errno())
    }

    pub fn skip_the_rest(&self) {
        while self.take(sys::WITHOUT_WAITING) > 0 {}
    }
}
