use std::ffi::{c_int, c_void};
#[path = "host/queue.rs"]
pub mod queue;

#[cfg(target_os = "freebsd")]
#[path = "host/freebsd.rs"]
mod platform;
#[cfg(target_os = "linux")]
#[path = "host/linux.rs"]
mod platform;

#[cfg(target_arch = "x86_64")]
pub use platform::set_gs;
pub use platform::{
    futex_wait, futex_wake, gettid, wait_until, wake_waiters, MAP_ANON, MAP_FIXED_NOREPLACE,
    MAP_NORESERVE,
};

extern "C" {
    pub fn mmap(a: *mut c_void, l: usize, p: c_int, f: c_int, fd: c_int, o: i64) -> *mut c_void;
    pub fn munmap(a: *mut c_void, l: usize) -> c_int;
}

pub const PROT_NONE: c_int = 0;
pub const PROT_RW: c_int = 3;
pub const PROT_EXEC: c_int = 4;
pub const PROT_RWX: c_int = PROT_RW | PROT_EXEC;
pub const MAP_FIXED: c_int = 0x10;
pub const MAP_PRIVATE_ANON: c_int = 0x02 | MAP_ANON;
pub const MAP_FAILED: *mut c_void = !0usize as *mut c_void;

pub unsafe fn map_image_at_or_anywhere(preferred: usize, length: usize) -> *mut c_void {
    if preferred != 0 {
        let address = mmap(
            preferred as *mut c_void,
            length,
            PROT_RW,
            MAP_PRIVATE_ANON | MAP_FIXED_NOREPLACE,
            -1,
            0,
        );
        // A mapping returned elsewhere is usable because the Mach-O loader can slide it.
        if address != MAP_FAILED {
            return address;
        }
    }
    mmap(
        std::ptr::null_mut(),
        length,
        PROT_RW,
        MAP_PRIVATE_ANON,
        -1,
        0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{Duration, Instant};

    #[test]
    fn image_mapping_preserves_an_occupied_address() {
        let length = 4096;
        unsafe {
            let first = map_image_at_or_anywhere(0, length).cast::<u32>();
            assert_ne!(first.cast(), MAP_FAILED);
            first.write(42);

            let image = map_image_at_or_anywhere(first as usize, length).cast::<u32>();
            assert_ne!(image.cast(), MAP_FAILED);
            assert_ne!(image, first);
            assert_eq!(image.read(), 0);
            assert_eq!(first.read(), 42);
            assert_eq!(munmap(image.cast(), length), 0);
            assert_eq!(munmap(first.cast(), length), 0);
        }
    }

    #[test]
    fn wait_word_handles_value_changes_and_timeouts() {
        let word = AtomicU32::new(0);
        let address = word.as_ptr() as usize;
        unsafe {
            assert!(futex_wait(address, 1, 20));
            let start = Instant::now();
            assert!(!futex_wait(address, 0, 20));
            assert!(start.elapsed() >= Duration::from_millis(15));
        }

        let ready = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            let worker = scope.spawn(|| {
                ready.wait();
                while word.load(Ordering::Acquire) == 0 {
                    assert!(unsafe { futex_wait(address, 0, 1000) }, "wake timed out");
                }
            });
            ready.wait();
            std::thread::sleep(Duration::from_millis(20));
            word.store(1, Ordering::Release);
            unsafe { futex_wake(address, 1) };
            worker.join().unwrap();
        });
    }

    #[test]
    fn host_threads_have_distinct_ids() {
        let parent = gettid();
        let child = std::thread::spawn(gettid).join().unwrap();
        assert_ne!(parent, 0);
        assert_ne!(child, 0);
        assert_ne!(parent, child);
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn guest_thread_block_can_be_read_via_gs() {
        std::thread::spawn(|| {
            let block = 42usize;
            let read: usize;
            unsafe {
                set_gs(&raw const block as usize);
                std::arch::asm!("mov {}, gs:[0]", out(reg) read, options(readonly, nostack));
                set_gs(0);
            }
            assert_eq!(read, block);
        })
        .join()
        .unwrap();
    }
}
