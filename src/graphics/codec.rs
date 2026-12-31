use std::sync::OnceLock;

use crate::library::{c, library, symbol};

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Pic {
    pub w: i32,
    pub h: i32,
    pub pixels: Vec<u32>,
    pub opaque: bool,
}

fn premul(r: u32, g: u32, b: u32, a: u32) -> u32 {
    let m = |v: u32| (v * a + 127) / 255;
    a << 24 | m(r) << 16 | m(g) << 8 | m(b)
}

impl Pic {
    pub fn new(w: i32, h: i32) -> Pic {
        Pic {
            w,
            h,
            pixels: vec![0; (w * h) as usize],
            opaque: false,
        }
    }

    pub fn resized(&self, w: i32, h: i32) -> Pic {
        if (w, h) == (self.w, self.h) {
            return self.clone();
        }
        let mut picture = Pic {
            opaque: self.opaque,
            ..Pic::new(w, h)
        };
        let canvas = super::draw::Canvas::on_pixels(&mut picture.pixels, w, h);
        super::draw::State {
            copy: true,
            ..Default::default()
        }
        .image(
            &canvas,
            &self.pixels,
            self.w,
            self.h,
            super::Rect {
                x: 0.0,
                y: 0.0,
                w: w as f64,
                h: h as f64,
            },
            false,
        );
        picture
    }

    pub fn turned(&self, o: u8) -> Pic {
        if !(2..=8).contains(&o) {
            return self.clone();
        }
        let (w, h) = if o > 4 {
            (self.h, self.w)
        } else {
            (self.w, self.h)
        };
        let mut picture = Pic {
            opaque: self.opaque,
            ..Pic::new(w, h)
        };
        let (mx, my) = (self.w - 1, self.h - 1);
        for y in 0..h {
            for x in 0..w {
                let (sx, sy) = match o {
                    2 => (mx - x, y),
                    3 => (mx - x, my - y),
                    4 => (x, my - y),
                    5 => (y, x),
                    6 => (y, my - x),
                    7 => (mx - y, my - x),
                    _ => (mx - y, x),
                };
                picture.pixels[(y * w + x) as usize] = self.pixels[(sy * self.w + sx) as usize];
            }
        }
        picture
    }
}

struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
    hold: u64,
    count: u32,
}

impl Bits<'_> {
    #[inline(always)]
    fn need(&mut self, count: u32) -> Option<()> {
        if self.count >= count {
            return Some(());
        }
        if let Some(w) = self.bytes.get(self.at..self.at + 8) {
            self.hold |= u64::from_le_bytes(w.try_into().unwrap()) << self.count;
            self.at += (63 - self.count as usize) >> 3;
            self.count |= 56;
            return Some(());
        }
        self.slow(count)
    }

    #[cold]
    fn slow(&mut self, count: u32) -> Option<()> {
        while self.count < count {
            let value = match self.bytes.get(self.at) {
                Some(v) => *v,
                None if self.at < self.bytes.len() + 8 => 0,
                None => return None,
            };
            self.at += 1;
            self.hold |= (value as u64) << self.count;
            self.count += 8;
        }
        Some(())
    }

    #[inline(always)]
    fn take(&mut self, count: u32) -> usize {
        let value = self.hold & ((1 << count) - 1);
        self.hold >>= count;
        self.count -= count;
        value as usize
    }

    #[inline(always)]
    fn get(&mut self, n: u32) -> Option<usize> {
        self.need(n)?;
        Some(self.take(n))
    }
}

struct Codes {
    short: [u16; 1 << SHORT],
    long: Vec<u16>,
}

const SHORT: u32 = 10;

impl Codes {
    fn new(len: &[u8]) -> Codes {
        let mut count = [0u32; 16];
        for l in len {
            count[*l as usize] += 1;
        }
        count[0] = 0;
        let mut next = [0u32; 16];
        for i in 1..16 {
            next[i] = (next[i - 1] + count[i - 1]) << 1;
        }
        let mut codes = Codes {
            short: [0; 1 << SHORT],
            long: if count[SHORT as usize + 1..].iter().any(|c| *c > 0) {
                vec![0; 1 << 15]
            } else {
                vec![]
            },
        };
        for (s, l) in len.iter().enumerate().filter(|x| *x.1 > 0) {
            let l = *l as u32;
            let c = next[l as usize];
            next[l as usize] += 1;
            let mut r = (c << (32 - l)).reverse_bits() as usize;
            let to: &mut [u16] = if l <= SHORT {
                &mut codes.short
            } else {
                &mut codes.long
            };
            while r < to.len() {
                to[r] = (s as u16) << 4 | l as u16;
                r += 1 << l;
            }
        }
        codes
    }

