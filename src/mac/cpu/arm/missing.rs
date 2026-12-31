use std::sync::atomic::{AtomicU16, AtomicU32, AtomicU64, AtomicU8};

use super::signals::{vectors, PROGRAM_COUNTER, REGISTERS};
use crate::order::*;
use crate::util::*;

pub unsafe fn compute(context: usize) -> bool {
    let Some(vectors) = vectors(context) else {
        return false;
    };
    let first: usize = read_at(context + PROGRAM_COUNTER);
    let mut at = first;
    while at & 3 == 0 && compute_one(read_at(at), context, vectors) {
        at += 4;
    }
    write_at(context + PROGRAM_COUNTER, at);
    at != first
}

unsafe fn compute_one(instruction: u32, context: usize, vectors: usize) -> bool {
    in_order(instruction, context)
        || mix(instruction, vectors)
        || turn_and_add(instruction, vectors)
}

unsafe fn in_order(instruction: u32, context: usize) -> bool {
    const ZERO: u32 = 31;
    if instruction & 0x3f20_0c00 != 0x1900_0000 {
        return false;
    }
    let register = |number: u32| context + REGISTERS + number as usize * 8;
    let offset = ((instruction << 11) as i32 >> 23) as isize;
    let address = read_at::<usize>(register(instruction >> 5 & 31)).wrapping_add_signed(offset);
    let (target, size, kind) = (instruction & 31, instruction >> 30, instruction >> 22 & 3);
    if kind == 0 {
        let value = if target == ZERO {
            0
        } else {
            read_at::<u64>(register(target))
        };
        match size {
            0 => (*(address as *const AtomicU8)).store(value as u8, Release),
            1 => (*(address as *const AtomicU16)).store(value as u16, Release),
            2 => (*(address as *const AtomicU32)).store(value as u32, Release),
            _ => (*(address as *const AtomicU64)).store(value, Release),
        }
        return true;
    }
    let value = match size {
        0 => (*(address as *const AtomicU8)).load(Acquire) as u64,
        1 => (*(address as *const AtomicU16)).load(Acquire) as u64,
        2 => (*(address as *const AtomicU32)).load(Acquire) as u64,
        _ => (*(address as *const AtomicU64)).load(Acquire),
    };
    let empty = 64 - (8 << size);
    let signed = (value << empty) as i64 >> empty;
    let value = match kind {
        1 => value,
        2 => signed as u64,
        _ => signed as u32 as u64,
    };
    if target != ZERO {
        write_at(register(target), value);
    }
    true
}

fn vector(instruction: u32, vectors: usize, shift: u32) -> usize {
    vectors + (instruction >> shift & 31) as usize * 16
}

unsafe fn mix(instruction: u32, vectors: usize) -> bool {
    let place = |shift| vector(instruction, vectors, shift);
    let (first, second, third): ([u64; 2], [u64; 2], [u64; 2]) =
        (read_at(place(5)), read_at(place(16)), read_at(place(10)));
    let turn = instruction >> 10 & 63;
    let result = |half: usize| {
        let (first, second, third) = (first[half], second[half], third[half]);
        match instruction >> 21 {
            0b110_0111_0000 if instruction & 0x8000 == 0 => Some(first ^ second ^ third),
            0b110_0111_0001 if instruction & 0x8000 == 0 => Some(first ^ (second & !third)),
            0b110_0111_0011 if turn == 0b10_0011 => Some(first ^ second.rotate_left(1)),
            0b110_0111_0100 => Some((first ^ second).rotate_right(turn)),
            _ => None,
        }
    };
    let (Some(low), Some(high)) = (result(0), result(1)) else {
        return false;
    };
    write_at(place(0), [low, high]);
    true
}

unsafe fn turn_and_add(instruction: u32, vectors: usize) -> bool {
    if instruction & 0xbf20_ec00 != 0x2e00_e400 {
        return false;
    }
    let place = |shift| vector(instruction, vectors, shift);
    let sign = if instruction & 0x1000 == 0 { 1.0 } else { -1.0 };
    let whole = instruction & 0x4000_0000 != 0;
    match instruction >> 22 & 3 {
        2 => {
            let (first, second): ([f32; 4], [f32; 4]) = (read_at(place(5)), read_at(place(16)));
            let mut result = [0f32; 4];
            for pair in 0..if whole { 2 } else { 1 } {
                let (real, other) = (pair * 2, pair * 2 + 1);
                result[real] = first[real] - sign * second[other];
                result[other] = first[other] + sign * second[real];
            }
            write_at(place(0), result);
            true
        }
        3 if whole => {
            let (first, second): ([f64; 2], [f64; 2]) = (read_at(place(5)), read_at(place(16)));
            let sign = sign as f64;
            write_at(
                place(0),
                [first[0] - sign * second[1], first[1] + sign * second[0]],
            );
            true
        }
        _ => false,
    }
}
