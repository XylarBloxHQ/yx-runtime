use std::borrow::Cow;
use std::cell::{Cell, UnsafeCell};
use std::ffi::{c_char, CStr};

use super::base::CFAllocatorDeallocate;
use super::*;

pub enum Body {
    A(Vec<u8>),
    W(Vec<u16>),
}

#[derive(Clone)]
pub enum Chars<'a> {
    A(&'a [u8]),
    W(&'a [u16]),
    O(Vec<u16>),
}

#[derive(Default)]
pub struct Str {
    body: UnsafeCell<Body>,
    utf8: AtomicUsize,
    hash: AtomicUsize,
    fixed: Cell<bool>,
}

impl Default for Body {
    fn default() -> Self {
        Body::A(vec![])
    }
}

impl Drop for Str {
    fn drop(&mut self) {
        let utf8 = *self.utf8.get_mut();
        if utf8 != 0 {
            unsafe {
                crate::sys::free(utf8 as *mut _);
            }
        }
    }
}

impl<'a> Chars<'a> {
    pub fn len(&self) -> usize {
        match self {
            Chars::A(b) => b.len(),
            Chars::W(w) => w.len(),
            Chars::O(w) => w.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn unit_at(&self, i: usize) -> u16 {
        match self {
            Chars::A(b) => b[i] as u16,
            Chars::W(w) => w[i],
            Chars::O(w) => w[i],
        }
    }

    pub fn cut(&self, a: usize, count: usize) -> Chars<'_> {
        match self {
            Chars::A(b) => Chars::A(&b[a..a + count]),
            Chars::W(w) => Chars::W(&w[a..a + count]),
            Chars::O(w) => Chars::W(&w[a..a + count]),
        }
    }

    pub fn units(&self) -> impl DoubleEndedIterator<Item = u16> + '_ {
        (0..self.len()).map(|i| self.unit_at(i))
    }

    pub fn wide(&self) -> Vec<u16> {
        match self {
            Chars::A(b) => b.iter().map(|c| *c as u16).collect(),
            Chars::W(w) => w.to_vec(),
            Chars::O(w) => w.clone(),
        }
    }

    pub fn narrow(&self) -> bool {
        match self {
            Chars::A(_) => true,
            _ => self.units().all(|c| c < 128),
        }
    }

    pub fn str(&self) -> Cow<'_, str> {
        match self {
            Chars::A(b) => Cow::Borrowed(unsafe { std::str::from_utf8_unchecked(b) }),
            Chars::W(w) => String::from_utf16_lossy(w).into(),
            Chars::O(w) => String::from_utf16_lossy(w).into(),
        }
    }

    pub fn same(&self, chars: &Chars) -> bool {
        match (self, chars) {
            (Chars::A(a), Chars::A(b)) => a == b,
            (Chars::W(a), Chars::W(b)) => a == b,
            _ => self.len() == chars.len() && self.units().eq(chars.units()),
        }
    }

    pub fn points(&self) -> impl Iterator<Item = (usize, u32)> + '_ {
        let mut i = 0;
        std::iter::from_fn(move || {
            if i >= self.len() {
                return None;
            }
            let (c, n) = self.point(i);
            i += n;
            Some((i - n, c))
        })
    }

    pub fn point(&self, i: usize) -> (u32, usize) {
        let unit = self.unit_at(i) as u32;
        if unit & 0xfc00 == 0xd800 && i + 1 < self.len() {
            let bits = self.unit_at(i + 1) as u32;
            if bits & 0xfc00 == 0xdc00 {
                return (0x10000 + ((unit & 0x3ff) << 10 | bits & 0x3ff), 2);
            }
        }
        (unit, 1)
    }

    pub fn hash(&self) -> usize {
        let count = self.len();
        let mut h = count as u64 ^ 0x9e37_79b9_7f4a_7c15;
        let mut add = |range: std::ops::Range<usize>| match self {
            Chars::A(bytes) => {
                for c in &bytes[range] {
                    h = (h ^ *c as u64).wrapping_mul(0x100_0000_01b3);
                }
            }
            _ => {
                for i in range {
                    h = (h ^ self.unit_at(i) as u64).wrapping_mul(0x100_0000_01b3);
                }
            }
        };
        if count <= 96 {
            add(0..count);
        } else {
            add(0..32);
            add(count / 2 - 16..count / 2 + 16);
            add(count - 32..count);
        }
        (h ^ h >> 32) as usize
    }
}

impl Body {
    pub fn chars(&self) -> Chars<'_> {
        match self {
            Body::A(v) => Chars::A(&v[..v.len().saturating_sub(1)]),
            Body::W(v) => Chars::W(v),
        }
    }

    pub fn text(text: &str) -> Body {
        if text.is_ascii() {
            let mut bytes = Vec::with_capacity(text.len() + 1);
            bytes.extend_from_slice(text.as_bytes());
            bytes.push(0);
            Body::A(bytes)
        } else {
            Body::W(text.encode_utf16().collect())
        }
    }

    pub fn units(w: &[u16]) -> Body {
        if w.iter().all(|c| *c < 128) {
            Body::A(w.iter().map(|c| *c as u8).chain([0]).collect())
        } else {
            Body::W(w.to_vec())
        }
    }

    pub fn from_chars(chars: &Chars) -> Body {
        match chars {
            Chars::A(bytes) => {
                let mut data = Vec::with_capacity(bytes.len() + 1);
                data.extend_from_slice(bytes);
                data.push(0);
                Body::A(data)
            }
            Chars::W(w) => Body::units(w),
            Chars::O(w) => Body::units(w),
        }
    }

    pub fn splice(&mut self, at: usize, count: usize, chars: &Chars) {
        if let Body::A(bytes) = self {
            if chars.narrow() {
                let end = at + 1 == bytes.len().max(1) && count == 0;
                if end {
                    bytes.pop();
                }
                match chars {
                    Chars::A(b) if end => bytes.extend_from_slice(b),
                    Chars::A(b) => {
                        bytes.splice(at..at + count, b.iter().copied());
                    }
                    _ => {
                        bytes.splice(at..at + count, chars.units().map(|c| c as u8));
                    }
                }
                if end {
                    bytes.push(0);
                }
                return;
            }
            *self = Body::W(
                bytes[..bytes.len().saturating_sub(1)]
                    .iter()
                    .map(|c| *c as u16)
                    .collect(),
            );
        }
        if let Body::W(w) = self {
            match chars {
                Chars::W(x) if at == w.len() => w.extend_from_slice(x),
                _ => {
                    w.splice(at..at + count, chars.units());
                }
            }
        }
    }

    pub fn push(&mut self, c: &Chars) {
        let n = self.chars().len();
        self.splice(n, 0, c);
    }

    pub fn push_str(&mut self, text: &str) {
        if text.is_ascii() {
            self.push(&Chars::A(text.as_bytes()));
        } else {
            self.push(&Chars::O(wide(text)));
        }
    }
}

unsafe fn is_const(o: Id) -> bool {
    isa(o) == cls!("__NSCFConstantString")
}

pub unsafe fn chars(object: Id) -> Chars<'static> {
    if object == 0 {
        return Chars::A(&[]);
    }
    if is_const(object) {
        let (flags, pointer, n): (u32, usize, usize) = (
            read_at(object + 8),
            read_at(object + 16),
            read_at(object + 24),
        );
        return if n == 0 {
            Chars::A(&[])
        } else if flags & 0x10 != 0 {
            Chars::W(std::slice::from_raw_parts(pointer as *const u16, n))
        } else {
            Chars::A(std::slice::from_raw_parts(pointer as *const u8, n))
        };
    }
    if let Some(s) = try_ivars::<Str>(object) {
        return (*s.body.get()).chars();
    }
    if !is!(object, "NSString") {
        return Chars::O(wide(&text(msg!(object, "description", () -> Id))));
    }
    let n = msg!(object, "length", () -> usize);
    let mut list = vec![0u16; n];
    msg!(
        object,
        "getCharacters:range:",
        (*mut u16, Range) -> (),
        list.as_mut_ptr(),
        Range { at: 0, length: n }
    );
    Chars::O(list)
}

pub unsafe fn make(body: Body) -> Id {
    let o = create(cls!("__NSCFString"));
    let string = ivars::<Str>(o);
    *string.body.get() = body;
    string.fixed.set(true);
    o
}

pub unsafe fn from(c: &Chars) -> Id {
    auto(make(Body::from_chars(c)))
}

pub unsafe fn body(b: Body) -> Id {
    auto(make(b))
}

unsafe fn frozen(object: Id) -> Id {
    if is_const(object) || try_ivars::<Str>(object).is_some_and(|s| s.fixed.get()) {
        objc_retain(object)
    } else {
        make(Body::from_chars(&chars(object)))
    }
}

unsafe fn fill(me: Id, body: Option<Body>) -> Id {
    match (body, try_ivars::<Str>(me)) {
        (Some(body), Some(s)) => {
            *s.body.get() = body;
            me
        }
        (None, _) => {
            objc_release(me);
            0
        }
        _ => me,
    }
}

unsafe fn fresh(class: Class, body: Option<Body>) -> Id {
    let Some(b) = body else { return 0 };
    let o = msg!(class, "alloc", () -> Id);
    auto(fill(o, Some(b)))
}

unsafe fn change(me: Id) -> &'static mut Body {
    let Some(string) = try_ivars::<Str>(me) else {
        raise(
            "NSInvalidArgumentException",
            "This string cannot be changed",
        )
    };
    if string.fixed.get() {
        raise(
            "NSInvalidArgumentException",
            "Attempt to mutate immutable object",
        );
    }
    &mut *string.body.get()
}

pub unsafe fn check(range: Range, count: usize, what: &str) {
    if range.at > count || range.length > count - range.at {
        raise(
            "NSRangeException",
            &format!(
                "{what}: Range {{{}, {}}} out of bounds; string length {count}",
                range.at, range.length
            ),
        );
    }
}

unsafe fn need(object: Id, what: &str) {
    if object == 0 {
        raise(
            "NSInvalidArgumentException",
            &format!("{what}: nil argument"),
        );
    }
}

pub unsafe fn utf8(me: Id) -> usize {
    static KEPT: Mutex<Option<HashMap<Id, usize>>> = Mutex::new(None);
    let copy = |chars: &Chars| {
        let cow = chars.str();
        let p = crate::sys::malloc(cow.len() + 1) as *mut u8;
        std::ptr::copy_nonoverlapping(cow.as_ptr(), p, cow.len());
        *p.add(cow.len()) = 0;
        p as usize
    };
    if me == 0 {
        return 0;
    }
    let c = chars(me);
    if c.is_empty() {
        return c"".as_ptr() as usize;
    }
    if is_const(me) {
        if let Chars::A(b) = c {
            return b.as_ptr() as usize;
        }
        return *KEPT
            .lock()
            .unwrap()
            .get_or_insert_default()
            .entry(me)
            .or_insert_with(|| copy(&c));
    }
    match try_ivars::<Str>(me) {
        Some(string) if string.fixed.get() => {
            if let Chars::A(b) = c {
                return b.as_ptr() as usize;
            }
            let utf8 = string.utf8.load(Acquire);
            if utf8 != 0 {
                return utf8;
            }
            let pointer = copy(&c);
            match string.utf8.compare_exchange(0, pointer, AcqRel, Acquire) {
                Ok(_) => pointer,
                Err(o) => {
                    crate::sys::free(pointer as *mut _);
                    o
                }
            }
        }
        _ => {
            let mut v = c.str().into_owned().into_bytes();
            v.push(0);
            bytes(own(v)).as_ptr() as usize
        }
    }
}

