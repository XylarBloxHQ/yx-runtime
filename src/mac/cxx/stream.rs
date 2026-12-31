use std::collections::HashMap;
use std::sync::atomic::AtomicI32;
use std::sync::atomic::Ordering::*;

use super::errors::throw_ios_failure;
use super::except::{self, attempt};
use super::format::*;
use super::locale::{self, facet, mask, nr, wide};
use super::text::{length, name, spell, Letter};
use super::types::{class, first, single, Class, Single};
use super::{delete, virt, Pointer, Shared, Var};
use crate::util::*;

pub const BAD: u32 = 1;
pub const EOF: u32 = 2;
pub const FAIL: u32 = 4;

#[repr(C)]
pub struct Ios {
    pub vtable: Pointer,
    pub flags: u32,
    pub precision: i64,
    pub width: i64,
    pub state: u32,
    pub throws: u32,
    pub buf: usize,
    pub loc: usize,
    calls: *mut usize,
    call_ids: *mut i32,
    call_n: usize,
    call_cap: usize,
    longs: *mut i64,
    long_n: usize,
    long_cap: usize,
    ptrs: *mut usize,
    ptr_n: usize,
    ptr_cap: usize,
    pub tie: usize,
    pub fill: i32,
}

const _: () = assert!(std::mem::offset_of!(Ios, tie) == 136 && size_of::<Ios>() == 152);

#[repr(C)]
pub struct Buf<T> {
    vtable: Pointer,
    loc: usize,
    get_start: *mut T,
    get: *mut T,
    get_end: *mut T,
    put_start: *mut T,
    put: *mut T,
    put_end: *mut T,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Pos([u64; 17]);

impl Pos {
    const fn position(o: i64) -> Pos {
        let mut p = [0; 17];
        p[16] = o as u64;
        Pos(p)
    }
}

#[inline]
unsafe fn buffer_at<T>(p: usize) -> &'static mut Buf<T> {
    &mut *(p as *mut Buf<T>)
}

#[inline]
unsafe fn ios(s: usize) -> &'static mut Ios {
    &mut *(s.wrapping_add_signed(read_at::<isize>(read_at::<usize>(s) - 24)) as *mut Ios)
}

#[inline]
unsafe fn sgetc<T: Letter>(p: usize) -> i32 {
    let buffer = buffer_at::<T>(p);
    if buffer.get < buffer.get_end {
        (*buffer.get).int()
    } else {
        virt!(p, 9, () -> i32)
    }
}

#[inline]
unsafe fn sbumpc<T: Letter>(p: usize) -> i32 {
    let buffer = buffer_at::<T>(p);
    if buffer.get < buffer.get_end {
        let c = *buffer.get;
        buffer.get = buffer.get.add(1);
        c.int()
    } else {
        virt!(p, 10, () -> i32)
    }
}

#[inline]
pub unsafe fn at_end<T: Letter>(p: &mut usize) -> bool {
    if *p != 0 && sgetc::<T>(*p) == -1 {
        *p = 0;
    }
    *p == 0
}

#[inline]
pub unsafe fn peek<T: Letter>(p: usize) -> T {
    T::from(sgetc::<T>(p))
}

#[inline]
pub unsafe fn skip<T: Letter>(p: usize) {
    sbumpc::<T>(p);
}

#[inline]
pub unsafe fn sputn<T: Letter>(p: usize, s: *const T, count: usize) -> usize {
    let f: usize = read_at(read_at::<usize>(p) + 96);
    if f == xsputn::<T> as *const () as usize {
        let buffer = buffer_at::<T>(p);
        if count <= (buffer.put_end as usize - buffer.put as usize) / size_of::<T>() {
            if count > 0 {
                std::ptr::copy_nonoverlapping(s, buffer.put, count);
                buffer.put = buffer.put.add(count);
            }
            return count;
        }
    }
    virt!(p, 12, (*const T, i64) -> i64, s, count as i64).max(0) as usize
}

pub unsafe fn padded<T: Letter>(p: usize, i: *mut Ios, fill: T, s: &[T], split: usize) -> usize {
    if p == 0 {
        return 0;
    }
    let w = (*i).width.max(0) as usize;
    (*i).width = 0;
    if w <= s.len() {
        return if sputn(p, s.as_ptr(), s.len()) == s.len() {
            p
        } else {
            0
        };
    }
    let at = match (*i).flags & (LEFT | RIGHT | INTERNAL) {
        LEFT => s.len(),
        INTERNAL => split,
        _ => 0,
    };
    let mut left = w - s.len();
    if at > 0 && sputn(p, s.as_ptr(), at) != at {
        return 0;
    }
    let block = [fill; 32];
    while left > 0 {
        let n = left.min(32);
        if sputn(p, block.as_ptr(), n) != n {
            return 0;
        }
        left -= n;
    }
    if at < s.len() && sputn(p, s.as_ptr().add(at), s.len() - at) != s.len() - at {
        return 0;
    }
    p
}

unsafe fn fill_of<T: Letter>(i: &mut Ios) -> T {
    if i.fill == -1 {
        i.fill = 32;
    }
    T::from(i.fill)
}

unsafe fn set_state(i: &mut Ios, s: u32) {
    if s != 0 {
        clear(i, i.state | s)
    }
}

unsafe fn guarded(i: &mut Ios, f: impl FnOnce() -> u32) {
    match attempt(f) {
        Ok(s) => set_state(i, s),
        Err(error) => {
            i.state |= BAD;
            let on = i.throws & BAD != 0;
            except::caught(error, || on)
        }
    }
}

unsafe fn ready(s: usize) -> bool {
    let i = ios(s);
    if i.state != 0 {
        return false;
    }
    if i.tie != 0 {
        let t = i.tie;
        flush(t);
    }
    i.state == 0
}

unsafe fn after(s: usize) {
    let i = ios(s);
    if i.flags & UNITBUF != 0 && i.buf != 0 && i.state == 0 && except::uncaught() == 0 {
        let buffer = i.buf;
        if let Err(error) = attempt(|| {
            if virt!(buffer, 6, () -> i32) == -1 {
                set_state(i, BAD)
            }
        }) {
            except::caught(error, || false)
        }
    }
}

#[inline]
unsafe fn output(s: usize, f: impl FnOnce(&mut Ios) -> bool) -> usize {
    let i = ios(s);
    if ready(s) {
        let j = i as *mut Ios;
        guarded(i, || if f(&mut *j) { 0 } else { BAD | FAIL });
        after(s);
    }
    s
}

unsafe fn number<T: Letter, V: Copy>(
    s: usize,
    k: usize,
    own: unsafe extern "C" fn(usize, usize, *mut Ios, T, V) -> usize,
    v: V,
) -> usize {
    output(s, |i| {
        let f = facet(i.loc, nr::NUM_PUT + wide::<T>());
        let c = fill_of::<T>(i);
        let g: usize = read_at(read_at::<usize>(f) + k * 8);
        if g == own as usize {
            own(f, i.buf, i, c, v) != 0
        } else {
            std::mem::transmute::<usize, unsafe extern "C" fn(usize, usize, *mut Ios, T, V) -> usize>(
                g,
            )(f, i.buf, i, c, v)
                != 0
        }
    })
}

unsafe fn small<T: Letter>(s: usize, value: i64, bits: u32) -> usize {
    let raw = ios(s).flags & (OCT | HEX) != 0;
    let v = if raw {
        value & ((1 << bits) - 1)
    } else {
        value
    };
    number::<T, i64>(s, 4, locale::put_signed::<T>, v)
}

unsafe fn ready_in<T: Letter>(s: usize, no_skip: bool) -> bool {
    let i = ios(s);
    if i.state != 0 {
        set_state(i, FAIL);
        return false;
    }
    if i.tie != 0 {
        let t = i.tie;
        flush(t);
    }
    if !no_skip && i.flags & SKIPWS != 0 {
        let (p, l) = (i.buf, i.loc);
        let s = (|| {
            let f = facet(l, nr::CTYPE + wide::<T>());
            let own = T::WIDE || read_at::<usize>(f + 16) == locale::classic_table();
            loop {
                let c = sgetc::<T>(p);
                if c == -1 {
                    return EOF | FAIL;
                }
                let m = if own {
                    mask(T::from(c))
                } else {
                    read_at::<u32>(read_at::<usize>(f + 16) + (c as u8 as usize) * 4)
                };
                if m & locale::SPACE == 0 {
                    return 0;
                }
                sbumpc::<T>(p);
            }
        })();
        set_state(i, s);
    }
    i.state == 0
}

