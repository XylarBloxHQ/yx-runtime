use crate::util::*;

const REGISTERS: usize = 40;
const NAMES: [&str; 16] = [
    "r8", "r9", "r10", "r11", "r12", "r13", "r14", "r15", "rdi", "rsi", "rbp", "rbx", "rdx", "rax",
    "rcx", "rsp",
];

unsafe fn register(context: usize, place: usize) -> usize {
    read_at(context + REGISTERS + place * 8)
}

pub unsafe fn registers(context: usize) -> Vec<(String, usize)> {
    let named = NAMES.iter().enumerate();
    named
        .map(|(place, name)| (name.to_string(), register(context, place)))
        .collect()
}

pub unsafe fn program_counter(context: usize) -> usize {
    register(context, 16)
}

pub unsafe fn stack_pointer(context: usize) -> usize {
    register(context, 15)
}

pub unsafe fn object_and_message(context: usize) -> (usize, usize) {
    (register(context, 8), register(context, 9))
}

pub const LONGEST_CALL: usize = 7;

pub unsafe fn follows_a_call(address: usize) -> bool {
    read_at::<u8>(address - 5) == 0xe8
        || [2, 3, 4, 6, 7].iter().any(|size| {
            read_at::<u8>(address - size) == 0xff && read_at::<u8>(address - size + 1) >> 3 & 7 == 2
        })
}
