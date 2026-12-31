use std::arch::naked_asm;
use std::ffi::c_int;

use crate::mac::system::madvise_from;

#[unsafe(naked)]
pub unsafe extern "C" fn madvise(a: usize, n: usize, w: c_int) -> c_int {
    naked_asm!("mov rcx, [rsp]", "jmp {f}", f = sym madvise_from)
}