#[inline]
unsafe fn input<T: Letter>(s: usize, no_skip: bool, f: impl FnOnce(&mut Ios) -> u32) -> usize {
    if ready_in::<T>(s, no_skip) {
        let i = ios(s);
        let j = i as *mut Ios;
        guarded(i, || f(&mut *j));
    }
    s
}

unsafe fn read_number<T: Letter, V: Default + Copy>(s: usize, k: usize) -> (Option<V>, u32) {
    let mut v = V::default();
    let mut err = 0;
    let mut ran = false;
    let (v2, e2, r2) = (&raw mut v, &raw mut err, &raw mut ran);
    input::<T>(s, false, |i| {
        let f = facet(i.loc, nr::NUM_GET + wide::<T>());
        virt!(
            f,
            k,
            (usize, usize, *mut Ios, *mut u32, *mut V) -> usize,
            i.buf,
            0usize,
            i,
            e2,
            v2
        );
        *r2 = true;
        0
    });
    (if ran { Some(v) } else { None }, err)
}

unsafe fn take<T: Letter, V: Default + Copy>(s: usize, k: usize, to: *mut V) -> usize {
    let (v, e) = read_number::<T, V>(s, k);
    if let Some(v) = v {
        *to = v;
        set_state(ios(s), e);
    }
    s
}

unsafe fn take_small<T: Letter, V: Copy>(
    s: usize,
    to: *mut V,
    lo: i64,
    hi: i64,
    cut: fn(i64) -> V,
) -> usize {
    let (value, mut e) = read_number::<T, i64>(s, 4);
    if let Some(v) = value {
        if v < lo || v > hi {
            e |= FAIL;
        }
        *to = cut(v.clamp(lo, hi));
        set_state(ios(s), e);
    }
    s
}

unsafe fn count(s: usize) -> *mut i64 {
    (s + 8) as *mut i64
}

unsafe extern "C" fn nothing_loc(_p: usize, _l: usize) {}

unsafe extern "C" fn zero(_p: usize) -> i32 {
    0
}

unsafe extern "C" fn zero_long(_p: usize) -> i64 {
    0
}

unsafe extern "C" fn none(_p: usize) -> i32 {
    -1
}

unsafe extern "C" fn none_of(_p: usize, _c: i32) -> i32 {
    -1
}

unsafe extern "C" fn setbuf(p: usize, _s: usize, _n: i64) -> usize {
    p
}

unsafe extern "C" fn seekoff(r: *mut Pos, _p: usize, _o: i64, _way: i32, _m: u32) -> *mut Pos {
    *r = Pos::position(-1);
    r
}

unsafe extern "C" fn seekpos(r: *mut Pos, _p: usize, _at: Pos, _m: u32) -> *mut Pos {
    *r = Pos::position(-1);
    r
}

unsafe extern "C" fn uflow(p: usize) -> i32 {
    let c = virt!(p, 9, () -> i32);
    if c != -1 {
        buffer_at::<u8>(p).get = buffer_at::<u8>(p).get.add(1);
    }
    c
}

unsafe extern "C" fn uflow_w(p: usize) -> i32 {
    let c = virt!(p, 9, () -> i32);
    if c != -1 {
        buffer_at::<i32>(p).get = buffer_at::<i32>(p).get.add(1);
    }
    c
}

unsafe extern "C" fn xsgetn<T: Letter>(p: usize, d: *mut T, count: i64) -> i64 {
    let buffer = buffer_at::<T>(p);
    let mut i = 0;
    while i < count {
        let have = (buffer.get_end as usize - buffer.get as usize) / size_of::<T>();
        if have > 0 {
            let k = have.min((count - i) as usize);
            std::ptr::copy_nonoverlapping(buffer.get, d.add(i as usize), k);
            buffer.get = buffer.get.add(k);
            i += k as i64;
        } else {
            let c = virt!(p, 10, () -> i32);
            if c == -1 {
                break;
            }
            *d.add(i as usize) = T::from(c);
            i += 1;
        }
    }
    i
}

unsafe extern "C" fn xsputn<T: Letter>(p: usize, s: *const T, count: i64) -> i64 {
    let buffer = buffer_at::<T>(p);
    let mut i = 0;
    while i < count {
        let room = (buffer.put_end as usize - buffer.put as usize) / size_of::<T>();
        if room > 0 {
            let k = room.min((count - i) as usize);
            std::ptr::copy_nonoverlapping(s.add(i as usize), buffer.put, k);
            buffer.put = buffer.put.add(k);
            i += k as i64;
        } else {
            if virt!(p, 13, (i32) -> i32, (*s.add(i as usize)).int()) == -1 {
                break;
            }
            i += 1;
        }
    }
    i
}

unsafe extern "C" fn buf_end(p: usize) {
    locale::let_go(read_at(p + 8))
}

unsafe extern "C" fn buf_delete(p: usize) {
    buf_end(p);
    delete(p)
}

unsafe extern "C" fn buf_new(pointer: usize) {
    std::ptr::write_bytes(pointer as *mut u8, 0, 64);
    write_at(pointer, first(&VT_BUF));
    write_at(pointer + 8, locale::current());
}

unsafe extern "C" fn buf_new_w(p: usize) {
    buf_new(p);
    write_at(p, first(&VT_BUF_W));
}

unsafe extern "C" fn buf_swap(p: usize, o: usize) {
    for k in 1..8 {
        std::ptr::swap((p + k * 8) as *mut usize, (o + k * 8) as *mut usize);
    }
}

unsafe extern "C" fn buf_copy(pointer: usize, o: usize) {
    let vt: usize = read_at(pointer);
    std::ptr::copy_nonoverlapping(o as *const u8, pointer as *mut u8, 64);
    write_at(pointer, vt);
    locale::hold(read_at(pointer + 8));
}

unsafe extern "C" fn buf_assign(p: usize, o: usize) -> usize {
    if p != o {
        let old: usize = read_at(p + 8);
        buf_copy(p, o);
        locale::let_go(old);
    }
    p
}

type Multi<const N: usize> = Shared<([Pointer; 3], [Pointer; N])>;

const fn virtual_base(name: &'static std::ffi::CStr, base: Pointer) -> Multi<2> {
    Shared((
        [
            first(&super::types::VT_VMI),
            name.as_ptr() as Pointer,
            (1usize << 32) as Pointer,
        ],
        [base, -6141isize as Pointer],
    ))
}

pub static TI_IOS_BASE: Class = class(c"NSt3__18ios_baseE");
static VT_IOS_BASE: Shared<[Pointer; 4]> = Shared([
    std::ptr::null(),
    &raw const TI_IOS_BASE as Pointer,
    ios_end as Pointer,
    ios_delete as Pointer,
]);

