use super::signals::{PROGRAM_COUNTER, REGISTERS, STACK_POINTER};
use crate::util::*;

pub unsafe fn registers(context: usize) -> Vec<(String, usize)> {
    let general = (0..31).map(|place| {
        (
            format!("x{place}"),
            read_at::<usize>(context + REGISTERS + place * 8),
        )
    });
    general
        .chain([("sp".to_string(), stack_pointer(context))])
        .collect()
}

pub unsafe fn program_counter(context: usize) -> usize {
    read_at(context + PROGRAM_COUNTER)
}

pub unsafe fn stack_pointer(context: usize) -> usize {
    read_at(context + STACK_POINTER)
}

pub unsafe fn object_and_message(context: usize) -> (usize, usize) {
    (
        read_at(context + REGISTERS),
        read_at(context + REGISTERS + 8),
    )
}

pub const LONGEST_CALL: usize = 4;

pub unsafe fn follows_a_call(address: usize) -> bool {
    if address & 3 != 0 {
        return false;
    }
    let before: u32 = read_at(address - 4);
    let direct = before & 0xfc00_0000 == 0x9400_0000;
    let through_a_register = before & 0xffff_fc1f == 0xd63f_0000;
    direct || through_a_register
}
