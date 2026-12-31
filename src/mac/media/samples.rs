use std::collections::HashMap;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::*;
use std::sync::OnceLock;

use crate::mac::net::cookies::{array, dict};
use crate::mac::objc::*;
use crate::util::*;
use crate::{msg, sys};

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Time {
    pub value: i64,
    pub scale: i32,
    pub flags: u32,
    pub epoch: i64,
}

pub const INVALID: Time = Time {
    value: 0,
    scale: 0,
    flags: 0,
    epoch: 0,
};

impl Time {
    fn seconds(self) -> f64 {
        match self.flags {
            f if f & 1 == 0 || f & 16 != 0 => f64::NAN,
            f if f & 4 != 0 => f64::INFINITY,
            f if f & 8 != 0 => f64::NEG_INFINITY,
            _ => self.value as f64 / self.scale as f64,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Timing {
    length: Time,
    shown: Time,
    decoded: Time,
}

#[derive(Default)]
pub struct BlockVars(OnceLock<Block>);

pub struct Block {
    pub at: usize,
    pub length: usize,
    free: Option<Free>,
    whole: Id,
}

enum Free {
    Us(usize),
    Allocator(usize, usize),
    Source {
        f: usize,
        ctx: usize,
        at: usize,
        n: usize,
    },
}

impl Drop for Block {
    fn drop(&mut self) {
        unsafe {
            match self.free.take() {
                Some(Free::Us(p)) => sys::free(p as *mut _),
                Some(Free::Allocator(a, p)) => {
                    if let Some(f) = crate::mac::api("_CFAllocatorDeallocate") {
                        std::mem::transmute::<usize, unsafe extern "C" fn(usize, usize)>(f)(a, p);
                    }
                }
                Some(Free::Source { f, ctx, at, n }) => std::mem::transmute::<
                    usize,
                    unsafe extern "C" fn(usize, usize, usize),
                >(f)(ctx, at, n),
                None => {}
            }
            objc_release(self.whole);
        }
    }
}

pub unsafe fn block(o: Id) -> Option<&'static Block> {
    try_ivars::<BlockVars>(o).and_then(|v| v.0.get())
}

unsafe fn new_block(block: Block) -> Id {
    let o = create(class("__CMBlockBuffer"));
    ivars::<BlockVars>(o).0.set(block).ok();
    o
}

unsafe fn null_allocator() -> usize {
    static N: OnceLock<usize> = OnceLock::new();
    *N.get_or_init(|| crate::mac::api("_kCFAllocatorNull").map_or(1, |a| read_at(a)))
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Dimensions {
    w: i32,
    h: i32,
}

#[derive(Default)]
pub struct FormatVars(OnceLock<Format>);

#[derive(PartialEq)]
pub struct Format {
    pub codec: u32,
    pub w: i32,
    pub h: i32,
    pub extra: Id,
    pub sets: Vec<Vec<u8>>,
    pub prefix: i32,
}

impl Drop for Format {
    fn drop(&mut self) {
        unsafe {
            objc_release(self.extra);
        }
    }
}

pub unsafe fn format(o: Id) -> Option<&'static Format> {
    try_ivars::<FormatVars>(o).and_then(|v| v.0.get())
}

unsafe fn new_format(format: Format) -> Id {
    let o = create(class("__CMFormatDescription"));
    ivars::<FormatVars>(o).0.set(format).ok();
    o
}

pub const AVC: u32 = 0x6176_6331;
pub const HEVC: u32 = 0x6876_6331;

unsafe fn data(bytes: &[u8]) -> Id {
    msg!(
        class("NSData"),
        "dataWithBytes:length:",
        (*const u8, usize) -> Id,
        bytes.as_ptr(),
        bytes.len()
    )
}

pub unsafe fn atom(format: &Format, name: &str) -> Vec<u8> {
    if format.extra == 0 {
        return vec![];
    }
    let get = |object: Id, key: &str| {
        if object == 0 {
            0
        } else {
            msg!(object, "objectForKey:", (Id) -> Id, cfstr(key))
        }
    };
    let object = get(get(format.extra, "SampleDescriptionExtensionAtoms"), name);
    if object == 0 || !is_kind(object, "NSData") {
        return vec![];
    }
    let n = msg!(object, "length", () -> usize);
    if n == 0 {
        vec![]
    } else {
        std::slice::from_raw_parts(msg!(object, "bytes", () -> *const u8), n).to_vec()
    }
}

unsafe fn sets(count: usize, l: *const *const u8, z: *const usize) -> Vec<Vec<u8>> {
    (0..count)
        .map(|i| std::slice::from_raw_parts(*l.add(i), *z.add(i)).to_vec())
        .collect()
}

struct Bits {
    bytes: Vec<u8>,
    at: usize,
}

impl Bits {
    fn new(bytes: &[u8]) -> Bits {
        let mut out = Vec::with_capacity(bytes.len());
        let mut z = 0;
        for x in bytes {
            if z >= 2 && *x == 3 {
                z = 0;
                continue;
            }
            z = if *x == 0 { z + 1 } else { 0 };
            out.push(*x);
        }
        Bits { bytes: out, at: 0 }
    }

    fn get(&mut self, count: u32) -> Option<u32> {
        let mut value = 0u32;
        for _ in 0..count {
            value = value << 1 | (self.bytes.get(self.at / 8)? >> (7 - self.at % 8) & 1) as u32;
            self.at += 1;
        }
        Some(value)
    }

    fn unsigned_golomb(&mut self) -> Option<u32> {
        let mut n = 0;
        while self.get(1)? == 0 {
            n += 1;
            if n > 31 {
                return None;
            }
        }
        Some((1u32 << n) - 1 + self.get(n)?)
    }

    fn signed_golomb(&mut self) -> Option<i32> {
        let value = self.unsigned_golomb()?;
        Some(if value & 1 == 1 {
            value.div_ceil(2) as i32
        } else {
            -((value / 2) as i32)
        })
    }
}

pub fn avc_size(sps: &[u8]) -> Option<(i32, i32)> {
    let mut bits = Bits::new(sps);
    bits.get(8)?;
    let profile = bits.get(8)?;
    bits.get(16)?;
    bits.unsigned_golomb()?;
    let mut chroma = 1;
    if [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135].contains(&profile) {
        chroma = bits.unsigned_golomb()?;
        if chroma == 3 {
            bits.get(1)?;
        }
        bits.unsigned_golomb()?;
        bits.unsigned_golomb()?;
        bits.get(1)?;
        if bits.get(1)? == 1 {
            for i in 0..if chroma == 3 { 12 } else { 8 } {
                if bits.get(1)? == 1 {
                    let (mut last, mut next) = (8, 8);
                    for _ in 0..if i < 6 { 16 } else { 64 } {
                        if next != 0 {
                            next = (last + bits.signed_golomb()? + 256) % 256;
                        }
                        if next != 0 {
                            last = next;
                        }
                    }
                }
            }
        }
    }
    bits.unsigned_golomb()?;
    match bits.unsigned_golomb()? {
        0 => {
            bits.unsigned_golomb()?;
        }
        1 => {
            bits.get(1)?;
            bits.signed_golomb()?;
            bits.signed_golomb()?;
            for _ in 0..bits.unsigned_golomb()?.min(255) {
                bits.signed_golomb()?;
            }
        }
        _ => {}
    }
    bits.unsigned_golomb()?;
    bits.get(1)?;
    let (w, h) = (
        bits.unsigned_golomb()? as i32 + 1,
        bits.unsigned_golomb()? as i32 + 1,
    );
    let frames = bits.get(1)? as i32;
    if frames == 0 {
        bits.get(1)?;
    }
    bits.get(1)?;
    let (mut w, mut h) = (w.checked_mul(16)?, h.checked_mul(16 * (2 - frames))?);
    if bits.get(1)? == 1 {
        let (l, result, t, d) = (
            bits.unsigned_golomb()? as i32,
            bits.unsigned_golomb()? as i32,
            bits.unsigned_golomb()? as i32,
            bits.unsigned_golomb()? as i32,
        );
        let (x, y) = (
            if chroma == 1 || chroma == 2 { 2 } else { 1 },
            if chroma == 1 { 2 } else { 1 } * (2 - frames),
        );
        w -= (l + result) * x;
        h -= (t + d) * y;
    }
    if w > 0 && h > 0 {
        Some((w, h))
    } else {
        None
    }
}

pub fn hevc_size(sps: &[u8]) -> Option<(i32, i32)> {
    let mut bits = Bits::new(sps);
    bits.get(16)?;
    bits.get(4)?;
    let layers = bits.get(3)?;
    bits.get(1)?;
    bits.at += 88;
    bits.get(8)?;
    let list: Vec<(u32, u32)> = (0..layers)
        .map(|_| Some((bits.get(1)?, bits.get(1)?)))
        .collect::<Option<_>>()?;
    if layers > 0 {
        bits.at += 2 * (8 - layers as usize);
    }
    for (p, v) in list {
        bits.at += p as usize * 88 + v as usize * 8;
    }
    bits.unsigned_golomb()?;
    let chroma = bits.unsigned_golomb()?;
    if chroma == 3 {
        bits.get(1)?;
    }
    let (mut w, mut h) = (
        bits.unsigned_golomb()? as i32,
        bits.unsigned_golomb()? as i32,
    );
    if bits.get(1)? == 1 {
        let (x, y) = (
            if chroma == 1 || chroma == 2 { 2 } else { 1 },
            if chroma == 1 { 2 } else { 1 },
        );
        w -= (bits.unsigned_golomb()? + bits.unsigned_golomb()?) as i32 * x;
        h -= (bits.unsigned_golomb()? + bits.unsigned_golomb()?) as i32 * y;
    }
    if w > 0 && h > 0 {
        Some((w, h))
    } else {
        None
    }
}

fn avcc(s: &[Vec<u8>], prefix: i32) -> Option<Vec<u8>> {
    let kind = |s: &Vec<u8>| s.first().map_or(0, |b| b & 31);
    let sps: Vec<_> = s.iter().filter(|s| kind(s) == 7).collect();
    let pps: Vec<_> = s.iter().filter(|s| kind(s) == 8).collect();
    let bytes = sps.first().filter(|s| s.len() > 3)?;
    let mut out = vec![
        1,
        bytes[1],
        bytes[2],
        bytes[3],
        0xfc | (prefix - 1) as u8,
        0xe0 | sps.len() as u8,
    ];
    let put = |o: &mut Vec<u8>, list: &[&Vec<u8>]| {
        for s in list {
            o.extend((s.len() as u16).to_be_bytes());
            o.extend(*s);
        }
    };
    put(&mut out, &sps);
    out.push(pps.len() as u8);
    put(&mut out, &pps);
    Some(out)
}

fn hvcc(s: &[Vec<u8>], prefix: i32) -> Option<Vec<u8>> {
    let kind = |s: &Vec<u8>| s.first().map_or(0, |b| b >> 1 & 63);
    let sps = Bits::new(s.iter().find(|s| kind(s) == 33)?);
    let bytes = sps.bytes.get(3..15)?;
    let mut out = vec![1];
    out.extend(bytes);
    out.extend([
        0xf0,
        0,
        0xfc,
        0xfd,
        0xf8,
        0xf8,
        0,
        0,
        0x0c | (prefix - 1) as u8,
    ]);
    let list: Vec<(u8, Vec<&Vec<u8>>)> = [32, 33, 34, 39, 40]
        .iter()
        .map(|k| (*k, s.iter().filter(|s| kind(s) == *k).collect()))
        .filter(|x: &(u8, Vec<_>)| !x.1.is_empty())
        .collect();
    out.push(list.len() as u8);
    for (k, l) in list {
        out.push(0x80 | k);
        out.extend((l.len() as u16).to_be_bytes());
        for s in l {
            out.extend((s.len() as u16).to_be_bytes());
            out.extend(s);
        }
    }
    Some(out)
}

unsafe fn atoms(name: &str, bytes: &[u8]) -> Id {
    objc_retain(dict([(
        cfstr("SampleDescriptionExtensionAtoms"),
        dict([(cfstr(name), data(bytes))]),
    )]))
}

unsafe fn set_at(
    f: Id,
    i: usize,
    p: *mut usize,
    z: *mut usize,
    count: *mut usize,
    prefix: *mut i32,
) -> i32 {
    let Some(f) = format(f) else { return -12710 };
    if !count.is_null() {
        *count = f.sets.len();
    }
    if !prefix.is_null() {
        *prefix = f.prefix;
    }
    let Some(sets) = f.sets.get(i) else {
        return if p.is_null() && z.is_null() {
            0
        } else {
            -12712
        };
    };
    if !p.is_null() {
        *p = sets.as_ptr() as usize;
    }
    if !z.is_null() {
        *z = sets.len();
    }
    0
}

#[derive(Default)]
pub struct SampleVars(OnceLock<Sample>);

pub struct Sample {
    pub block: Id,
    pub format: Id,
    pub image: Id,
    pub count: usize,
    pub times: Vec<Timing>,
    ready: bool,
    notes: AtomicUsize,
}

impl Drop for Sample {
    fn drop(&mut self) {
        unsafe {
            for object in [
                self.block,
                self.format,
                self.image,
                self.notes.load(Relaxed),
            ] {
                objc_release(object);
            }
        }
    }
}

pub unsafe fn sample(o: Id) -> Option<&'static Sample> {
    try_ivars::<SampleVars>(o).and_then(|v| v.0.get())
}

impl Sample {
    pub fn shown(&self) -> Time {
        self.times.first().map_or(INVALID, |t| t.shown)
    }

