use crate::mac::cpu::string as layout;
use std::collections::HashMap;
use std::fmt::Write;
use std::marker::PhantomData;
use std::ptr;

use super::except::*;
use super::{delete, new};

pub trait Letter: Copy + PartialEq + Ord + Default + 'static {
    const WIDE: bool;

    fn from_byte(c: u8) -> Self;
    fn code(self) -> u32;
    fn int(self) -> i32;
    fn as_result(self) -> i32;
    fn from(i: i32) -> Self;
}

impl Letter for u8 {
    const WIDE: bool = false;

    #[inline]
    fn from_byte(c: u8) -> u8 {
        c
    }

    #[inline]
    fn code(self) -> u32 {
        self as u32
    }

    #[inline]
    fn int(self) -> i32 {
        self as i32
    }

    #[inline]
    fn as_result(self) -> i32 {
        self as i8 as i32
    }

    #[inline]
    fn from(i: i32) -> u8 {
        i as u8
    }
}

impl Letter for i32 {
    const WIDE: bool = true;

    #[inline]
    fn from_byte(c: u8) -> i32 {
        c as i32
    }

    #[inline]
    fn code(self) -> u32 {
        self as u32
    }

    #[inline]
    fn int(self) -> i32 {
        self
    }

    #[inline]
    fn as_result(self) -> i32 {
        self
    }

    #[inline]
    fn from(i: i32) -> i32 {
        i
    }
}

#[repr(C)]
pub struct Str<T>(pub [usize; 3], PhantomData<T>);

pub const NPOS: usize = usize::MAX;

extern "C" {
    fn memchr(p: *const u8, c: i32, n: usize) -> *const u8;
    fn memrchr(p: *const u8, c: i32, n: usize) -> *const u8;
    fn memmem(p: *const u8, n: usize, q: *const u8, m: usize) -> *const u8;
    fn strtod(p: *const u8, e: *mut *const u8) -> f64;
    fn strtof(p: *const u8, e: *mut *const u8) -> f32;
    fn wcslen(p: *const i32) -> usize;
}

#[inline]
pub unsafe fn length<T: Letter>(p: *const T) -> usize {
    if T::WIDE {
        wcslen(p as *const i32)
    } else {
        std::ffi::CStr::from_ptr(p as *const _).count_bytes()
    }
}

#[cold]
fn too_long() -> ! {
    unsafe { throw_length_error("basic_string") }
}

#[cold]
fn outside() -> ! {
    unsafe { throw_out_of_range("basic_string") }
}

impl<T: Letter> Str<T> {
    pub const EMPTY: Self = Str([0; 3], PhantomData);
    const Z: usize = size_of::<T>();
    const SHORT_START: usize = layout::short_start(size_of::<T>());

    const SHORT: usize = if size_of::<T>() == 1 { 23 } else { 5 };
    const MAX: usize = usize::MAX / 2 / size_of::<T>() - 16;

    #[inline]
    fn long(&self) -> bool {
        layout::is_long(&self.0)
    }

    #[inline]
    pub fn len(&self) -> usize {
        if self.long() {
            self.0[1]
        } else {
            layout::short_size(&self.0)
        }
    }

    #[inline]
    pub fn data(&self) -> *const T {
        if self.long() {
            layout::pointer(&self.0) as *const T
        } else {
            (self as *const Self as usize + Self::SHORT_START) as *const T
        }
    }

    #[inline]
    fn start(&mut self) -> *mut T {
        self.data() as *mut T
    }

    #[inline]
    fn room(&self) -> usize {
        if self.long() {
            layout::long_room(&self.0) - 1
        } else {
            Self::SHORT - 1
        }
    }

    #[inline]
    pub unsafe fn slice(&self) -> &[T] {
        std::slice::from_raw_parts(self.data(), self.len())
    }

    #[inline]
    unsafe fn set_len(&mut self, count: usize) {
        if self.long() {
            self.0[1] = count;
        } else {
            layout::set_short_size(&mut self.0, count);
        }
        *self.start().add(count) = T::default();
    }

    #[inline]
    fn good(n: usize) -> usize {
        (n + 1 + 16 / Self::Z - 1) & !(16 / Self::Z - 1)
    }

    unsafe fn memory(room: usize) -> *mut T {
        new(room * Self::Z) as *mut T
    }

    unsafe fn drop_memory(&mut self) {
        if self.long() {
            delete(layout::pointer(&self.0));
        }
    }

    unsafe fn adopt(&mut self, p: *mut T, room: usize, n: usize) {
        self.0 = layout::long(p as usize, n, room);
        *p.add(n) = T::default();
    }

    #[inline]
    pub unsafe fn init(me: *mut Self, p: *const T, count: usize) {
        (*me).0 = [0; 3];
        if count >= Self::SHORT {
            if count > Self::MAX {
                too_long()
            }
            let room = Self::good(count);
            let m = Self::memory(room);
            ptr::copy_nonoverlapping(p, m, count);
            (*me).adopt(m, room, count);
        } else {
            ptr::copy_nonoverlapping(p, (*me).start(), count);
            (*me).set_len(count);
        }
    }

