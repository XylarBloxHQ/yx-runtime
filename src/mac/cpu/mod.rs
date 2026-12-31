#[cfg(target_arch = "aarch64")]
mod arm;
#[cfg(target_arch = "x86_64")]
mod intel;

#[cfg(target_arch = "aarch64")]
pub use arm::*;
#[cfg(target_arch = "x86_64")]
pub use intel::*;

use crate::sys::{mmap, MAP_PRIVATE_ANON, PROT_RWX};

const PIECE: usize = 32;
const PAGES: usize = 0x10000;

pub struct Code {
    next: usize,
    left: usize,
}

impl Code {
    pub const fn new() -> Code {
        Code { next: 0, left: 0 }
    }

    pub unsafe fn add(&mut self, bytes: [u8; PIECE]) -> usize {
        if self.left < PIECE {
            self.next = mmap(
                std::ptr::null_mut(),
                PAGES,
                PROT_RWX,
                MAP_PRIVATE_ANON,
                -1,
                0,
            ) as usize;
            self.left = PAGES;
        }
        let address = self.next;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), address as *mut u8, PIECE);
        code_changed(address, PIECE);
        self.next += PIECE;
        self.left -= PIECE;
        address
    }
}
