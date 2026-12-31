use std::f64::consts::PI;
use std::sync::Once;

use super::hal::{four_letters, Asbd};
use super::stream::{Buf, Kind, List};
use crate::util::*;

const FORMAT: i32 = four_letters("fmt?") as i32;
const NO_PROPERTY: i32 = four_letters("prop") as i32;
const BAD_SIZE: i32 = four_letters("!siz") as i32;

const SIDE: usize = 16;
const STEPS: usize = 512;

pub struct Conv {
    from: Asbd,
    to: Asbd,
    from_kind: Kind,
    to_kind: Kind,
    map: Vec<i32>,
    queue: Vec<f64>,
    at: usize,
    frac: u64,
    table: Vec<f64>,
    side: usize,
    ended: bool,
}

unsafe fn get(kind: Kind, p: usize) -> f64 {
    match kind {
        Kind::U8 => (read_at::<u8>(p) as f64 - 128.0) / 128.0,
        Kind::S16 => read_at::<i16>(p) as f64 / 32768.0,
        Kind::S24 => {
            (((read_at::<u16>(p) as i32) | (read_at::<i8>(p + 2) as i32) << 16) as f64) / 8388608.0
        }
        Kind::S32 => read_at::<i32>(p) as f64 / 2147483648.0,
        Kind::F32 => read_at::<f32>(p) as f64,
        Kind::F64 => read_at(p),
    }
}

unsafe fn put(kind: Kind, p: usize, value: f64) {
    match kind {
        Kind::U8 => write_at(p, (value * 128.0 + 128.0).round() as u8),
        Kind::S16 => write_at(p, (value * 32768.0).round() as i16),
        Kind::S24 => {
            let v = (value * 8388608.0).round().clamp(-8388608.0, 8388607.0) as i32;
            write_at(p, v as u16);
            write_at(p + 2, (v >> 16) as u8);
        }
        Kind::S32 => write_at(p, (value * 2147483648.0).round() as i32),
        Kind::F32 => write_at(p, value as f32),
        Kind::F64 => write_at(p, value),
    }
}

fn place(list: &List, asbd: &Asbd, kind: Kind, c: usize) -> (usize, usize) {
    if asbd.planar() {
        (list.buffers[c].data, kind.size())
    } else {
        (list.buffers[0].data + c * kind.size(), asbd.frame as usize)
    }
}

fn filter(cut: f64, side: usize) -> Vec<f64> {
    let bessel = |x: f64| {
        let (mut s, mut time) = (1.0, 1.0);
        for i in 1..30 {
            time *= (x / 2.0 / i as f64).powi(2);
            s += time;
        }
        s
    };
    let beta = 9.0;
    (0..=STEPS)
        .flat_map(|p| {
            let mut r: Vec<f64> = (0..2 * side)
                .map(|i| {
                    let x = i as f64 - (side - 1) as f64 - p as f64 / STEPS as f64;
                    let w = (1.0 - (x / side as f64).powi(2)).max(0.0).sqrt();
                    (if x == 0.0 {
                        cut
                    } else {
                        (PI * x * cut).sin() / (PI * x)
                    }) * bessel(beta * w)
                        / bessel(beta)
                })
                .collect();
            let s: f64 = r.iter().sum();
            for v in &mut r {
                *v /= s;
            }
            r
        })
        .collect()
}

impl Conv {
    fn new(from: Asbd, to: Asbd) -> Option<Conv> {
        let (kind, ko) = (from.kind()?, to.kind()?);
        if !(1.0..1e6).contains(&from.rate) || !(1.0..1e6).contains(&to.rate) {
            return None;
        }
        let map = (0..to.channels as i32)
            .map(|c| {
                if from.channels == 1 && c < 2 {
                    0
                } else if c < from.channels as i32 {
                    c
                } else {
                    -1
                }
            })
            .collect();

        let down = (to.rate / from.rate).clamp(0.125, 1.0);
        let side = (SIDE as f64 / down).ceil() as usize;
        let table = if from.rate == to.rate {
            vec![]
        } else {
            filter(down * 0.94, side)
        };
        let mut converter = Conv {
            from,
            to,
            from_kind: kind,
            to_kind: ko,
            map,
            queue: vec![],
            at: 0,
            frac: 0,
            table,
            side,
            ended: false,
        };
        converter.reset();
        Some(converter)
    }