macro_rules! streams {
    (
        $(
            $buf:ident $tbuf:ident $ios:ident $tios:ident $is:ident $tis:ident
            $os:ident $tos:ident $ioss:ident $tioss:ident $t:ty, $c:literal $uflow:ident;
        )*
    ) => {
        $(
            static $tbuf: Class = class(cstr(concat!(
                "NSt3__115basic_streambufI",
                $c,
                "NS_11char_traitsI",
                $c,
                "EEEE\0"
            )));

            static $buf: Shared<[Pointer; 16]> = Shared([
                std::ptr::null(),
                &raw const $tbuf as Pointer,
                buf_end as Pointer,
                buf_delete as Pointer,
                nothing_loc as Pointer,
                setbuf as Pointer,
                seekoff as Pointer,
                seekpos as Pointer,
                zero as Pointer,
                zero_long as Pointer,
                xsgetn::<$t> as Pointer,
                none as Pointer,
                $uflow as Pointer,
                none_of as Pointer,
                xsputn::<$t> as Pointer,
                none_of as Pointer
            ]);

            static $tios: Single = single(
                cstr(concat!("NSt3__19basic_iosI", $c, "NS_11char_traitsI", $c, "EEEE\0")),
                &raw const TI_IOS_BASE as Pointer
            );

            static $ios: Shared<[Pointer; 4]> = Shared([
                std::ptr::null(),
                &raw const $tios as Pointer,
                ios_end as Pointer,
                ios_delete as Pointer
            ]);

            static $tis: Multi<2> = virtual_base(
                cstr(concat!("NSt3__113basic_istreamI", $c, "NS_11char_traitsI", $c, "EEEE\0")),
                &raw const $tios as Pointer
            );

            static $tos: Multi<2> = virtual_base(
                cstr(concat!("NSt3__113basic_ostreamI", $c, "NS_11char_traitsI", $c, "EEEE\0")),
                &raw const $tios as Pointer
            );

            static $tioss: Multi<4> = Shared((
                [
                    first(&super::types::VT_VMI),
                    concat!(
                        "NSt3__114basic_iostreamI",
                        $c,
                        "NS_11char_traitsI",
                        $c,
                        "EEEE\0"
                    ).as_ptr() as Pointer,
                    (2usize << 32 | 2) as Pointer
                ],
                [&raw const $tis as Pointer, 2usize as Pointer, &raw const $tos as Pointer, 4098usize as Pointer]
            ));

            static $is: Shared<[Pointer; 10]> = Shared([
                16usize as Pointer,
                std::ptr::null(),
                &raw const $tis as Pointer,
                istream_end as Pointer,
                istream_delete as Pointer,
                -16isize as Pointer,
                -16isize as Pointer,
                &raw const $tis as Pointer,
                istream_end_v as Pointer,
                istream_delete_v as Pointer
            ]);

            static $os: Shared<[Pointer; 10]> = Shared([
                8usize as Pointer,
                std::ptr::null(),
                &raw const $tos as Pointer,
                ostream_end as Pointer,
                ostream_delete as Pointer,
                -8isize as Pointer,
                -8isize as Pointer,
                &raw const $tos as Pointer,
                ostream_end_v as Pointer,
                ostream_delete_v as Pointer
            ]);

            static $ioss: Shared<[Pointer; 15]> = Shared([
                24usize as Pointer,
                std::ptr::null(),
                &raw const $tioss as Pointer,
                iostream_end as Pointer,
                iostream_delete as Pointer,
                8usize as Pointer,
                -16isize as Pointer,
                &raw const $tioss as Pointer,
                iostream_end_o as Pointer,
                iostream_delete_o as Pointer,
                -24isize as Pointer,
                -24isize as Pointer,
                &raw const $tioss as Pointer,
                iostream_end_v as Pointer,
                iostream_delete_v as Pointer
            ]);
        )*
    };
}