    #[inline(always)]
    fn get(&self, bits: &mut Bits) -> Option<usize> {
        let mut value = self.short[bits.hold as usize & ((1 << SHORT) - 1)];
        if value == 0 {
            value = *self.long.get(bits.hold as usize & 0x7fff)?;
            if value == 0 {
                return None;
            }
        }
        bits.take(value as u32 & 15);
        Some(value as usize >> 4)
    }
}

fn unpack(
    bytes: &[u8],
    lim: usize,
    out: &mut Vec<u8>,
    room: &mut dyn FnMut(&mut Vec<u8>) -> Option<()>,
) -> Option<()> {
    let mut bits = Bits {
        bytes: bytes,
        at: 0,
        hold: 0,
        count: 0,
    };
    loop {
        let last = bits.get(1)?;
        match bits.get(2)? {
            0 => {
                let r = bits.count % 8;
                bits.get(r)?;
                let n = bits.get(16)?;
                bits.get(16)?;
                let from = bits.at - bits.count as usize / 8;
                for byte in bits.bytes.get(from..from + n)?.chunks(1 << 14) {
                    out.extend_from_slice(byte);
                    if out.len() > lim {
                        room(out)?;
                    }
                }
                bits = Bits {
                    bytes: bits.bytes,
                    at: from + n,
                    hold: 0,
                    count: 0,
                };
            }
            k @ 1..=2 => {
                let (lit, dist) = if k == 1 {
                    let mut list = [8u8; 288];
                    list[144..256].fill(9);
                    list[256..280].fill(7);
                    (Codes::new(&list), Codes::new(&[5; 30]))
                } else {
                    let (nl, nd, nc) = (bits.get(5)? + 257, bits.get(5)? + 1, bits.get(4)? + 4);
                    let mut list = [0u8; 19];
                    for i in [
                        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                    ]
                    .iter()
                    .take(nc)
                    {
                        list[*i] = bits.get(3)? as u8;
                    }
                    let codes = Codes::new(&list);
                    let mut data = vec![];
                    while data.len() < nl + nd {
                        bits.need(15)?;
                        match codes.get(&mut bits)? {
                            s @ 0..=15 => data.push(s as u8),
                            16 => {
                                let p = *data.last()?;
                                for _ in 0..bits.get(2)? + 3 {
                                    data.push(p);
                                }
                            }
                            17 => {
                                let n = bits.get(3)? + 3;
                                data.resize(data.len() + n, 0);
                            }
                            _ => {
                                let n = bits.get(7)? + 11;
                                data.resize(data.len() + n, 0);
                            }
                        }
                    }
                    (Codes::new(&data[..nl]), Codes::new(&data[nl..nl + nd]))
                };

                loop {
                    bits.need(48)?;
                    match lit.get(&mut bits)? {
                        s @ 0..=255 => {
                            out.push(s as u8);
                            if bits.count >= 15 {
                                if let s @ 1..=0xfff =
                                    lit.short[bits.hold as usize & ((1 << SHORT) - 1)]
                                {
                                    bits.take(s as u32 & 15);
                                    out.push((s >> 4) as u8);
                                }
                            }
                        }
                        256 => break,
                        s => {
                            let s = s - 257;
                            let count = if s < 8 {
                                s + 3
                            } else if s >= 28 {
                                258
                            } else {
                                let e = s / 4 - 1;
                                ((4 + s % 4) << e) + 3 + bits.take(e as u32)
                            };
                            let d = dist.get(&mut bits).filter(|d| *d < 30)?;
                            let d = if d < 4 {
                                d + 1
                            } else {
                                let e = d / 2 - 1;
                                ((2 + d % 2) << e) + 1 + bits.take(e as u32)
                            };
                            if d > out.len() {
                                return None;
                            }
                            let from = out.len() - d;
                            if d >= count {
                                out.extend_from_within(from..from + count);
                            } else {
                                for i in 0..count {
                                    let v = out[from + i];
                                    out.push(v);
                                }
                            }
                        }
                    }
                    if out.len() > lim {
                        room(out)?;
                    }
                }
            }
            _ => return None,
        }

        if last == 1 {
            return (bits.at - bits.count as usize / 8 <= bits.bytes.len()).then_some(());
        }
    }
}