    fn reset(&mut self) {
        self.at = 0;
        self.frac = 0;
        self.ended = false;
        self.queue.clear();
        if !self.table.is_empty() {
            self.queue
                .resize((self.side - 1) * self.to.channels as usize, 0.0);
        }
    }

    fn have(&self) -> usize {
        self.queue.len() / self.to.channels as usize - self.at
    }

    fn ready(&self) -> usize {
        let h = self.have();
        if self.table.is_empty() {
            return h;
        }
        let w = 2 * self.side;
        if h < w {
            return 0;
        }
        let (a, b) = (self.from.rate as u64, self.to.rate as u64);
        (((h - w + 1) as u64 * b - self.frac).div_ceil(a)) as usize
    }

    unsafe fn emit(&mut self, out: &List, done: usize, count: usize) {
        let channels = self.to.channels as usize;
        let w = 2 * self.side;
        let (a, b) = (self.from.rate as u64, self.to.rate as u64);
        for c in 0..channels {
            let (p, step) = place(out, &self.to, self.to_kind, c);
            if p == 0 {
                continue;
            }
            let p = p + done * step;
            if self.table.is_empty() {
                for i in 0..count {
                    put(
                        self.to_kind,
                        p + i * step,
                        self.queue[(self.at + i) * channels + c],
                    );
                }
                continue;
            }
            let (mut at, mut frac) = (self.at, self.frac);
            for i in 0..count {
                let x = frac as f64 / b as f64 * STEPS as f64;
                let (s, time) = (x as usize, x.fract());
                let (f, g) = (&self.table[s * w..][..w], &self.table[(s + 1) * w..][..w]);
                let value: f64 = self.queue[at * channels..(at + w) * channels]
                    .chunks_exact(channels)
                    .zip(f.iter().zip(g))
                    .map(|(q, (f, g))| q[c] * (f + (g - f) * time))
                    .sum();
                put(self.to_kind, p + i * step, value);
                frac += a;
                at += (frac / b) as usize;
                frac %= b;
            }
        }
        if self.table.is_empty() {
            self.at += count;
        } else {
            let t = self.frac + a * count as u64;
            self.at += (t / b) as usize;
            self.frac = t % b;
        }
        if self.at > 4096 || self.have() == 0 {
            self.queue.drain(..self.at * channels);
            self.at = 0;
        }
    }
}

type Feed = unsafe extern "C" fn(*mut Conv, *mut u32, *mut List, *mut usize, usize) -> i32;

fn unsupported(asbd: &Asbd) {
    static O: Once = Once::new();
    O.call_once(|| {
        eprintln!(
            "yx: AudioConverter: format '{}' is not supported",
            String::from_utf8_lossy(&asbd.id.to_be_bytes())
        )
    });
}