const fn cstr(text: &'static str) -> &'static std::ffi::CStr {
    match std::ffi::CStr::from_bytes_with_nul(text.as_bytes()) {
        Ok(s) => s,
        Err(_) => panic!(),
    }
}
streams! {
    VT_BUF TI_BUF VT_IOS TI_IOS VT_IS TI_IS VT_OS TI_OS VT_IOSS TI_IOSS u8, "c" uflow;
    VT_BUF_W TI_BUF_W VT_IOS_W TI_IOS_W VT_IS_W TI_IS_W VT_OS_W TI_OS_W VT_IOSS_W TI_IOSS_W
        i32, "w" uflow_w;
}

unsafe fn whole(i: usize) -> usize {
    i.wrapping_add_signed(read_at::<isize>(read_at::<usize>(i) - 24))
}

unsafe extern "C" fn istream_end(s: usize) {
    ios_end(s + 16)
}

unsafe extern "C" fn istream_delete(s: usize) {
    istream_end(s);
    delete(s)
}

unsafe extern "C" fn istream_end_v(i: usize) {
    istream_end(whole(i))
}

unsafe extern "C" fn istream_delete_v(i: usize) {
    istream_delete(whole(i))
}

unsafe extern "C" fn ostream_end(s: usize) {
    ios_end(s + 8)
}

unsafe extern "C" fn ostream_delete(s: usize) {
    ostream_end(s);
    delete(s)
}

unsafe extern "C" fn ostream_end_v(i: usize) {
    ostream_end(whole(i))
}

unsafe extern "C" fn ostream_delete_v(i: usize) {
    ostream_delete(whole(i))
}

unsafe extern "C" fn iostream_end(s: usize) {
    ios_end(s + 24)
}

unsafe extern "C" fn iostream_delete(s: usize) {
    iostream_end(s);
    delete(s)
}

unsafe extern "C" fn iostream_end_v(i: usize) {
    iostream_end(whole(i))
}

unsafe extern "C" fn iostream_delete_v(i: usize) {
    iostream_delete(whole(i))
}

unsafe extern "C" fn iostream_end_o(s: usize) {
    iostream_end(s - 16)
}

unsafe extern "C" fn iostream_delete_o(s: usize) {
    iostream_delete(s - 16)
}

unsafe extern "C" fn base_end(s: usize, vtt: *const usize) {
    write_at(s, *vtt);
    write_at(
        s.wrapping_add_signed(read_at::<isize>(*vtt - 24)),
        *vtt.add(1),
    );
}

unsafe extern "C" fn iostream_base_end(s: usize, vtt: *const usize) {
    write_at(s, *vtt);
    write_at(
        s.wrapping_add_signed(read_at::<isize>(*vtt - 24)),
        *vtt.add(5),
    );
    write_at(s + 16, *vtt.add(6));
}

extern "C" {
    fn fwrite(p: *const u8, s: usize, n: usize, f: usize) -> usize;
    fn fflush(f: usize) -> i32;
    fn getc(f: usize) -> i32;
    fn ungetc(c: i32, f: usize) -> i32;

    static stdin: usize;
    static stdout: usize;
    static stderr: usize;
}

unsafe fn file(p: usize) -> usize {
    match read_at::<usize>(p + 64) {
        0 => stdin,
        1 => stdout,
        _ => stderr,
    }
}

unsafe extern "C" fn std_put(p: usize, s: *const u8, n: i64) -> i64 {
    fwrite(s, 1, n.max(0) as usize, file(p)) as i64
}

unsafe extern "C" fn std_over(p: usize, c: i32) -> i32 {
    if c == -1 {
        return 0;
    }
    if fwrite(&(c as u8), 1, 1, file(p)) == 1 {
        c
    } else {
        -1
    }
}

unsafe extern "C" fn std_sync(p: usize) -> i32 {
    if fflush(file(p)) == 0 {
        0
    } else {
        -1
    }
}

unsafe extern "C" fn std_put_w(p: usize, s: *const i32, count: i64) -> i64 {
    for i in 0..count {
        if std_over_w(p, *s.add(i as usize)) == -1 {
            return i;
        }
    }
    count
}

unsafe extern "C" fn std_over_w(p: usize, c: i32) -> i32 {
    let mut u = [0; 4];
    let Some(letter) = char::from_u32(c as u32) else {
        return if c == -1 { 0 } else { -1 };
    };
    let text = letter.encode_utf8(&mut u);
    if fwrite(text.as_ptr(), 1, text.len(), file(p)) == text.len() {
        c
    } else {
        -1
    }
}

unsafe extern "C" fn in_under(p: usize) -> i32 {
    let c = getc(file(p));
    if c != -1 {
        ungetc(c, file(p));
    }
    c
}

unsafe extern "C" fn in_uflow(p: usize) -> i32 {
    let c = getc(file(p));
    write_at(p + 72, c);
    c
}

unsafe extern "C" fn in_back(p: usize, c: i32) -> i32 {
    let c = if c == -1 { read_at(p + 72) } else { c };
    write_at(p + 72, -1i32);
    if c == -1 {
        -1
    } else {
        ungetc(c, file(p))
    }
}

unsafe extern "C" fn in_under_w(p: usize) -> i32 {
    let q = p + 72;
    let c: i32 = read_at(q);
    if c != -1 {
        return c;
    }
    let c = in_wide(p);
    write_at(q, c);
    c
}

unsafe extern "C" fn in_uflow_w(p: usize) -> i32 {
    let c = in_under_w(p);
    write_at(p + 72, -1i32);
    c
}

unsafe extern "C" fn in_back_w(p: usize, c: i32) -> i32 {
    if c != -1 {
        write_at(p + 72, c);
    }
    c
}

unsafe fn in_wide(p: usize) -> i32 {
    let c = getc(file(p));
    if c < 0x80 {
        return c;
    }
    let count = c.leading_ones_of_byte();
    let mut value = c & (0x7f >> count);
    for _ in 1..count {
        let d = getc(file(p));
        if d == -1 {
            return -1;
        }
        value = value << 6 | (d & 0x3f);
    }
    value
}

trait Lead {
    fn leading_ones_of_byte(self) -> u32;
}

impl Lead for i32 {
    fn leading_ones_of_byte(self) -> u32 {
        (self as u8).leading_ones().clamp(2, 4)
    }
}

static VT_OUT: Shared<[Pointer; 16]> = Shared([
    std::ptr::null(),
    &raw const TI_BUF as Pointer,
    buf_end as Pointer,
    buf_delete as Pointer,
    nothing_loc as Pointer,
    setbuf as Pointer,
    seekoff as Pointer,
    seekpos as Pointer,
    std_sync as Pointer,
    zero_long as Pointer,
    xsgetn::<u8> as Pointer,
    none as Pointer,
    uflow as Pointer,
    none_of as Pointer,
    std_put as Pointer,
    std_over as Pointer,
]);

static VT_OUT_W: Shared<[Pointer; 16]> = Shared([
    std::ptr::null(),
    &raw const TI_BUF_W as Pointer,
    buf_end as Pointer,
    buf_delete as Pointer,
    nothing_loc as Pointer,
    setbuf as Pointer,
    seekoff as Pointer,
    seekpos as Pointer,
    std_sync as Pointer,
    zero_long as Pointer,
    xsgetn::<i32> as Pointer,
    none as Pointer,
    uflow_w as Pointer,
    none_of as Pointer,
    std_put_w as Pointer,
    std_over_w as Pointer,
]);

static VT_IN: Shared<[Pointer; 16]> = Shared([
    std::ptr::null(),
    &raw const TI_BUF as Pointer,
    buf_end as Pointer,
    buf_delete as Pointer,
    nothing_loc as Pointer,
    setbuf as Pointer,
    seekoff as Pointer,
    seekpos as Pointer,
    zero as Pointer,
    zero_long as Pointer,
    xsgetn::<u8> as Pointer,
    in_under as Pointer,
    in_uflow as Pointer,
    in_back as Pointer,
    xsputn::<u8> as Pointer,
    none_of as Pointer,
]);

static VT_IN_W: Shared<[Pointer; 16]> = Shared([
    std::ptr::null(),
    &raw const TI_BUF_W as Pointer,
    buf_end as Pointer,
    buf_delete as Pointer,
    nothing_loc as Pointer,
    setbuf as Pointer,
    seekoff as Pointer,
    seekpos as Pointer,
    zero as Pointer,
    zero_long as Pointer,
    xsgetn::<i32> as Pointer,
    in_under_w as Pointer,
    in_uflow_w as Pointer,
    in_back_w as Pointer,
    xsputn::<i32> as Pointer,
    none_of as Pointer,
]);

static STD: Var<[[usize; 21]; 8]> = Var::new([[0; 21]; 8]);
static BUFS: Var<[[usize; 10]; 8]> = Var::new([[0; 10]; 8]);

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    unsafe {
        let (s, bufs) = (STD.pointer() as usize, BUFS.pointer() as usize);
        let at = |k: usize| s + k * 168;
        for k in 0..8 {
            let p = bufs + k * 80;
            let (w, input) = (k >= 4, k % 4 == 0);
            write_at(
                p,
                match (w, input) {
                    (false, true) => first(&VT_IN),
                    (false, false) => first(&VT_OUT),
                    (true, true) => first(&VT_IN_W),
                    _ => first(&VT_OUT_W),
                },
            );
            write_at(p + 8, locale::classic_imp());
            write_at(p + 64, [0usize, 1, 2, 2][k % 4]);
            write_at(p + 72, -1i32);
            let o = at(k);
            let (vt, off): (usize, usize) = if input {
                (
                    if w {
                        &raw const VT_IS_W as usize
                    } else {
                        &raw const VT_IS as usize
                    },
                    16,
                )
            } else {
                (
                    if w {
                        &raw const VT_OS_W as usize
                    } else {
                        &raw const VT_OS as usize
                    },
                    8,
                )
            };
            write_at(o, vt + 24);
            write_at(o + off, vt + 64);
            init((o + off) as *mut Ios, p);
            (*((o + off) as *mut Ios)).fill = -1;
            if k % 4 == 2 {
                (*((o + off) as *mut Ios)).flags |= UNITBUF;
            }
        }
        for w in [0, 4] {
            ios(at(w)).tie = at(w + 1);
            ios(at(w + 2)).tie = at(w + 1);
        }
        for (k, name) in [
            "_ZNSt3__13cinE",
            "_ZNSt3__14coutE",
            "_ZNSt3__14cerrE",
            "_ZNSt3__14clogE",
            "_ZNSt3__14wcinE",
            "_ZNSt3__15wcoutE",
            "_ZNSt3__15wcerrE",
            "_ZNSt3__15wclogE",
        ]
        .into_iter()
        .enumerate()
        {
            map.insert(name, at(k));
        }
    }
    map.insert("_ZTINSt3__18ios_baseE", &raw const TI_IOS_BASE as usize);
    map.insert("_ZTVNSt3__18ios_baseE", &raw const VT_IOS_BASE as usize);

    macro_rules! put {
        ($c:literal, $($m:literal = $f:expr),* $(,)?) => {
            $({
                const N: &[u8] = &spell::<{ $m.len() }>("", $m, $c);
                map.insert(name(N), $f as *const () as usize);
            })*
        };
    }

    macro_rules! both {
        (
            $c:literal,
            $t:ty,
            $buf:ident $tbuf:ident $ios:ident $tios:ident $is:ident $tis:ident
            $os:ident $tos:ident $ioss:ident $tioss:ident $uflow:ident $new:ident
        ) => {
            put!(
                $c,
                "_ZTVNSt3__115basic_streambufI$NS_11char_traitsI$EEEE" = &raw const $buf,
                "_ZTINSt3__115basic_streambufI$NS_11char_traitsI$EEEE" = &raw const $tbuf,
                "_ZTVNSt3__19basic_iosI$NS_11char_traitsI$EEEE" = &raw const $ios,
                "_ZTINSt3__19basic_iosI$NS_11char_traitsI$EEEE" = &raw const $tios,
                "_ZTVNSt3__113basic_istreamI$NS_11char_traitsI$EEEE" = &raw const $is,
                "_ZTINSt3__113basic_istreamI$NS_11char_traitsI$EEEE" = &raw const $tis,
                "_ZTVNSt3__113basic_ostreamI$NS_11char_traitsI$EEEE" = &raw const $os,
                "_ZTINSt3__113basic_ostreamI$NS_11char_traitsI$EEEE" = &raw const $tos,
                "_ZTVNSt3__114basic_iostreamI$NS_11char_traitsI$EEEE" = &raw const $ioss,
                "_ZTINSt3__114basic_iostreamI$NS_11char_traitsI$EEEE" = &raw const $tioss,
                "_ZNSt3__19basic_iosI$NS_11char_traitsI$EEE7copyfmtERKS3_" = copyfmt_all,
                "_ZNSt3__19basic_iosI$NS_11char_traitsI$EEED0Ev" = ios_delete,
                "_ZNSt3__19basic_iosI$NS_11char_traitsI$EEED1Ev" = ios_end,
                "_ZNSt3__19basic_iosI$NS_11char_traitsI$EEED2Ev" = ios_end,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEED0Ev" = istream_delete,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEED1Ev" = istream_end,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEED2Ev" = base_end,
                "_ZTv0_n24_NSt3__113basic_istreamI$NS_11char_traitsI$EEED0Ev" = istream_delete_v,
                "_ZTv0_n24_NSt3__113basic_istreamI$NS_11char_traitsI$EEED1Ev" = istream_end_v,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEED0Ev" = ostream_delete,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEED1Ev" = ostream_end,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEED2Ev" = base_end,
                "_ZTv0_n24_NSt3__113basic_ostreamI$NS_11char_traitsI$EEED0Ev" = ostream_delete_v,
                "_ZTv0_n24_NSt3__113basic_ostreamI$NS_11char_traitsI$EEED1Ev" = ostream_end_v,
                "_ZNSt3__114basic_iostreamI$NS_11char_traitsI$EEED0Ev" = iostream_delete,
                "_ZNSt3__114basic_iostreamI$NS_11char_traitsI$EEED1Ev" = iostream_end,
                "_ZNSt3__114basic_iostreamI$NS_11char_traitsI$EEED2Ev" = iostream_base_end,
                "_ZThn16_NSt3__114basic_iostreamI$NS_11char_traitsI$EEED0Ev" = iostream_delete_o,
                "_ZThn16_NSt3__114basic_iostreamI$NS_11char_traitsI$EEED1Ev" = iostream_end_o,
                "_ZTv0_n24_NSt3__114basic_iostreamI$NS_11char_traitsI$EEED0Ev" = iostream_delete_v,
                "_ZTv0_n24_NSt3__114basic_iostreamI$NS_11char_traitsI$EEED1Ev" = iostream_end_v,
                "_ZNSt3__115basic_streambufI$NS_11char_traitsI$EEEC1Ev" = $new,
                "_ZNSt3__115basic_streambufI$NS_11char_traitsI$EEEC2Ev" = $new,
                "_ZNSt3__115basic_streambufI$NS_11char_traitsI$EEED0Ev" = buf_delete,
                "_ZNSt3__115basic_streambufI$NS_11char_traitsI$EEED1Ev" = buf_end,
                "_ZNSt3__115basic_streambufI$NS_11char_traitsI$EEED2Ev" = buf_end,
                "_ZNSt3__115basic_streambufI$NS_11char_traitsI$EEEC1ERKS3_" = buf_copy_new,
                "_ZNSt3__115basic_streambufI$NS_11char_traitsI$EEEC2ERKS3_" = buf_copy_new,
                "_ZNSt3__115basic_streambufI$NS_11char_traitsI$EEEaSERKS3_" = buf_assign,
                "_ZNSt3__115basic_streambufI$NS_11char_traitsI$EEE4swapERS3_" = buf_swap,
                "_ZNSt3__115basic_streambufI$NS_11char_traitsI$EEE5imbueERKNS_6localeE" = nothing_loc,
                "_ZNSt3__115basic_streambufI$NS_11char_traitsI$EEE6setbufEP$l" = setbuf,
                "_ZNSt3__115basic_streambufI$NS_11char_traitsI$EEE7seekoffExNS_8ios_base7seekdirEj" = seekoff,
                "_ZNSt3__115basic_streambufI$NS_11char_traitsI$EEE7seekposENS_4fposI11__mbstate_tEEj" = seekpos,
                "_ZNSt3__115basic_streambufI$NS_11char_traitsI$EEE4syncEv" = zero,
                "_ZNSt3__115basic_streambufI$NS_11char_traitsI$EEE9showmanycEv" = zero_long,
                "_ZNSt3__115basic_streambufI$NS_11char_traitsI$EEE6xsgetnEP$l" = xsgetn::<$t>,
                "_ZNSt3__115basic_streambufI$NS_11char_traitsI$EEE9underflowEv" = none,
                "_ZNSt3__115basic_streambufI$NS_11char_traitsI$EEE5uflowEv" = $uflow,
                "_ZNSt3__115basic_streambufI$NS_11char_traitsI$EEE9pbackfailEi" = none_of,
                "_ZNSt3__115basic_streambufI$NS_11char_traitsI$EEE6xsputnEPK$l" = xsputn::<$t>,
                "_ZNSt3__115basic_streambufI$NS_11char_traitsI$EEE8overflowEi" = none_of,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEE6sentryC1ERS3_b" = in_sentry::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEE6sentryC2ERS3_b" = in_sentry::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEE3getEv" = get::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEE4peekEv" = peek_in::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEE4readEP$l" = read::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEE8readsomeEP$l" = readsome::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEE6ignoreEli" = ignore::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEE7getlineEP$l$" = getline::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEE3getEP$l$" = get_line::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEE7putbackE$" = putback::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEE5ungetEv" = unget::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEE4syncEv" = sync_in::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEE5seekgENS_4fposI11__mbstate_tEE" = seekg::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEE5seekgExNS_8ios_base7seekdirE" = seekg_off::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEE5tellgEv" = tellg::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEErsEPNS_15basic_streambufI$S2_EE" = in_buf::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEErsERb" = in_bool::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEErsERs" = in_i16::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEErsERt" = in_u16::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEErsERi" = in_i32::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEErsERj" = in_u32::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEErsERl" = in_i64::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEErsERx" = in_i64l::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEErsERm" = in_u64::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEErsERy" = in_u64l::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEErsERf" = in_f32::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEErsERd" = in_f64::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEErsERe" = in_f80::<$t>,
                "_ZNSt3__113basic_istreamI$NS_11char_traitsI$EEErsERPv" = in_pointer::<$t>,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEE6sentryC1ERS3_" = out_sentry,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEE6sentryC2ERS3_" = out_sentry,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEE6sentryD1Ev" = out_sentry_end,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEE6sentryD2Ev" = out_sentry_end,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEE3putE$" = put_char::<$t>,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEE5writeEPK$l" = write::<$t>,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEE5flushEv" = flush,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEE5tellpEv" = tellp,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEE5seekpENS_4fposI11__mbstate_tEE" = seekp,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEE5seekpExNS_8ios_base7seekdirE" = seekp_off,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEElsEb" = out_bool::<$t>,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEElsEs" = out_i16::<$t>,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEElsEt" = out_u16::<$t>,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEElsEi" = out_i32::<$t>,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEElsEj" = out_u32::<$t>,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEElsEl" = out_i64::<$t>,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEElsEx" = out_i64l::<$t>,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEElsEm" = out_u64::<$t>,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEElsEy" = out_u64l::<$t>,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEElsEf" = out_f32::<$t>,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEElsEd" = out_f64::<$t>,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEElsEe" = out_f80::<$t>,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEElsEPKv" = out_pointer::<$t>,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEElsEDn" = out_null::<$t>,
                "_ZNSt3__113basic_ostreamI$NS_11char_traitsI$EEElsEPNS_15basic_streambufI$S2_EE" = out_buf::<$t>,
            )
        };
    }
    both!(
        "c",
        u8,
        VT_BUF TI_BUF VT_IOS TI_IOS VT_IS TI_IS VT_OS TI_OS VT_IOSS TI_IOSS uflow buf_new
    );
    both!(
        "w",
        i32,
        VT_BUF_W TI_BUF_W VT_IOS_W TI_IOS_W VT_IS_W TI_IS_W VT_OS_W TI_OS_W VT_IOSS_W TI_IOSS_W
            uflow_w buf_new_w
    );
    put!(
        "c",
        "_ZNSt3__1lsINS_11char_traitsI$EEEERNS_13basic_ostreamI$T_EES6_PKc" = out_text,
        "_ZNSt3__1lsINS_11char_traitsI$EEEERNS_13basic_ostreamI$T_EES6_$" = out_char
    );
}