    #[cold]
    unsafe fn regrow(&mut self, pos: usize, del: usize, count: usize, f: impl FnOnce(*mut T)) {
        let (len, old) = (self.len(), self.data());
        if count > Self::MAX - (len - del) {
            too_long()
        }
        let total = len - del + count;
        let room = Self::good(total.max(if self.room() < Self::MAX / 2 {
            self.room() * 2
        } else {
            Self::MAX
        }));
        let memory = Self::memory(room);
        ptr::copy_nonoverlapping(old, memory, pos);
        f(memory.add(pos));
        ptr::copy_nonoverlapping(old.add(pos + del), memory.add(pos + count), len - pos - del);
        self.drop_memory();
        self.adopt(memory, room, total);
    }

    #[inline]
    fn look(&mut self) -> (*mut T, usize, usize) {
        if self.long() {
            (
                layout::pointer(&self.0) as *mut T,
                self.0[1],
                layout::long_room(&self.0) - 1,
            )
        } else {
            (
                (self as *mut Self as usize + Self::SHORT_START) as *mut T,
                layout::short_size(&self.0),
                Self::SHORT - 1,
            )
        }
    }

    #[inline]
    unsafe fn close(&mut self, p: *mut T, count: usize) {
        *p.add(count) = T::default();
        if p as usize == self as *mut Self as usize + Self::SHORT_START {
            layout::set_short_size(&mut self.0, count);
        } else {
            self.0[1] = count;
        }
    }

    #[inline]
    pub unsafe fn push(&mut self, c: T) {
        let (p, n, room) = self.look();
        if n == room {
            return self.regrow(n, 0, 1, |d| *d = c);
        }
        *p.add(n) = c;
        self.close(p, n + 1);
    }

    #[inline]
    pub unsafe fn append(&mut self, s: *const T, k: usize) {
        let (p, n, room) = self.look();
        if k > room - n {
            return self.regrow(n, 0, k, |d| ptr::copy_nonoverlapping(s, d, k));
        }
        if k > 0 {
            ptr::copy_nonoverlapping(s, p.add(n), k);
            self.close(p, n + k);
        }
    }

    unsafe fn append_fill(&mut self, count: usize, c: T) {
        let len = self.len();
        if count > self.room() - len {
            return self.regrow(len, 0, count, |d| fill(d, count, c));
        }
        if count > 0 {
            fill(self.start().add(len), count, c);
            self.set_len(len + count);
        }
    }

    #[inline]
    pub unsafe fn assign(&mut self, p: *const T, count: usize) {
        if count > self.room() {
            let len = self.len();
            return self.regrow(0, len, count, |d| ptr::copy_nonoverlapping(p, d, count));
        }
        ptr::copy(p, self.start(), count);
        self.set_len(count);
    }

    unsafe fn replace(&mut self, pos: usize, del: usize, p: *const T, count: usize) {
        let len = self.len();
        if pos > len {
            outside()
        }
        let del = del.min(len - pos);
        if count > self.room() - (len - del) {
            return self.regrow(pos, del, count, |d| ptr::copy_nonoverlapping(p, d, count));
        }
        let start = self.start();
        let tail = len - pos - del;
        let (a, b, end) = (start as usize, p as usize, start.add(len) as usize);
        if count != del && tail > 0 && b < end && b + count * Self::Z > a + pos * Self::Z {
            let copy: Vec<T> = std::slice::from_raw_parts(p, count).to_vec();
            ptr::copy(start.add(pos + del), start.add(pos + count), tail);
            ptr::copy_nonoverlapping(copy.as_ptr(), start.add(pos), count);
        } else {
            if count != del && tail > 0 {
                ptr::copy(start.add(pos + del), start.add(pos + count), tail);
            }
            ptr::copy(p, start.add(pos), count);
        }
        self.set_len(len - del + count);
    }

    unsafe fn replace_fill(&mut self, pos: usize, del: usize, count: usize, c: T) {
        let len = self.len();
        if pos > len {
            outside()
        }
        let del = del.min(len - pos);
        if count > self.room() - (len - del) {
            return self.regrow(pos, del, count, |d| fill(d, count, c));
        }
        let start = self.start();
        if count != del {
            ptr::copy(
                start.add(pos + del),
                start.add(pos + count),
                len - pos - del,
            );
        }
        fill(start.add(pos), count, c);
        self.set_len(len - del + count);
    }

    unsafe fn part(&self, pos: usize, count: usize) -> (*const T, usize) {
        let len = self.len();
        if pos > len {
            outside()
        }
        (self.data().add(pos), count.min(len - pos))
    }
}

#[inline]
unsafe fn fill<T: Letter>(d: *mut T, count: usize, c: T) {
    if T::WIDE {
        for i in 0..count {
            *d.add(i) = c;
        }
    } else {
        ptr::write_bytes(d as *mut u8, c.code() as u8, count);
    }
}

pub unsafe fn end<T: Letter>(s: *mut Str<T>) {
    (*s).drop_memory();
}