pub fn inflate(bytes: &[u8], most: usize) -> Option<Vec<u8>> {
    let mut o = Vec::with_capacity(most.min(1 << 28));
    unpack(bytes, most, &mut o, &mut |_| None)?;
    Some(o)
}

pub fn inflate_to(bytes: &[u8], out: &mut dyn FnMut(&[u8]) -> Option<()>) -> Option<()> {
    let mut o = Vec::with_capacity((1 << 20) + (1 << 15));
    unpack(bytes, 1 << 20, &mut o, &mut |o| {
        let n = o.len() - (1 << 15);
        out(&o[..n])?;
        o.copy_within(n.., 0);
        o.truncate(1 << 15);
        Some(())
    })?;
    out(&o)
}

pub fn crc32(c: u32, bytes: &[u8]) -> u32 {
    static T: OnceLock<[[u32; 256]; 8]> = OnceLock::new();
    let t = T.get_or_init(|| {
        let mut t = [[0u32; 256]; 8];
        for i in 0..256 {
            t[0][i] = (0..8).fold(i as u32, |c, _| {
                if c & 1 != 0 {
                    0xedb8_8320 ^ c >> 1
                } else {
                    c >> 1
                }
            });
        }
        for index in 1..8 {
            for i in 0..256 {
                let p = t[index - 1][i];
                t[index][i] = t[0][p as usize & 255] ^ p >> 8;
            }
        }
        t
    });
    let mut c = !c;
    let mut chunks = bytes.chunks_exact(8);
    for w in &mut chunks {
        let v = u64::from_le_bytes(w.try_into().unwrap()) ^ c as u64;
        c = (0..8).fold(0, |a, k| a ^ t[7 - k][(v >> (8 * k)) as usize & 255]);
    }
    !chunks
        .remainder()
        .iter()
        .fold(c, |c, v| t[0][((c ^ *v as u32) & 255) as usize] ^ c >> 8)
}

