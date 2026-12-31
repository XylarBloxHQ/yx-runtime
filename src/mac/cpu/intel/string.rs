pub type Words = [usize; 3];

#[inline]
pub fn is_long(words: &Words) -> bool {
    words[0] & 1 != 0
}

#[inline]
pub fn long(pointer: usize, size: usize, room: usize) -> Words {
    [room | 1, size, pointer]
}

#[inline]
pub fn pointer(words: &Words) -> usize {
    words[2]
}

#[inline]
pub fn long_room(words: &Words) -> usize {
    words[0] & !1
}

#[inline]
pub fn short_size(words: &Words) -> usize {
    (words[0] as u8 >> 1) as usize
}

#[inline]
pub fn set_short_size(words: &mut Words, size: usize) {
    unsafe { *words.as_mut_ptr().cast::<u8>() = (size as u8) << 1 }
}

#[inline]
pub const fn short_start(letter_size: usize) -> usize {
    letter_size
}
