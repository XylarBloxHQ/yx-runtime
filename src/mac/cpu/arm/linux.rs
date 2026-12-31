pub const NO_FOLLOW: i32 = 0x8000;
pub const DIRECTORY: i32 = 0x4000;

pub struct Owner {
    pub mode: u32,
    pub links: u32,
    pub user: u32,
    pub group: u32,
    pub device: u64,
}

pub fn owner(stat: &[u64; 18]) -> Owner {
    Owner {
        mode: stat[2] as u32,
        links: (stat[2] >> 32) as u32,
        user: stat[3] as u32,
        group: (stat[3] >> 32) as u32,
        device: stat[4],
    }
}