fn crc(b: &[u8]) -> u32 {
    crc32(0, b)
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

fn big_endian(b: &[u8], o: usize) -> Option<usize> {
    Some(u32::from_be_bytes(b.get(o..o + 4)?.try_into().ok()?) as usize)
}

pub fn png(bytes: &[u8]) -> Option<Pic> {
    if !bytes.starts_with(PNG) {
        return None;
    }
    let (mut at, mut data, mut pal, mut clear) = (8, vec![], vec![], vec![]);
    let (w, h, depth, kind, lace) = (
        big_endian(bytes, 16)?,
        big_endian(bytes, 20)?,
        *bytes.get(24)? as usize,
        *bytes.get(25)?,
        *bytes.get(28)?,
    );
    if w == 0 || h == 0 || w > 32768 || h > 32768 {
        return None;
    }
    while let Some(n) = big_endian(bytes, at) {
        let d = bytes.get(at + 8..(at + 8).checked_add(n)?)?;
        match bytes.get(at + 4..at + 8)? {
            b"IDAT" => data.extend_from_slice(d),
            b"PLTE" => pal = d.to_vec(),
            b"tRNS" => clear = d.to_vec(),
            b"IEND" => break,
            _ => {}
        }
        at += n + 12;
    }
    let ch = match kind {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => return None,
    };
    if !matches!(depth, 1 | 2 | 4 | 8 | 16) {
        return None;
    }
    let bpp = (ch * depth).div_ceil(8);
    let row = |w: usize| (w * ch * depth).div_ceil(8);
    let passes: &[(usize, usize, usize, usize)] = if lace == 1 {
        &[
            (0, 0, 8, 8),
            (4, 0, 8, 8),
            (0, 4, 4, 8),
            (2, 0, 4, 4),
            (0, 2, 2, 4),
            (1, 0, 2, 2),
            (0, 1, 1, 2),
        ]
    } else {
        &[(0, 0, 1, 1)]
    };
    let mut raw = inflate(data.get(2..)?, (row(w) + 1) * h * 2 + 1024)?;
    let mut place = 0;
    let mut picture = Pic {
        opaque: kind & 4 == 0 && clear.is_empty(),
        ..Pic::new(w as i32, h as i32)
    };
    let key = |i: usize| {
        clear
            .get(i * 2..i * 2 + 2)
            .map(|v| u16::from_be_bytes([v[0], v[1]]) as u32)
    };
    for &(x0, y0, dx, dy) in passes {
        let (pw, ph) = ((w + dx - 1 - x0) / dx, (h + dy - 1 - y0) / dy);
        if pw == 0 || ph == 0 {
            continue;
        }
        let r = row(pw);
        let mut up: Option<usize> = None;
        for y in 0..ph {
            let f = *raw.get(place)?;
            place += 1;
            if place + r > raw.len() {
                return None;
            }
            for i in 0..r {
                let a = if i >= bpp { raw[place + i - bpp] } else { 0 } as i32;
                let u = up.map_or(0, |u| raw[u + i]) as i32;
                let c = if i >= bpp {
                    up.map_or(0, |u| raw[u + i - bpp])
                } else {
                    0
                } as i32;
                let add = match f {
                    0 => 0,
                    1 => a,
                    2 => u,
                    3 => (a + u) / 2,
                    4 => {
                        let q = a + u - c;
                        let (da, du, dc) = ((q - a).abs(), (q - u).abs(), (q - c).abs());
                        if da <= du && da <= dc {
                            a
                        } else if du <= dc {
                            u
                        } else {
                            c
                        }
                    }
                    _ => return None,
                };
                raw[place + i] = raw[place + i].wrapping_add(add as u8);
            }
            let line = &raw[place..place + r];
            let v = |x: usize, k: usize| -> u32 {
                let i = x * ch + k;
                match depth {
                    8 => line[i] as u32,
                    16 => (line[i * 2] as u32) << 8 | line[i * 2 + 1] as u32,
                    d => line[i * d / 8] as u32 >> (8 - d - i * d % 8) & ((1 << d) - 1),
                }
            };
            let to8 = |value: u32| match depth {
                8 => value,
                16 => value >> 8,
                d => value * 255 / ((1 << d) - 1),
            };
            for x in 0..pw {
                picture.pixels[(y0 + y * dy) * w + x0 + x * dx] = match kind {
                    0 => {
                        let g = v(x, 0);
                        let a = if key(0) == Some(g) { 0 } else { 255 };
                        let g = to8(g);
                        premul(g, g, g, a)
                    }
                    2 => {
                        let (r, g, b) = (v(x, 0), v(x, 1), v(x, 2));
                        let a = if key(0) == Some(r) && key(1) == Some(g) && key(2) == Some(b) {
                            0
                        } else {
                            255
                        };
                        premul(to8(r), to8(g), to8(b), a)
                    }
                    3 => {
                        let i = v(x, 0) as usize;
                        let c = pal.get(i * 3..i * 3 + 3)?;
                        premul(
                            c[0] as u32,
                            c[1] as u32,
                            c[2] as u32,
                            clear.get(i).map_or(255, |a| *a as u32),
                        )
                    }
                    4 => {
                        let g = to8(v(x, 0));
                        premul(g, g, g, to8(v(x, 1)))
                    }
                    _ => premul(to8(v(x, 0)), to8(v(x, 1)), to8(v(x, 2)), to8(v(x, 3))),
                };
            }
            up = Some(place);
            place += r;
        }
    }
    Some(picture)
}

fn plain(p: u32) -> [u8; 4] {
    let a = p >> 24;
    let d = |value: u32| {
        if a == 0 {
            0
        } else {
            ((value & 255) * 255 + a / 2)
                .checked_div(a)
                .unwrap_or(0)
                .min(255) as u8
        }
    };
    [d(p >> 16), d(p >> 8), d(p), a as u8]
}

pub fn to_png(picture: &Pic) -> Vec<u8> {
    let ch = if picture.opaque { 3 } else { 4 };
    let mut raw = Vec::with_capacity((picture.w as usize * ch + 1) * picture.h as usize);
    for y in picture.pixels.chunks(picture.w as usize) {
        raw.push(1);
        let mut list = [0u8; 4];
        for value in y {
            let c = plain(*value);
            for k in 0..ch {
                raw.push(c[k].wrapping_sub(list[k]));
            }
            list = c;
        }
    }
    let l = library(if cfg!(target_os = "macos") {
        "/usr/lib/libz.1.dylib"
    } else {
        "libz.so.1"
    });
    let f = symbol(l, "compress2");
    let mut bytes = vec![0u8; raw.len() + raw.len() / 500 + 64];
    let mut count = bytes.len();
    if f == 0
        || unsafe {
            c!(
                f,
                (*mut u8, *mut usize, *const u8, usize, i32) -> i32,
                bytes.as_mut_ptr(),
                &mut count,
                raw.as_ptr(),
                raw.len(),
                6
            )
        } != 0
    {
        bytes = vec![0x78, 1];
        let l = raw.chunks(65535).count();
        for (i, data) in raw.chunks(65535).enumerate() {
            bytes.push((i + 1 == l) as u8);
            bytes.extend((data.len() as u16).to_le_bytes());
            bytes.extend((!(data.len() as u16)).to_le_bytes());
            bytes.extend(data);
        }
        let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), v| {
            let a = (a + *v as u32) % 65521;
            (a, (b + a) % 65521)
        });
        bytes.extend((b << 16 | a).to_be_bytes());
        count = bytes.len();
    }
    bytes.truncate(count);
    let mut png = PNG.to_vec();
    let mut put = |data: &[u8], d: &[u8]| {
        png.extend((d.len() as u32).to_be_bytes());
        let start = png.len();
        png.extend(data);
        png.extend(d);
        let c = crc(&png[start..]);
        png.extend(c.to_be_bytes());
    };
    let mut head = vec![];
    head.extend((picture.w as u32).to_be_bytes());
    head.extend((picture.h as u32).to_be_bytes());
    head.extend([8, if picture.opaque { 2 } else { 6 }, 0, 0, 0]);
    put(b"IHDR", &head);
    put(b"IDAT", &bytes);
    put(b"IEND", b"");
    png
}

