use std::fs;

use crate::files;

const ALLOWED: isize = 3;
const REFUSED: isize = 2;

pub fn permission() -> isize {
    if !crate::mac::audio::microphone_allowed() {
        return REFUSED;
    }
    let wished = std::env::var("YX_MICROPHONE").ok();
    let wished = wished.filter(|word| word == "yes" || word == "no");
    let word = wished.or_else(|| fs::read_to_string(files::microphone_answer()).ok());
    match word.as_deref().map(str::trim) {
        Some("yes") => ALLOWED,
        _ => REFUSED,
    }
}

pub fn is_allowed() -> bool {
    permission() == ALLOWED
}

pub fn is_open() -> bool {
    false
}

pub unsafe fn ask(then: impl FnOnce(bool) + Send + 'static) {
    then(is_allowed());
}