unsafe extern "C" fn buf_copy_new(p: usize, o: usize) {
    write_at(p, first(&VT_BUF));
    buf_copy(p, o)
}

unsafe extern "C" fn out_text(s: usize, p: *const u8) -> usize {
    output(s, |i| {
        let c = fill_of::<u8>(i);
        padded(i.buf, i, c, std::slice::from_raw_parts(p, length(p)), 0) != 0
    })
}

unsafe extern "C" fn out_char(s: usize, ch: u8) -> usize {
    output(s, |i| {
        let c = fill_of::<u8>(i);
        padded(i.buf, i, c, &[ch], 0) != 0
    })
}

unsafe extern "C" fn in_sentry<T: Letter>(o: *mut bool, s: usize, no_skip: bool) {
    *o = false;
    *o = ready_in::<T>(s, no_skip);
}

unsafe extern "C" fn get<T: Letter>(s: usize) -> i32 {
    let mut result = -1;
    *count(s) = 0;
    let p = &raw mut result;
    input::<T>(s, true, |i| {
        *p = sbumpc::<T>(i.buf);
        if *p == -1 {
            FAIL | EOF
        } else {
            *count(s) = 1;
            0
        }
    });
    result
}

unsafe extern "C" fn peek_in<T: Letter>(s: usize) -> i32 {
    let mut result = -1;
    *count(s) = 0;
    let p = &raw mut result;
    input::<T>(s, true, |i| {
        *p = sgetc::<T>(i.buf);
        if *p == -1 {
            EOF
        } else {
            0
        }
    });
    result
}