fn jpeg_lib() -> usize {
    static L: OnceLock<usize> = OnceLock::new();
    *L.get_or_init(|| {
        let l = library("libturbojpeg.so.0");
        if l == 0 {
            eprintln!("yx: libturbojpeg was not found, so JPEG pictures cannot be used");
        }
        l
    })
}

fn webp_lib() -> usize {
    static L: OnceLock<usize> = OnceLock::new();
    *L.get_or_init(|| {
        let l = library("libwebp.so.7");
        if l == 0 {
            eprintln!("yx: libwebp was not found, so WebP pictures cannot be used");
        }
        l
    })
}

pub fn peek(bytes: &[u8]) -> Option<(&'static str, i32, i32)> {
    if bytes.starts_with(PNG) {
        return Some((
            "public.png",
            big_endian(bytes, 16)? as i32,
            big_endian(bytes, 20)? as i32,
        ));
    }
    if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        let l = webp_lib();
        if l == 0 {
            return None;
        }
        let (mut w, mut h) = (0, 0);
        return (unsafe {
            c!(
                symbol(l, "WebPGetInfo"),
                (*const u8, usize, *mut i32, *mut i32) -> i32,
                bytes.as_ptr(),
                bytes.len(),
                &mut w,
                &mut h
            )
        } != 0)
            .then_some(("org.webmproject.webp", w, h));
    }
    if bytes.starts_with(&[0xff, 0xd8]) {
        let mut i = 2;
        while i + 9 < bytes.len() {
            if bytes[i] != 0xff {
                i += 1;
                continue;
            }
            let m = bytes[i + 1];
            if m == 0xff || m == 0 || (0xd0..=0xd9).contains(&m) {
                i += if m == 0xff { 1 } else { 2 };
                continue;
            }
            if (0xc0..=0xcf).contains(&m) && !matches!(m, 0xc4 | 0xc8 | 0xcc) {
                return Some((
                    "public.jpeg",
                    (bytes[i + 7] as i32) << 8 | bytes[i + 8] as i32,
                    (bytes[i + 5] as i32) << 8 | bytes[i + 6] as i32,
                ));
            }
            i += 2 + ((bytes[i + 2] as usize) << 8 | bytes[i + 3] as usize);
        }
    }
    None
}

