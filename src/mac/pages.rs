use super::{boost, ext};

const LARGE_PAGE: usize = 2 << 20;
const MADV_HUGEPAGE: i32 = 14;
const MADV_COLLAPSE: i32 = 25;

#[cfg(target_os = "linux")]
pub fn large_for_code(address: usize, size: usize) {
    if size < 2 * LARGE_PAGE || !boost::wanted() {
        return;
    }
    let ask = move || unsafe {
        ext::madvise(address, size, MADV_HUGEPAGE);
        ext::madvise(address, size, MADV_COLLAPSE);
    };
    std::thread::Builder::new()
        .name("large pages".into())
        .spawn(ask)
        .ok();
}

#[cfg(target_os = "linux")]
pub fn large_for_memory(address: usize, size: usize) {
    if size >= LARGE_PAGE && boost::wanted() {
        unsafe {
            ext::madvise(address, size, MADV_HUGEPAGE);
        }
    }
}

#[cfg(target_os = "freebsd")]
pub fn large_for_code(_address: usize, _size: usize) {}

#[cfg(target_os = "freebsd")]
pub fn large_for_memory(_address: usize, _size: usize) {}
