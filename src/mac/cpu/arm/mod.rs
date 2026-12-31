pub mod arguments;
pub mod block;
pub mod called;
pub mod caller;
pub mod clock;
pub mod crash;
pub mod facts;
pub mod jump;
pub mod leave;
pub mod linux;
pub mod long;
pub mod message;
mod missing;
pub mod names;
pub mod signals;
pub mod string;
pub mod stubs;
pub mod trace;
mod tries;
pub mod unwind;

use std::arch::asm;

pub const NAME: &str = "arm64";
pub const MAC_PROCESSOR: usize = 0x0100_000c;
pub const NOT_FOR_US: &str = "this Mac program is for Intel Macs only";
pub const LINUX_LOADER: &str = "ld-linux-aarch64.so.1";

pub unsafe fn code_changed(address: usize, size: usize) {
    let sizes: usize;
    asm!("mrs {}, ctr_el0", out(reg) sizes);
    let data_line = 4usize << (sizes >> 16 & 15);
    let code_line = 4usize << (sizes & 15);
    let end = address + size;
    for line in (address & !(data_line - 1)..end).step_by(data_line) {
        asm!("dc cvau, {}", in(reg) line);
    }
    asm!("dsb ish");
    for line in (address & !(code_line - 1)..end).step_by(code_line) {
        asm!("ic ivau, {}", in(reg) line);
    }
    asm!("dsb ish", "isb");
}