pub fn orientation(bytes: &[u8]) -> u8 {
    fn find(data: &[u8]) -> Option<u8> {
        let mut i = 2;
        while *data.get(i)? == 0xff {
            let n = (*data.get(i + 2)? as usize) << 8 | *data.get(i + 3)? as usize;
            if data[i + 1] == 0xe1 && data.get(i + 4..i + 10)? == b"Exif\0\0" {
                let t = data.get(i + 10..i + 2 + n)?;
                let big = t[0] == b'M';
                let u = |o: usize, n: usize| -> Option<usize> {
                    let s = t.get(o..o + n)?;
                    Some(if big {
                        s.iter().fold(0, |a, v| a << 8 | *v as usize)
                    } else {
                        s.iter().rev().fold(0, |a, v| a << 8 | *v as usize)
                    })
                };
                let d = u(4, 4)?;
                for k in 0..u(d, 2)? {
                    let e = d + 2 + k * 12;
                    if u(e, 2)? == 0x112 {
                        return Some(u(e + 8, 2)? as u8);
                    }
                }
                return None;
            }
            if data[i + 1] == 0xda {
                return None;
            }
            i += 2 + n;
        }
        None
    }
    if bytes.starts_with(&[0xff, 0xd8]) {
        find(bytes).filter(|o| (1..=8).contains(o)).unwrap_or(1)
    } else {
        1
    }
}

pub fn read(bytes: &[u8]) -> Option<Pic> {
    match peek(bytes)? {
        ("public.png", ..) => png(bytes),
        ("public.jpeg", ..) => unsafe {
            let l = jpeg_lib();
            if l == 0 {
                return None;
            }
            let t = c!(symbol(l, "tjInitDecompress"), () -> usize,);
            let (mut w, mut h, mut s, mut cs) = (0, 0, 0, 0);
            let ok = c!(
                symbol(l, "tjDecompressHeader3"),
                (usize, *const u8, usize, *mut i32, *mut i32, *mut i32, *mut i32) -> i32,
                t,
                bytes.as_ptr(),
                bytes.len(),
                &mut w,
                &mut h,
                &mut s,
                &mut cs
            ) == 0
                && w > 0
                && h > 0;
            let mut picture = Pic {
                opaque: true,
                ..Pic::new(if ok { w } else { 0 }, h)
            };
            if ok {
                c!(
                    symbol(l, "tjDecompress2"),
                    (usize, *const u8, usize, *mut u32, i32, i32, i32, i32, i32) -> i32,
                    t,
                    bytes.as_ptr(),
                    bytes.len(),
                    picture.pixels.as_mut_ptr(),
                    w,
                    w * 4,
                    h,
                    3,
                    0
                );
                for v in &mut picture.pixels {
                    *v |= 0xff00_0000;
                }
            }
            c!(symbol(l, "tjDestroy"), (usize) -> i32, t);
            ok.then_some(picture)
        },
        (_, w, h) => unsafe {
            let mut picture = Pic::new(w, h);
            if c!(
                symbol(webp_lib(), "WebPDecodeBGRAInto"),
                (*const u8, usize, *mut u32, usize, i32) -> usize,
                bytes.as_ptr(),
                bytes.len(),
                picture.pixels.as_mut_ptr(),
                picture.pixels.len() * 4,
                w * 4
            ) == 0
            {
                return None;
            }
            picture.opaque = picture.pixels.iter().all(|v| v >> 24 == 255);
            if !picture.opaque {
                for v in &mut picture.pixels {
                    *v = premul(*v >> 16 & 255, *v >> 8 & 255, *v & 255, *v >> 24);
                }
            }
            Some(picture)
        },
    }
}