    pub fn length(&self) -> Time {
        self.times.first().map_or(INVALID, |t| t.length)
    }
}

crate::apis_c! {
    fn CMTimeMake(value: i64, scale: i32) -> Time {
        Time {
            value,
            scale,
            flags: 1,
            epoch: 0,
        }
    }

    fn CMTimeMakeWithSeconds(s: f64, scale: i32) -> Time {
        Time {
            value: (s * scale as f64).round() as i64,
            scale,
            flags: 1,
            epoch: 0,
        }
    }

    fn CMTimeGetSeconds(t: Time) -> f64 {
        t.seconds()
    }

    fn CMTimeCompare(a: Time, b: Time) -> i32 {
        let v = |time: Time| {
            (
                if time.flags & 1 == 0 {
                    3
                } else if time.flags & 16 != 0 {
                    2
                } else if time.flags & 4 != 0 {
                    1
                } else if time.flags & 8 != 0 {
                    -1
                } else {
                    0
                },
                time,
            )
        };
        let ((x, time), (y, b)) = (v(a), v(b));
        if x != y || x != 0 {
            return x.cmp(&y) as i32;
        }
        (time.value as i128 * b.scale as i128).cmp(&(b.value as i128 * time.scale as i128)) as i32
    }

    fn CMBlockBufferCreateWithMemoryBlock(
        z: usize,
        p: usize,
        count: usize,
        freer: usize,
        source: usize,
        off: usize,
        len: usize,
        f: u32,
        out: *mut Id,
    ) -> i32 {
        if out.is_null() || len == 0 || off.checked_add(len).is_none_or(|e| e > count) {
            return -12705;
        }
        *out = 0;

        let (p, free) = if source != 0 {
            let p = if p != 0 {
                p
            } else {
                std::mem::transmute::<usize, unsafe extern "C" fn(usize, usize) -> usize>(read_at(
                    source + 4,
                ))(read_at(source + 20), count)
            };
            let f: usize = read_at(source + 12);
            (
                p,
                if f != 0 {
                    Some(Free::Source {
                        f,
                        ctx: read_at(source + 20),
                        at: p,
                        n: count,
                    })
                } else {
                    None
                },
            )
        } else if p == 0 {
            let p = sys::malloc(count) as usize;
            (p, Some(Free::Us(p)))
        } else if freer == null_allocator() {
            (p, None)
        } else {
            (p, Some(Free::Allocator(freer, p)))
        };
        if p == 0 {
            return -12700;
        }
        *out = new_block(Block {
            at: p + off,
            length: len,
            free,
            whole: 0,
        });
        0
    }

    fn CMBlockBufferCreateContiguous(
        z: usize,
        from: Id,
        a: usize,
        source: usize,
        off: usize,
        len: usize,
        f: u32,
        out: *mut Id,
    ) -> i32 {
        let Some(b) = block(from) else { return -12705 };
        let len = if len == 0 {
            b.length.saturating_sub(off)
        } else {
            len
        };
        if len == 0 || off.checked_add(len).is_none_or(|e| e > b.length) {
            return -12705;
        }

        *out = if f & 2 == 0 {
            new_block(Block {
                at: b.at + off,
                length: len,
                free: None,
                whole: objc_retain(from),
            })
        } else {
            let pointer = sys::malloc(len) as usize;
            if pointer == 0 {
                return -12700;
            }
            std::ptr::copy_nonoverlapping((b.at + off) as *const u8, pointer as *mut u8, len);
            new_block(Block {
                at: pointer,
                length: len,
                free: Some(Free::Us(pointer)),
                whole: 0,
            })
        };
        0
    }

    fn CMBlockBufferGetDataPointer(
        o: Id,
        off: usize,
        here: *mut usize,
        all: *mut usize,
        p: *mut usize,
    ) -> i32 {
        let Some(b) = block(o) else { return -12705 };
        if off >= b.length {
            return -12705;
        }
        if !here.is_null() {
            *here = b.length - off;
        }
        if !all.is_null() {
            *all = b.length;
        }
        if !p.is_null() {
            *p = b.at + off;
        }
        0
    }

    fn CMBlockBufferReplaceDataBytes(from: *const u8, o: Id, off: usize, n: usize) -> i32 {
        let Some(b) = block(o) else { return -12705 };
        if from.is_null() || off.checked_add(n).is_none_or(|e| e > b.length) {
            return -12705;
        }
        std::ptr::copy(from, (b.at + off) as *mut u8, n);
        0
    }

    fn CMBlockBufferCopyDataBytes(o: Id, off: usize, n: usize, to: *mut u8) -> i32 {
        let Some(b) = block(o) else { return -12705 };
        if off.checked_add(n).is_none_or(|e| e > b.length) {
            return -12705;
        }
        std::ptr::copy((b.at + off) as *const u8, to, n);
        0
    }

    fn CMBlockBufferGetDataLength(o: Id) -> usize {
        block(o).map_or(0, |b| b.length)
    }

    fn CMBlockBufferIsRangeContiguous(o: Id, off: usize, n: usize) -> bool {
        block(o).is_some_and(|b| off + n <= b.length)
    }

    fn CMVideoFormatDescriptionCreate(
        z: usize,
        codec: u32,
        w: i32,
        h: i32,
        extra: Id,
        out: *mut Id,
    ) -> i32 {
        if out.is_null() {
            return -12710;
        }
        let mut format = Format {
            codec,
            w,
            h,
            extra: if extra == 0 {
                0
            } else {
                msg!(extra, "copy", () -> Id)
            },
            sets: vec![],
            prefix: 4,
        };

        if codec == AVC {
            let bytes = atom(&format, "avcC");
            let mut p = 5;
            let mut list = vec![];
            for mask in [31u8, 255] {
                let count = bytes.get(p).copied().unwrap_or(0) & mask;
                p += 1;
                for _ in 0..count {
                    let Some(data) = bytes.get(p..p + 2) else { break };
                    let z = u16::from_be_bytes([data[0], data[1]]) as usize;
                    if let Some(s) = bytes.get(p + 2..p + 2 + z) {
                        list.push(s.to_vec());
                    }
                    p += 2 + z;
                }
            }
            format.prefix = bytes.get(4).map_or(4, |b| (b & 3) as i32 + 1);
            format.sets = list;
        }
        *out = new_format(format);
        0
    }

    fn CMVideoFormatDescriptionCreateFromH264ParameterSets(
        z: usize,
        n: usize,
        l: *const *const u8,
        s: *const usize,
        prefix: i32,
        out: *mut Id,
    ) -> i32 {
        if out.is_null() || n < 2 || !matches!(prefix, 1 | 2 | 4) {
            return -12710;
        }
        let s = sets(n, l, s);
        let (Some((w, h)), Some(bytes)) = (
            s.iter()
                .find(|s| s.first().is_some_and(|b| b & 31 == 7))
                .and_then(|s| avc_size(s)),
            avcc(&s, prefix),
        ) else {
            return -12712;
        };
        *out = new_format(Format {
            codec: AVC,
            w,
            h,
            extra: atoms("avcC", &bytes),
            sets: s,
            prefix,
        });
        0
    }

    fn CMVideoFormatDescriptionCreateFromHEVCParameterSets(
        z: usize,
        n: usize,
        l: *const *const u8,
        s: *const usize,
        prefix: i32,
        extra: Id,
        out: *mut Id,
    ) -> i32 {
        if out.is_null() || n < 3 || !matches!(prefix, 1 | 2 | 4) {
            return -12710;
        }
        let s = sets(n, l, s);
        let (Some((w, h)), Some(bytes)) = (
            s.iter()
                .find(|s| s.first().is_some_and(|b| b >> 1 & 63 == 33))
                .and_then(|s| hevc_size(s)),
            hvcc(&s, prefix),
        ) else {
            return -12712;
        };
        *out = new_format(Format {
            codec: HEVC,
            w,
            h,
            extra: atoms("hvcC", &bytes),
            sets: s,
            prefix,
        });
        0
    }

    fn CMVideoFormatDescriptionGetH264ParameterSetAtIndex(
        f: Id,
        i: usize,
        p: *mut usize,
        z: *mut usize,
        n: *mut usize,
        x: *mut i32,
    ) -> i32 {
        set_at(f, i, p, z, n, x)
    }

    fn CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(
        f: Id,
        i: usize,
        p: *mut usize,
        z: *mut usize,
        n: *mut usize,
        x: *mut i32,
    ) -> i32 {
        set_at(f, i, p, z, n, x)
    }

    fn CMVideoFormatDescriptionGetDimensions(f: Id) -> Dimensions {
        format(f).map_or(Dimensions::default(), |f| Dimensions { w: f.w, h: f.h })
    }

    fn CMFormatDescriptionGetMediaSubType(f: Id) -> u32 {
        format(f).map_or(0, |f| f.codec)
    }

    fn CMFormatDescriptionGetMediaType(f: Id) -> u32 {
        0x7669_6465
    }

    fn CMFormatDescriptionGetExtensions(f: Id) -> Id {
        format(f).map_or(0, |f| f.extra)
    }

    fn CMFormatDescriptionEqual(a: Id, b: Id) -> bool {
        if a == b {
            return true;
        }
        match (format(a), format(b)) {
            (Some(a), Some(b)) => (a.codec, a.w, a.h, &a.sets) == (b.codec, b.w, b.h, &b.sets),
            _ => false,
        }
    }

    fn CMSampleBufferCreate(
        z: usize,
        b: Id,
        ready: bool,
        make: usize,
        ctx: usize,
        f: Id,
        count: isize,
        nt: isize,
        timing: *const Timing,
        nz: isize,
        sizes: *const usize,
        out: *mut Id,
    ) -> i32 {
        if out.is_null() || count < 0 || nt > 0 && timing.is_null() {
            return -12731;
        }
        let o = create(class("__CMSampleBuffer"));
        ivars::<SampleVars>(o)
            .0
            .set(Sample {
                block: objc_retain(b),
                format: objc_retain(f),
                image: 0,
                count: count as usize,
                times: (0..nt.max(0) as usize)
                    .map(|i| timing.add(i).read_unaligned())
                    .collect(),
                ready,
                notes: 0.into(),
            })
            .ok();
        *out = o;
        0
    }

    fn CMSampleBufferGetDataBuffer(o: Id) -> Id {
        sample(o).map_or(0, |s| s.block)
    }

    fn CMSampleBufferGetImageBuffer(o: Id) -> Id {
        sample(o).map_or(0, |s| s.image)
    }

    fn CMSampleBufferGetFormatDescription(o: Id) -> Id {
        sample(o).map_or(0, |s| s.format)
    }

    fn CMSampleBufferGetNumSamples(o: Id) -> usize {
        sample(o).map_or(0, |s| s.count)
    }

    fn CMSampleBufferGetPresentationTimeStamp(o: Id) -> Time {
        sample(o).map_or(INVALID, |s| s.shown())
    }

    fn CMSampleBufferGetDecodeTimeStamp(o: Id) -> Time {
        sample(o)
            .and_then(|s| s.times.first())
            .map_or(INVALID, |t| t.decoded)
    }

    fn CMSampleBufferGetDuration(o: Id) -> Time {
        sample(o).map_or(INVALID, |s| s.length())
    }

    fn CMSampleBufferIsValid(o: Id) -> bool {
        sample(o).is_some()
    }

    fn CMSampleBufferDataIsReady(o: Id) -> bool {
        sample(o).is_some_and(|s| s.ready)
    }

    fn CMSampleBufferGetSampleAttachmentsArray(o: Id, make: bool) -> Id {
        let Some(s) = sample(o) else { return 0 };
        let notes = s.notes.load(Acquire);
        if notes != 0 || !make {
            return notes;
        }
        let n = objc_retain(array((0..s.count).map(|_| dict([]))));
        match s.notes.compare_exchange(0, n, AcqRel, Acquire) {
            Ok(_) => n,
            Err(a) => {
                objc_release(n);
                a
            }
        }
    }

    fn CMCopyDictionaryOfAttachments(z: usize, o: Id, mode: u32) -> Id {
        0
    }
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    string_constants(
        map,
        "kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms=SampleDescriptionExtensionAtoms \
         kCMSampleAttachmentKey_NotSync=NotSync \
         kCMSampleAttachmentKey_DependsOnOthers=DependsOnOthers",
    );
    for (name, time) in [
        ("kCMTimeInvalid", INVALID),
        (
            "kCMTimeZero",
            Time {
                value: 0,
                scale: 1,
                flags: 1,
                epoch: 0,
            },
        ),
        (
            "kCMTimeIndefinite",
            Time {
                flags: 17,
                ..INVALID
            },
        ),
        (
            "kCMTimePositiveInfinity",
            Time {
                flags: 5,
                ..INVALID
            },
        ),
        (
            "kCMTimeNegativeInfinity",
            Time {
                flags: 9,
                ..INVALID
            },
        ),
    ] {
        map.insert(name, Box::leak(Box::new(time)) as *const Time as usize);
    }
}

crate::classes! {
    class __CMBlockBuffer: NSObject [BlockVars] {}

    class __CMFormatDescription: NSObject [FormatVars] {}

    class __CMSampleBuffer: NSObject [SampleVars] {}
}