const MACROMAN: &str = "ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü†°¢£§•¶ß®©™´¨≠ÆØ∞±≤≥¥µ∂∑∏π∫ªºΩæø¿¡¬√ƒ≈∆«»…\u{a0}ÀÃÕŒœ–—“”‘’÷◊ÿŸ⁄€‹›ﬁﬂ‡·‚„‰ÂÊÁËÈÍÎÏÌÓÔ\u{f8ff}ÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ";
const CP1252: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";

pub fn decode(bytes: &[u8], enc: usize) -> Option<Body> {
    let table = |text: &str| {
        let t = wide(text);
        Body::W(
            bytes
                .iter()
                .map(|letter| {
                    if *letter >= 0x80 && ((*letter - 0x80) as usize) < t.len() {
                        t[(*letter - 0x80) as usize]
                    } else {
                        *letter as u16
                    }
                })
                .collect(),
        )
    };
    let w16 = |data: &[u8], big: bool| {
        Some(Body::units(
            &data
                .chunks_exact(2)
                .map(|c| {
                    if big {
                        u16::from_be_bytes([c[0], c[1]])
                    } else {
                        u16::from_le_bytes([c[0], c[1]])
                    }
                })
                .collect::<Vec<_>>(),
        ))
    };
    let w32 = |data: &[u8], big: bool| {
        data.chunks_exact(4)
            .map(|c| {
                let c: [u8; 4] = c.try_into().unwrap();
                char::from_u32(if big {
                    u32::from_be_bytes(c)
                } else {
                    u32::from_le_bytes(c)
                })
            })
            .collect::<Option<String>>()
            .map(|s| Body::text(&s))
    };
    match enc {
        1 | 4 | 5 | 2 | 7 | 9 | 11 | 12 | 30 | 0 if bytes.is_ascii() => {
            Some(Body::from_chars(&Chars::A(bytes)))
        }
        1 | 7 => None,
        4 => {
            let b = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
            std::str::from_utf8(b).ok().map(Body::text)
        }
        5 => Some(Body::W(bytes.iter().map(|c| *c as u16).collect())),
        12 => Some(table(CP1252)),
        30 | 0 | 2 => Some(table(MACROMAN)),
        10 => match bytes {
            [0xfe, 0xff, r @ ..] => w16(r, true),
            [0xff, 0xfe, r @ ..] => w16(r, false),
            _ => w16(bytes, false),
        },
        0x9000_0100 => w16(bytes, true),
        0x9400_0100 => w16(bytes, false),
        0x8c00_0100 => match bytes {
            [0, 0, 0xfe, 0xff, r @ ..] => w32(r, true),
            [0xff, 0xfe, 0, 0, r @ ..] => w32(r, false),
            _ => w32(bytes, false),
        },
        0x9800_0100 => w32(bytes, true),
        0x9c00_0100 => w32(bytes, false),
        _ => {
            partly!("text encoding {enc} is not written yet");
            None
        }
    }
}

pub fn encode(chars: &Chars, enc: usize, lossy: bool) -> Option<Vec<u8>> {
    if let (Chars::A(b), 1 | 4 | 5 | 2 | 7 | 9 | 11 | 12 | 30 | 0) = (chars, enc) {
        return Some(b.to_vec());
    }
    let table = |text: &str| -> Option<Vec<u8>> {
        let t: Vec<u32> = text.chars().map(|c| c as u32).collect();
        let mut bytes = vec![];
        for (_, c) in chars.points() {
            bytes.push(if c < 0x80 || t.len() == 32 && (0xa0..0x100).contains(&c) {
                c as u8
            } else if let Some(i) = t.iter().position(|x| *x == c) {
                i as u8 + 0x80
            } else if lossy {
                b'?'
            } else {
                return None;
            });
        }
        Some(bytes)
    };
    match enc {
        4 => match chars {
            Chars::W(w) if !lossy => String::from_utf16(w).ok().map(|s| s.into_bytes()),
            _ => Some(chars.str().into_owned().into_bytes()),
        },
        1 | 5 | 7 => {
            let top = if enc == 5 { 256 } else { 128 };
            let mut bytes = vec![];
            for (_, p) in chars.points() {
                bytes.push(if p < top {
                    p as u8
                } else if lossy {
                    b'?'
                } else {
                    return None;
                });
            }
            Some(bytes)
        }
        12 => table(CP1252),
        30 | 0 | 2 => table(MACROMAN),
        10 => Some(
            [0xff, 0xfe]
                .into_iter()
                .chain(chars.units().flat_map(|c| c.to_le_bytes()))
                .collect(),
        ),
        0x9400_0100 => Some(chars.units().flat_map(|c| c.to_le_bytes()).collect()),
        0x9000_0100 => Some(chars.units().flat_map(|c| c.to_be_bytes()).collect()),
        0x8c00_0100 => Some(
            [0xff, 0xfe, 0, 0]
                .into_iter()
                .chain(chars.points().flat_map(|c| c.1.to_le_bytes()))
                .collect(),
        ),
        0x9c00_0100 => Some(chars.points().flat_map(|c| c.1.to_le_bytes()).collect()),
        0x9800_0100 => Some(chars.points().flat_map(|c| c.1.to_be_bytes()).collect()),
        _ => {
            partly!("text encoding {enc} is not written yet");
            None
        }
    }
}

const ENC: &[(u32, usize)] = &[
    (0, 30),
    (0x500, 12),
    (0x201, 5),
    (0xb01, 2),
    (0x600, 1),
    (0x100, 10),
    (0x0800_0100, 4),
    (0xbff, 7),
    (0x1000_0100, 0x9000_0100),
    (0x1400_0100, 0x9400_0100),
    (0x0c00_0100, 0x8c00_0100),
    (0x1800_0100, 0x9800_0100),
    (0x1c00_0100, 0x9c00_0100),
    (0x202, 9),
    (0x501, 15),
    (0x502, 11),
    (0x420, 8),
    (0x920, 3),
];

pub fn from_cf(e: u32) -> usize {
    ENC.iter().find(|x| x.0 == e).map_or(usize::MAX, |x| x.1)
}

const ACCENTS: &str = "AÀÁÂÃÄÅĀĂĄǍ CÇĆĈĊČ DĎ EÈÉÊËĒĔĖĘĚ GĜĞĠĢ HĤ IÌÍÎÏĨĪĬĮİǏ JĴ KĶ LĹĻĽ NÑŃŅŇ \
                       OÒÓÔÕÖŌŎŐǑ RŔŖŘ SŚŜŞŠ TŢŤ UÙÚÛÜŨŪŬŮŰŲǓ WŴ YÝŶŸ ZŹŻŽ aàáâãäåāăąǎ cçćĉċč dď \
                       eèéêëēĕėęě gĝğġģ hĥ iìíîïĩīĭįǐ jĵ kķ lĺļľ nñńņň oòóôõöōŏőǒ rŕŗř sśŝşš tţť \
                       uùúûüũūŭůűųǔ wŵ yýÿŷ zźżž";
fn plain(letter: char) -> char {
    if (letter as u32) < 0xc0 {
        return letter;
    }

    static T: OnceLock<HashMap<char, char>> = OnceLock::new();
    *T.get_or_init(|| {
        ACCENTS
            .split(' ')
            .flat_map(|g| {
                let b = g.chars().next().unwrap();
                g.chars().skip(1).map(move |c| (c, b))
            })
            .collect()
    })
    .get(&letter)
    .unwrap_or(&letter)
}

fn mark(c: u32) -> bool {
    matches!(
        c,
        0x300..=0x36f | 0x483..=0x489 | 0x591..=0x5bd | 0x610..=0x61a | 0x64b..=0x65f
            | 0x900..=0x903 | 0x93a..=0x94f | 0x1ab0..=0x1aff | 0x1dc0..=0x1dff | 0x200d
            | 0x20d0..=0x20ff | 0x3099 | 0x309a | 0xfe00..=0xfe0f | 0xfe20..=0xfe2f
            | 0x1f3fb..=0x1f3ff | 0xe0020..=0xe007f | 0xe0100..=0xe01ef
    )
}

fn fold(c: u32, o: usize) -> u32 {
    let Some(mut letter) = char::from_u32(c) else {
        return c;
    };
    if o & 128 != 0 {
        letter = plain(letter);
    }
    if o & 1 != 0 {
        if letter.is_ascii() {
            letter = letter.to_ascii_lowercase();
        } else {
            let mut l = letter.to_lowercase();
            if l.len() == 1 {
                letter = l.next().unwrap();
            }
        }
    }
    letter as u32
}

pub fn compare(chars: &Chars, b: &Chars, o: usize) -> isize {
    if let (Chars::A(a), Chars::A(b), 0) = (chars, b, o & !(2 | 512)) {
        return a.cmp(b) as isize;
    }
    let digit = |c: &Chars, i: usize| i < c.len() && (48..58).contains(&c.unit_at(i));
    let (mut i, mut j) = (0, 0);
    while i < chars.len() && j < b.len() {
        if o & 64 != 0 && digit(chars, i) && digit(b, j) {
            let run = |c: &Chars, mut i: usize| {
                while digit(c, i) && c.unit_at(i) == 48 {
                    i += 1;
                }
                let s = i;
                while digit(c, i) {
                    i += 1;
                }
                (s, i)
            };
            let ((s, e), (t, f)) = (run(chars, i), run(b, j));
            let order = (e - s)
                .cmp(&(f - t))
                .then_with(|| chars.cut(s, e - s).units().cmp(b.cut(t, f - t).units()));
            if order.is_ne() {
                return order as isize;
            }
            i = e;
            j = f;
            continue;
        }
        let ((x, n), (y, m)) = (chars.point(i), b.point(j));
        if o & 128 != 0 {
            if mark(x) {
                i += n;
                continue;
            }
            if mark(y) {
                j += m;
                continue;
            }
        }
        let order = fold(x, o).cmp(&fold(y, o));
        if order.is_ne() {
            return order as isize;
        }
        i += n;
        j += m;
    }
    let order = (chars.len() - i).cmp(&(b.len() - j));
    if order.is_eq() && o & 512 != 0 {
        return compare(chars, b, 0);
    }
    order as isize
}

pub fn compare_local(chars: &Chars, b: &Chars, o: usize) -> isize {
    let result = compare(chars, b, o | 129);
    if result != 0 {
        return result;
    }
    let r = compare(chars, b, o | 1);
    if r != 0 || o & 1 != 0 {
        return r;
    }
    -compare(chars, b, o)
}

