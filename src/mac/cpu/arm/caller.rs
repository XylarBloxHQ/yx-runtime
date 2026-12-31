use std::arch::naked_asm;
use std::ffi::c_int;

use crate::mac::system::madvise_from;

#[unsafe(naked)]
pub unsafe extern "C" fn madvise(address: usize, size: usize, wish: c_int) -> c_int {
    naked_asm!("mov x3, x30", "b {f}", f = sym madvise_from)
}
