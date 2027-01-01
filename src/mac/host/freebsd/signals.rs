pub const SIGNALS: [i32; 32] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
    26, 27, 28, 29, 30, 31,
];

pub const BUS: i32 = 10;
pub const BAD_ADDRESS: i32 = 11;
pub const CHILD: i32 = 20;

pub const WITH_FACTS: i32 = 0x40;
pub const ON_OWN_STACK: i32 = 1;
pub const GO_ON: i32 = 2;
pub const MAY_NEST: i32 = 0x10;
pub const KERNELS_OWN_FLAGS: i32 = 0;

pub const SIGNAL_FLAGS: &[(i32, i32)] = &[
    (1, ON_OWN_STACK),
    (2, GO_ON),
    (8, 8),
    (0x10, MAY_NEST),
    (0x20, 0x20),
];

pub const FIRST_WAY_TO_BLOCK: i32 = 1;

pub const NO_STACK: i32 = 4;
pub const GOES_ON: i32 = 19;

pub type SignalSet = [u64; 2];

pub fn signal_set(bits: u64) -> SignalSet {
    [bits, 0]
}

pub unsafe fn sender_of(info: usize) -> i32 {
    crate::util::read_at(info + 12)
}

pub unsafe fn address_of(info: usize) -> usize {
    crate::util::read_at(info + 24)
}

pub unsafe fn sender_and_user_of(info: usize) -> [i32; 2] {
    crate::util::read_at(info + 12)
}

pub unsafe fn status_of(info: usize) -> i32 {
    crate::util::read_at(info + 20)
}

pub unsafe fn value_of(info: usize) -> u64 {
    crate::util::read_at(info + 32)
}

pub fn reason(signal: i32, code: i32) -> i32 {
    const NUMBERS: i32 = 8;
    if signal == NUMBERS {
        [0, 8, 7, 1, 2, 3, 4, 5, 6][code.clamp(0, 8) as usize]
    } else {
        code
    }
}

pub fn was_sent(code: i32) -> bool {
    const BY_THE_KERNEL: i32 = 0x10006;
    code == 0 || code > 0x10000 && code != BY_THE_KERNEL
}

pub unsafe fn stack_in(context: usize) -> [u64; 2] {
    crate::util::read_at(context + 824)
}