pub fn find(h: &Chars, chars: &Chars, o: usize, range: Range) -> Range {
    if chars.is_empty() || range.length == 0 {
        return NONE;
    }
    let end = range.at + range.length;
    if o & (1 | 128 | 8) == 0 {
        if chars.len() > range.length {
            return NONE;
        }
        if let (Chars::A(h), Chars::A(bytes)) = (h, chars) {
            let (h, name) = unsafe {
                (
                    std::str::from_utf8_unchecked(&h[range.at..end]),
                    std::str::from_utf8_unchecked(bytes),
                )
            };
            return if o & 4 != 0 {
                h.rfind(name)
            } else {
                h.find(name)
            }
            .map_or(NONE, |i| Range {
                at: range.at + i,
                length: name.len(),
            });
        }
        if matches!(h, Chars::A(_)) && !chars.narrow() {
            return NONE;
        }
        let first = chars.unit_at(0);
        let hit = |i: &usize| h.unit_at(*i) == first && h.cut(*i, chars.len()).same(chars);
        let mut all = range.at..end - chars.len() + 1;
        return if o & 4 != 0 {
            all.rfind(hit)
        } else {
            all.find(hit)
        }
        .map_or(NONE, |at| Range {
            at,
            length: chars.len(),
        });
    }

    let hit = |s: usize| -> Option<usize> {
        let (mut i, mut j) = (s, 0);
        while j < chars.len() {
            if i >= end {
                return None;
            }
            let ((x, a), (y, b)) = (h.point(i), chars.point(j));
            if o & 128 != 0 {
                if mark(y) {
                    j += b;
                    continue;
                }
                if mark(x) && i > s {
                    i += a;
                    continue;
                }
            }
            if x != y && fold(x, o) != fold(y, o) {
                return None;
            }
            i += a;
            j += b;
        }
        if o & 128 != 0 {
            while i < end {
                let (x, a) = h.point(i);
                if !mark(x) {
                    break;
                }
                i += a;
            }
        }
        Some(i - s)
    };
    if o & 8 != 0 {
        if o & 4 != 0 {
            return (range.at..end)
                .find_map(|s| {
                    hit(s)
                        .filter(|k| s + k == end)
                        .map(|n| Range { at: s, length: n })
                })
                .unwrap_or(NONE);
        }
        return hit(range.at).map_or(NONE, |n| Range {
            at: range.at,
            length: n,
        });
    }
    if o & 4 != 0 {
        (range.at..end)
            .rev()
            .find_map(|s| hit(s).map(|n| Range { at: s, length: n }))
    } else {
        (range.at..end).find_map(|s| hit(s).map(|n| Range { at: s, length: n }))
    }
    .unwrap_or(NONE)
}

unsafe fn find_in(me: Id, what: Id, o: usize, range: Range) -> Range {
    need(what, "-[NSString rangeOfString:options:range:]");
    let h = chars(me);
    check(range, h.len(), "-[NSString rangeOfString:options:range:]");
    if o & 1024 != 0 {
        partly!("searching text by pattern is not written yet");
        return NONE;
    }
    find(&h, &chars(what), o, range)
}

unsafe fn whole(me: Id) -> Range {
    Range {
        at: 0,
        length: chars(me).len(),
    }
}

pub fn cluster(chars: &Chars, i: usize) -> Range {
    let joined = |i: usize| -> bool {
        let (p, _) = chars.point(i);
        if mark(p) || (0xdc00..0xe000).contains(&p) {
            return true;
        }
        if i > 0 {
            let unit = chars.unit_at(i - 1) as u32;
            if unit == 0x200d || p == 10 && unit == 13 {
                return true;
            }
            if (0x1f1e6..0x1f200).contains(&p) {
                let mut k = 0;
                let mut j = i;
                while j >= 2 && (0x1f1e6..0x1f200).contains(&chars.point(j - 2).0) {
                    k += 1;
                    j -= 2;
                }
                return k % 2 == 1;
            }
        }
        false
    };
    let mut a = i;
    while a > 0 && joined(a) {
        a -= 1;
    }
    let mut e = i + 1;
    while e < chars.len() && joined(e) {
        e += 1;
    }
    Range {
        at: a,
        length: e - a,
    }
}

pub fn line(chars: &Chars, range: Range, paragraph: bool) -> (usize, usize, usize) {
    let brk = |u: u16| matches!(u, 10 | 13 | 0x2029) || !paragraph && matches!(u, 0x85 | 0x2028);
    let count = chars.len();
    let mut s = range.at;
    if s > 0 && s < count && chars.unit_at(s) == 10 && chars.unit_at(s - 1) == 13 {
        s -= 1;
    }
    while s > 0 && !brk(chars.unit_at(s - 1)) {
        s -= 1;
    }
    let mut e = if range.length > 0 {
        range.at + range.length - 1
    } else {
        range.at
    };
    if e > 0 && e < count && chars.unit_at(e) == 10 && chars.unit_at(e - 1) == 13 {
        e -= 1;
    }
    while e < count && !brk(chars.unit_at(e)) {
        e += 1;
    }
    let ce = e;
    if e < count {
        e += if chars.unit_at(e) == 13 && e + 1 < count && chars.unit_at(e + 1) == 10 {
            2
        } else {
            1
        };
    }
    (s, e, ce)
}

fn space(c: u16) -> bool {
    c == 32 || (9..14).contains(&c)
}

fn parse_int(chars: &Chars) -> i64 {
    let mut rest = chars.units().skip_while(|c| space(*c)).peekable();
    let neg = match rest.peek() {
        Some(45) => {
            rest.next();
            true
        }
        Some(43) => {
            rest.next();
            false
        }
        _ => false,
    };
    let mut v = 0i128;
    for letter in rest {
        if !(48..58).contains(&letter) {
            break;
        }
        v = (v * 10 + (letter - 48) as i128).min(1 << 64);
    }
    (if neg { -v } else { v }).clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

pub fn parse_double(text: &str) -> (f64, usize) {
    let bytes = text.as_bytes();
    let g = |i: usize| bytes.get(i).copied().unwrap_or(0);
    let mut i = 0;
    while space(g(i) as u16) {
        i += 1;
    }
    let st = i;
    if matches!(g(i), b'+' | b'-') {
        i += 1;
    }
    let d = i;
    while g(i).is_ascii_digit() {
        i += 1;
    }
    let mut n = i - d;
    if g(i) == b'.' {
        let k = i + 1;
        let mut j = k;
        while g(j).is_ascii_digit() {
            j += 1;
        }
        n += j - k;
        if n > 0 {
            i = j;
        }
    }
    if n == 0 {
        return (0.0, 0);
    }
    if matches!(g(i), b'e' | b'E') {
        let mut j = i + 1;
        if matches!(g(j), b'+' | b'-') {
            j += 1;
        }
        if g(j).is_ascii_digit() {
            while g(j).is_ascii_digit() {
                j += 1;
            }
            i = j;
        }
    }
    (text[st..i].parse().unwrap_or(0.0), i)
}

fn capital(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut start = true;
    for letter in text.chars() {
        if letter.is_alphabetic() {
            if start {
                out.extend(letter.to_uppercase());
            } else {
                out.extend(letter.to_lowercase());
            }
            start = false;
        } else {
            out.push(letter);
            if !(letter.is_numeric() || letter == '\'' || letter == '’') {
                start = true;
            }
        }
    }
    out
}

pub fn last_part(path: &str) -> &str {
    let text = path.trim_end_matches('/');
    if text.is_empty() {
        return if path.is_empty() { "" } else { "/" };
    }
    text.rsplit('/').next().unwrap()
}

pub fn parent(path: &str) -> &str {
    let text = path.trim_end_matches('/');
    if text.is_empty() {
        return if path.is_empty() { "" } else { "/" };
    }
    match text.rfind('/') {
        Some(i) => {
            let q = text[..i].trim_end_matches('/');
            if q.is_empty() {
                "/"
            } else {
                q
            }
        }
        None => "",
    }
}

pub fn extension(path: &str) -> &str {
    let line = last_part(path);
    match line.rfind('.') {
        Some(i) if i > 0 && i + 1 < line.len() && !line[i + 1..].contains(' ') => &line[i + 1..],
        _ => "",
    }
}

pub fn without_extension(path: &str) -> &str {
    let text = path.trim_end_matches('/');
    if text.is_empty() {
        return path;
    }
    let e = extension(text);
    if e.is_empty() {
        text
    } else {
        &text[..text.len() - e.len() - 1]
    }
}

pub fn join(a: &str, b: &str) -> String {
    let mut out = String::with_capacity(a.len() + b.len() + 1);
    for letter in a
        .chars()
        .chain(if a.is_empty() { None } else { Some('/') })
        .chain(b.chars())
    {
        if letter != '/' || !out.ends_with('/') {
            out.push(letter);
        }
    }
    if out.len() > 1 && out.ends_with('/') {
        out.pop();
    }
    out
}

pub fn expand(path: &str) -> String {
    if path == "~" || path.starts_with("~/") {
        join(&home(), &path[1..])
    } else {
        path.into()
    }
}

pub fn home() -> String {
    static H: OnceLock<String> = OnceLock::new();
    H.get_or_init(|| {
        let h = std::env::var("YX_HOME").unwrap_or_else(|_| {
            format!(
                "{}/.local/share/yx/home",
                std::env::var("HOME").unwrap_or("/tmp".into())
            )
        });
        std::fs::create_dir_all(format!("{h}/Library/Preferences")).ok();
        h
    })
    .clone()
}

pub fn standard(path: &str) -> String {
    let p = expand(path);
    let abs = p.starts_with('/');
    let mut list: Vec<&str> = vec![];
    for x in p.split('/') {
        match x {
            "" | "." => {}
            ".." if abs || list.last().is_some_and(|l| *l != "..") => {
                list.pop();
            }
            x => list.push(x),
        }
    }
    let rest = list.join("/");
    if abs {
        format!("/{rest}")
    } else {
        rest
    }
}

pub fn percent_encode(text: &str, keep: &dyn Fn(u32) -> bool) -> String {
    let mut out = String::with_capacity(text.len());
    for letter in text.chars() {
        if letter.is_ascii() && keep(letter as u32) {
            out.push(letter);
        } else {
            let mut b = [0; 4];
            for x in letter.encode_utf8(&mut b).bytes() {
                out.push('%');
                for d in [x >> 4, x & 15] {
                    out.push(b"0123456789ABCDEF"[d as usize] as char);
                }
            }
        }
    }
    out
}

pub fn percent_decode(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let h = |k: usize| bytes.get(k).and_then(|c| (*c as char).to_digit(16));
            out.push((h(i + 1)? << 4 | h(i + 2)?) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Some(out)
}

unsafe fn split(me: Id, by: Id) -> Id {
    need(by, "-[NSString componentsSeparatedByString:]");
    let (h, n) = (chars(me), chars(by));
    let (mut list, mut a) = (vec![], 0);
    loop {
        let range = find(
            &h,
            &n,
            2,
            Range {
                at: a,
                length: h.len() - a,
            },
        );
        let e = if range.at == NOT_FOUND {
            h.len()
        } else {
            range.at
        };
        list.push(make(Body::from_chars(&h.cut(a, e - a))));
        if range.at == NOT_FOUND {
            break;
        }
        a = e + range.length;
    }
    owned_array(list)
}

unsafe fn replaced(me: Id, a: Id, b: Id, o: usize, range: Range) -> (Option<Body>, usize) {
    const W: &str = "-[NSString stringByReplacingOccurrencesOfString:withString:options:range:]";
    need(a, W);
    need(b, W);
    let h = chars(me);
    check(range, h.len(), W);
    let end = range.at + range.length;
    let n = chars(a);
    let w = chars(b);
    let mut out = Body::default();
    let (mut done, mut at, mut k) = (0, range.at, 0);
    if o & 1024 != 0 {
        partly!("searching text by pattern is not written yet");
        return (None, 0);
    }
    while at < end {
        let f = find(
            &h,
            &n,
            o & !4,
            Range {
                at,
                length: end - at,
            },
        );
        if f.at == NOT_FOUND {
            break;
        }
        out.push(&h.cut(done, f.at - done));
        out.push(&w);
        at = f.at + f.length;
        done = at;
        k += 1;
        if o & 8 != 0 {
            break;
        }
    }
    if k == 0 {
        return (None, 0);
    }
    out.push(&h.cut(done, h.len() - done));
    (Some(out), k)
}

pub unsafe fn put_error(e: usize, make: impl FnOnce() -> Id) {
    if e != 0 {
        write_at(e, make());
    }
}

unsafe fn read_file(path: Id, enc: usize, used: usize, err: usize) -> Option<Body> {
    let p = text(path);
    let bytes = match std::fs::read(&p) {
        Ok(b) => b,
        Err(error) => {
            put_error(err, || file_error(&error, &p, false));
            return None;
        }
    };
    let guess = if enc != 0 {
        enc
    } else if bytes.starts_with(&[0xfe, 0xff]) || bytes.starts_with(&[0xff, 0xfe]) {
        10
    } else if std::str::from_utf8(&bytes).is_ok() {
        4
    } else {
        30
    };
    let body = decode(&bytes, guess);
    if body.is_none() {
        put_error(err, || {
            error_with(
                "NSCocoaErrorDomain",
                261,
                &format!(
                    "The file “{}” couldn’t be opened using the text encoding.",
                    last_part(&p)
                ),
                &[("NSFilePath", path)],
            )
        });
    } else if used != 0 {
        write_at(used, guess);
    }
    body
}

unsafe fn url_path(u: Id) -> Id {
    msg!(u, "path", () -> Id)
}

pub unsafe fn write_file(path: &str, bytes: &[u8], atomic: bool, err: usize) -> bool {
    let r = if atomic {
        let text = format!("{path}.tmp{}", crate::sys::gettid());
        std::fs::write(&text, bytes)
            .and_then(|_| {
                if let Ok(m) = std::fs::metadata(path) {
                    std::fs::set_permissions(&text, m.permissions()).ok();
                }
                std::fs::rename(&text, path)
            })
            .inspect_err(|_| {
                std::fs::remove_file(&text).ok();
            })
    } else {
        std::fs::write(path, bytes)
    };
    match r {
        Ok(_) => true,
        Err(error) => {
            put_error(err, || file_error(&error, path, true));
            false
        }
    }
}

unsafe fn write_text(me: Id, path: &str, atomic: bool, enc: usize, err: usize) -> bool {
    match encode(&chars(me), enc, false) {
        Some(b) => write_file(path, &b, atomic, err),
        None => {
            put_error(err, || {
                error(
                    "NSCocoaErrorDomain",
                    517,
                    "The text cannot be saved in this encoding.",
                )
            });
            false
        }
    }
}

pub unsafe fn raw(pointer: usize, count: usize) -> &'static [u8] {
    if count == 0 || pointer == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(pointer as *const u8, count)
    }
}

