#[cfg(target_os = "freebsd")]
mod freebsd;
#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "freebsd")]
pub use freebsd::*;
#[cfg(target_os = "linux")]
pub use linux::*;

pub struct About {
    pub device: u64,
    pub inode: u64,
    pub mode: u32,
    pub links: u32,
    pub user: u32,
    pub group: u32,
    pub special: u64,
    pub read: [i64; 2],
    pub written: [i64; 2],
    pub changed: [i64; 2],
    pub born: [i64; 2],
    pub size: u64,
    pub blocks: u64,
    pub block_size: u32,
    pub flags: u32,
}

pub struct Disk {
    pub block: u32,
    pub best_size: i32,
    pub blocks: [i64; 5],
    pub kind: u32,
    pub id: u64,
    pub read_only: bool,
}

pub struct Terminal {
    pub flags: [u64; 4],
    pub keys: [u8; 20],
}

pub enum End {
    WithCode(i32),
    BySignal(i32),
}

pub struct Mount {
    pub folder: String,
    pub kind: String,
    pub from: String,
}

pub struct Lock {
    pub start: i64,
    pub length: i64,
    pub process: i32,
    pub kind: i16,
    pub from: i16,
}

pub enum Direct {
    Handle(i32),
    Path(*const u8),
    Link(*const u8),
}

pub fn translated(value: i32, table: &[(i32, i32)]) -> i32 {
    table
        .iter()
        .filter(|(from, _)| value & from != 0)
        .fold(0, |all, (_, to)| all | to)
}

pub fn translated_back(value: i32, table: &[(i32, i32)]) -> i32 {
    table
        .iter()
        .filter(|(_, from)| value & from != 0)
        .fold(0, |all, (to, _)| all | to)
}

pub fn second(first: i32, table: &[(i32, i32)]) -> Option<i32> {
    let found = table.iter().find(|pair| pair.0 == first)?;
    Some(found.1)
}

pub fn first(second: i32, table: &[(i32, i32)]) -> Option<i32> {
    let found = table.iter().find(|pair| pair.1 == second)?;
    Some(found.0)
}
