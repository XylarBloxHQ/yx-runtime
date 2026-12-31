use std::fmt::Write;

use super::text::digits;

pub const BOOLALPHA: u32 = 1;
pub const DEC: u32 = 2;
pub const FIXED: u32 = 4;
pub const HEX: u32 = 8;
pub const INTERNAL: u32 = 0x10;
pub const LEFT: u32 = 0x20;
pub const OCT: u32 = 0x40;
pub const RIGHT: u32 = 0x80;
pub const SCIENTIFIC: u32 = 0x100;
pub const SHOWBASE: u32 = 0x200;
pub const SHOWPOINT: u32 = 0x400;
pub const SHOWPOS: u32 = 0x800;
pub const SKIPWS: u32 = 0x1000;
pub const UNITBUF: u32 = 0x2000;
pub const UPPERCASE: u32 = 0x4000;

pub struct Out {
    small: [u8; 400],
    length: usize,
    large: Vec<u8>,
}

impl Out {
    pub fn new() -> Self {
        Out {
            small: [0; 400],
            length: 0,
            large: vec![],
        }
    }

    #[inline]
    pub fn add(&mut self, bytes: &[u8]) {
        if self.large.is_empty() && self.length + bytes.len() <= 400 {
            self.small[self.length..self.length + bytes.len()].copy_from_slice(bytes);
            self.length += bytes.len();
        } else {
            if self.large.is_empty() {
                self.large.extend(&self.small[..self.length]);
            }
            self.large.extend(bytes);
        }
    }

    pub fn get(&self) -> &[u8] {
        if self.large.is_empty() {
            &self.small[..self.length]
        } else {
            &self.large
        }
    }

    pub fn upper(&mut self) {
        if self.large.is_empty() {
            self.small[..self.length].make_ascii_uppercase()
        } else {
            self.large.make_ascii_uppercase()
        }
    }
}

impl Write for Out {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.add(s.as_bytes());
        Ok(())
    }
}

pub fn int(out: &mut Out, value: u64, neg: bool, signed: bool, fl: u32) -> usize {
    match fl & (DEC | OCT | HEX) {
        HEX => {
            if fl & SHOWBASE != 0 && value != 0 {
                out.add(b"0x");
            }
            let k = out.get().len();
            let _ = write!(out, "{value:x}");
            if fl & UPPERCASE != 0 {
                out.upper();
            }
            k
        }
        OCT => {
            if fl & SHOWBASE != 0 && value != 0 {
                out.add(b"0");
            }
            let _ = write!(out, "{value:o}");
            0
        }
        _ => {
            let mut b = [0; 24];
            let i = digits(&mut b, value, neg);
            let plus = signed && !neg && fl & SHOWPOS != 0;
            if plus {
                out.add(b"+");
            }
            out.add(&b[i..]);
            (neg || plus) as usize
        }
    }
}