unsafe fn raw16(pointer: usize, count: usize) -> Body {
    if count == 0 || pointer == 0 {
        Body::default()
    } else if pointer & 1 == 0 {
        Body::units(std::slice::from_raw_parts(pointer as *const u16, count))
    } else {
        Body::units(
            &(0..count)
                .map(|i| read_at(pointer + i * 2))
                .collect::<Vec<u16>>(),
        )
    }
}

unsafe fn cstr(pointer: *const c_char, what: &str) -> &'static [u8] {
    if pointer.is_null() {
        raise(
            "NSInvalidArgumentException",
            &format!("{what}: NULL cString"),
        );
    }
    CStr::from_ptr(pointer).to_bytes()
}

crate::classes! {
    class NSString: NSObject [()] {
        + "allocWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            let fixed = me == cls!("NSString");
            let o = create(if fixed || me == cls!("NSMutableString") {
                cls!("__NSCFString")
            } else {
                me
            });
            if fixed {
                ivars::<Str>(o).fixed.set(true);
            }
            o
        }

        + "string" "@@:"
        fn(me: Id, s: Sel) -> Id {
            fresh(me, Some(Body::default()))
        }

        + "stringWithString:" "@@:@"
        fn(me: Id, s: Sel, o: Id) -> Id {
            need(o, "+[NSString stringWithString:]");
            if me == cls!("NSString") {
                auto(frozen(o))
            } else {
                fresh(me, Some(Body::from_chars(&chars(o))))
            }
        }

        + "stringWithUTF8String:" "@@:r*"
        fn(me: Id, s: Sel, p: *const c_char) -> Id {
            fresh(me, decode(cstr(p, "+[NSString stringWithUTF8String:]"), 4))
        }

        + "stringWithCString:encoding:" "@@:r*Q"
        fn(me: Id, s: Sel, p: *const c_char, e: usize) -> Id {
            fresh(
                me,
                decode(cstr(p, "+[NSString stringWithCString:encoding:]"), e),
            )
        }

        + "stringWithCString:" "@@:r*"
        fn(me: Id, s: Sel, p: *const c_char) -> Id {
            fresh(me, decode(cstr(p, "+[NSString stringWithCString:]"), 4))
        }

        + "stringWithCString:length:" "@@:r*Q"
        fn(me: Id, s: Sel, p: usize, n: usize) -> Id {
            fresh(me, decode(raw(p, n), 4))
        }

        + "stringWithCharacters:length:" "@@:r^SQ"
        fn(me: Id, s: Sel, p: usize, n: usize) -> Id {
            fresh(me, Some(raw16(p, n)))
        }

        + "stringWithCapacity:" "@@:Q"
        fn(me: Id, s: Sel, n: usize) -> Id {
            fresh(me, Some(Body::default()))
        }

        + "stringWithContentsOfFile:encoding:error:" "@@:@Q^@"
        fn(me: Id, s: Sel, p: Id, e: usize, err: usize) -> Id {
            fresh(me, read_file(p, e, 0, err))
        }

        + "stringWithContentsOfURL:encoding:error:" "@@:@Q^@"
        fn(me: Id, s: Sel, p: Id, e: usize, err: usize) -> Id {
            fresh(me, read_file(url_path(p), e, 0, err))
        }

        + "stringWithContentsOfFile:usedEncoding:error:" "@@:@^Q^@"
        fn(me: Id, s: Sel, p: Id, e: usize, err: usize) -> Id {
            fresh(me, read_file(p, 0, e, err))
        }

        + "stringWithContentsOfURL:usedEncoding:error:" "@@:@^Q^@"
        fn(me: Id, s: Sel, p: Id, e: usize, err: usize) -> Id {
            fresh(me, read_file(url_path(p), 0, e, err))
        }

        + "stringWithContentsOfFile:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            fresh(me, read_file(p, 0, 0, 0))
        }

        + "pathWithComponents:" "@@:@"
        fn(me: Id, s: Sel, a: Id) -> Id {
            string(
                &items(a)
                    .into_iter()
                    .fold(String::new(), |p, x| join(&p, &text(x))),
            )
        }

        + "defaultCStringEncoding" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            30
        }

        + "localizedNameOfStringEncoding:" "@@:Q"
        fn(me: Id, s: Sel, e: usize) -> Id {
            cfstr(match e {
                1 => "Western (ASCII)",
                4 => "Unicode (UTF-8)",
                5 => "Western (ISO Latin 1)",
                10 => "Unicode (UTF-16)",
                12 => "Western (Windows Latin 1)",
                30 => "Western (Mac OS Roman)",
                _ => "",
            })
        }

        + "supportsSecureCoding" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        - "init" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        - "initWithCapacity:" "@@:Q"
        fn(me: Id, s: Sel, n: usize) -> Id {
            fill(me, Some(Body::A(Vec::with_capacity(n.min(1 << 20) + 1))))
        }

        - "initWithString:" "@@:@"
        fn(me: Id, s: Sel, o: Id) -> Id {
            need(o, "-[NSString initWithString:]");
            if try_ivars::<Str>(me).is_some_and(|s| s.fixed.get()) {
                objc_release(me);
                return frozen(o);
            }
            fill(me, Some(Body::from_chars(&chars(o))))
        }

        - "initWithUTF8String:" "@@:r*"
        fn(me: Id, s: Sel, p: *const c_char) -> Id {
            fill(me, decode(cstr(p, "-[NSString initWithUTF8String:]"), 4))
        }

        - "initWithCString:encoding:" "@@:r*Q"
        fn(me: Id, s: Sel, p: *const c_char, e: usize) -> Id {
            fill(
                me,
                decode(cstr(p, "-[NSString initWithCString:encoding:]"), e),
            )
        }

        - "initWithBytes:length:encoding:" "@@:r^vQQ"
        fn(me: Id, s: Sel, p: usize, n: usize, e: usize) -> Id {
            fill(me, decode(raw(p, n), e))
        }

        - "initWithBytesNoCopy:length:encoding:freeWhenDone:" "@@:^vQQc"
        fn(me: Id, s: Sel, p: usize, n: usize, e: usize, f: i8) -> Id {
            let body = decode(raw(p, n), e);
            if f != 0 && body.is_some() {
                crate::mac::free(p);
            }
            fill(me, body)
        }

        - "initWithBytesNoCopy:length:encoding:deallocator:" "@@:^vQQ@?"
        fn(me: Id, s: Sel, p: usize, n: usize, e: usize, f: Id) -> Id {
            let body = decode(raw(p, n), e);
            if f != 0 && body.is_some() {
                crate::call_block!(f, (usize, usize) -> (), p, n);
            }
            fill(me, body)
        }

        - "initWithCharacters:length:" "@@:r^SQ"
        fn(me: Id, s: Sel, p: usize, n: usize) -> Id {
            fill(me, Some(raw16(p, n)))
        }

        - "initWithCharactersNoCopy:length:freeWhenDone:" "@@:^SQc"
        fn(me: Id, s: Sel, p: usize, n: usize, f: i8) -> Id {
            let body = raw16(p, n);
            if f != 0 {
                crate::mac::free(p);
            }
            fill(me, Some(body))
        }

        - "initWithData:encoding:" "@@:@Q"
        fn(me: Id, s: Sel, d: Id, e: usize) -> Id {
            fill(me, decode(bytes(d), e))
        }

        - "initWithContentsOfFile:encoding:error:" "@@:@Q^@"
        fn(me: Id, s: Sel, p: Id, e: usize, err: usize) -> Id {
            fill(me, read_file(p, e, 0, err))
        }

        - "initWithContentsOfURL:encoding:error:" "@@:@Q^@"
        fn(me: Id, s: Sel, p: Id, e: usize, err: usize) -> Id {
            fill(me, read_file(url_path(p), e, 0, err))
        }

        - "initWithContentsOfFile:usedEncoding:error:" "@@:@^Q^@"
        fn(me: Id, s: Sel, p: Id, e: usize, err: usize) -> Id {
            fill(me, read_file(p, 0, e, err))
        }

        - "initWithContentsOfURL:usedEncoding:error:" "@@:@^Q^@"
        fn(me: Id, s: Sel, p: Id, e: usize, err: usize) -> Id {
            fill(me, read_file(url_path(p), 0, e, err))
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            frozen(me)
        }

        - "mutableCopyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            let o = create(cls!("__NSCFString"));
            *ivars::<Str>(o).body.get() = Body::from_chars(&chars(me));
            o
        }

        - "length" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            if is_const(me) {
                read_at(me + 24)
            } else if let Some(s) = try_ivars::<Str>(me) {
                (*s.body.get()).chars().len()
            } else {
                0
            }
        }

        - "characterAtIndex:" "S@:Q"
        fn(me: Id, s: Sel, i: usize) -> u32 {
            if !is_const(me) && try_ivars::<Str>(me).is_none() {
                return 0;
            }
            let c = chars(me);
            if i >= c.len() {
                raise(
                    "NSRangeException",
                    &format!(
                        "-[__NSCFString characterAtIndex:]: Range or index out of bounds: {i} of \
                         {}",
                        c.len()
                    ),
                );
            }
            c.unit_at(i) as u32
        }

        - "getCharacters:" "v@:^S"
        fn(me: Id, s: Sel, o: *mut u16) {
            for (i, c) in chars(me).units().enumerate() {
                *o.add(i) = c;
            }
        }

        - "getCharacters:range:" "v@:^S{_NSRange=QQ}"
        fn(me: Id, s: Sel, o: *mut u16, r: Range) {
            if !is_const(me) && try_ivars::<Str>(me).is_none() {
                for i in 0..r.length {
                    *o.add(i) = msg!(me, "characterAtIndex:", (usize) -> u16, r.at + i);
                }
                return;
            }
            let c = chars(me);
            check(r, c.len(), "-[NSString getCharacters:range:]");
            for (i, c) in c.cut(r.at, r.length).units().enumerate() {
                *o.add(i) = c;
            }
        }

        - "UTF8String" "r*@:"
        fn(me: Id, s: Sel) -> usize {
            utf8(me)
        }

        - "cString" "r*@:"
        fn(me: Id, s: Sel) -> usize {
            utf8(me)
        }

        - "lossyCString" "r*@:"
        fn(me: Id, s: Sel) -> usize {
            utf8(me)
        }

        - "cStringUsingEncoding:" "r*@:Q"
        fn(me: Id, s: Sel, e: usize) -> usize {
            if e == 4 || chars(me).narrow() && matches!(e, 1 | 5 | 12 | 30) {
                return utf8(me);
            }
            match encode(&chars(me), e, false) {
                Some(mut data) => {
                    data.extend([0; 4]);
                    bytes(own(data)).as_ptr() as usize
                }
                None => 0,
            }
        }

        - "getCString:maxLength:encoding:" "c@:*QQ"
        fn(me: Id, s: Sel, o: *mut u8, n: usize, e: usize) -> bool {
            match encode(&chars(me), e, false) {
                Some(bytes) if bytes.len() < n => {
                    std::ptr::copy_nonoverlapping(bytes.as_ptr(), o, bytes.len());
                    *o.add(bytes.len()) = 0;
                    true
                }
                _ => {
                    if n > 0 {
                        *o = 0;
                    }
                    false
                }
            }
        }

        - "getBytes:maxLength:usedLength:encoding:options:range:remainingRange:" "c@:^vQ^QQQ{_NSRange=QQ}^{_NSRange=QQ}"
        fn(
            me: Id,
            s: Sel,
            o: *mut u8,
            max: usize,
            used: *mut usize,
            e: usize,
            opt: usize,
            r: Range,
            left: *mut Range,
        ) -> bool {
            let c = chars(me);
            check(r, c.len(), "-[NSString getBytes:]");
            let end = r.at + r.length;
            let e = if e == 10 { 0x9400_0100 } else { e };
            let (mut i, mut n) = (r.at, 0);
            while i < end {
                let k = c.point(i).1.min(end - i);
                let Some(bytes) = encode(&c.cut(i, k), e, opt & 1 != 0) else {
                    break;
                };
                if !o.is_null() {
                    if n + bytes.len() > max {
                        break;
                    }
                    std::ptr::copy_nonoverlapping(bytes.as_ptr(), o.add(n), bytes.len());
                }
                n += bytes.len();
                i += k;
            }
            if !used.is_null() {
                *used = n;
            }
            if !left.is_null() {
                *left = Range { at: i, length: end - i };
            }
            i > r.at || r.length == 0
        }

        - "lengthOfBytesUsingEncoding:" "Q@:Q"
        fn(me: Id, s: Sel, e: usize) -> usize {
            let c = chars(me);
            if let (Chars::A(b), 4 | 1) = (&c, e) {
                return b.len();
            }
            let n = encode(&c, e, false).map_or(0, |v| v.len());
            if e == 10 {
                n - 2
            } else if e == 0x8c00_0100 {
                n - 4
            } else {
                n
            }
        }

        - "maximumLengthOfBytesUsingEncoding:" "Q@:Q"
        fn(me: Id, s: Sel, e: usize) -> usize {
            chars(me).len()
                * match e {
                    4 => 3,
                    10 | 0x9400_0100 | 0x9000_0100 => 2,
                    0x8c00_0100 | 0x9800_0100 | 0x9c00_0100 => 4,
                    _ => 1,
                }
        }

        - "canBeConvertedToEncoding:" "c@:Q"
        fn(me: Id, s: Sel, e: usize) -> bool {
            encode(&chars(me), e, false).is_some()
        }

        - "fastestEncoding" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            if let Chars::A(_) = chars(me) {
                1
            } else {
                10
            }
        }

        - "smallestEncoding" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            if let Chars::A(_) = chars(me) {
                1
            } else {
                10
            }
        }

        - "dataUsingEncoding:" "@@:Q"
        fn(me: Id, s: Sel, e: usize) -> Id {
            encode(&chars(me), e, false).map_or(0, |v| own(v))
        }

        - "dataUsingEncoding:allowLossyConversion:" "@@:Qc"
        fn(me: Id, s: Sel, e: usize, l: i8) -> Id {
            encode(&chars(me), e, l != 0).map_or(0, |v| own(v))
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            if let Some(string) = try_ivars::<Str>(me).filter(|s| s.fixed.get()) {
                let h = string.hash.load(Relaxed);
                if h != 0 {
                    return h;
                }
                let h = chars(me).hash();
                string.hash.store(h, Relaxed);
                return h;
            }
            chars(me).hash()
        }

        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            me == o || is!(o, "NSString") && chars(me).same(&chars(o))
        }

        - "isEqualToString:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            me == o || o != 0 && chars(me).same(&chars(o))
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        - "stringValue" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        - "classForCoder" "#@:"
        fn(me: Id, s: Sel) -> Class {
            if try_ivars::<Str>(me).is_some_and(|s| !s.fixed.get()) {
                cls!("NSMutableString")
            } else {
                cls!("NSString")
            }
        }

        - "compare:" "q@:@"
        fn(me: Id, s: Sel, o: Id) -> isize {
            if me == o {
                0
            } else {
                compare(&chars(me), &chars(o), 0)
            }
        }

        - "compare:options:" "q@:@Q"
        fn(me: Id, s: Sel, o: Id, k: usize) -> isize {
            compare(&chars(me), &chars(o), k)
        }

        - "compare:options:range:" "q@:@Q{_NSRange=QQ}"
        fn(me: Id, s: Sel, o: Id, k: usize, r: Range) -> isize {
            let c = chars(me);
            check(r, c.len(), "-[NSString compare:options:range:]");
            compare(&c.cut(r.at, r.length), &chars(o), k)
        }

        - "compare:options:range:locale:" "q@:@Q{_NSRange=QQ}@"
        fn(me: Id, s: Sel, o: Id, k: usize, r: Range, l: Id) -> isize {
            let c = chars(me);
            check(r, c.len(), "-[NSString compare:options:range:locale:]");
            (if l == 0 { compare } else { compare_local })(&c.cut(r.at, r.length), &chars(o), k)
        }

        - "caseInsensitiveCompare:" "q@:@"
        fn(me: Id, s: Sel, o: Id) -> isize {
            compare(&chars(me), &chars(o), 1)
        }

        - "localizedCompare:" "q@:@"
        fn(me: Id, s: Sel, o: Id) -> isize {
            compare_local(&chars(me), &chars(o), 0)
        }

        - "localizedCaseInsensitiveCompare:" "q@:@"
        fn(me: Id, s: Sel, o: Id) -> isize {
            compare_local(&chars(me), &chars(o), 1)
        }

        - "localizedStandardCompare:" "q@:@"
        fn(me: Id, s: Sel, o: Id) -> isize {
            compare_local(&chars(me), &chars(o), 64)
        }

        - "hasPrefix:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            let (a, b) = (chars(me), chars(o));
            o != 0 && a.len() >= b.len() && a.cut(0, b.len()).same(&b)
        }

        - "hasSuffix:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            let (a, b) = (chars(me), chars(o));
            o != 0 && a.len() >= b.len() && a.cut(a.len() - b.len(), b.len()).same(&b)
        }

        - "containsString:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            find_in(me, o, 2, whole(me)).at != NOT_FOUND
        }

        - "localizedCaseInsensitiveContainsString:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            find_in(me, o, 1, whole(me)).at != NOT_FOUND
        }

        - "localizedStandardContainsString:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            find_in(me, o, 129, whole(me)).at != NOT_FOUND
        }

        - "localizedStandardRangeOfString:" "{_NSRange=QQ}@:@"
        fn(me: Id, s: Sel, o: Id) -> Range {
            find_in(me, o, 129, whole(me))
        }

        - "rangeOfString:" "{_NSRange=QQ}@:@"
        fn(me: Id, s: Sel, o: Id) -> Range {
            find_in(me, o, 2, whole(me))
        }

        - "rangeOfString:options:" "{_NSRange=QQ}@:@Q"
        fn(me: Id, s: Sel, o: Id, k: usize) -> Range {
            find_in(me, o, k, whole(me))
        }

        - "rangeOfString:options:range:" "{_NSRange=QQ}@:@Q{_NSRange=QQ}"
        fn(me: Id, s: Sel, o: Id, k: usize, r: Range) -> Range {
            find_in(me, o, k, r)
        }

        - "rangeOfString:options:range:locale:" "{_NSRange=QQ}@:@Q{_NSRange=QQ}@"
        fn(me: Id, s: Sel, o: Id, k: usize, r: Range, l: Id) -> Range {
            find_in(me, o, k, r)
        }

        - "rangeOfCharacterFromSet:" "{_NSRange=QQ}@:@"
        fn(me: Id, s: Sel, o: Id) -> Range {
            find_set(&chars(me), o, 0, whole(me))
        }

        - "rangeOfCharacterFromSet:options:" "{_NSRange=QQ}@:@Q"
        fn(me: Id, s: Sel, o: Id, k: usize) -> Range {
            find_set(&chars(me), o, k, whole(me))
        }

        - "rangeOfCharacterFromSet:options:range:" "{_NSRange=QQ}@:@Q{_NSRange=QQ}"
        fn(me: Id, s: Sel, o: Id, k: usize, r: Range) -> Range {
            let c = chars(me);
            check(
                r,
                c.len(),
                "-[NSString rangeOfCharacterFromSet:options:range:]",
            );
            find_set(&c, o, k, r)
        }

        - "rangeOfComposedCharacterSequenceAtIndex:" "{_NSRange=QQ}@:Q"
        fn(me: Id, s: Sel, i: usize) -> Range {
            let c = chars(me);
            if i >= c.len() {
                raise(
                    "NSRangeException",
                    "-[NSString rangeOfComposedCharacterSequenceAtIndex:]: The index is out of \
                     bounds",
                );
            }
            cluster(&c, i)
        }

        - "rangeOfComposedCharacterSequencesForRange:" "{_NSRange=QQ}@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) -> Range {
            let c = chars(me);
            check(
                r,
                c.len(),
                "-[NSString rangeOfComposedCharacterSequencesForRange:]",
            );
            if r.at >= c.len() {
                return r;
            }
            let range = cluster(&c, r.at);
            if r.length == 0 {
                return range;
            }
            let b = cluster(&c, r.at + r.length - 1);
            Range {
                at: range.at,
                length: b.at + b.length - range.at,
            }
        }

        - "commonPrefixWithString:options:" "@@:@Q"
        fn(me: Id, s: Sel, o: Id, k: usize) -> Id {
            let (a, b) = (chars(me), chars(o));
            let n = a
                .points()
                .zip(b.points())
                .take_while(|(x, y)| x.0 == y.0 && fold(x.1, k) == fold(y.1, k))
                .last()
                .map_or(0, |(x, _)| x.0 + a.point(x.0).1);
            from(&a.cut(0, n))
        }

        - "lineRangeForRange:" "{_NSRange=QQ}@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) -> Range {
            let c = chars(me);
            check(r, c.len(), "-[NSString lineRangeForRange:]");
            let l = line(&c, r, false);
            Range {
                at: l.0,
                length: l.1 - l.0,
            }
        }

        - "paragraphRangeForRange:" "{_NSRange=QQ}@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) -> Range {
            let c = chars(me);
            check(r, c.len(), "-[NSString paragraphRangeForRange:]");
            let l = line(&c, r, true);
            Range {
                at: l.0,
                length: l.1 - l.0,
            }
        }

        - "getLineStart:end:contentsEnd:forRange:" "v@:^Q^Q^Q{_NSRange=QQ}"
        fn(me: Id, s: Sel, a: *mut usize, e: *mut usize, ce: *mut usize, r: Range) {
            let c = chars(me);
            check(
                r,
                c.len(),
                "-[NSString getLineStart:end:contentsEnd:forRange:]",
            );
            let l = line(&c, r, false);
            for (p, v) in [(a, l.0), (e, l.1), (ce, l.2)] {
                if !p.is_null() {
                    *p = v;
                }
            }
        }

        - "getParagraphStart:end:contentsEnd:forRange:" "v@:^Q^Q^Q{_NSRange=QQ}"
        fn(me: Id, s: Sel, a: *mut usize, e: *mut usize, ce: *mut usize, r: Range) {
            let c = chars(me);
            check(
                r,
                c.len(),
                "-[NSString getParagraphStart:end:contentsEnd:forRange:]",
            );
            let l = line(&c, r, true);
            for (p, v) in [(a, l.0), (e, l.1), (ce, l.2)] {
                if !p.is_null() {
                    *p = v;
                }
            }
        }

        - "enumerateLinesUsingBlock:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            let c = chars(me);
            let (mut i, mut stop) = (0, 0u8);
            while i < c.len() && stop == 0 {
                let l = line(&c, Range { at: i, length: 0 }, false);
                let t = from(&c.cut(i, l.2 - i));
                crate::call_block!(b, (Id, *mut u8) -> (), t, &mut stop);
                i = l.1;
            }
        }

        - "enumerateSubstringsInRange:options:usingBlock:" "v@:{_NSRange=QQ}Q@?"
        fn(me: Id, s: Sel, r: Range, o: usize, b: Id) {
            let c = chars(me);
            check(
                r,
                c.len(),
                "-[NSString enumerateSubstringsInRange:options:usingBlock:]",
            );
            let end = r.at + r.length;
            let mut list: Vec<(Range, Range)> = vec![];
            let mut i = r.at;
            while i < end {
                match o & 0xff {
                    0 | 1 => {
                        let x = line(&c, Range { at: i, length: 0 }, o & 0xff == 1);
                        let (e, ce) = (x.1.min(end), x.2.min(end));
                        list.push((Range { at: i, length: ce - i }, Range { at: i, length: e - i }));
                        i = e;
                    }
                    2 => {
                        let x = cluster(&c, i);
                        list.push((x, x));
                        i = x.at + x.length;
                    }
                    _ => {
                        let word = |i: usize| {
                            char::from_u32(c.point(i).0)
                                .is_some_and(|c| c.is_alphanumeric() || c == '\'')
                        };
                        while i < end && !word(i) {
                            i += 1;
                        }
                        let a = i;
                        while i < end && word(i) {
                            i += c.point(i).1;
                        }
                        let i = i.min(end);
                        if i > a {
                            list.push((Range { at: a, length: i - a }, Range { at: a, length: i - a }));
                        }
                    }
                }
            }
            if o & 0x100 != 0 {
                list.reverse();
            }
            let mut stop = 0u8;
            for (range, e) in list {
                let t = if o & 0x200 != 0 {
                    0
                } else {
                    from(&c.cut(range.at, range.length))
                };
                crate::call_block!(b, (Id, Range, Range, *mut u8) -> (), t, range, e, &mut stop);
                if stop != 0 {
                    break;
                }
            }
        }

        - "substringFromIndex:" "@@:Q"
        fn(me: Id, s: Sel, i: usize) -> Id {
            let c = chars(me);
            check(
                Range { at: i, length: 0 },
                c.len(),
                "-[NSString substringFromIndex:]",
            );
            from(&c.cut(i, c.len() - i))
        }

        - "substringToIndex:" "@@:Q"
        fn(me: Id, s: Sel, i: usize) -> Id {
            let c = chars(me);
            check(
                Range { at: i, length: 0 },
                c.len(),
                "-[NSString substringToIndex:]",
            );
            from(&c.cut(0, i))
        }

        - "substringWithRange:" "@@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) -> Id {
            let c = chars(me);
            check(r, c.len(), "-[NSString substringWithRange:]");
            from(&c.cut(r.at, r.length))
        }

        - "stringByAppendingString:" "@@:@"
        fn(me: Id, s: Sel, o: Id) -> Id {
            need(o, "-[NSString stringByAppendingString:]");
            let mut b = Body::from_chars(&chars(me));
            b.push(&chars(o));
            body(b)
        }

        - "stringByReplacingOccurrencesOfString:withString:" "@@:@@"
        fn(me: Id, s: Sel, a: Id, b: Id) -> Id {
            match replaced(me, a, b, 2, whole(me)).0 {
                Some(b) => body(b),
                None => auto(frozen(me)),
            }
        }

        - "stringByReplacingOccurrencesOfString:withString:options:range:" "@@:@@Q{_NSRange=QQ}"
        fn(me: Id, s: Sel, a: Id, b: Id, o: usize, r: Range) -> Id {
            match replaced(me, a, b, o, r).0 {
                Some(b) => body(b),
                None => auto(frozen(me)),
            }
        }

        - "stringByReplacingCharactersInRange:withString:" "@@:{_NSRange=QQ}@"
        fn(me: Id, s: Sel, r: Range, o: Id) -> Id {
            let c = chars(me);
            need(
                o,
                "-[NSString stringByReplacingCharactersInRange:withString:]",
            );
            check(
                r,
                c.len(),
                "-[NSString stringByReplacingCharactersInRange:withString:]",
            );
            let mut b = Body::from_chars(&c);
            b.splice(r.at, r.length, &chars(o));
            body(b)
        }

        - "stringByTrimmingCharactersInSet:" "@@:@"
        fn(me: Id, s: Sel, o: Id) -> Id {
            let c = chars(me);
            let (mut a, mut e) = (0, c.len());
            while a < e && in_set(o, c.point(a).0) {
                a += c.point(a).1;
            }
            while e > a {
                let k = if e - a > 1 && c.unit_at(e - 1) & 0xfc00 == 0xdc00 {
                    2
                } else {
                    1
                };
                if !in_set(o, c.point(e - k).0) {
                    break;
                }
                e -= k;
            }
            if a == 0 && e == c.len() {
                return auto(frozen(me));
            }
            from(&c.cut(a, e - a))
        }

        - "stringByPaddingToLength:withString:startingAtIndex:" "@@:Q@Q"
        fn(me: Id, s: Sel, n: usize, p: Id, i: usize) -> Id {
            let c = chars(me);
            if n <= c.len() {
                return from(&c.cut(0, n));
            }
            let p = chars(p);
            if p.is_empty() {
                raise(
                    "NSInvalidArgumentException",
                    "-[NSString stringByPaddingToLength:withString:startingAtIndex:]: empty pad \
                     string",
                );
            }
            let mut w = c.wide();
            let mut k = i;
            while w.len() < n {
                w.push(p.unit_at(k % p.len()));
                k += 1;
            }
            body(Body::units(&w))
        }

        - "componentsSeparatedByString:" "@@:@"
        fn(me: Id, s: Sel, o: Id) -> Id {
            split(me, o)
        }

        - "componentsSeparatedByCharactersInSet:" "@@:@"
        fn(me: Id, s: Sel, o: Id) -> Id {
            let c = chars(me);
            let (mut list, mut a) = (vec![], 0);
            for (i, p) in c.points() {
                if in_set(o, p) {
                    list.push(make(Body::from_chars(&c.cut(a, i - a))));
                    a = i + c.point(i).1;
                }
            }
            list.push(make(Body::from_chars(&c.cut(a, c.len() - a))));
            owned_array(list)
        }

        - "uppercaseString" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&chars(me).str().to_uppercase())
        }

        - "lowercaseString" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&chars(me).str().to_lowercase())
        }

        - "capitalizedString" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&capital(&chars(me).str()))
        }

        - "localizedUppercaseString" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&chars(me).str().to_uppercase())
        }

        - "localizedLowercaseString" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&chars(me).str().to_lowercase())
        }

        - "localizedCapitalizedString" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&capital(&chars(me).str()))
        }

        - "uppercaseStringWithLocale:" "@@:@"
        fn(me: Id, s: Sel, l: Id) -> Id {
            string(&chars(me).str().to_uppercase())
        }

        - "lowercaseStringWithLocale:" "@@:@"
        fn(me: Id, s: Sel, l: Id) -> Id {
            string(&chars(me).str().to_lowercase())
        }

        - "capitalizedStringWithLocale:" "@@:@"
        fn(me: Id, s: Sel, l: Id) -> Id {
            string(&capital(&chars(me).str()))
        }

        - "stringByFoldingWithOptions:locale:" "@@:Q@"
        fn(me: Id, s: Sel, o: usize, l: Id) -> Id {
            string(&folded(&chars(me), o))
        }

        - "precomposedStringWithCanonicalMapping" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&composed(&chars(me)))
        }

        - "precomposedStringWithCompatibilityMapping" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&composed(&chars(me)))
        }

        - "decomposedStringWithCanonicalMapping" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&decomposed(&chars(me)))
        }

        - "decomposedStringWithCompatibilityMapping" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&decomposed(&chars(me)))
        }

        - "doubleValue" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            parse_double(&chars(me).str()).0
        }

        - "floatValue" "f@:"
        fn(me: Id, s: Sel) -> f32 {
            parse_double(&chars(me).str()).0 as f32
        }

        - "intValue" "i@:"
        fn(me: Id, s: Sel) -> i32 {
            parse_int(&chars(me)).clamp(i32::MIN as i64, i32::MAX as i64) as i32
        }

        - "integerValue" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            parse_int(&chars(me))
        }

        - "longLongValue" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            parse_int(&chars(me))
        }

        - "unsignedLongLongValue" "Q@:"
        fn(me: Id, s: Sel) -> u64 {
            let t = chars(me);
            let cow = t.str();
            let rest = cow.trim_start().trim_start_matches('+');
            rest[..rest
                .bytes()
                .position(|c| !c.is_ascii_digit())
                .unwrap_or(rest.len())]
                .parse()
                .unwrap_or(0)
        }

        - "boolValue" "c@:"
        fn(me: Id, s: Sel) -> bool {
            let c = chars(me);
            let mut rest = c.units().skip_while(|c| space(*c)).peekable();
            if matches!(rest.peek(), Some(43 | 45)) {
                rest.next();
            }
            rest.find(|c| *c != 48).is_some_and(|c| {
                c < 128 && matches!(c as u8, b'1'..=b'9' | b'Y' | b'y' | b'T' | b't')
            })
        }

        - "lastPathComponent" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(last_part(&chars(me).str()))
        }

        - "stringByDeletingLastPathComponent" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(parent(&chars(me).str()))
        }

        - "pathExtension" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(extension(&chars(me).str()))
        }

        - "stringByDeletingPathExtension" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(without_extension(&chars(me).str()))
        }

        - "stringByAppendingPathComponent:" "@@:@"
        fn(me: Id, s: Sel, o: Id) -> Id {
            need(o, "-[NSString stringByAppendingPathComponent:]");
            string(&join(&chars(me).str(), &chars(o).str()))
        }

        - "stringByAppendingPathExtension:" "@@:@"
        fn(me: Id, s: Sel, o: Id) -> Id {
            need(o, "-[NSString stringByAppendingPathExtension:]");
            let c = chars(me);
            let cow = c.str();
            let text = cow.trim_end_matches('/');
            if text.is_empty() {
                return auto(frozen(me));
            }
            string(&format!("{text}.{}", chars(o).str()))
        }

        - "stringsByAppendingPaths:" "@@:@"
        fn(me: Id, s: Sel, a: Id) -> Id {
            let path = text(me);
            array(
                &items(a)
                    .into_iter()
                    .map(|x| string(&join(&path, &text(x))))
                    .collect::<Vec<_>>(),
            )
        }

        - "pathComponents" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let path = text(me);
            let mut list = vec![];
            if path.starts_with('/') {
                list.push(cfstr("/"));
            }
            list.extend(path.split('/').filter(|x| !x.is_empty()).map(|x| string(x)));
            if path.ends_with('/') && !path.trim_end_matches('/').is_empty() {
                list.push(cfstr("/"));
            }
            array(&list)
        }

        - "isAbsolutePath" "c@:"
        fn(me: Id, s: Sel) -> bool {
            let c = chars(me);
            !c.is_empty() && matches!(c.unit_at(0), 47 | 126)
        }

        - "stringByExpandingTildeInPath" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let c = chars(me);
            if c.is_empty() || c.unit_at(0) != 126 {
                return auto(frozen(me));
            }
            string(&expand(&c.str()))
        }

        - "stringByAbbreviatingWithTildeInPath" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let path = text(me);
            match path.strip_prefix(&home()) {
                Some(r) if r.is_empty() || r.starts_with('/') => string(&format!("~{r}")),
                _ => auto(frozen(me)),
            }
        }

        - "stringByStandardizingPath" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&standard(&chars(me).str()))
        }

        - "stringByResolvingSymlinksInPath" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let p = standard(&chars(me).str());
            string(&std::fs::canonicalize(&p).map_or(p, |q| q.to_string_lossy().into_owned()))
        }

        - "fileSystemRepresentation" "r*@:"
        fn(me: Id, s: Sel) -> usize {
            utf8(me)
        }

        - "getFileSystemRepresentation:maxLength:" "c@:*Q"
        fn(me: Id, s: Sel, o: *mut u8, n: usize) -> bool {
            let c = chars(me);
            let cow = c.str();
            if cow.len() >= n {
                return false;
            }
            std::ptr::copy_nonoverlapping(cow.as_ptr(), o, cow.len());
            *o.add(cow.len()) = 0;
            true
        }

        - "stringByAddingPercentEncodingWithAllowedCharacters:" "@@:@"
        fn(me: Id, s: Sel, set: Id) -> Id {
            string(&percent_encode(&chars(me).str(), &|c| in_set(set, c)))
        }

        - "stringByRemovingPercentEncoding" "@@:"
        fn(me: Id, s: Sel) -> Id {
            percent_decode(&chars(me).str())
                .and_then(|b| String::from_utf8(b).ok())
                .map_or(0, |t| string(&t))
        }

        - "stringByAddingPercentEscapesUsingEncoding:" "@@:Q"
        fn(me: Id, s: Sel, e: usize) -> Id {
            string(&percent_encode(&chars(me).str(), &|c| {
                (33..127).contains(&c) && !b"\"#%<>[\\]^`{|}".contains(&(c as u8))
            }))
        }

        - "stringByReplacingPercentEscapesUsingEncoding:" "@@:Q"
        fn(me: Id, s: Sel, e: usize) -> Id {
            percent_decode(&chars(me).str())
                .and_then(|b| decode(&b, e))
                .map_or(0, |b| body(b))
        }

        - "writeToFile:atomically:encoding:error:" "c@:@cQ^@"
        fn(me: Id, s: Sel, p: Id, a: i8, e: usize, err: usize) -> bool {
            write_text(me, &text(p), a != 0, e, err)
        }

        - "writeToURL:atomically:encoding:error:" "c@:@cQ^@"
        fn(me: Id, s: Sel, p: Id, a: i8, e: usize, err: usize) -> bool {
            write_text(me, &text(url_path(p)), a != 0, e, err)
        }

        - "writeToFile:atomically:" "c@:@c"
        fn(me: Id, s: Sel, p: Id, a: i8) -> bool {
            write_text(me, &text(p), a != 0, 4, 0)
        }

        - "encodeWithCoder:" "v@:@"
        fn(me: Id, s: Sel, c: Id) {
            msg!(
                c,
                "encodeObject:forKey:",
                (Id, Id) -> (),
                me,
                cfstr("NS.string")
            );
        }

        - "initWithCoder:" "@@:@"
        fn(me: Id, s: Sel, c: Id) -> Id {
            let o = msg!(c, "decodeObjectForKey:", (Id) -> Id, cfstr("NS.string"));
            fill(me, Some(Body::from_chars(&chars(o))))
        }
    }

    class NSMutableString: NSString [()] {
        - "appendString:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            need(o, "-[NSMutableString appendString:]");
            let c = if o == me {
                Chars::O(chars(o).wide())
            } else {
                chars(o)
            };
            change(me).push(&c);
        }

        - "insertString:atIndex:" "v@:@Q"
        fn(me: Id, s: Sel, o: Id, i: usize) {
            need(o, "-[NSMutableString insertString:atIndex:]");
            let c = if o == me {
                Chars::O(chars(o).wide())
            } else {
                chars(o)
            };
            let body = change(me);
            check(
                Range { at: i, length: 0 },
                body.chars().len(),
                "-[NSMutableString insertString:atIndex:]",
            );
            body.splice(i, 0, &c);
        }

        - "deleteCharactersInRange:" "v@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) {
            let body = change(me);
            check(
                r,
                body.chars().len(),
                "-[NSMutableString deleteCharactersInRange:]",
            );
            if r.length > 0 {
                body.splice(r.at, r.length, &Chars::A(&[]));
            }
        }

        - "replaceCharactersInRange:withString:" "v@:{_NSRange=QQ}@"
        fn(me: Id, s: Sel, r: Range, o: Id) {
            need(o, "-[NSMutableString replaceCharactersInRange:withString:]");
            let c = if o == me {
                Chars::O(chars(o).wide())
            } else {
                chars(o)
            };
            let body = change(me);
            check(
                r,
                body.chars().len(),
                "-[NSMutableString replaceCharactersInRange:withString:]",
            );
            body.splice(r.at, r.length, &c);
        }

        - "replaceOccurrencesOfString:withString:options:range:" "Q@:@@Q{_NSRange=QQ}"
        fn(me: Id, s: Sel, a: Id, b: Id, o: usize, r: Range) -> usize {
            change(me);
            let (body, k) = replaced(me, a, b, o, r);
            if let Some(n) = body {
                *change(me) = n;
            }
            k
        }

        - "setString:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            need(o, "-[NSMutableString setString:]");
            let n = Body::from_chars(&chars(o));
            *change(me) = n;
        }
    }

    class __NSCFString: NSMutableString [Str] {}

    class __NSCFConstantString: NSString [()] {
        - "retain" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        - "release" "v@:"
        fn(me: Id, s: Sel) {}

        - "autorelease" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            me
        }
    }
}

