pub const SIGNALS: [i32; 32] = [
    0, 1, 2, 3, 4, 5, 6, 16, 8, 9, 7, 11, 31, 13, 14, 15, 23, 19, 20, 18, 17, 21, 22, 29, 24, 25,
    26, 27, 28, 30, 10, 12,
];

pub const BUS: i32 = 7;
pub const BAD_ADDRESS: i32 = 11;
pub const CHILD: i32 = 17;

pub const WITH_FACTS: i32 = 4;
pub const ON_OWN_STACK: i32 = 0x0800_0000;
pub const GO_ON: i32 = 0x1000_0000;
pub const MAY_NEST: i32 = 0x4000_0000;
pub const KERNELS_OWN_FLAGS: i32 = 0x0400_0000;

pub const SIGNAL_FLAGS: &[(i32, i32)] = &[
    (1, ON_OWN_STACK),
    (2, GO_ON),
    (8, 1),
    (0x10, MAY_NEST),
    (0x20, 2),
];

pub const FIRST_WAY_TO_BLOCK: i32 = 0;

pub const NO_STACK: i32 = 2;
pub const GOES_ON: i32 = 0xffff;

pub type SignalSet = [u64; 16];

pub fn signal_set(bits: u64) -> SignalSet {
    let mut set = [0; 16];
    set[0] = bits;
    set
}

const FACTS: usize = 16;

pub unsafe fn sender_of(info: usize) -> i32 {
    crate::util::read_at(info + FACTS)
}

pub unsafe fn address_of(info: usize) -> usize {
    crate::util::read_at(info + FACTS)
}

pub unsafe fn sender_and_user_of(info: usize) -> [i32; 2] {
    crate::util::read_at(info + FACTS)
}

pub unsafe fn status_of(info: usize) -> i32 {
    crate::util::read_at(info + FACTS + 8)
}

pub unsafe fn value_of(info: usize) -> u64 {
    crate::util::read_at(info + FACTS + 8)
}

pub fn reason(signal: i32, code: i32) -> i32 {
    const NUMBERS: i32 = 8;
    if signal == NUMBERS {
        [0, 7, 8, 1, 2, 3, 4, 5, 6][code.clamp(0, 8) as usize]
    } else {
        code
    }
}

pub fn was_sent(code: i32) -> bool {
    code <= 0
}

pub unsafe fn stack_in(context: usize) -> [u64; 2] {
    [
        crate::util::read_at(context + 16),
        crate::util::read_at(context + 32),
    ]
}
