use crate::util::*;

pub const NO_FOLLOW: i32 = 0x2_0000;
pub const DIRECTORY: i32 = 0x1_0000;

pub struct Owner {
    pub mode: u32,
    pub links: u32,
    pub user: u32,
    pub group: u32,
    pub device: u64,
}

pub fn owner(stat: &[u64; 18]) -> Owner {
    Owner {
        mode: stat[3] as u32,
        links: stat[2] as u32,
        user: (stat[3] >> 32) as u32,
        group: stat[4] as u32,
        device: stat[5],
    }
}

pub const MASK: usize = 296;
pub const REGISTERS: [usize; 18] = [
    144, 128, 152, 136, 104, 112, 120, 160, 40, 48, 56, 64, 72, 80, 88, 96, 168, 176,
];

pub unsafe fn trap_error_and_address(context: usize) -> (u16, u32, u64) {
    let [error, trap, _, address]: [u64; 4] = read_at(context + 192);
    (trap as u16, error as u32, address)
}

pub unsafe fn floats(context: usize) -> usize {
    read_at(context + 224)
}