unsafe fn folded(chars: &Chars, o: usize) -> String {
    chars
        .points()
        .filter(|p| o & 128 == 0 || !mark(p.1))
        .filter_map(|p| char::from_u32(fold(p.1, o)))
        .collect()
}

const JOINED: [(u32, &str, &str); 9] = [
    (0x300, "AEIOUNaeioun", "ÀÈÌÒÙǸàèìòùǹ"),
    (0x301, "AEIOUYCNSZaeiouycnsz", "ÁÉÍÓÚÝĆŃŚŹáéíóúýćńśź"),
    (0x302, "AEIOUaeiou", "ÂÊÎÔÛâêîôû"),
    (0x303, "ANOano", "ÃÑÕãñõ"),
    (0x308, "AEIOUYaeiouy", "ÄËÏÖÜŸäëïöüÿ"),
    (0x30a, "AUau", "ÅŮåů"),
    (0x327, "CSTcst", "ÇŞŢçşţ"),
    (0x30c, "CDENRSTZcdenrstz", "ČĎĚŇŘŠŤŽčďěňřšťž"),
    (
        0x3099,
        "かきくけこさしすせそたちつてとはひふへほカキクケコサシスセソタチツテトハヒフヘホ",
        "がぎぐげござじずぜぞだぢづでどばびぶべぼガギグゲゴザジズゼゾダヂヅデドバビブベボ",
    ),
];