pub unsafe fn put(r: *mut Str<u8>, s: &str) -> *mut Str<u8> {
    Str::init(r, s.as_ptr(), s.len());
    r
}

pub unsafe fn put_as<T: Letter>(string: *mut Str<T>, bytes: &[u8]) -> *mut Str<T> {
    (*string).0 = [0; 3];
    for c in bytes {
        (*string).push(T::from_byte(*c));
    }
    string
}

pub unsafe fn made(text: &str) -> Str<u8> {
    let mut string = Str::EMPTY;
    put(&mut string, text);
    string
}

pub unsafe fn made_as<T: Letter>(bytes: &[u8]) -> Str<T> {
    let mut string = Str::EMPTY;
    put_as(&mut string, bytes);
    string
}

unsafe fn find<T: Letter>(s: &[T], from: usize, q: &[T]) -> usize {
    if from > s.len() || q.len() > s.len() - from {
        return NPOS;
    }
    if q.is_empty() {
        return from;
    }
    if T::WIDE {
        return s[from..]
            .windows(q.len())
            .position(|w| w == q)
            .map_or(NPOS, |i| i + from);
    }
    let b = s.as_ptr() as usize;
    let r = memmem(
        (b + from) as *const u8,
        s.len() - from,
        q.as_ptr() as *const u8,
        q.len(),
    ) as usize;
    if r == 0 {
        NPOS
    } else {
        r - b
    }
}

unsafe fn find_char<T: Letter>(s: &[T], from: usize, c: T) -> usize {
    if from >= s.len() {
        return NPOS;
    }
    if T::WIDE {
        return s[from..]
            .iter()
            .position(|x| *x == c)
            .map_or(NPOS, |i| i + from);
    }
    let b = s.as_ptr() as usize;
    let r = memchr((b + from) as *const u8, c.int(), s.len() - from) as usize;
    if r == 0 {
        NPOS
    } else {
        r - b
    }
}

unsafe fn compare<T: Letter>(a: &[T], b: &[T]) -> i32 {
    match a.cmp(b) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        _ => 1,
    }
}

unsafe fn slice_of<'a, T>(p: *const T, count: usize) -> &'a [T] {
    if count == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(p, count)
    }
}

type StringPointer<T> = *mut Str<T>;

