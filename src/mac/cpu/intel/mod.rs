pub mod arguments;
pub mod block;
pub mod called;
pub mod caller;
pub mod clock;
pub mod crash;
pub mod facts;
#[cfg(target_os = "freebsd")]
pub mod freebsd;
pub mod jump;
pub mod leave;
#[cfg(target_os = "linux")]
pub mod linux;
pub mod long;
pub mod message;
pub mod names;
pub mod signals;
pub mod string;
pub mod stubs;
pub mod trace;
mod tries;
pub mod unwind;

#[cfg(target_os = "freebsd")]
use freebsd as context;
#[cfg(target_os = "linux")]
use linux as context;

pub const NAME: &str = "x86_64";
pub const MAC_PROCESSOR: usize = 0x0100_0007;
pub const NOT_FOR_US: &str = "this Mac program is for Apple chips only";
pub const LINUX_LOADER: &str = "ld-linux-x86-64.so.2";

pub unsafe fn code_changed(_address: usize, _size: usize) {}