fn composed(chars: &Chars) -> String {
    if chars.narrow() {
        return chars.str().into();
    }
    let mut letter: Vec<char> = vec![];
    for k in chars.str().chars() {
        let u = k as u32;
        if let Some(l) = letter.last().copied() {
            if let Some(joined) = JOINED
                .iter()
                .find(|m| m.0 == u)
                .and_then(|m| m.1.chars().zip(m.2.chars()).find(|x| x.0 == l))
            {
                *letter.last_mut().unwrap() = joined.1;
                continue;
            }

            let (p, value) = (l as u32, u.wrapping_sub(0x1161));
            if (0x1100..0x1113).contains(&p) && value < 21 {
                *letter.last_mut().unwrap() =
                    char::from_u32(0xac00 + ((p - 0x1100) * 21 + value) * 28).unwrap();
                continue;
            }
            let t = u.wrapping_sub(0x11a7);
            if (0xac00..0xd7a4).contains(&p) && (p - 0xac00) % 28 == 0 && (1..28).contains(&t) {
                *letter.last_mut().unwrap() = char::from_u32(p + t).unwrap();
                continue;
            }
        }
        letter.push(k);
    }
    letter.into_iter().collect()
}

fn decomposed(chars: &Chars) -> String {
    if chars.narrow() {
        return chars.str().into();
    }
    let mut out = String::new();
    for letter in chars.str().chars() {
        let p = letter as u32;
        if let Some((m, l)) = JOINED.iter().find_map(|m| {
            m.2.chars()
                .zip(m.1.chars())
                .find(|x| x.0 == letter)
                .map(|x| (m.0, x.1))
        }) {
            out.push(l);
            out.extend(char::from_u32(m));
        } else if (0xac00..0xd7a4).contains(&p) {
            let i = p - 0xac00;
            for x in [0x1100 + i / 588, 0x1161 + i % 588 / 28, 0x11a7 + i % 28] {
                if x != 0x11a7 {
                    out.extend(char::from_u32(x));
                }
            }
        } else {
            out.push(letter);
        }
    }
    out
}

