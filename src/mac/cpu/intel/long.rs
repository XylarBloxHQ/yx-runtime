use std::arch::asm;

#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct Long(pub [u64; 4]);

pub type Stored = u128;
pub type Bytes = [u8; 10];

pub fn as_f64(long: Long) -> f64 {
    parts_as_f64(long.0[0], long.0[1] as u16)
}

pub unsafe fn next_as_f64(at: usize) -> f64 {
    let at = at as *const u64;
    parts_as_f64(*at, *at.add(1) as u16)
}

fn parts_as_f64(fraction: u64, sign_and_exponent: u16) -> f64 {
    const BIAS: i32 = 16383 + 63;
    let exponent = (sign_and_exponent & 0x7fff) as i32;
    let sign = if sign_and_exponent >> 15 != 0 {
        -1.0
    } else {
        1.0
    };
    if exponent == 0x7fff {
        return if fraction << 1 == 0 {
            sign * f64::INFINITY
        } else {
            f64::NAN
        };
    }
    if fraction == 0 {
        return sign * 0.0;
    }
    let value = fraction as f64;
    let power = exponent - BIAS;
    sign * if power < -1000 {
        value * 2f64.powi(-1000) * 2f64.powi((power + 1000).max(-1000))
    } else {
        value * 2f64.powi(power.min(1023))
    }
}

pub unsafe fn print(long: Long, flags: &[u8], precision: i32, letter: u8) -> Vec<u8> {
    extern "C" {
        fn snprintf(to: *mut u8, room: usize, format: *const u8, ...) -> i32;
    }
    let format = [b"%", flags, b".*L", &[letter, 0]].concat();
    let mut text = vec![0u8; 64];
    loop {
        let size = snprintf(
            text.as_mut_ptr(),
            text.len(),
            format.as_ptr(),
            precision,
            0usize,
            0usize,
            long.0[0],
            long.0[1],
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
        fn strtold();
    }
    let mut bytes = [0u8; 10];
    asm!(
        "call {f}",
        "fstp tbyte ptr [r12]",
        f = in(reg) strtold as *const () as usize,
        in("r12") bytes.as_mut_ptr(),
        in("rdi") text,
        in("rsi") end,
        clobber_abi("C")
    );
    bytes
}
