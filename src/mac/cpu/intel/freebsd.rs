use crate::util::*;

const MACHINE: usize = 16;

pub const MASK: usize = 0;
pub const REGISTERS: [usize; 18] = [
    MACHINE + 56,
    MACHINE + 64,
    MACHINE + 32,
    MACHINE + 24,
    MACHINE + 8,
    MACHINE + 16,
    MACHINE + 72,
    MACHINE + 184,
    MACHINE + 40,
    MACHINE + 48,
    MACHINE + 80,
    MACHINE + 88,
    MACHINE + 96,
    MACHINE + 104,
    MACHINE + 112,
    MACHINE + 120,
    MACHINE + 160,
    MACHINE + 176,
];

const TRAPS: [(u32, u16); 16] = [
    (1, 6),
    (6, 16),
    (9, 13),
    (10, 1),
    (12, 14),
    (14, 17),
    (18, 0),
    (19, 2),
    (20, 4),
    (21, 5),
    (22, 7),
    (23, 8),
    (24, 9),
    (25, 10),
    (28, 18),
    (29, 19),
];

pub unsafe fn trap_error_and_address(context: usize) -> (u16, u32, u64) {
    let trap: u32 = read_at(context + MACHINE + 128);
    let known = TRAPS.iter().find(|pair| pair.0 == trap);
    (
        known.map_or(trap as u16, |pair| pair.1),
        read_at(context + MACHINE + 152),
        read_at(context + MACHINE + 136),
    )
}

pub unsafe fn floats(context: usize) -> usize {
    const HAS_FLOATS: u64 = 0x20001;
    let owned: u64 = read_at(context + MACHINE + 216);
    if owned >= HAS_FLOATS {
        context + MACHINE + 224
    } else {
        0
    }
}