fn wide_enc(e: u32) -> usize {
    match from_cf(e) {
        10 => 0x9400_0100,
        0x8c00_0100 => 0x9c00_0100,
        e => e,
    }
}

crate::apis_c! {
    fn CFStringCreateWithCString(a: Id, p: *const c_char, e: u32) -> Id {
        if p.is_null() {
            return 0;
        }
        decode(CStr::from_ptr(p).to_bytes(), from_cf(e)).map_or(0, |b| make(b))
    }

    fn CFStringCreateWithCStringNoCopy(a: Id, p: *const c_char, e: u32, d: Id) -> Id {
        let string = CFStringCreateWithCString(a, p, e);
        if string != 0 {
            CFAllocatorDeallocate(d, p as usize);
        }
        string
    }

    fn CFStringCreateWithBytes(a: Id, p: usize, n: isize, e: u32, bom: bool) -> Id {
        decode(raw(p, n.max(0) as usize), from_cf(e)).map_or(0, |b| make(b))
    }

    fn CFStringCreateWithBytesNoCopy(a: Id, p: usize, n: isize, e: u32, bom: bool, d: Id) -> Id {
        let string = CFStringCreateWithBytes(a, p, n, e, bom);
        if string != 0 {
            CFAllocatorDeallocate(d, p);
        }
        string
    }

    fn CFStringCreateWithCharacters(a: Id, p: usize, n: isize) -> Id {
        make(raw16(p, n.max(0) as usize))
    }

    fn CFStringCreateWithCharactersNoCopy(a: Id, p: usize, n: isize, d: Id) -> Id {
        let o = CFStringCreateWithCharacters(a, p, n);
        CFAllocatorDeallocate(d, p);
        o
    }

    fn CFStringCreateCopy(a: Id, o: Id) -> Id {
        copy(o)
    }

    fn CFStringCreateMutable(a: Id, max: isize) -> Id {
        create(cls!("__NSCFString"))
    }

    fn CFStringCreateMutableCopy(a: Id, max: isize, o: Id) -> Id {
        msg!(o, "mutableCopyWithZone:", (usize) -> Id, 0)
    }

    fn CFStringCreateWithSubstring(a: Id, o: Id, r: Range) -> Id {
        let c = chars(o);
        check(r, c.len(), "CFStringCreateWithSubstring");
        make(Body::from_chars(&c.cut(r.at, r.length)))
    }

    fn CFStringCreateFromExternalRepresentation(a: Id, d: Id, e: u32) -> Id {
        decode(bytes(d), from_cf(e)).map_or(0, |b| make(b))
    }

    fn CFStringCreateExternalRepresentation(a: Id, o: Id, e: u32, lossy: u8) -> Id {
        encode(&chars(o), from_cf(e), lossy != 0).map_or(0, |v| objc_retain(own(v)))
    }

    fn CFStringCreateWithFileSystemRepresentation(a: Id, p: *const c_char) -> Id {
        CFStringCreateWithCString(a, p, 0x0800_0100)
    }

    fn CFStringCreateArrayBySeparatingStrings(a: Id, o: Id, by: Id) -> Id {
        objc_retain(split(o, by))
    }

    fn CFStringCreateByCombiningStrings(a: Id, l: Id, by: Id) -> Id {
        objc_retain(msg!(l, "componentsJoinedByString:", (Id) -> Id, by))
    }

    fn CFStringGetLength(o: Id) -> isize {
        chars(o).len() as isize
    }

    fn CFStringGetCharacterAtIndex(o: Id, i: isize) -> u32 {
        msg!(o, "characterAtIndex:", (usize) -> u16, i as usize) as u32
    }

    fn CFStringGetCharacters(o: Id, r: Range, p: *mut u16) {
        msg!(o, "getCharacters:range:", (*mut u16, Range) -> (), p, r)
    }

    fn CFStringGetCharactersPtr(o: Id) -> usize {
        match chars(o) {
            Chars::W(w) => w.as_ptr() as usize,
            _ => 0,
        }
    }

    fn CFStringGetCString(o: Id, p: *mut u8, n: isize, e: u32) -> bool {
        if o == 0 || p.is_null() || n <= 0 {
            return false;
        }
        match encode(&chars(o), wide_enc(e), false) {
            Some(bytes) if (bytes.len() as isize) < n => {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
                *p.add(bytes.len()) = 0;
                true
            }
            _ => false,
        }
    }

    fn CFStringGetCStringPtr(o: Id, e: u32) -> usize {
        if o == 0 {
            return 0;
        }
        match chars(o) {
            Chars::A(bytes)
                if wide_enc(e) < 0x100
                    && (is_const(o) || try_ivars::<Str>(o).is_some_and(|s| s.fixed.get())) =>
            {
                if bytes.is_empty() {
                    c"".as_ptr() as usize
                } else {
                    bytes.as_ptr() as usize
                }
            }
            _ => 0,
        }
    }

    fn CFStringGetBytes(
        o: Id,
        r: Range,
        e: u32,
        lossy: u8,
        bom: bool,
        p: *mut u8,
        max: isize,
        used: *mut isize,
    ) -> isize {
        let c = chars(o);
        check(r, c.len(), "CFStringGetBytes");
        let end = r.at + r.length;
        let enc = wide_enc(e);
        let (mut i, mut n) = (r.at, 0usize);
        let put = |bytes: &[u8], n: &mut usize| {
            if !p.is_null() {
                if *n + bytes.len() > max as usize {
                    return false;
                }
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), p.add(*n), bytes.len());
            }
            *n += bytes.len();
            true
        };
        if bom && e == 0x100 {
            put(&[0xff, 0xfe], &mut n);
        }
        while i < end {
            let k = c.point(i).1.min(end - i);
            let bytes = match encode(&c.cut(i, k), enc, false) {
                Some(v) => v,
                None if lossy != 0 => vec![lossy],
                None => break,
            };
            if !put(&bytes, &mut n) {
                break;
            }
            i += k;
        }
        if !used.is_null() {
            *used = n as isize;
        }
        (i - r.at) as isize
    }

    fn CFStringGetMaximumSizeForEncoding(n: isize, e: u32) -> isize {
        n * match e {
            0x0800_0100 => 3,
            0x100 | 0x1000_0100 | 0x1400_0100 => 2,
            0x0c00_0100 | 0x1800_0100 | 0x1c00_0100 => 4,
            _ => 1,
        }
    }

    fn CFStringGetMaximumSizeOfFileSystemRepresentation(o: Id) -> isize {
        chars(o).len() as isize * 3 + 1
    }

    fn CFStringGetFileSystemRepresentation(o: Id, p: *mut u8, n: isize) -> bool {
        CFStringGetCString(o, p, n, 0x0800_0100)
    }

    fn CFStringGetSystemEncoding() -> u32 {
        0
    }

    fn CFStringGetFastestEncoding(o: Id) -> u32 {
        if let Chars::A(_) = chars(o) {
            0x600
        } else {
            0x100
        }
    }

    fn CFStringGetSmallestEncoding(o: Id) -> u32 {
        if let Chars::A(_) = chars(o) {
            0x600
        } else {
            0x100
        }
    }

    fn CFStringIsEncodingAvailable(e: u32) -> bool {
        from_cf(e) != usize::MAX
    }

    fn CFStringConvertEncodingToNSStringEncoding(e: u32) -> usize {
        from_cf(e)
    }

    fn CFStringConvertNSStringEncodingToEncoding(e: usize) -> u32 {
        ENC.iter().find(|x| x.1 == e).map_or(u32::MAX, |x| x.0)
    }

    fn CFStringConvertEncodingToIANACharSetName(e: u32) -> Id {
        cfstr(match e {
            0x0800_0100 => "utf-8",
            0x100 => "utf-16",
            0x600 => "us-ascii",
            0x201 => "iso-8859-1",
            0x500 => "windows-1252",
            0 => "macintosh",
            _ => return 0,
        })
    }

    fn CFStringConvertIANACharSetNameToEncoding(o: Id) -> u32 {
        match &*text(o).to_ascii_lowercase() {
            "utf-8" | "utf8" => 0x0800_0100,
            "utf-16" => 0x100,
            "us-ascii" | "ascii" => 0x600,
            "iso-8859-1" | "latin1" => 0x201,
            "windows-1252" => 0x500,
            "macintosh" => 0,
            _ => u32::MAX,
        }
    }

    fn CFStringCompare(a: Id, b: Id, o: usize) -> isize {
        (if o & 32 != 0 { compare_local } else { compare })(&chars(a), &chars(b), o & 0x3c1)
    }

    fn CFStringCompareWithOptions(a: Id, b: Id, r: Range, o: usize) -> isize {
        let c = chars(a);
        check(r, c.len(), "CFStringCompareWithOptions");
        compare(&c.cut(r.at, r.length), &chars(b), o & 0x3c1)
    }

    fn CFStringCompareWithOptionsAndLocale(a: Id, b: Id, r: Range, o: usize, l: Id) -> isize {
        CFStringCompareWithOptions(a, b, r, o)
    }

    fn CFStringFindWithOptions(o: Id, w: Id, r: Range, k: usize, f: *mut Range) -> bool {
        let c = chars(o);
        check(r, c.len(), "CFStringFindWithOptions");
        let x = find(&c, &chars(w), k & 0xcd, r);
        if x.at == NOT_FOUND {
            return false;
        }
        if !f.is_null() {
            *f = x;
        }
        true
    }

    fn CFStringFindWithOptionsAndLocale(
        o: Id,
        w: Id,
        r: Range,
        k: usize,
        l: Id,
        f: *mut Range,
    ) -> bool {
        CFStringFindWithOptions(o, w, r, k, f)
    }

    fn CFStringFind(o: Id, w: Id, k: usize) -> Range {
        let c = chars(o);
        let x = find(&c, &chars(w), k & 0xcd, Range { at: 0, length: c.len() });
        if x.at == NOT_FOUND {
            Range {
                at: usize::MAX,
                length: 0,
            }
        } else {
            x
        }
    }

    fn CFStringHasPrefix(o: Id, p: Id) -> bool {
        msg!(o, "hasPrefix:", (Id) -> bool, p)
    }

    fn CFStringHasSuffix(o: Id, p: Id) -> bool {
        msg!(o, "hasSuffix:", (Id) -> bool, p)
    }

    fn CFStringGetIntValue(o: Id) -> i32 {
        let v = parse_int(&chars(o));
        v.clamp(i32::MIN as i64, i32::MAX as i64) as i32
    }

    fn CFStringGetDoubleValue(o: Id) -> f64 {
        parse_double(&chars(o).str()).0
    }

    fn CFStringGetRangeOfComposedCharactersAtIndex(o: Id, i: isize) -> Range {
        cluster(&chars(o), i as usize)
    }

    fn CFStringAppend(o: Id, w: Id) {
        msg!(o, "appendString:", (Id) -> (), w)
    }

    fn CFStringAppendCString(o: Id, p: *const c_char, e: u32) {
        if let Some(b) = decode(CStr::from_ptr(p).to_bytes(), from_cf(e)) {
            change(o).push(&b.chars());
        }
    }

    fn CFStringAppendCharacters(o: Id, p: usize, n: isize) {
        change(o).push(&raw16(p, n.max(0) as usize).chars());
    }

    fn CFStringInsert(o: Id, i: isize, w: Id) {
        msg!(o, "insertString:atIndex:", (Id, usize) -> (), w, i as usize)
    }

    fn CFStringDelete(o: Id, r: Range) {
        msg!(o, "deleteCharactersInRange:", (Range) -> (), r)
    }

    fn CFStringReplace(o: Id, r: Range, w: Id) {
        msg!(
            o,
            "replaceCharactersInRange:withString:",
            (Range, Id) -> (),
            r,
            w
        )
    }

    fn CFStringReplaceAll(o: Id, w: Id) {
        msg!(o, "setString:", (Id) -> (), w)
    }

    fn CFStringFindAndReplace(o: Id, a: Id, b: Id, r: Range, k: usize) -> isize {
        msg!(
            o,
            "replaceOccurrencesOfString:withString:options:range:",
            (Id, Id, usize, Range) -> usize,
            a,
            b,
            k & 0xcd,
            r
        ) as isize
    }

    fn CFStringUppercase(o: Id, l: Id) {
        let t = Body::text(&chars(o).str().to_uppercase());
        *change(o) = t;
    }

    fn CFStringLowercase(o: Id, l: Id) {
        let t = Body::text(&chars(o).str().to_lowercase());
        *change(o) = t;
    }

    fn CFStringCapitalize(o: Id, l: Id) {
        let t = Body::text(&capital(&chars(o).str()));
        *change(o) = t;
    }

    fn CFStringTrimWhitespace(o: Id) {
        let t = Body::text(chars(o).str().trim());
        *change(o) = t;
    }

    fn CFStringNormalize(o: Id, form: isize) {
        let body = Body::text(&if form & 2 != 0 {
            composed(&chars(o))
        } else {
            decomposed(&chars(o))
        });
        *change(o) = body;
    }

    fn CFStringFold(o: Id, k: usize, l: Id) {
        let t = Body::text(&folded(&chars(o), k));
        *change(o) = t;
    }

    fn __CFStringMakeConstantString(p: *const c_char) -> Id {
        cfstr(&astr(p as *const u8))
    }
}