macro_rules! members {
    ($v:ident, $c:literal, $t:ty) => {
        members!(@ $v, $c, $t;
            "C1ERKS5_mmRKS4_" "C2ERKS5_mmRKS4_"
            fn(s: StringPointer<$t>, o: StringPointer<$t>, pos: usize, n: usize, _a: usize) {
                let (p, n) = (*o).part(pos, n);
                Str::init(s, p, n)
            }

            "C1ERKS5_" "C2ERKS5_" "C1ERKS5_RKS4_" "C2ERKS5_RKS4_"
            fn(s: StringPointer<$t>, o: StringPointer<$t>) {
                if (*o).long() {
                    Str::init(s, (*o).data(), (*o).len())
                } else {
                    *s = Str((*o).0, PhantomData);
                }
            }

            "D1Ev" "D2Ev"
            fn(s: StringPointer<$t>) {
                (*s).drop_memory()
            }

            "aSERKS5_"
            fn(s: StringPointer<$t>, o: StringPointer<$t>) -> StringPointer<$t> {
                if s != o {
                    if !(*s).long() && !(*o).long() {
                        (*s).0 = (*o).0;
                    } else {
                        (*s).assign((*o).data(), (*o).len());
                    }
                }
                s
            }

            "aSE$"
            fn(s: StringPointer<$t>, c: $t) -> StringPointer<$t> {
                *(*s).start() = c;
                (*s).set_len(1);
                s
            }

            "6__initEPK$m"
            fn(s: StringPointer<$t>, p: *const $t, n: usize) {
                Str::init(s, p, n)
            }

            "6__initEPK$mm"
            fn(s: StringPointer<$t>, p: *const $t, n: usize, room: usize) {
                (*s).0 = [0; 3];
                (*s).reserve(room);
                (*s).append(p, n)
            }

            "6__initEm$"
            fn(s: StringPointer<$t>, n: usize, c: $t) {
                (*s).0 = [0; 3];
                (*s).append_fill(n, c)
            }

            "25__init_copy_ctor_externalEPK$m"
            fn(s: StringPointer<$t>, p: *const $t, n: usize) {
                Str::init(s, p, n)
            }

            "17__assign_externalEPK$m" "17__assign_externalEPK$"
            fn(s: StringPointer<$t>, p: *const $t, n: usize) -> StringPointer<$t> {
                (*s).assign(p, n);
                s
            }

            "6appendEPK$"
            fn(s: StringPointer<$t>, p: *const $t) -> StringPointer<$t> {
                (*s).append(p, length(p));
                s
            }

            "6appendEPK$m"
            fn(s: StringPointer<$t>, p: *const $t, n: usize) -> StringPointer<$t> {
                (*s).append(p, n);
                s
            }

            "6appendERKS5_mm"
            fn(s: StringPointer<$t>, o: StringPointer<$t>, pos: usize, n: usize) -> StringPointer<$t> {
                let (p, n) = (*o).part(pos, n);
                (*s).append(p, n);
                s
            }

            "6appendEm$"
            fn(s: StringPointer<$t>, n: usize, c: $t) -> StringPointer<$t> {
                (*s).append_fill(n, c);
                s
            }

            "6assignEPK$"
            fn(s: StringPointer<$t>, p: *const $t) -> StringPointer<$t> {
                (*s).assign(p, length(p));
                s
            }

            "6assignEPK$m"
            fn(s: StringPointer<$t>, p: *const $t, n: usize) -> StringPointer<$t> {
                (*s).assign(p, n);
                s
            }

            "6assignERKS5_mm"
            fn(s: StringPointer<$t>, o: StringPointer<$t>, pos: usize, n: usize) -> StringPointer<$t> {
                let (p, n) = (*o).part(pos, n);
                (*s).assign(p, n);
                s
            }

            "6assignEm$"
            fn(s: StringPointer<$t>, n: usize, c: $t) -> StringPointer<$t> {
                let len = (*s).len();
                (*s).replace_fill(0, len, n, c);
                s
            }

            "6insertENS_11__wrap_iterIPK$EE$"
            fn(s: StringPointer<$t>, at: *const $t, c: $t) -> *const $t {
                let pos = (at as usize - (*s).data() as usize) / size_of::<$t>();
                (*s).replace_fill(pos, 0, 1, c);
                (*s).data().add(pos)
            }

            "6insertEmPK$"
            fn(s: StringPointer<$t>, pos: usize, p: *const $t) -> StringPointer<$t> {
                (*s).replace(pos, 0, p, length(p));
                s
            }

            "6insertEmPK$m"
            fn(s: StringPointer<$t>, pos: usize, p: *const $t, n: usize) -> StringPointer<$t> {
                (*s).replace(pos, 0, p, n);
                s
            }

            "6insertEmRKS5_mm"
            fn(s: StringPointer<$t>, pos: usize, o: StringPointer<$t>, from: usize, n: usize) -> StringPointer<$t> {
                let (p, n) = (*o).part(from, n);
                (*s).replace(pos, 0, p, n);
                s
            }

            "6insertEmm$"
            fn(s: StringPointer<$t>, pos: usize, n: usize, c: $t) -> StringPointer<$t> {
                (*s).replace_fill(pos, 0, n, c);
                s
            }

            "5eraseEmm"
            fn(s: StringPointer<$t>, pos: usize, n: usize) -> StringPointer<$t> {
                (*s).erase(pos, n);
                s
            }

            "26__erase_external_with_moveEmm"
            fn(s: StringPointer<$t>, pos: usize, n: usize) {
                (*s).erase(pos, n)
            }

            "7replaceEmmPK$"
            fn(s: StringPointer<$t>, pos: usize, del: usize, p: *const $t) -> StringPointer<$t> {
                (*s).replace(pos, del, p, length(p));
                s
            }

            "7replaceEmmPK$m"
            fn(s: StringPointer<$t>, pos: usize, del: usize, p: *const $t, n: usize) -> StringPointer<$t> {
                (*s).replace(pos, del, p, n);
                s
            }

            "7replaceEmmRKS5_mm"
            fn(s: StringPointer<$t>, pos: usize, del: usize, o: StringPointer<$t>, from: usize, n: usize) -> StringPointer<$t> {
                let (p, n) = (*o).part(from, n);
                (*s).replace(pos, del, p, n);
                s
            }

            "7replaceEmmm$"
            fn(s: StringPointer<$t>, pos: usize, del: usize, n: usize, c: $t) -> StringPointer<$t> {
                (*s).replace_fill(pos, del, n, c);
                s
            }

            "6resizeEm$"
            fn(s: StringPointer<$t>, n: usize, c: $t) {
                let len = (*s).len();
                if n > len {
                    (*s).append_fill(n - len, c)
                } else {
                    (*s).set_len(n)
                }
            }

            "7reserveEm"
            fn(s: StringPointer<$t>, n: usize) {
                (*s).reserve(n)
            }

            "13shrink_to_fitEv"
            fn(s: StringPointer<$t>) {
                (*s).shrink()
            }

            "9push_backE$"
            fn(s: StringPointer<$t>, c: $t) {
                (*s).push(c)
            }

            "2atEm"
            fn(s: StringPointer<$t>, i: usize) -> *const $t {
                if i >= (*s).len() {
                    outside()
                }
                (*s).data().add(i)
            }

            "8pop_backEv"
            fn(s: StringPointer<$t>) {
                let n = (*s).len();
                (*s).set_len(n - 1)
            }

            "9__grow_byEmmmmmm" "27__grow_by_without_replaceEmmmmmm"
            fn(
                s: StringPointer<$t>,
                old: usize,
                more: usize,
                len: usize,
                keep: usize,
                del: usize,
                add: usize,
            ) {
                (*s).grow(old, more, len, keep, del, add, std::ptr::null())
            }

            "21__grow_by_and_replaceEmmmmmmPK$"
            fn(
                s: StringPointer<$t>,
                old: usize,
                more: usize,
                len: usize,
                keep: usize,
                del: usize,
                add: usize,
                p: *const $t,
            ) {
                (*s).grow(old, more, len, keep, del, add, p)
            }

            ; const

            "2atEm"
            fn(s: StringPointer<$t>, i: usize) -> *const $t {
                if i >= (*s).len() {
                    outside()
                }
                (*s).data().add(i)
            }

            "4copyEP$mm"
            fn(s: StringPointer<$t>, d: *mut $t, n: usize, pos: usize) -> usize {
                let (p, n) = (*s).part(pos, n);
                ptr::copy(p, d, n);
                n
            }

            "4findEPK$mm"
            fn(s: StringPointer<$t>, p: *const $t, pos: usize, n: usize) -> usize {
                find((*s).slice(), pos, slice_of(p, n))
            }

            "4findE$m"
            fn(s: StringPointer<$t>, c: $t, pos: usize) -> usize {
                find_char((*s).slice(), pos, c)
            }

            "5rfindEPK$mm"
            fn(s: StringPointer<$t>, p: *const $t, pos: usize, n: usize) -> usize {
                let (t, q) = ((*s).slice(), slice_of(p, n));
                if n > t.len() {
                    return NPOS;
                }
                (0..=pos.min(t.len() - n))
                    .rev()
                    .find(|i| &t[*i..*i + n] == q)
                    .unwrap_or(NPOS)
            }

            "5rfindE$m"
            fn(s: StringPointer<$t>, c: $t, pos: usize) -> usize {
                let t = (*s).slice();
                let t = &t[..t.len().min(pos.saturating_add(1))];
                if <$t>::WIDE {
                    t.iter().rposition(|x| *x == c).unwrap_or(NPOS)
                } else {
                    let r = memrchr(t.as_ptr() as *const u8, c.int(), t.len()) as usize;
                    if r == 0 {
                        NPOS
                    } else {
                        r - t.as_ptr() as usize
                    }
                }
            }

            "13find_first_ofEPK$mm"
            fn(s: StringPointer<$t>, p: *const $t, pos: usize, n: usize) -> usize {
                let (t, q) = ((*s).slice(), slice_of(p, n));
                (pos..t.len()).find(|i| q.contains(&t[*i])).unwrap_or(NPOS)
            }

            "17find_first_not_ofEPK$mm"
            fn(s: StringPointer<$t>, p: *const $t, pos: usize, n: usize) -> usize {
                let (t, q) = ((*s).slice(), slice_of(p, n));
                (pos..t.len()).find(|i| !q.contains(&t[*i])).unwrap_or(NPOS)
            }

            "17find_first_not_ofE$m"
            fn(s: StringPointer<$t>, c: $t, pos: usize) -> usize {
                let t = (*s).slice();
                (pos..t.len()).find(|i| t[*i] != c).unwrap_or(NPOS)
            }

            "12find_last_ofEPK$mm"
            fn(s: StringPointer<$t>, p: *const $t, pos: usize, n: usize) -> usize {
                let (t, q) = ((*s).slice(), slice_of(p, n));
                (0..t.len().min(pos.saturating_add(1)))
                    .rev()
                    .find(|i| q.contains(&t[*i]))
                    .unwrap_or(NPOS)
            }

            "16find_last_not_ofEPK$mm"
            fn(s: StringPointer<$t>, p: *const $t, pos: usize, n: usize) -> usize {
                let (t, q) = ((*s).slice(), slice_of(p, n));
                (0..t.len().min(pos.saturating_add(1)))
                    .rev()
                    .find(|i| !q.contains(&t[*i]))
                    .unwrap_or(NPOS)
            }

            "16find_last_not_ofE$m"
            fn(s: StringPointer<$t>, c: $t, pos: usize) -> usize {
                let t = (*s).slice();
                (0..t.len().min(pos.saturating_add(1)))
                    .rev()
                    .find(|i| t[*i] != c)
                    .unwrap_or(NPOS)
            }

            "7compareEPK$"
            fn(s: StringPointer<$t>, p: *const $t) -> i32 {
                compare((*s).slice(), slice_of(p, length(p)))
            }

            "7compareEmmPK$"
            fn(s: StringPointer<$t>, pos: usize, n: usize, p: *const $t) -> i32 {
                let (a, n) = (*s).part(pos, n);
                compare(slice_of(a, n), slice_of(p, length(p)))
            }

            "7compareEmmPK$m"
            fn(s: StringPointer<$t>, pos: usize, n: usize, p: *const $t, m: usize) -> i32 {
                let (a, n) = (*s).part(pos, n);
                compare(slice_of(a, n), slice_of(p, m))
            }

            "7compareEmmRKS5_mm"
            fn(s: StringPointer<$t>, pos: usize, n: usize, o: StringPointer<$t>, from: usize, m: usize) -> i32 {
                let (a, n) = (*s).part(pos, n);
                let (b, m) = (*o).part(from, m);
                compare(slice_of(a, n), slice_of(b, m))
            }
        )
    };
    (@ $v:ident, $c:literal, $t:ty;
        $($($m:literal)+ fn($($a:ident: $at:ty),* $(,)?) $(-> $r:ty)? $b:block)*
        ; const
        $($($km:literal)+ fn($($ka:ident: $kat:ty),* $(,)?) $(-> $kr:ty)? $kb:block)*
    ) => {
        $({
            #[allow(clippy::too_many_arguments)]
            unsafe extern "C" fn f($($a: $at),*) $(-> $r)? $b
            $({
                const N: &[u8] = &spell::<{ $m.len() + 100 }>("_ZNSt3__112basic_stringI$NS_11char_traitsI$EENS_9allocatorI$EEE", $m, $c);
                $v.insert(name(N), f as *const () as usize);
            })+
        })*
        $({
            unsafe extern "C" fn f($($ka: $kat),*) $(-> $kr)? $kb
            $({
                const N: &[u8] = &spell::<{ $km.len() + 100 }>("_ZNKSt3__112basic_stringI$NS_11char_traitsI$EENS_9allocatorI$EEE", $km, $c);
                $v.insert(name(N), f as *const () as usize);
            })+
        })*
    };
}