unsafe extern "C" fn read<T: Letter>(s: usize, d: *mut T, n: i64) -> usize {
    *count(s) = 0;
    input::<T>(s, true, |i| {
        let k = virt!(i.buf, 8, (*mut T, i64) -> i64, d, n);
        *count(s) = k;
        if k != n {
            FAIL | EOF
        } else {
            0
        }
    })
}

unsafe extern "C" fn readsome<T: Letter>(s: usize, d: *mut T, n: i64) -> i64 {
    *count(s) = 0;
    input::<T>(s, true, |i| {
        let buffer = buffer_at::<T>(i.buf);
        let mut have = (buffer.get_end as i64 - buffer.get as i64) / size_of::<T>() as i64;
        if have == 0 {
            have = virt!(i.buf, 7, () -> i64);
        }
        if have == -1 {
            return EOF;
        }
        if have > 0 {
            let k = virt!(i.buf, 8, (*mut T, i64) -> i64, d, n.min(have));
            *count(s) = k;
            if k != n.min(have) {
                return FAIL | EOF;
            }
        }
        0
    });
    *count(s)
}

unsafe extern "C" fn ignore<T: Letter>(s: usize, n: i64, stop: i32) -> usize {
    *count(s) = 0;
    input::<T>(s, true, |i| {
        let mut k = 0;
        while n == i64::MAX || k < n {
            let c = sbumpc::<T>(i.buf);
            if c == -1 {
                *count(s) = k;
                return EOF;
            }
            k += 1;
            if c == stop {
                break;
            }
        }
        *count(s) = k;
        0
    })
}

unsafe fn line<T: Letter>(s: usize, d: *mut T, n: i64, stop: T, eat: bool) -> usize {
    let mut k = 0;
    let kp = &raw mut k;
    let mut ran = false;
    let r = &raw mut ran;
    *count(s) = 0;
    if n > 0 {
        *d = T::default();
    }
    input::<T>(s, true, |i| {
        *r = true;
        loop {
            let c = sgetc::<T>(i.buf);
            if c == -1 {
                return if *kp == 0 { EOF | FAIL } else { EOF };
            }
            if T::from(c) == stop {
                if eat {
                    sbumpc::<T>(i.buf);
                    *count(s) += 1;
                } else if *kp == 0 {
                    return FAIL;
                }
                return 0;
            }
            if *kp >= n - 1 {
                return if eat { FAIL } else { 0 };
            }
            *d.add(*kp as usize) = T::from(c);
            *kp += 1;
            *count(s) += 1;
            sbumpc::<T>(i.buf);
        }
    });
    if n > 0 {
        *d.add(k as usize) = T::default();
    }
    s
}

unsafe extern "C" fn getline<T: Letter>(s: usize, d: *mut T, n: i64, stop: T) -> usize {
    line(s, d, n, stop, true)
}

unsafe extern "C" fn get_line<T: Letter>(s: usize, d: *mut T, n: i64, stop: T) -> usize {
    line(s, d, n, stop, false)
}

unsafe fn back<T: Letter>(s: usize, c: Option<T>) -> usize {
    *count(s) = 0;
    let i = ios(s);
    let now = i.state & !EOF;
    clear(i, now);
    input::<T>(s, true, |i| {
        if i.buf == 0 {
            return BAD;
        }
        let buffer = buffer_at::<T>(i.buf);
        if buffer.get > buffer.get_start && c.is_none_or(|c| *buffer.get.sub(1) == c) {
            buffer.get = buffer.get.sub(1);
            return 0;
        }
        if virt!(i.buf, 11, (i32) -> i32, c.map_or(-1, |c| c.int())) == -1 {
            BAD
        } else {
            0
        }
    })
}

unsafe extern "C" fn putback<T: Letter>(s: usize, c: T) -> usize {
    back(s, Some(c))
}

unsafe extern "C" fn unget<T: Letter>(s: usize) -> usize {
    back::<T>(s, None)
}

unsafe extern "C" fn sync_in<T: Letter>(s: usize) -> i32 {
    let mut result = -1;
    let p = &raw mut result;
    if ios(s).buf == 0 {
        return -1;
    }
    input::<T>(s, true, |i| {
        if virt!(i.buf, 6, () -> i32) == -1 {
            return BAD;
        }
        *p = 0;
        0
    });
    result
}

unsafe fn sync_pos(r: *mut Pos, p: usize, off: i64, way: i32, m: u32) {
    virt!(p, 4, (i64, i32, u32) -> (); to r, off, way, m)
}

unsafe fn seek_pos(position: *mut Pos, p: usize, at: Pos, m: u32) {
    let vt: usize = read_at(p);
    std::mem::transmute::<usize, unsafe extern "C" fn(*mut Pos, usize, Pos, u32) -> *mut Pos>(
        read_at(vt + 40),
    )(position, p, at, m);
}

unsafe extern "C" fn tellg<T: Letter>(position: *mut Pos, s: usize) -> *mut Pos {
    *position = Pos::position(-1);
    input::<T>(s, true, |i| {
        sync_pos(position, i.buf, 0, 1, 8);
        0
    });
    position
}

unsafe extern "C" fn seekg<T: Letter>(s: usize, at: Pos) -> usize {
    let i = ios(s);
    let now = i.state & !EOF;
    clear(i, now);
    input::<T>(s, true, |i| {
        let mut position = Pos::position(-1);
        seek_pos(&mut position, i.buf, at, 8);
        if position.0[16] as i64 == -1 {
            FAIL
        } else {
            0
        }
    })
}

unsafe extern "C" fn seekg_off<T: Letter>(s: usize, off: i64, way: i32) -> usize {
    let i = ios(s);
    let now = i.state & !EOF;
    clear(i, now);
    input::<T>(s, true, |i| {
        let mut position = Pos::position(-1);
        sync_pos(&mut position, i.buf, off, way, 8);
        if position.0[16] as i64 == -1 {
            FAIL
        } else {
            0
        }
    })
}

unsafe fn pour<T: Letter>(from: usize, to: usize) -> i64 {
    let mut number = 0;
    loop {
        let buffer = buffer_at::<T>(from);
        let have = (buffer.get_end as usize - buffer.get as usize) / size_of::<T>();
        if have > 0 {
            let k = sputn(to, buffer.get as *const T, have);
            buffer.get = buffer.get.add(k);
            number += k as i64;
            if k < have {
                return number;
            }
            continue;
        }
        let c = sgetc::<T>(from);
        if c == -1 || sputn(to, &T::from(c), 1) != 1 {
            return number;
        }
        number += 1;
        sbumpc::<T>(from);
    }
}

unsafe extern "C" fn in_buf<T: Letter>(s: usize, to: usize) -> usize {
    *count(s) = 0;
    input::<T>(s, false, |i| {
        if to == 0 {
            return FAIL;
        }
        let n = pour::<T>(i.buf, to);
        *count(s) = n;
        (if n == 0 { FAIL } else { 0 }) | if sgetc::<T>(i.buf) == -1 { EOF } else { 0 }
    })
}

unsafe extern "C" fn in_bool<T: Letter>(s: usize, v: *mut u8) -> usize {
    take::<T, u8>(s, 3, v)
}

unsafe extern "C" fn in_i16<T: Letter>(s: usize, v: *mut i16) -> usize {
    take_small::<T, i16>(s, v, i16::MIN as i64, i16::MAX as i64, |x| x as i16)
}