pub fn to_jpeg(picture: &Pic, quality: f64, under: [f64; 3]) -> Option<Vec<u8>> {
    let l = jpeg_lib();
    if l == 0 {
        return None;
    }
    let u: Vec<u32> = under.iter().map(|v| (v * 255.0).round() as u32).collect();
    let px: Vec<u32> = if picture.opaque {
        picture.pixels.clone()
    } else {
        picture
            .pixels
            .iter()
            .map(|value| {
                let k = 255 - (value >> 24);
                let m = |s: u32, c: u32| ((value >> s & 255) + c * k / 255).min(255) << s;
                m(16, u[0]) | m(8, u[1]) | m(0, u[2])
            })
            .collect()
    };
    unsafe {
        let t = c!(symbol(l, "tjInitCompress"), () -> usize,);
        let (mut pointer, mut n) = (0usize, 0usize);
        let result = c!(
            symbol(l, "tjCompress2"),
            (usize, *const u32, i32, i32, i32, i32, *mut usize, *mut usize, i32, i32, i32) -> i32,
            t,
            px.as_ptr(),
            picture.w,
            picture.w * 4,
            picture.h,
            3,
            &mut pointer,
            &mut n,
            if quality > 0.9 { 0 } else { 2 },
            (quality * 100.0).round().clamp(1.0, 100.0) as i32,
            0
        );
        let list =
            (result == 0).then(|| std::slice::from_raw_parts(pointer as *const u8, n).to_vec());
        c!(symbol(l, "tjFree"), (usize) -> (), pointer);
        c!(symbol(l, "tjDestroy"), (usize) -> i32, t);
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Pic {
        let mut p = Pic::new(37, 23);
        for (i, v) in p.pixels.iter_mut().enumerate() {
            let i = i as u32;
            *v = premul(i * 7 & 255, i * 3 & 255, i & 255, 255 - (i & 1) * 100);
        }
        p
    }

    #[test]
    fn unpacking() {
        assert_eq!(crc32(0, b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(crc32(0, b"1234"), b"56789"), 0xcbf4_3926);
        assert_eq!(
            inflate(&[1, 3, 0, 252, 255, b'a', b'b', b'c'], 9).unwrap(),
            b"abc"
        );
        assert_eq!(
            inflate(&[75, 76, 74, 78, 73, 77, 75, 68, 34, 1], 18).unwrap(),
            b"abcdefabcdefabcdef"
        );
        const MAKE: &str = r#"
import random, sys, zlib

r = random.Random(5)
d = bytes(r.choice(b'aaaaabcdefgh') for _ in range(1500000))
d += r.randbytes(300000) + b'x' * 2500000
c = zlib.compressobj(9, zlib.DEFLATED, -15)
sys.stdout.buffer.write(zlib.crc32(d).to_bytes(4, 'little') + c.compress(d) + c.flush())
"#;
        let Some(z) = std::process::Command::new("python3")
            .args(["-c", MAKE])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| o.stdout)
        else {
            return;
        };
        let sum = u32::from_le_bytes(z[..4].try_into().unwrap());
        let z = &z[4..];
        let all = inflate(z, 5 << 20).unwrap();
        assert_eq!(all.len(), 4_300_000);
        assert_eq!(crc32(0, &all), sum);
        let (mut n, mut c, mut parts) = (0, 0, 0);
        inflate_to(z, &mut |b| {
            c = crc32(c, b);
            n += b.len();
            parts += 1;
            Some(())
        })
        .unwrap();
        assert_eq!((n, c), (all.len(), sum));
        assert!(parts >= 4);
        assert!(inflate(z, 4_299_999).is_none());
        assert!(inflate(&z[..z.len() - 9], 5 << 20).is_none());
        assert!(inflate_to(z, &mut |_| None).is_none());
        let mut r = 7u64;
        for _ in 0..300 {
            r = r.wrapping_mul(6364136223846793005).wrapping_add(1);
            let mut b = z[..3000].to_vec();
            for k in 0..3 {
                let i = (r >> (20 + k * 7)) as usize % 200;
                b[i] ^= (r >> (40 + k)) as u8;
            }
            inflate(&b, 1 << 20);
        }
    }

    #[test]
    fn pictures() {
        let p = sample();
        let q = png(&to_png(&p)).unwrap();
        assert_eq!((q.w, q.h), (37, 23));
        assert!(p
            .pixels
            .iter()
            .zip(&q.pixels)
            .all(|(a, b)| (0..4).all(|k| (a >> k * 8 & 255).abs_diff(b >> k * 8 & 255) <= 2)));
        let mut o = p.clone();
        for v in &mut o.pixels {
            *v |= 0xff00_0000;
        }
        o.opaque = true;
        assert_eq!(png(&to_png(&o)).unwrap(), o);
        let j = to_jpeg(&o, 0.95, [1.0; 3]).unwrap();
        assert_eq!(peek(&j), Some(("public.jpeg", 37, 23)));
        assert_eq!(read(&j).unwrap().w, 37);
        assert_eq!(orientation(&j), 1);
        for f in std::env::var("PICTURES")
            .unwrap_or_default()
            .split_whitespace()
        {
            let b = std::fs::read(f).unwrap();
            let p = read(&b).unwrap_or_else(|| panic!("{f}"));
            println!("{f} {}x{} {:?}", p.w, p.h, p.opaque);
            std::fs::write(
                format!(
                    "{}/{}.out.png",
                    std::env::var("OUT").unwrap(),
                    f.rsplit('/').next().unwrap()
                ),
                to_png(&p),
            )
            .unwrap();
        }
    }
}