pub const fn spell<const N: usize>(a: &str, b: &str, c: &str) -> [u8; N] {
    let mut o = [0; N];
    let mut n = 0;
    let mut k = 0;
    while k < 2 {
        let bytes = if k == 0 { a.as_bytes() } else { b.as_bytes() };
        let mut i = 0;
        while i < bytes.len() {
            o[n] = if bytes[i] == b'$' {
                c.as_bytes()[0]
            } else {
                bytes[i]
            };
            n += 1;
            i += 1;
        }
        k += 1;
    }
    o
}

pub fn name(b: &'static [u8]) -> &'static str {
    std::str::from_utf8(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]).unwrap()
}

impl<T: Letter> Str<T> {
    unsafe fn erase(&mut self, pos: usize, count: usize) {
        let len = self.len();
        if pos > len {
            outside()
        }
        let n = count.min(len - pos);
        if n > 0 {
            let d = self.start();
            ptr::copy(d.add(pos + n), d.add(pos), len - pos - n);
            self.set_len(len - n);
        }
    }

    pub unsafe fn reserve(&mut self, count: usize) {
        if count > Self::MAX {
            too_long()
        }
        if count > self.room() {
            let (len, old) = (self.len(), self.data());
            let room = Self::good(count);
            let memory = Self::memory(room);
            ptr::copy_nonoverlapping(old, memory, len);
            self.drop_memory();
            self.adopt(memory, room, len);
        }
    }

