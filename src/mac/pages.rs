use super::{boost, host};

const LARGE_PAGE: usize = 2 << 20;

pub fn large_for_code(address: usize, size: usize) {
    if size < 2 * LARGE_PAGE || !boost::large_pages() {
        return;
    }
    let ask = move || {
        host::allow_large_pages(address, size);
        host::make_large_pages(address, size);
    };
    std::thread::Builder::new()
        .name("large pages".into())
        .spawn(ask)
        .ok();
}

pub fn large_for_memory(address: usize, size: usize) {
    if size >= LARGE_PAGE && boost::large_pages() {
        host::allow_large_pages(address, size);
    }
}