unsafe extern "C" fn in_i32<T: Letter>(s: usize, v: *mut i32) -> usize {
    take_small::<T, i32>(s, v, i32::MIN as i64, i32::MAX as i64, |x| x as i32)
}

unsafe extern "C" fn in_i64<T: Letter>(s: usize, v: *mut i64) -> usize {
    take::<T, i64>(s, 4, v)
}

unsafe extern "C" fn in_i64l<T: Letter>(s: usize, v: *mut i64) -> usize {
    take::<T, i64>(s, 5, v)
}

unsafe extern "C" fn in_u16<T: Letter>(s: usize, v: *mut u16) -> usize {
    take::<T, u16>(s, 6, v)
}

unsafe extern "C" fn in_u32<T: Letter>(s: usize, v: *mut u32) -> usize {
    take::<T, u32>(s, 7, v)
}

unsafe extern "C" fn in_u64<T: Letter>(s: usize, v: *mut u64) -> usize {
    take::<T, u64>(s, 8, v)
}

unsafe extern "C" fn in_u64l<T: Letter>(s: usize, v: *mut u64) -> usize {
    take::<T, u64>(s, 9, v)
}

unsafe extern "C" fn in_f32<T: Letter>(s: usize, v: *mut f32) -> usize {
    take::<T, f32>(s, 10, v)
}

unsafe extern "C" fn in_f64<T: Letter>(s: usize, v: *mut f64) -> usize {
    take::<T, f64>(s, 11, v)
}

unsafe extern "C" fn in_f80<T: Letter>(s: usize, v: *mut u128) -> usize {
    take::<T, u128>(s, 12, v)
}

unsafe extern "C" fn in_pointer<T: Letter>(s: usize, v: *mut usize) -> usize {
    take::<T, usize>(s, 13, v)
}

unsafe extern "C" fn out_sentry(o: usize, s: usize) {
    write_at(o, false);
    write_at(o + 8, s);
    if ready(s) {
        write_at(o, true);
    }
}

unsafe extern "C" fn out_sentry_end(o: usize) {
    after(read_at(o + 8))
}

unsafe extern "C" fn put_char<T: Letter>(s: usize, c: T) -> usize {
    let i = ios(s);
    if ready(s) {
        let buffer = i.buf;
        guarded(i, || {
            if buffer != 0 && sputn(buffer, &c, 1) == 1 {
                0
            } else {
                BAD
            }
        });
        after(s);
    }
    s
}

unsafe extern "C" fn write<T: Letter>(s: usize, d: *const T, count: i64) -> usize {
    let i = ios(s);
    if count > 0 && ready(s) {
        let buffer = i.buf;
        guarded(i, || {
            if sputn(buffer, d, count as usize) == count as usize {
                0
            } else {
                BAD
            }
        });
        after(s);
    }
    s
}

unsafe extern "C" fn tellp(position: *mut Pos, s: usize) -> *mut Pos {
    *position = Pos::position(-1);
    let i = ios(s);
    if i.state & (FAIL | BAD) == 0 {
        sync_pos(position, i.buf, 0, 1, 16);
    }
    position
}

unsafe extern "C" fn seekp(s: usize, at: Pos) -> usize {
    if ready(s) {
        let i = ios(s);
        let mut position = Pos::position(-1);
        seek_pos(&mut position, i.buf, at, 16);
        if position.0[16] as i64 == -1 {
            set_state(i, FAIL);
        }
        after(s);
    }
    s
}

unsafe extern "C" fn seekp_off(s: usize, off: i64, way: i32) -> usize {
    if ready(s) {
        let i = ios(s);
        let mut position = Pos::position(-1);
        sync_pos(&mut position, i.buf, off, way, 16);
        if position.0[16] as i64 == -1 {
            set_state(i, FAIL);
        }
        after(s);
    }
    s
}

unsafe extern "C" fn out_bool<T: Letter>(s: usize, v: bool) -> usize {
    output(s, |i| {
        let f = facet(i.loc, nr::NUM_PUT + wide::<T>());
        let c = fill_of::<T>(i);
        virt!(f, 3, (usize, *mut Ios, T, bool) -> usize, i.buf, i, c, v) != 0
    })
}

unsafe extern "C" fn out_i16<T: Letter>(s: usize, v: i16) -> usize {
    small::<T>(s, v as i64, 16)
}

unsafe extern "C" fn out_i32<T: Letter>(s: usize, v: i32) -> usize {
    small::<T>(s, v as i64, 32)
}

unsafe extern "C" fn out_i64<T: Letter>(s: usize, v: i64) -> usize {
    number::<T, i64>(s, 4, locale::put_signed::<T>, v)
}

unsafe extern "C" fn out_i64l<T: Letter>(s: usize, v: i64) -> usize {
    number::<T, i64>(s, 5, locale::put_signed::<T>, v)
}

unsafe extern "C" fn out_u16<T: Letter>(s: usize, v: u16) -> usize {
    number::<T, u64>(s, 6, locale::put_unsigned::<T>, v as u64)
}

unsafe extern "C" fn out_u32<T: Letter>(s: usize, v: u32) -> usize {
    number::<T, u64>(s, 6, locale::put_unsigned::<T>, v as u64)
}

unsafe extern "C" fn out_u64<T: Letter>(s: usize, v: u64) -> usize {
    number::<T, u64>(s, 6, locale::put_unsigned::<T>, v)
}

unsafe extern "C" fn out_u64l<T: Letter>(s: usize, v: u64) -> usize {
    number::<T, u64>(s, 7, locale::put_unsigned::<T>, v)
}

unsafe extern "C" fn out_f32<T: Letter>(s: usize, v: f32) -> usize {
    out_f64::<T>(s, v as f64)
}

unsafe extern "C" fn out_f64<T: Letter>(s: usize, v: f64) -> usize {
    number::<T, f64>(s, 8, locale::put_f64::<T>, v)
}

unsafe extern "C" fn out_f80<T: Letter>(s: usize, long: Long) -> usize {
    output(s, |i| {
        let f = facet(i.loc, nr::NUM_PUT + wide::<T>());
        let c = fill_of::<T>(i);
        virt!(f, 9, (usize, *mut Ios, T, Long) -> usize, i.buf, i, c, long) != 0
    })
}

unsafe extern "C" fn out_pointer<T: Letter>(s: usize, v: usize) -> usize {
    output(s, |i| {
        let f = facet(i.loc, nr::NUM_PUT + wide::<T>());
        let c = fill_of::<T>(i);
        virt!(f, 10, (usize, *mut Ios, T, usize) -> usize, i.buf, i, c, v) != 0
    })
}

unsafe extern "C" fn out_null<T: Letter>(s: usize) -> usize {
    output(s, |i| {
        let c = fill_of::<T>(i);
        let t: Vec<T> = b"nullptr".iter().map(|c| T::from_byte(*c)).collect();
        padded(i.buf, i, c, &t, 0) != 0
    })
}

unsafe extern "C" fn out_buf<T: Letter>(s: usize, from: usize) -> usize {
    let i = ios(s);
    if ready(s) {
        let to = i.buf;
        guarded(i, || {
            if from == 0 {
                BAD
            } else if pour::<T>(from, to) == 0 {
                FAIL
            } else {
                0
            }
        });
        after(s);
    }
    s
}

unsafe extern "C" fn copyfmt_all(i: *mut Ios, stream: *const Ios) -> *mut Ios {
    if i as *const Ios != stream {
        call_back(i as usize, 0);
        copyfmt(i, stream);
        (*i).tie = (*stream).tie;
        (*i).fill = (*stream).fill;
        call_back(i as usize, 2);
        (*i).throws = (*stream).throws;
        clear(i, (*i).state);
    }
    i
}

unsafe extern "C" fn ios_delete(i: usize) {
    ios_end(i);
    delete(i)
}

