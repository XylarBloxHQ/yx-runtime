pub type Long = f64;
pub type Stored = f64;
pub type Bytes = f64;

pub fn as_f64(long: Long) -> f64 {
    long
}

pub unsafe fn next_as_f64(at: usize) -> f64 {
    *(at as *const f64)
}

pub unsafe fn print(long: Long, flags: &[u8], precision: i32, letter: u8) -> Vec<u8> {
    extern "C" {
        fn snprintf(to: *mut u8, room: usize, format: *const u8, ...) -> i32;
    }
    let format = [b"%", flags, b".*", &[letter, 0]].concat();
    let mut text = vec![0u8; 64];
    loop {
        let size = snprintf(
            text.as_mut_ptr(),
            text.len(),
            format.as_ptr(),
            precision,
            long,
        ) as usize;
        if size < text.len() {
            text.truncate(size);
            return text;
        }
        text.resize(size + 1, 0);
    }
}

pub unsafe fn scan(text: *const u8, end: &mut usize) -> Bytes {
    extern "C" {
        fn strtod(text: *const u8, end: *mut usize) -> f64;
    }
    strtod(text, end)
}