crate::apis_c! {
    fn AudioConverterNew(from: *const Asbd, to: *const Asbd, out: *mut *mut Conv) -> i32 {
        *out = std::ptr::null_mut();
        match Conv::new(*from, *to) {
            Some(converter) => {
                *out = Box::into_raw(Box::new(converter));
                0
            }
            None => {
                unsupported(if (*from).kind().is_none() {
                    &*from
                } else {
                    &*to
                });
                FORMAT
            }
        }
    }

    fn AudioConverterNewSpecific(
        from: *const Asbd,
        to: *const Asbd,
        n: u32,
        classes: usize,
        out: *mut *mut Conv,
    ) -> i32 {
        AudioConverterNew(from, to, out)
    }

    fn AudioConverterDispose(c: *mut Conv) -> i32 {
        if c.is_null() {
            return -50;
        }
        drop(Box::from_raw(c));
        0
    }

    fn AudioConverterReset(c: *mut Conv) -> i32 {
        if c.is_null() {
            return -50;
        }
        (*c).reset();
        0
    }

    fn AudioConverterFillComplexBuffer(
        c: *mut Conv,
        feed: usize,
        ctx: usize,
        n: *mut u32,
        out: *mut List,
        desc: usize,
    ) -> i32 {
        if c.is_null() || out.is_null() || feed == 0 {
            return -50;
        }
        let feed = std::mem::transmute::<usize, Feed>(feed);
        let me = &mut *c;
        let mut list = List {
            count: (*(out as *const u32)).min(32),
            pad: 0,
            buffers: [Buf::default(); 32],
        };
        for i in 0..list.count as usize {
            list.buffers[i] = read_at(out as usize + 8 + i * 16);
        }
        let bufs = if me.to.planar() { me.to.channels } else { 1 };
        if list.count < bufs {
            return -50;
        }
        let want = (*n as usize).min(
            (0..bufs as usize)
                .map(|i| list.buffers[i].size / me.to.frame)
                .min()
                .unwrap_or(0) as usize,
        );
        let channels = me.to.channels as usize;
        let (mut done, mut err, mut over) = (0, 0, false);
        while done < want {
            let ready = me.ready().min(want - done);
            if ready > 0 {
                me.emit(&list, done, ready);
                done += ready;
                continue;
            }
            if over {
                break;
            }
            let need = if me.table.is_empty() {
                want
            } else {
                (((want - done) as u64 * me.from.rate as u64 + me.frac).div_ceil(me.to.rate as u64)
                    as usize
                    + 2 * me.side)
                    .saturating_sub(me.have())
            };
            let mut l = List {
                count: if me.from.planar() { me.from.channels } else { 1 },
                pad: 0,
                buffers: [Buf {
                    channels: if me.from.planar() { 1 } else { me.from.channels },
                    size: 0,
                    data: 0,
                }; 32],
            };
            let asked = if me.table.is_empty() {
                need - done
            } else {
                need.max(1)
            };
            let mut got = asked as u32;
            err = feed(c, &mut got, &mut l, std::ptr::null_mut(), ctx);
            if err != 0 {
                break;
            }

            let got = (got as usize).min(
                l.buffers[..l.count as usize]
                    .iter()
                    .map(|buffer| {
                        if buffer.data == 0 {
                            0
                        } else {
                            (buffer.size / me.from.frame) as usize
                        }
                    })
                    .min()
                    .unwrap_or(0),
            );
            if got == 0 {
                if me.table.is_empty() || me.ended {
                    break;
                }
                (me.ended, over) = (true, true);
                let k = me.queue.len() + me.side * channels;
                me.queue.resize(k, 0.0);
                continue;
            }
            me.ended = false;
            let old = me.queue.len();
            me.queue.resize(old + got * channels, 0.0);
            for c in 0..channels {
                let m = me.map[c];
                if m < 0 || m >= me.from.channels as i32 {
                    continue;
                }
                let (p, step) = place(&l, &me.from, me.from_kind, m as usize);
                for i in 0..got {
                    me.queue[old + i * channels + c] = get(me.from_kind, p + i * step);
                }
            }
        }
        for i in 0..bufs as usize {
            write_at(out as usize + 8 + i * 16 + 4, done as u32 * me.to.frame);
        }
        *n = done as u32;
        err
    }

    fn AudioConverterGetPropertyInfo(c: *mut Conv, id: u32, n: *mut u32, w: *mut u8) -> i32 {
        if c.is_null() {
            return -50;
        }
        let size = if id == four_letters("chmp") {
            (*c).to.channels * 4
        } else if id == four_letters("acif") || id == four_letters("acod") {
            40
        } else if id == four_letters("prim") {
            8
        } else if value(&*c, id, 0).is_some() || id == four_letters("cibs") || id == four_letters("cobs") {
            4
        } else {
            return NO_PROPERTY;
        };
        if !n.is_null() {
            *n = size;
        }
        if !w.is_null() {
            *w = [four_letters("chmp"), four_letters("srcq"), four_letters("srca"), four_letters("prmm")].contains(&id) as u8;
        }
        0
    }

    fn AudioConverterGetProperty(c: *mut Conv, id: u32, n: *mut u32, out: usize) -> i32 {
        if c.is_null() {
            return -50;
        }
        let me = &*c;
        let mut size = 0;
        let result = AudioConverterGetPropertyInfo(c, id, &mut size, std::ptr::null_mut());
        if result != 0 {
            return result;
        }
        if *n < size {
            return BAD_SIZE;
        }
        *n = size;
        if id == four_letters("chmp") {
            std::ptr::copy_nonoverlapping(me.map.as_ptr(), out as *mut i32, me.map.len());
        } else if id == four_letters("acif") {
            write_at(out, me.from);
        } else if id == four_letters("acod") {
            write_at(out, me.to);
        } else if id == four_letters("prim") {
            write_at(
                out,
                [
                    0u32,
                    if me.table.is_empty() {
                        0
                    } else {
                        me.side as u32
                    },
                ],
            );
        } else {
            write_at(out, value(me, id, read_at(out)).unwrap_or(0));
        }
        0
    }

    fn AudioConverterSetProperty(c: *mut Conv, id: u32, n: u32, v: usize) -> i32 {
        if c.is_null() {
            return -50;
        }
        let me = &mut *c;
        if id == four_letters("chmp") {
            if n != me.to.channels * 4 {
                return BAD_SIZE;
            }
            me.map = std::slice::from_raw_parts(v as *const i32, me.to.channels as usize).to_vec();
            return 0;
        }

        if [
            four_letters("srcq"),
            four_letters("srca"),
            four_letters("srcc"),
            four_letters("prmm"),
            four_letters("icl "),
            four_letters("ocl "),
        ]
        .contains(&id)
        {
            0
        } else {
            NO_PROPERTY
        }
    }

    fn AudioFormatGetProperty(id: u32, ns: u32, spec: usize, n: *mut u32, out: usize) -> i32 {
        if id != four_letters("fmti") {
            return NO_PROPERTY;
        }
        if n.is_null() || *n < 40 || out == 0 {
            return BAD_SIZE;
        }
        let mut asbd: Asbd = read_at(out);
        if asbd.id != four_letters("lpcm") {
            unsupported(&asbd);
            return FORMAT;
        }
        if asbd.frame == 0 && asbd.bits % 8 == 0 {
            asbd.frame = asbd.bits / 8 * if asbd.planar() { 1 } else { asbd.channels };
        }
        if asbd.per_packet == 0 {
            asbd.per_packet = 1;
        }
        if asbd.packet == 0 {
            asbd.packet = asbd.frame * asbd.per_packet;
        }
        write_at(out, asbd);
        *n = 40;
        0
    }
}

fn value(converter: &Conv, id: u32, x: u32) -> Option<u32> {
    let frames = |bytes: u32, a: &Asbd, b: &Asbd| {
        (((bytes / a.frame) as f64 * b.rate / a.rate).ceil() as u32).saturating_mul(b.frame)
    };
    let s = id.to_be_bytes();
    Some(match std::str::from_utf8(&s).ok()? {
        "mibs" | "xips" => converter.from.frame,
        "mobs" | "xops" => converter.to.frame,
        "cibs" => {
            frames(x, &converter.to, &converter.from)
                + if converter.table.is_empty() {
                    0
                } else {
                    converter.side as u32 * converter.from.frame
                }
        }
        "cobs" => frames(x, &converter.from, &converter.to),
        "srcq" => 127,
        "srca" => four_letters("norm"),
        "prmm" => 1,
        _ => return None,
    })
}