pub fn float(out: &mut Out, value: f64, fl: u32, prec: i64) -> usize {
    let neg = value.is_sign_negative() && !value.is_nan();
    let a = value.abs();
    if neg {
        out.add(b"-");
    } else if fl & SHOWPOS != 0 {
        out.add(b"+");
    }
    let mut k = (neg || fl & SHOWPOS != 0) as usize;
    let p = if prec < 0 {
        6
    } else {
        prec.min(60000) as usize
    };
    if !value.is_finite() {
        out.add(if value.is_nan() { b"nan" } else { b"inf" });
    } else {
        match fl & (FIXED | SCIENTIFIC) {
            FIXED => {
                let _ = write!(out, "{a:.p$}");
                if p == 0 && fl & SHOWPOINT != 0 {
                    out.add(b".");
                }
            }
            SCIENTIFIC => {
                let mut t = Out::new();
                let _ = write!(t, "{a:.p$e}");
                let bytes = t.get();
                let end = bytes.iter().rposition(|c| *c == b'e').unwrap();
                out.add(&bytes[..end]);
                if p == 0 && fl & SHOWPOINT != 0 {
                    out.add(b".");
                }
                exponent(out, b'e', power(&bytes[end + 1..]), 2);
            }
            0 => {
                let p = p.max(1);
                let mut t = Out::new();
                let _ = write!(t, "{a:.*e}", p - 1);
                let bytes = t.get();
                let end = bytes.iter().rposition(|c| *c == b'e').unwrap();
                let x = power(&bytes[end + 1..]);
                let keep = fl & SHOWPOINT != 0;
                let mut data: Vec<u8> = vec![];
                let mut s = [0u8; 24];
                let all = if end <= 25 {
                    let mut n = 0;
                    for letter in &bytes[..end] {
                        if *letter != b'.' {
                            s[n] = *letter;
                            n += 1;
                        }
                    }
                    &s[..n]
                } else {
                    data.extend(bytes[..end].iter().filter(|c| **c != b'.'));
                    &data[..]
                };
                let all = if keep {
                    all
                } else {
                    &all[..all.iter().rposition(|c| *c != b'0').map_or(1, |i| i + 1)]
                };
                if x < -4 || x >= p as i32 {
                    out.add(&all[..1]);
                    if all.len() > 1 || keep {
                        out.add(b".");
                    }
                    out.add(&all[1..]);
                    exponent(out, b'e', x, 2);
                } else if x < 0 {
                    out.add(b"0.");
                    out.add(&b"000"[..(-x - 1) as usize]);
                    out.add(all);
                } else {
                    let w = x as usize + 1;
                    if all.len() <= w {
                        out.add(all);
                        for _ in all.len()..w {
                            out.add(b"0");
                        }
                        if keep {
                            out.add(b".");
                        }
                    } else {
                        out.add(&all[..w]);
                        out.add(b".");
                        out.add(&all[w..]);
                    }
                }
            }
            _ => {
                let b = a.to_bits();
                let (error, m) = ((b >> 52) as i32, b & ((1 << 52) - 1));
                out.add(b"0x");
                k += 2;
                let (lead, e, m) = if error == 0 && m == 0 {
                    (0, 0, 0)
                } else if error == 0 {
                    let s = m.leading_zeros() - 11;
                    (1, -1022 - s as i32, m << s & ((1 << 52) - 1))
                } else {
                    (1, error - 1023, m)
                };
                let _ = write!(out, "{lead}");
                if m != 0 || fl & SHOWPOINT != 0 {
                    out.add(b".");
                }
                if m != 0 {
                    let mut b = Out::new();
                    let _ = write!(b, "{m:013x}");
                    let b = b.get();
                    out.add(&b[..b.iter().rposition(|c| *c != b'0').unwrap() + 1]);
                }
                exponent(out, b'p', e, 1);
            }
        }
    }
    if fl & UPPERCASE != 0 {
        out.upper();
    }
    k
}

fn power(s: &[u8]) -> i32 {
    std::str::from_utf8(s).unwrap().parse().unwrap()
}

fn exponent(out: &mut Out, letter: u8, e: i32, least: usize) {
    let _ = write!(
        out,
        "{}{}{:0least$}",
        letter as char,
        if e < 0 { '-' } else { '+' },
        e.unsigned_abs()
    );
}

#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct Long(pub [u64; 4]);

pub fn from_long(m: u64, se: u16) -> f64 {
    let error = (se & 0x7fff) as i32;
    let s = if se >> 15 != 0 { -1.0 } else { 1.0 };
    if error == 0x7fff {
        return if m << 1 == 0 {
            s * f64::INFINITY
        } else {
            f64::NAN
        };
    }
    if m == 0 {
        return s * 0.0;
    }
    let value = m as f64;
    let k = error - 16383 - 63;
    s * if k < -1000 {
        value * 2f64.powi(-1000) * 2f64.powi((k + 1000).max(-1000))
    } else {
        value * 2f64.powi(k.min(1023))
    }
}