    unsafe fn shrink(&mut self) {
        let n = self.len();
        if self.long() && Self::good(n) < self.room() + 1 {
            let old = std::ptr::read(self);
            Self::init(self, old.data(), n);
            delete(layout::pointer(&old.0));
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn grow(
        &mut self,
        old: usize,
        more: usize,
        len: usize,
        keep: usize,
        del: usize,
        add: usize,
        p: *const T,
    ) {
        if more > Self::MAX - old {
            too_long()
        }
        let from = self.data();
        let room = Self::good((old + more).max(if old < Self::MAX / 2 {
            old * 2
        } else {
            Self::MAX
        }));
        let memory = Self::memory(room);
        ptr::copy_nonoverlapping(from, memory, keep);
        if !p.is_null() {
            ptr::copy_nonoverlapping(p, memory.add(keep), add);
        }
        ptr::copy_nonoverlapping(
            from.add(keep + del),
            memory.add(keep + add),
            len - del - keep,
        );
        if old + 1 != Self::SHORT {
            delete(from as usize);
        }
        self.adopt(memory, room, len - del + add);
    }
}

pub fn list(map: &mut HashMap<&'static str, usize>) {
    members!(map, "c", u8);
    members!(map, "w", i32);
    numbers(map);
}

pub fn integer<T: Letter>(s: &[T], mut base: u32) -> (Option<(bool, u128)>, usize) {
    let at = |i: usize| s.get(i).map_or(0, |c| c.code());
    let mut i = 0;
    while matches!(at(i), 9..=13 | 32) {
        i += 1;
    }
    let neg = at(i) == 45;
    if neg || at(i) == 43 {
        i += 1;
    }
    let digit = |c: u32| char::from_u32(c).and_then(|c| c.to_digit(36));
    if (base == 0 || base == 16)
        && at(i) == 48
        && at(i + 1) | 32 == 120
        && digit(at(i + 2)).is_some_and(|d| d < 16)
    {
        i += 2;
        base = 16;
    } else if base == 0 {
        base = if at(i) == 48 { 8 } else { 10 };
    }
    let (from, mut v) = (i, 0u128);
    while let Some(d) = digit(at(i)).filter(|d| *d < base) {
        v = (v * base as u128 + d as u128).min(1 << 100);
        i += 1;
    }
    if i == from {
        (None, 0)
    } else {
        (Some((neg, v)), i)
    }
}

unsafe fn signed<T: Letter>(
    string: StringPointer<T>,
    used: *mut usize,
    base: i32,
    lo: i128,
    hi: i128,
    name: &str,
) -> i64 {
    let (r, n) = integer((*string).slice(), base as u32);
    let Some((neg, v)) = r else {
        throw_invalid_argument(&format!("{name}: no conversion"))
    };
    let v = if neg { -(v as i128) } else { v as i128 };
    if v < lo || v > hi {
        throw_out_of_range(&format!("{name}: out of range"))
    }
    if !used.is_null() {
        *used = n;
    }
    v as i64
}

unsafe fn unsigned<T: Letter>(
    string: StringPointer<T>,
    used: *mut usize,
    base: i32,
    name: &str,
) -> u64 {
    let (r, n) = integer((*string).slice(), base as u32);
    let Some((neg, v)) = r else {
        throw_invalid_argument(&format!("{name}: no conversion"))
    };
    if v > u64::MAX as u128 {
        throw_out_of_range(&format!("{name}: out of range"))
    }
    if !used.is_null() {
        *used = n;
    }
    if neg {
        (v as u64).wrapping_neg()
    } else {
        v as u64
    }
}

unsafe fn checked(from: *const u8, end: *const u8, lost: bool, used: *mut usize, name: &str) {
    if from == end {
        throw_invalid_argument(&format!("{name}: no conversion"))
    }
    if lost && *crate::mac::system::__error() == 34 {
        throw_out_of_range(&format!("{name}: out of range"))
    }
    if !used.is_null() {
        *used = end as usize - from as usize;
    }
}

#[inline]
pub fn digits(b: &mut [u8; 24], mut value: u64, neg: bool) -> usize {
    let mut i = 24;
    loop {
        i -= 1;
        b[i] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    if neg {
        i -= 1;
        b[i] = b'-';
    }
    i
}

unsafe fn put_int(string: StringPointer<u8>, value: u64, neg: bool) -> StringPointer<u8> {
    let mut b = [0; 24];
    let i = digits(&mut b, value, neg);
    Str::init(string, b.as_ptr().add(i), 24 - i);
    string
}

pub struct Room<const N: usize>(pub [u8; N], pub usize);

impl<const N: usize> Write for Room<N> {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        let end = self.1 + text.len();
        self.0
            .get_mut(self.1..end)
            .ok_or(std::fmt::Error)?
            .copy_from_slice(text.as_bytes());
        self.1 = end;
        Ok(())
    }
}

unsafe fn put_float(string: StringPointer<u8>, value: f64) -> StringPointer<u8> {
    let mut room = Room([0; 330], 0);
    if value.is_nan() {
        return put(string, "nan");
    }
    let _ = write!(room, "{value:.6}");
    Str::init(string, room.0.as_ptr(), room.1);
    string
}

symbols! { numbers;
    "_ZNSt3__19to_stringEi"
    fn to_string_i(result: StringPointer<u8>, v: i32) -> StringPointer<u8> {
        put_int(result, v.unsigned_abs() as u64, v < 0)
    }

    "_ZNSt3__19to_stringEj"
    fn to_string_j(result: StringPointer<u8>, v: u32) -> StringPointer<u8> {
        put_int(result, v as u64, false)
    }

    "_ZNSt3__19to_stringEl" | "_ZNSt3__19to_stringEx"
    fn to_string_l(result: StringPointer<u8>, v: i64) -> StringPointer<u8> {
        put_int(result, v.unsigned_abs(), v < 0)
    }

    "_ZNSt3__19to_stringEm" | "_ZNSt3__19to_stringEy"
    fn to_string_m(result: StringPointer<u8>, v: u64) -> StringPointer<u8> {
        put_int(result, v, false)
    }

    "_ZNSt3__19to_stringEf"
    fn to_string_f(result: StringPointer<u8>, v: f32) -> StringPointer<u8> {
        put_float(result, v as f64)
    }

    "_ZNSt3__19to_stringEd"
    fn to_string_d(result: StringPointer<u8>, v: f64) -> StringPointer<u8> {
        put_float(result, v)
    }

    "_ZNSt3__14stoiERKNS_12basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEEPmi"
    fn stoi(s: StringPointer<u8>, n: *mut usize, b: i32) -> i32 {
        signed(s, n, b, i32::MIN as i128, i32::MAX as i128, "stoi") as i32
    }

    "_ZNSt3__14stolERKNS_12basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEEPmi"
    fn stol(s: StringPointer<u8>, n: *mut usize, b: i32) -> i64 {
        signed(s, n, b, i64::MIN as i128, i64::MAX as i128, "stol")
    }

    "_ZNSt3__15stollERKNS_12basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEEPmi"
    fn stoll(s: StringPointer<u8>, n: *mut usize, b: i32) -> i64 {
        signed(s, n, b, i64::MIN as i128, i64::MAX as i128, "stoll")
    }

    "_ZNSt3__15stoulERKNS_12basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEEPmi"
    fn stoul(s: StringPointer<u8>, n: *mut usize, b: i32) -> u64 {
        unsigned(s, n, b, "stoul")
    }

    "_ZNSt3__16stoullERKNS_12basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEEPmi"
    fn stoull(s: StringPointer<u8>, n: *mut usize, b: i32) -> u64 {
        unsigned(s, n, b, "stoull")
    }

    "_ZNSt3__14stodERKNS_12basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEEPm"
    fn stod(s: StringPointer<u8>, n: *mut usize) -> f64 {
        let p = (*s).data();
        let mut e = p;
        *crate::mac::system::__error() = 0;
        let v = strtod(p, &mut e);
        checked(p, e, v == 0.0 || v.is_infinite(), n, "stod");
        v
    }

    "_ZNSt3__14stofERKNS_12basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEEPm"
    fn stof(s: StringPointer<u8>, n: *mut usize) -> f32 {
        let p = (*s).data();
        let mut e = p;
        *crate::mac::system::__error() = 0;
        let v = strtof(p, &mut e);
        checked(p, e, v == 0.0 || v.is_infinite(), n, "stof");
        v
    }

    "_ZNSt3__14stoiERKNS_12basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEEEPmi"
    fn stoi_w(s: StringPointer<i32>, n: *mut usize, b: i32) -> i32 {
        signed(s, n, b, i32::MIN as i128, i32::MAX as i128, "stoi") as i32
    }

    "_ZNSt3__14stolERKNS_12basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEEEPmi"
    fn stol_w(s: StringPointer<i32>, n: *mut usize, b: i32) -> i64 {
        signed(s, n, b, i64::MIN as i128, i64::MAX as i128, "stol")
    }

    "_ZNSt3__15stollERKNS_12basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEEEPmi"
    fn stoll_w(s: StringPointer<i32>, n: *mut usize, b: i32) -> i64 {
        signed(s, n, b, i64::MIN as i128, i64::MAX as i128, "stoll")
    }

    "_ZNSt3__15stoulERKNS_12basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEEEPmi"
    fn stoul_w(s: StringPointer<i32>, n: *mut usize, b: i32) -> u64 {
        unsigned(s, n, b, "stoul")
    }

    "_ZNSt3__16stoullERKNS_12basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEEEPmi"
    fn stoull_w(s: StringPointer<i32>, n: *mut usize, b: i32) -> u64 {
        unsigned(s, n, b, "stoull")
    }

    "_ZNSt3__14stodERKNS_12basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEEEPm"
    fn stod_w(s: StringPointer<i32>, count: *mut usize) -> f64 {
        let mut empty = Str::EMPTY;
        for c in (*s).slice() {
            empty.push(if *c < 128 { *c as u8 } else { 1 });
        }
        let v = attempt(|| stod(&mut empty, count));
        end(&mut empty);
        match v {
            Ok(v) => v,
            Err(e) => resume(e),
        }
    }

    "_ZNSt3__14stofERKNS_12basic_stringIwNS_11char_traitsIwEENS_9allocatorIwEEEEPm"
    fn stof_w(s: StringPointer<i32>, count: *mut usize) -> f32 {
        let mut empty = Str::EMPTY;
        for c in (*s).slice() {
            empty.push(if *c < 128 { *c as u8 } else { 1 });
        }
        let v = attempt(|| stof(&mut empty, count));
        end(&mut empty);
        match v {
            Ok(v) => v,
            Err(e) => resume(e),
        }
    }

    "_ZNSt3__110to_wstringEi"
    fn to_wstring_i(result: StringPointer<i32>, v: i32) -> StringPointer<i32> {
        let mut b = [0; 24];
        let i = digits(&mut b, v.unsigned_abs() as u64, v < 0);
        put_as(result, &b[i..])
    }

    "_ZNSt3__110to_wstringEj"
    fn to_wstring_j(result: StringPointer<i32>, v: u32) -> StringPointer<i32> {
        let mut b = [0; 24];
        let i = digits(&mut b, v as u64, false);
        put_as(result, &b[i..])
    }

    "_ZNSt3__110to_wstringEl" | "_ZNSt3__110to_wstringEx"
    fn to_wstring_l(result: StringPointer<i32>, v: i64) -> StringPointer<i32> {
        let mut b = [0; 24];
        let i = digits(&mut b, v.unsigned_abs(), v < 0);
        put_as(result, &b[i..])
    }

    "_ZNSt3__110to_wstringEm" | "_ZNSt3__110to_wstringEy"
    fn to_wstring_m(result: StringPointer<i32>, v: u64) -> StringPointer<i32> {
        let mut b = [0; 24];
        let i = digits(&mut b, v, false);
        put_as(result, &b[i..])
    }

    "_ZNSt3__1plIcNS_11char_traitsIcEENS_9allocatorIcEEEENS_12basic_stringIT_T0_T1_EEPKS6_RKS9_"
    fn plus(result: StringPointer<u8>, p: *const u8, s: StringPointer<u8>) -> StringPointer<u8> {
        let n = length(p);
        (*result).0 = [0; 3];
        (*result).reserve(n + (*s).len());
        (*result).append(p, n);
        (*result).append((*s).data(), (*s).len());
        result
    }
}
