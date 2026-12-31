use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::mac::net::links::{Kind, Link};
use crate::sys;

extern "C" {
    fn socket(a: i32, b: i32, c: i32) -> i32;
    fn bind(f: i32, a: *const u32, n: u32) -> i32;
    fn recv(f: i32, b: *mut u8, n: usize, g: i32) -> isize;
    fn send(f: i32, b: *const u8, n: usize, g: i32) -> isize;
}

struct Kernel(i32);

impl Drop for Kernel {
    fn drop(&mut self) {
        unsafe {
            sys::close(self.0);
        }
    }
}

fn open(groups: u32) -> Option<Kernel> {
    unsafe {
        let f = socket(16, 3 | 0x80000, 0);
        if f < 0 {
            return None;
        }
        let kernel = Kernel(f);
        let a = [16u32, 0, groups];
        if bind(f, a.as_ptr(), 12) == 0 {
            Some(kernel)
        } else {
            None
        }
    }
}

fn attrs(mut bytes: &[u8]) -> Vec<(u16, &[u8])> {
    let mut list = vec![];
    while bytes.len() >= 4 {
        let n = u16::from_le_bytes([bytes[0], bytes[1]]) as usize;
        if n < 4 || n > bytes.len() {
            break;
        }
        list.push((
            u16::from_le_bytes([bytes[2], bytes[3]]) & 0x3fff,
            &bytes[4..n],
        ));
        bytes = &bytes[(n + 3 & !3).min(bytes.len())..];
    }
    list
}

fn ask(kernel: &Kernel, kind: u16, all: bool, body: &[u8]) -> Option<Vec<(u16, Vec<u8>)>> {
    let mut bytes = ((16 + body.len()) as u32).to_le_bytes().to_vec();
    bytes.extend(kind.to_le_bytes());
    bytes.extend((if all { 0x301u16 } else { 1 }).to_le_bytes());
    bytes.extend([1, 0, 0, 0, 0, 0, 0, 0]);
    bytes.extend(body);
    let mut list = vec![];
    let mut data = vec![0u8; 32768];
    unsafe {
        if send(kernel.0, bytes.as_ptr(), bytes.len(), 0) < 0 {
            return None;
        }
        loop {
            let count = recv(kernel.0, data.as_mut_ptr(), data.len(), 0);
            if count <= 0 {
                return None;
            }
            let mut r = &data[..count as usize];
            while r.len() >= 16 {
                let l = u32::from_le_bytes(r[..4].try_into().unwrap()) as usize;
                let t = u16::from_le_bytes([r[4], r[5]]);
                if l < 16 || l > r.len() {
                    break;
                }
                match t {
                    3 => return Some(list),
                    2 => {
                        return if r.get(16..20) == Some(&[0; 4]) {
                            Some(list)
                        } else {
                            None
                        }
                    }
                    _ => list.push((t, r[16..l].to_vec())),
                }
                r = &r[(l + 3 & !3).min(r.len())..];
            }
            if !all {
                return Some(list);
            }
        }
    }
}

fn number(b: &[u8]) -> u32 {
    b.get(..4)
        .map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()))
}

fn address(bytes: &[u8]) -> Option<IpAddr> {
    match bytes.len() {
        4 => Some(Ipv4Addr::from(<[u8; 4]>::try_from(bytes).unwrap()).into()),
        16 => Some(Ipv6Addr::from(<[u8; 16]>::try_from(bytes).unwrap()).into()),
        _ => None,
    }
}

fn kind(name: &str, hw: u16) -> Kind {
    let path = std::path::Path::new("/sys/class/net").join(name);
    if hw == 772 {
        Kind::Loop
    } else if path.join("wireless").exists() || path.join("phy80211").exists() {
        Kind::Wifi
    } else if std::fs::read_to_string(path.join("uevent")).is_ok_and(|t| t.contains("DEVTYPE=wwan"))
    {
        Kind::Mobile
    } else if hw == 1 && path.join("device").exists() {
        Kind::Cable
    } else {
        Kind::Other
    }
}

pub struct Road {
    pub link: u32,
    pub through: Option<IpAddr>,
    pub is_local: bool,
}

pub fn road_to(to: IpAddr) -> Option<Road> {
    const LOCAL: u8 = 2;
    let kernel = open(0)?;
    let (f, bytes) = match to {
        IpAddr::V4(a) => (2u8, a.octets().to_vec()),
        IpAddr::V6(a) => (10, a.octets().to_vec()),
    };
    let mut data = vec![f, bytes.len() as u8 * 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    data.extend((bytes.len() as u16 + 4).to_le_bytes());
    data.extend([1, 0]);
    data.extend(bytes);
    let r = ask(&kernel, 26, false, &data)?;
    let b = &r.iter().find(|x| x.0 == 24)?.1;
    let t = *b.get(7)?;
    if t != 1 && t != LOCAL {
        return None;
    }
    let l = attrs(b.get(12..)?);
    let get = |n: u16| l.iter().find(|a| a.0 == n).map(|a| a.1);
    Some(Road {
        link: number(get(4)?),
        through: get(5).and_then(address),
        is_local: t == LOCAL,
    })
}

pub fn all() -> Vec<Link> {
    const IS_ON_AND_CONNECTED: u32 = 0x10041;
    let Some(kernel) = open(0) else {
        return vec![];
    };
    let answers = ask(&kernel, 18, true, &[0; 16]).unwrap_or_default();
    let link = |bytes: &[u8]| {
        let hardware = u16::from_le_bytes([bytes[2], bytes[3]]);
        let (index, flags) = (number(&bytes[4..]), number(&bytes[8..]));
        let facts = attrs(&bytes[16..]);
        let name = facts.iter().find(|fact| fact.0 == 3)?.1;
        let name = String::from_utf8_lossy(name);
        let name = name.trim_end_matches('\0').to_string();
        Some(Link {
            index,
            kind: kind(&name, hardware),
            name,
            up: flags & IS_ON_AND_CONNECTED == IS_ON_AND_CONNECTED,
        })
    };
    answers
        .iter()
        .filter(|(kind, bytes)| *kind == 16 && bytes.len() >= 16)
        .filter_map(|(_, bytes)| link(bytes))
        .collect()
}

pub struct News(Kernel);

impl News {
    pub fn open() -> Option<News> {
        open(0x1 | 0x10 | 0x40 | 0x100 | 0x400).map(News)
    }

    pub fn wait(&self) -> bool {
        const TOO_MANY_AT_ONCE: i32 = 105;
        let mut bytes = [0u8; 16384];
        let count = unsafe { recv(self.0 .0, bytes.as_mut_ptr(), bytes.len(), 0) };
        count >= 0 || [sys::INTERRUPTED, TOO_MANY_AT_ONCE].contains(&sys::errno())
    }

    pub fn skip_the_rest(&self) {
        let mut bytes = [0u8; 16384];
        let how = sys::WITHOUT_WAITING;
        while unsafe { recv(self.0 .0, bytes.as_mut_ptr(), bytes.len(), how) } > 0 {}
    }
}
