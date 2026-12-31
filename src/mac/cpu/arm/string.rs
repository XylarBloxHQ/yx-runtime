pub type Words = [usize; 3];

const LONG: usize = 1 << 63;
const SIZE_BYTE: usize = 23;

#[inline]
pub fn is_long(words: &Words) -> bool {
    words[2] & LONG != 0
}

#[inline]
pub fn long(pointer: usize, size: usize, room: usize) -> Words {
    [pointer, size, room | LONG]
}

#[inline]
pub fn pointer(words: &Words) -> usize {
    words[0]
}

#[inline]
pub fn long_room(words: &Words) -> usize {
    words[2] & !LONG
}

#[inline]
pub fn short_size(words: &Words) -> usize {
    unsafe { *words.as_ptr().cast::<u8>().add(SIZE_BYTE) as usize }
}

#[inline]
pub fn set_short_size(words: &mut Words, size: usize) {
    unsafe { *words.as_mut_ptr().cast::<u8>().add(SIZE_BYTE) = size as u8 }
}

#[inline]
pub const fn short_start(_letter_size: usize) -> usize {
    0
}