unsafe fn slot<V: Copy + Default>(
    p: &mut *mut V,
    count: &mut usize,
    cap: &mut usize,
    k: usize,
) -> *mut V {
    if k >= *cap {
        let c = (k + 1).max(*cap * 2);
        let q = crate::mac::realloc(*p as usize, c * size_of::<V>()) as *mut V;
        if q.is_null() {
            return q;
        }
        *p = q;
        *cap = c;
    }
    while *count <= k {
        *p.add(*count) = V::default();
        *count += 1;
    }
    p.add(k)
}

unsafe fn copy_array<V: Copy>(p: *mut V, count: usize) -> *mut V {
    if count == 0 {
        return std::ptr::null_mut();
    }
    let q = crate::mac::malloc(count * size_of::<V>()) as *mut V;
    std::ptr::copy_nonoverlapping(p, q, count);
    q
}

unsafe fn free<V>(p: *mut V) {
    if !p.is_null() {
        crate::mac::free(p as usize)
    }
}

symbols! { list;
    "_ZNSt3__18ios_baseD1Ev" | "_ZNSt3__18ios_baseD2Ev"
    fn ios_end(i: usize) {
        let stream = &mut *(i as *mut Ios);
        if stream.vtable.is_null() {
            return;
        }
        call_back(i, 0);
        locale::let_go(stream.loc);
        free(stream.calls);
        free(stream.call_ids);
        free(stream.longs);
        free(stream.ptrs);
    }

    "_ZNSt3__18ios_baseD0Ev"
    fn ios_del(i: usize) {
        ios_delete(i)
    }

    "_ZNSt3__18ios_base4initEPv"
    fn init(i: *mut Ios, buf: usize) {
        let vtable = (*i).vtable;
        std::ptr::write_bytes(i as *mut u8, 0, 136);
        (*i).vtable = vtable;
        (*i).buf = buf;
        (*i).state = if buf == 0 { BAD } else { 0 };
        (*i).flags = SKIPWS | DEC;
        (*i).precision = 6;
        (*i).loc = locale::current();
    }

    "_ZNSt3__18ios_base5clearEj"
    fn clear(i: *mut Ios, s: u32) {
        (*i).state = if (*i).buf == 0 { s | BAD } else { s };
        if (*i).state & (*i).throws != 0 {
            throw_ios_failure("ios_base::clear")
        }
    }

    "_ZNSt3__18ios_base33__set_badbit_and_consider_rethrowEv"
    fn set_bad(i: *mut Ios) {
        (*i).state |= BAD;
        if (*i).throws & BAD != 0 {
            except::rethrow()
        }
    }

    "_ZNSt3__18ios_base34__set_failbit_and_consider_rethrowEv"
    fn set_fail(i: *mut Ios) {
        (*i).state |= FAIL;
        if (*i).throws & FAIL != 0 {
            except::rethrow()
        }
    }

    "_ZNKSt3__18ios_base6getlocEv"
    fn getloc(r: *mut usize, i: *const Ios) -> *mut usize {
        *r = locale::hold((*i).loc);
        r
    }

    "_ZNSt3__18ios_base5imbueERKNS_6localeE"
    fn imbue(r: *mut usize, i: *mut Ios, l: *const usize) -> *mut usize {
        *r = (*i).loc;
        (*i).loc = locale::hold(*l);
        call_back(i as usize, 1);
        r
    }

    "_ZNSt3__18ios_base16__call_callbacksENS0_5eventE"
    fn call_back(i: usize, what: i32) {
        let stream = &*(i as *const Ios);
        for k in (0..stream.call_n).rev() {
            std::mem::transmute::<usize, unsafe extern "C" fn(i32, usize, i32)>(*stream.calls.add(k))(
                what,
                i,
                *stream.call_ids.add(k),
            );
        }
    }

    "_ZNSt3__18ios_base17register_callbackEPFvNS0_5eventERS0_iEi"
    fn register_callback(i: *mut Ios, f: usize, id: i32) {
        let stream = &mut *i;
        let (mut n, mut c) = (stream.call_n, stream.call_cap);
        let a = slot(&mut stream.calls, &mut n, &mut c, stream.call_n);
        let (mut n, mut c) = (stream.call_n, stream.call_cap);
        let q = slot(&mut stream.call_ids, &mut n, &mut c, stream.call_n);
        if a.is_null() || q.is_null() {
            set_state(stream, BAD);
            return;
        }
        *a = f;
        *q = id;
        stream.call_n = n;
        stream.call_cap = c;
    }

    "_ZNSt3__18ios_base6xallocEv"
    fn xalloc() -> i32 {
        static N: AtomicI32 = AtomicI32::new(0);
        N.fetch_add(1, Relaxed)
    }

    "_ZNSt3__18ios_base5iwordEi"
    fn iword(i: *mut Ios, k: i32) -> *mut i64 {
        static E: Var<i64> = Var::new(0);
        let stream = &mut *i;
        let p = slot(&mut stream.longs, &mut stream.long_n, &mut stream.long_cap, k as usize);
        if p.is_null() {
            set_state(stream, BAD);
            return E.pointer();
        }
        p
    }

    "_ZNSt3__18ios_base5pwordEi"
    fn pword(i: *mut Ios, k: i32) -> *mut usize {
        static E: Var<usize> = Var::new(0);
        let stream = &mut *i;
        let p = slot(&mut stream.ptrs, &mut stream.ptr_n, &mut stream.ptr_cap, k as usize);
        if p.is_null() {
            set_state(stream, BAD);
            return E.pointer();
        }
        p
    }

    "_ZNSt3__18ios_base15sync_with_stdioEb"
    fn sync_with_stdio(on: bool) -> bool {
        static S: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
        S.swap(on, Relaxed)
    }

    "_ZNSt3__18ios_base7copyfmtERKS0_"
    fn copyfmt(i: *mut Ios, o: *const Ios) {
        if i as *const Ios == o {
            return;
        }
        let (stream, o) = (&mut *i, &*o);
        stream.flags = o.flags;
        stream.precision = o.precision;
        stream.width = o.width;
        let l = locale::hold(o.loc);
        locale::let_go(stream.loc);
        stream.loc = l;
        free(stream.calls);
        free(stream.call_ids);
        free(stream.longs);
        free(stream.ptrs);
        stream.calls = copy_array(o.calls, o.call_n);
        stream.call_ids = copy_array(o.call_ids, o.call_n);
        stream.longs = copy_array(o.longs, o.long_n);
        stream.ptrs = copy_array(o.ptrs, o.ptr_n);
        (
            stream.call_n, stream.call_cap, stream.long_n, stream.long_cap, stream.ptr_n, stream.ptr_cap,
        ) = (o.call_n, o.call_n, o.long_n, o.long_n, o.ptr_n, o.ptr_n);
    }

    "_ZNSt3__18ios_base4moveERS0_"
    fn ios_move(i: *mut Ios, o: *mut Ios) {
        let vtable = (*i).vtable;
        std::ptr::copy_nonoverlapping(o as *const u8, i as *mut u8, 136);
        (*i).vtable = vtable;
        (*i).buf = 0;
        locale::hold((*i).loc);
        let stream = &mut *o;
        stream.calls = std::ptr::null_mut();
        stream.call_ids = std::ptr::null_mut();
        stream.longs = std::ptr::null_mut();
        stream.ptrs = std::ptr::null_mut();
        (
            stream.call_n, stream.call_cap, stream.long_n, stream.long_cap, stream.ptr_n, stream.ptr_cap,
        ) = (0, 0, 0, 0, 0, 0);
    }

    "_ZNSt3__18ios_base4swapERS0_"
    fn ios_swap(i: usize, o: usize) {
        for k in (1..17).filter(|k| *k != 5) {
            std::ptr::swap((i + k * 8) as *mut usize, (o + k * 8) as *mut usize);
        }
    }

    "_ZNSt3__18ios_base4InitC1Ev" | "_ZNSt3__18ios_base4InitC2Ev" | "_ZNSt3__18ios_base4InitD1Ev"
    | "_ZNSt3__18ios_base4InitD2Ev"
    fn init_object(_i: usize) {}
}

pub unsafe extern "C" fn flush(s: usize) -> usize {
    let i = ios(s);
    if i.buf != 0 && i.state == 0 {
        let p = i.buf;
        guarded(i, || if virt!(p, 6, () -> i32) == -1 { BAD } else { 0 });
    }
    s
}
