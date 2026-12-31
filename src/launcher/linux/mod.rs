pub mod check;
pub mod desk;
pub mod hardware;
pub mod pane;
pub mod player;
pub mod program;
pub mod report;

use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::Path;

pub use crate::mac::misc::tell;
use crate::mac::vr::openxr::Runtime;

pub const IS_INSTALLED: &str = "yx is in the menu.";
pub const WHAT_A_WINDOW_NEEDS: &str =
    "It needs a Wayland or X11 desktop. \"yx check\" in a terminal says what is missing.";

const POLLIN: i16 = 1;

#[repr(C)]
struct Watched {
    file: i32,
    wanted: i16,
    seen: i16,
}

extern "C" {
    #[cfg(target_os = "linux")]
    fn syncfs(file: i32) -> i32;
    fn poll(files: *mut Watched, count: u64, milliseconds: i32) -> i32;
}

fn wait_for<const COUNT: usize>(files: [i32; COUNT], milliseconds: i32) -> [bool; COUNT] {
    let mut watched = files.map(|file| Watched {
        file,
        wanted: POLLIN,
        seen: 0,
    });
    unsafe {
        poll(watched.as_mut_ptr(), COUNT as u64, milliseconds);
    }
    watched.map(|file| file.seen != 0)
}

pub fn vr_software() -> Option<String> {
    Runtime::find().map(|runtime| runtime.name)
}

pub fn explain(_error: &std::io::Error) -> Option<String> {
    None
}

pub fn write_to_the_disk(folder: &Path) {
    if let Ok(folder) = File::open(folder) {
        unsafe {
            #[cfg(target_os = "linux")]
            syncfs(folder.as_raw_fd());
            #[cfg(target_os = "freebsd")]
            libc::fsync(folder.as_raw_fd());
        }
    }
}
