pub use std::sync::atomic::Ordering::{AcqRel, Acquire, Release, SeqCst};

#[cfg(target_arch = "x86_64")]
pub use std::sync::atomic::Ordering::Relaxed;
#[cfg(not(target_arch = "x86_64"))]
pub use std::sync::atomic::Ordering::SeqCst as Relaxed;
