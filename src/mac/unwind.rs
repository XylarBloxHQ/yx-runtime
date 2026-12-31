use std::collections::HashMap;
use std::ffi::c_int;
use std::sync::{OnceLock, RwLock};

use crate::util::*;

extern "C" {
    fn dl_iterate_phdr(
        f: unsafe extern "C" fn(*const ProgramHeaders, usize, usize) -> c_int,
        search: usize,
    ) -> c_int;
    fn rust_eh_personality();
}

#[repr(C)]
struct ProgramHeaders {
    base: usize,
    name: usize,
    list: usize,
    count: u16,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Object {
    start: usize,
    table: usize,
}

struct Search {
    pc: usize,
    found: Option<Object>,
}

type Regs = [usize; 17];

const BP: usize = 6;
const SP: usize = 7;
const IP: usize = 16;

struct Image {
    base: usize,
    end: usize,
    info: usize,
    eh_frame: Option<(usize, usize)>,
    list: OnceLock<Vec<[usize; 3]>>,
}

static IMAGES: RwLock<Vec<&'static Image>> = RwLock::new(Vec::new());

static MADE: RwLock<Vec<[usize; 3]>> = RwLock::new(Vec::new());

pub fn register(base: usize, end: usize, info: Option<(usize, usize)>, eh: Option<(usize, usize)>) {
    IMAGES.write().unwrap().push(Box::leak(Box::new(Image {
        base,
        end,
        info: info.map_or(0, |i| i.0),
        eh_frame: eh,
        list: OnceLock::new(),
    })));
}

unsafe fn ruleb(p: &mut usize) -> usize {
    let (mut v, mut s) = (0, 0);
    loop {
        let byte: u8 = read_at(*p);
        *p += 1;
        if s < 64 {
            v |= ((byte & 0x7f) as usize) << s;
        }
        s += 7;
        if byte & 0x80 == 0 {
            return v;
        }
    }
}

unsafe fn rsleb(p: &mut usize) -> isize {
    let (mut value, mut s) = (0isize, 0);
    loop {
        let byte: u8 = read_at(*p);
        *p += 1;
        if s < 64 {
            value |= ((byte & 0x7f) as isize) << s;
        }
        s += 7;
        if byte & 0x80 == 0 {
            return if byte & 0x40 != 0 && s < 64 {
                value | -1 << s
            } else {
                value
            };
        }
    }
}

unsafe fn take<T: Copy>(p: &mut usize) -> T {
    let v = read_at(*p);
    *p += std::mem::size_of::<T>();
    v
}

unsafe fn pointer(p: &mut usize, enc: u8) -> usize {
    if enc == 0xff {
        return 0;
    }
    let at = *p;
    let v = match enc & 15 {
        0 | 4 | 12 => take::<usize>(p),
        3 => take::<u32>(p) as usize,
        11 => take::<i32>(p) as usize,
        2 => take::<u16>(p) as usize,
        10 => take::<i16>(p) as usize,
        9 => rsleb(p) as usize,
        _ => ruleb(p),
    };
    if v == 0 {
        return 0;
    }
    let v = if enc & 0x70 == 0x10 {
        v.wrapping_add(at)
    } else {
        v
    };
    if enc & 0x80 != 0 {
        read_at(v)
    } else {
        v
    }
}

fn last(count: usize, f: impl Fn(usize) -> bool) -> Option<usize> {
    let (mut a, mut b) = (0, count);
    while a < b {
        let m = (a + b) / 2;
        if f(m) {
            a = m + 1;
        } else {
            b = m;
        }
    }
    a.checked_sub(1)
}

#[derive(Clone, Copy)]
struct Dwarf {
    code_align: usize,
    data_align: isize,
    return_register: usize,
    common: (usize, usize),
    own: (usize, usize),
}

#[derive(Clone, Copy)]
enum How {
    Compact(u32),
    Dwarf(Dwarf),
}

#[derive(Clone, Copy)]
struct Frame {
    start: usize,
    end: usize,
    person: usize,
    lsda: usize,
    signal: bool,
    how: How,
}

unsafe fn dwarf(f: usize) -> Option<Frame> {
    let number: u32 = read_at(f);
    let id: u32 = read_at(f + 4);
    if number == 0 || number == !0 || id == 0 {
        return None;
    }
    let c = f + 4 - id as usize;
    let cend = c + 4 + read_at::<u32>(c) as usize;
    let mut p = c + 9;
    let aug = p;
    while take::<u8>(&mut p) != 0 {}
    let ca = ruleb(&mut p);
    let da = rsleb(&mut p);
    let ra = if read_at::<u8>(c + 8) == 1 {
        take::<u8>(&mut p) as usize
    } else {
        ruleb(&mut p)
    };
    let (mut person, mut le, mut fe, mut signal) = (0, 0xff, 0, false);
    let z = read_at::<u8>(aug) == b'z';
    if z {
        let n = ruleb(&mut p);
        let e = p + n;
        let mut a = aug + 1;
        loop {
            match take::<u8>(&mut a) {
                b'P' => {
                    let e = take(&mut p);
                    person = pointer(&mut p, e);
                }
                b'L' => le = take(&mut p),
                b'R' => fe = take(&mut p),
                b'S' => signal = true,
                _ => break,
            }
        }
        p = e;
    }
    let common = (p, cend);
    let mut p = f + 8;
    let start = pointer(&mut p, fe);
    let len = pointer(&mut p, fe & 15);
    let mut lsda = 0;
    if z {
        let k = ruleb(&mut p);
        let e = p + k;
        if k > 0 {
            lsda = pointer(&mut p, le);
        }
        p = e;
    }
    Some(Frame {
        start,
        end: start + len,
        person,
        lsda,
        signal,
        how: How::Dwarf(Dwarf {
            code_align: ca,
            data_align: da,
            return_register: ra,
            common,
            own: (p, f + 4 + number as usize),
        }),
    })
}

impl Image {
    unsafe fn find(&self, pc: usize) -> Option<Frame> {
        if self.info != 0 {
            if let Some(f) = self.compact(pc) {
                return Some(f);
            }
        }

        let list = self.list.get_or_init(|| {
            let mut l = vec![];
            if let Some((s, n)) = self.eh_frame {
                let mut p = s;
                while p + 8 < s + n {
                    let k: u32 = read_at(p);
                    if k == 0 {
                        break;
                    }
                    if let Some(f) = dwarf(p) {
                        l.push([f.start, f.end, p]);
                    }
                    p += k as usize + 4;
                }
            }
            l.sort_unstable();
            l
        });
        search(list, pc)
    }

    unsafe fn compact(&self, pc: usize) -> Option<Frame> {
        let info = self.info;
        let w = |o: usize| read_at::<u32>(info + o) as usize;
        let h = |o: usize| read_at::<u16>(info + o) as usize;
        let t = pc - self.base;
        let (ce, cn, po, ix, n) = (w(4), w(8), w(12), w(20), w(24));

        let k = last(n, |k| w(ix + k * 12) <= t)?;
        let (first, pg) = (w(ix + k * 12), w(ix + k * 12 + 4));
        if k + 1 >= n || pg == 0 {
            return None;
        }
        let (at, m) = (pg + h(pg + 4), h(pg + 6));
        let (start, enc) = if w(pg) == 2 {
            let e = last(m, |e| w(at + e * 8) <= t)?;
            (w(at + e * 8), w(at + e * 8 + 4))
        } else {
            let e = last(m, |e| w(at + e * 4) & 0xff_ffff <= t - first)?;
            let v = w(at + e * 4);
            let j = v >> 24;
            (
                first + (v & 0xff_ffff),
                if j < cn {
                    w(ce + j * 4)
                } else {
                    w(pg + h(pg + 8) + (j - cn) * 4)
                },
            )
        };
        match enc >> 24 & 15 {
            0 => return None,
            4 => return dwarf(self.eh_frame?.0 + (enc & 0xff_ffff)),
            _ => {}
        }
        let k2 = enc >> 28 & 3;
        let person = if k2 > 0 {
            read_at::<usize>(self.base + w(po + (k2 - 1) * 4))
        } else {
            0
        };
        let mut lsda = 0;
        if enc & 0x4000_0000 != 0 {
            let (a, b) = (w(ix + k * 12 + 8), w(ix + k * 12 + 20));
            if let Some(e) = last((b - a) / 8, |e| w(a + e * 8) <= start) {
                if w(a + e * 8) == start {
                    lsda = self.base + w(a + e * 8 + 4);
                }
            }
        }
        Some(Frame {
            start: self.base + start,
            end: 0,
            person,
            lsda,
            signal: false,
            how: How::Compact(enc as u32),
        })
    }
}

unsafe fn search(list: &[[usize; 3]], pc: usize) -> Option<Frame> {
    let e = list[last(list.len(), |i| list[i][0] <= pc)?];
    if pc < e[1] {
        dwarf(e[2])
    } else {
        None
    }
}

unsafe extern "C" fn holds(headers: *const ProgramHeaders, _: usize, search: usize) -> c_int {
    const LOADED: u32 = 1;
    const UNWIND_TABLE: u32 = 0x6474_e550;
    let (headers, search) = (&*headers, &mut *(search as *mut Search));
    let parts = (0..headers.count as usize).map(|i| {
        let part = headers.list + i * 56;
        let address = headers.base + read_at::<usize>(part + 16);
        (
            read_at::<u32>(part),
            address,
            address + read_at::<usize>(part + 40),
        )
    });
    let loaded = || parts.clone().filter(|part| part.0 == LOADED);
    if !loaded().any(|(_, start, end)| (start..end).contains(&search.pc)) {
        return 0;
    }
    search.found = parts
        .clone()
        .find(|part| part.0 == UNWIND_TABLE)
        .map(|(_, table, _)| Object {
            start: loaded().map(|part| part.1).min().unwrap_or(0) & !4095,
            table,
        });
    1
}

unsafe fn search_objects(pc: usize) -> Option<Object> {
    let mut search = Search { pc, found: None };
    dl_iterate_phdr(holds, &raw mut search as usize);
    search.found
}

unsafe fn ask_loader(find: usize, pc: usize) -> Option<Object> {
    let mut answer = [0usize; 16];
    let find: unsafe extern "C" fn(usize, *mut [usize; 16]) -> c_int = std::mem::transmute(find);
    (find(pc, &mut answer) == 0).then_some(Object {
        start: answer[1],
        table: answer[4],
    })
}

fn loader_function() -> usize {
    static FIND: OnceLock<usize> = OnceLock::new();
    *FIND.get_or_init(|| {
        let loader = crate::gl::library("ld-linux-x86-64.so.2");
        crate::gl::symbol(loader, "_dl_find_object")
    })
}

unsafe fn object(pc: usize) -> Option<Object> {
    match loader_function() {
        0 => search_objects(pc),
        find => ask_loader(find, pc),
    }
}

unsafe fn linux(pc: usize) -> Option<Frame> {
    static OWN: OnceLock<usize> = OnceLock::new();
    let Object { start, table: t } = object(pc)?;
    if t == 0 || read_at::<[u8; 4]>(t) != [1, 0x1b, 3, 0x3b] {
        return None;
    }
    let i = last(read_at::<u32>(t + 8) as usize, |i| {
        t.wrapping_add_signed(read_at::<i32>(t + 12 + i * 8) as isize) <= pc
    })?;
    let mut frame = dwarf(t.wrapping_add_signed(read_at::<i32>(t + 16 + i * 8) as isize))?;
    if pc >= frame.end {
        return None;
    }
    if *OWN.get_or_init(|| object(linux as *const () as usize).map_or(0, |o| o.start)) != start
        || cfg!(panic = "abort") && frame.person == rust_eh_personality as *const () as usize
    {
        frame.person = 0;
    }
    Some(frame)
}

unsafe fn find(pc: usize) -> Option<Frame> {
    if let Some(i) = IMAGES
        .read()
        .unwrap()
        .iter()
        .find(|i| pc >= i.base && pc < i.end)
        .copied()
    {
        return i.find(pc);
    }
    let made = search(&MADE.read().unwrap(), pc);
    made.or_else(|| linux(pc))
}

#[derive(Clone, Copy)]
enum Rule {
    Same,
    None,
    At(isize),
    Is(isize),
    Copy(usize),
    AtExpr(usize),
    IsExpr(usize),
}

#[derive(Clone, Copy)]
struct Row {
    rules: [Rule; 17],
    cfa: (usize, isize),
    expr: usize,
    args: usize,
}

unsafe fn run(
    dwarf: &Dwarf,
    (mut p, end): (usize, usize),
    mut at: usize,
    to: usize,
    row: &mut Row,
    first: Option<&Row>,
) {
    let mut kept: Vec<Row> = vec![];
    let reset = |r: usize| {
        first
            .and_then(|f| f.rules.get(r))
            .copied()
            .unwrap_or(Rule::Same)
    };
    let da = |v: usize| v as isize * dwarf.data_align;
    while p < end {
        let byte: u8 = take(&mut p);
        let low = (byte & 63) as usize;
        let mut set = |r: usize, rule: Rule| {
            if r < 17 {
                row.rules[r] = rule;
            }
        };
        match byte >> 6 {
            1 => {
                at += low * dwarf.code_align;
                if at > to {
                    return;
                }
                continue;
            }
            2 => {
                let o = ruleb(&mut p);
                set(low, Rule::At(da(o)));
                continue;
            }
            3 => {
                set(low, reset(low));
                continue;
            }
            _ => {}
        }
        match byte {
            1..=4 => {
                at = match byte {
                    1 => take(&mut p),
                    2 => at + take::<u8>(&mut p) as usize * dwarf.code_align,
                    3 => at + take::<u16>(&mut p) as usize * dwarf.code_align,
                    _ => at + take::<u32>(&mut p) as usize * dwarf.code_align,
                };
                if at > to {
                    return;
                }
            }
            0xa => kept.push(*row),
            0xb => {
                if let Some(k) = kept.pop() {
                    let a = row.args;
                    *row = k;
                    row.args = a;
                }
            }
            0xc => {
                let r = ruleb(&mut p);
                row.cfa = (r, ruleb(&mut p) as isize);
                row.expr = 0;
            }
            0x12 => {
                let r = ruleb(&mut p);
                row.cfa = (r, rsleb(&mut p) * dwarf.data_align);
                row.expr = 0;
            }
            0xd => row.cfa.0 = ruleb(&mut p),
            0xe => row.cfa.1 = ruleb(&mut p) as isize,
            0x13 => row.cfa.1 = rsleb(&mut p) * dwarf.data_align,
            0xf => {
                row.expr = p;
                let n = ruleb(&mut p);
                p += n;
            }
            0x2e => row.args = ruleb(&mut p),
            5..=9 | 0x10 | 0x11 | 0x14..=0x16 | 0x2f => {
                let r = ruleb(&mut p);
                let rule = match byte {
                    5 => Rule::At(da(ruleb(&mut p))),
                    6 => reset(r),
                    7 => Rule::None,
                    8 => Rule::Same,
                    9 => Rule::Copy(ruleb(&mut p)),
                    0x11 => Rule::At(rsleb(&mut p) * dwarf.data_align),
                    0x14 => Rule::Is(da(ruleb(&mut p))),
                    0x15 => Rule::Is(rsleb(&mut p) * dwarf.data_align),
                    0x2f => Rule::At(-da(ruleb(&mut p))),
                    _ => {
                        let e = p;
                        let n = ruleb(&mut p);
                        p += n;
                        if byte == 0x10 {
                            Rule::AtExpr(e)
                        } else {
                            Rule::IsExpr(e)
                        }
                    }
                };
                set(r, rule);
            }
            _ => {}
        }
    }
}

unsafe fn expr(mut p: usize, regs: &Regs, start: usize) -> usize {
    let n = ruleb(&mut p);
    let end = p + n;
    let mut s = vec![start];
    while p < end {
        let op: u8 = take(&mut p);

        macro_rules! two {
            ($f:expr) => {{
                let b = s.pop().unwrap_or(0);
                let a = s.pop().unwrap_or(0);
                let f: fn(usize, usize) -> usize = $f;
                s.push(f(a, b));
            }};
        }
        let reg = |i: usize| regs.get(i).copied().unwrap_or(0);
        match op {
            3 | 0xe | 0xf => s.push(take(&mut p)),
            8 => s.push(take::<u8>(&mut p) as usize),
            9 => s.push(take::<i8>(&mut p) as usize),
            0xa => s.push(take::<u16>(&mut p) as usize),
            0xb => s.push(take::<i16>(&mut p) as usize),
            0xc => s.push(take::<u32>(&mut p) as usize),
            0xd => s.push(take::<i32>(&mut p) as usize),
            0x10 => s.push(ruleb(&mut p)),
            0x11 => s.push(rsleb(&mut p) as usize),
            6 => {
                let a = s.pop().unwrap_or(0);
                s.push(read_at(a));
            }
            0x94 => {
                let a = s.pop().unwrap_or(0);
                s.push(match take::<u8>(&mut p) {
                    1 => read_at::<u8>(a) as usize,
                    2 => read_at::<u16>(a) as usize,
                    4 => read_at::<u32>(a) as usize,
                    _ => read_at(a),
                });
            }
            0x12 | 0x14 | 0x15 => {
                let k = match op {
                    0x12 => 0,
                    0x14 => 1,
                    _ => take::<u8>(&mut p) as usize,
                };
                s.push(s[s.len() - 1 - k]);
            }
            0x13 => {
                s.pop();
            }
            0x16 => {
                let k = s.len();
                s.swap(k - 1, k - 2);
            }
            0x17 => {
                let k = s.len();
                s[k - 3..].rotate_right(1);
            }
            0x1a => two!(|a, b| a & b),
            0x1c => two!(|a, b| a.wrapping_sub(b)),
            0x1e => two!(|a, b| a.wrapping_mul(b)),
            0x21 => two!(|a, b| a | b),
            0x22 => two!(|a, b| a.wrapping_add(b)),
            0x24 => two!(|a, b| a << (b & 63)),
            0x25 => two!(|a, b| a >> (b & 63)),
            0x26 => two!(|a, b| (a as isize >> (b & 63)) as usize),
            0x27 => two!(|a, b| a ^ b),
            0x29 => two!(|a, b| (a == b) as usize),
            0x2a => two!(|a, b| (a as isize >= b as isize) as usize),
            0x2b => two!(|a, b| (a as isize > b as isize) as usize),
            0x2c => two!(|a, b| (a as isize <= b as isize) as usize),
            0x2d => two!(|a, b| ((a as isize) < b as isize) as usize),
            0x2e => two!(|a, b| (a != b) as usize),
            0x1f => {
                let a = s.pop().unwrap_or(0);
                s.push(a.wrapping_neg());
            }
            0x20 => {
                let a = s.pop().unwrap_or(0);
                s.push(!a);
            }
            0x23 => {
                let a = s.pop().unwrap_or(0);
                s.push(a.wrapping_add(ruleb(&mut p)));
            }
            0x28 | 0x2f => {
                let k: i16 = take(&mut p);
                if op == 0x2f || s.pop().unwrap_or(0) != 0 {
                    p = p.wrapping_add_signed(k as isize);
                }
            }
            0x30..=0x4f => s.push(op as usize - 0x30),
            0x50..=0x6f => s.push(reg(op as usize - 0x50)),
            0x70..=0x8f => {
                let o = rsleb(&mut p);
                s.push(reg(op as usize - 0x70).wrapping_add_signed(o));
            }
            0x92 => {
                let k = ruleb(&mut p);
                let o = rsleb(&mut p);
                s.push(reg(k).wrapping_add_signed(o));
            }
            0x96 => {}
            _ => return 0,
        }
    }
    s.pop().unwrap_or(0)
}

unsafe fn row(frame: &Frame, dwarf: &Dwarf, pc: usize) -> Row {
    let mut w = Row {
        rules: [Rule::Same; 17],
        cfa: (SP, 8),
        expr: 0,
        args: 0,
    };
    run(dwarf, dwarf.common, 0, !0, &mut w, None);
    let first = w;
    run(dwarf, dwarf.own, frame.start, pc, &mut w, Some(&first));
    w
}

struct Ctx {
    regs: Regs,
    exact: bool,
    frame: Frame,
}

impl Ctx {
    unsafe fn new(regs: *const Regs) -> Ctx {
        Ctx {
            regs: *regs,
            exact: false,
            frame: Frame {
                start: 0,
                end: 0,
                person: 0,
                lsda: 0,
                signal: false,
                how: How::Compact(0),
            },
        }
    }

    fn program_counter(&self) -> usize {
        self.regs[IP].wrapping_sub(!self.exact as usize)
    }

    unsafe fn look(&mut self) -> bool {
        let frame = if self.regs[IP] < 4096 {
            None
        } else {
            find(self.program_counter())
        };
        match frame {
            Some(f) => {
                self.frame = f;
                true
            }
            None => {
                self.frame = Ctx::new(&self.regs).frame;
                false
            }
        }
    }

    unsafe fn step_up(&mut self) {
        const NUMBER: [usize; 7] = [0, 3, 12, 13, 14, 15, BP];
        let old = self.regs;
        let regs = &mut self.regs;
        match self.frame.how {
            How::Compact(e) if e >> 24 & 15 == 1 => {
                let bp = old[BP];
                let at = bp - (e >> 16 & 0xff) as usize * 8;
                for i in 0..5 {
                    let index = (e >> (i * 3) & 7) as usize;
                    if (1..6).contains(&index) {
                        regs[NUMBER[index]] = read_at(at + i * 8);
                    }
                }
                regs[SP] = bp + 16;
                regs[IP] = read_at(bp + 8);
                regs[BP] = read_at(bp);
            }
            How::Compact(e) => {
                let imm = (e >> 16 & 0xff) as usize;
                let count = (e >> 10 & 7) as usize;
                let size = if e >> 24 & 15 == 2 {
                    imm * 8
                } else {
                    read_at::<u32>(self.frame.start + imm) as usize + (e >> 13 & 7) as usize * 8
                };
                let top = old[SP] + size;
                let mut perm = (e & 0x3ff) as usize;

                let f: &[usize] = match count {
                    5 | 6 => &[120, 24, 6, 2, 1],
                    4 => &[60, 12, 3, 1],
                    3 => &[20, 4, 1],
                    2 => &[5, 1],
                    1 => &[1],
                    _ => &[],
                };
                let mut free = 0b111_1110u32;
                for i in 0..count.min(6) {
                    let d = f.get(i).map_or(0, |f| {
                        let d = perm / f;
                        perm %= f;
                        d
                    });
                    let k = (1..7).filter(|k| free >> k & 1 != 0).nth(d).unwrap_or(1);
                    free &= !(1 << k);
                    regs[NUMBER[k]] = read_at(top - 8 - 8 * (count - i));
                }
                regs[SP] = top;
                regs[IP] = read_at(top - 8);
            }
            How::Dwarf(dwarf) => {
                let pc = old[IP].wrapping_sub(!self.exact as usize);
                let w = row(&self.frame, &dwarf, pc);
                let cfa = if w.expr != 0 {
                    expr(w.expr, &old, 0)
                } else {
                    old[w.cfa.0.min(16)].wrapping_add_signed(w.cfa.1)
                };
                regs[SP] = cfa;
                for i in 0..17 {
                    regs[i] = match w.rules[i] {
                        Rule::Same => {
                            if i == SP {
                                cfa
                            } else {
                                old[i]
                            }
                        }
                        Rule::None => 0,
                        Rule::At(o) => read_at(cfa.wrapping_add_signed(o)),
                        Rule::Is(o) => cfa.wrapping_add_signed(o),
                        Rule::Copy(k) => old[k.min(16)],
                        Rule::AtExpr(e) => read_at(expr(e, &old, cfa)),
                        Rule::IsExpr(e) => expr(e, &old, cfa),
                    };
                }
                if dwarf.return_register != IP {
                    regs[IP] = regs[dwarf.return_register.min(16)];
                }
                if matches!(w.rules[dwarf.return_register.min(16)], Rule::Same) {
                    regs[IP] = 0;
                }
            }
        }
        self.exact = self.frame.signal;
    }

    unsafe fn ask(&mut self, act: i32, e: usize) -> i32 {
        if self.frame.person == 0 {
            return 8;
        }
        std::mem::transmute::<usize, extern "C" fn(i32, i32, u64, usize, *mut Ctx) -> i32>(
            self.frame.person,
        )(1, act, read_at(e), e, self)
    }

    unsafe fn resume(&mut self) -> ! {
        if let How::Dwarf(d) = self.frame.how {
            self.regs[SP] += row(&self.frame, &d, self.program_counter()).args;
        }
        install(&self.regs)
    }
}

#[unsafe(naked)]
unsafe extern "C" fn install(regs: *const Regs) -> ! {
    std::arch::naked_asm!(
        "mov rax, [rdi]",
        "mov rdx, [rdi+8]",
        "mov rbx, [rdi+24]",
        "mov rsi, [rdi+32]",
        "mov rbp, [rdi+48]",
        "mov r8, [rdi+64]",
        "mov r9, [rdi+72]",
        "mov r10, [rdi+80]",
        "mov r11, [rdi+56]",
        "mov r12, [rdi+96]",
        "mov r13, [rdi+104]",
        "mov r14, [rdi+112]",
        "mov r15, [rdi+120]",
        "mov rcx, [rdi+128]",
        "mov rdi, [rdi+40]",
        "mov rsp, r11",
        "jmp rcx"
    )
}

unsafe extern "C" fn raise(e: usize, _: usize, _: usize, regs: *const Regs) -> i32 {
    let mut context = Ctx::new(regs);
    loop {
        if !context.look() {
            return 5;
        }
        match context.ask(1, e) {
            6 => break,
            8 => context.step_up(),
            _ => return 3,
        }
    }
    write_at(e + 16, [0, context.regs[SP]]);
    second(e, regs)
}

unsafe fn second(e: usize, regs: *const Regs) -> i32 {
    let to: usize = read_at(e + 24);
    let mut context = Ctx::new(regs);
    loop {
        if !context.look() {
            return 2;
        }
        let here = context.regs[SP] == to;
        match context.ask(if here { 6 } else { 2 }, e) {
            7 => context.resume(),
            8 if !here => context.step_up(),
            _ => return 2,
        }
    }
}

unsafe fn forced(e: usize, regs: *const Regs) -> i32 {
    let [stop, arg]: [usize; 2] = read_at(e + 16);
    let stop: extern "C" fn(i32, i32, u64, usize, *mut Ctx, usize) -> i32 =
        std::mem::transmute(stop);
    let mut context = Ctx::new(regs);
    loop {
        let more = context.look();
        if stop(
            1,
            if more { 10 } else { 26 },
            read_at(e),
            e,
            &mut context,
            arg,
        ) != 0
        {
            return 2;
        }
        if !more {
            return 5;
        }
        match context.ask(10, e) {
            7 => context.resume(),
            8 => context.step_up(),
            _ => return 2,
        }
    }
}

unsafe extern "C" fn force(e: usize, stop: usize, arg: usize, r: *const Regs) -> i32 {
    write_at(e + 16, [stop, arg]);
    forced(e, r)
}

unsafe extern "C" fn resume(e: usize, _: usize, _: usize, regs: *const Regs) -> i32 {
    if read_at::<usize>(e + 16) == 0 {
        second(e, regs);
    } else {
        forced(e, regs);
    }
    eprintln!("yx: an exception could not go on");
    std::process::abort()
}

unsafe extern "C" fn rethrow(e: usize, _: usize, _: usize, regs: *const Regs) -> i32 {
    if read_at::<usize>(e + 16) == 0 {
        raise(e, 0, 0, regs)
    } else {
        forced(e, regs)
    }
}

unsafe extern "C" fn backtrace(
    f: extern "C" fn(*mut Ctx, usize) -> i32,
    arg: usize,
    _: usize,
    regs: *const Regs,
) -> i32 {
    let mut context = Ctx::new(regs);
    loop {
        let more = context.look();
        if f(&mut context, arg) != 0 {
            return 3;
        }
        if !more {
            return 5;
        }
        context.step_up();
    }
}

unsafe extern "C" fn delete(e: usize) {
    let f: usize = read_at(e + 8);
    if f != 0 {
        std::mem::transmute::<usize, extern "C" fn(i32, usize)>(f)(1, e);
    }
}

unsafe extern "C" fn get_gr(c: *const Ctx, i: c_int) -> usize {
    (*c).regs.get(i as usize).copied().unwrap_or(0)
}

unsafe extern "C" fn set_gr(context: *mut Ctx, i: c_int, v: usize) {
    if let Some(r) = (*context).regs.get_mut(i as usize) {
        *r = v;
    }
}

unsafe extern "C" fn get_ip(c: *const Ctx) -> usize {
    (*c).regs[IP]
}

unsafe extern "C" fn get_ip_info(c: *const Ctx, before: *mut c_int) -> usize {
    *before = (*c).exact as c_int;
    (*c).regs[IP]
}

unsafe extern "C" fn set_ip(c: *mut Ctx, v: usize) {
    (*c).regs[IP] = v;
}

unsafe extern "C" fn get_cfa(c: *const Ctx) -> usize {
    (*c).regs[SP]
}

unsafe extern "C" fn get_lsda(c: *const Ctx) -> usize {
    (*c).frame.lsda
}

unsafe extern "C" fn get_start(c: *const Ctx) -> usize {
    (*c).frame.start
}

unsafe extern "C" fn no_base(_: *const Ctx) -> usize {
    0
}

unsafe extern "C" fn enclosing(pc: usize) -> usize {
    find(pc.wrapping_sub(1)).map_or(0, |f| f.start)
}

unsafe extern "C" fn register_frame(f: usize) {
    if let Some(frame) = dwarf(f) {
        let mut l = MADE.write().unwrap();
        let e = [frame.start, frame.end, f];
        let i = l.partition_point(|x| *x < e);
        l.insert(i, e);
    }
}

unsafe extern "C" fn deregister_frame(f: usize) {
    MADE.write().unwrap().retain(|x| x[2] != f);
}

macro_rules! names {
    ($($n:ident $f:path,)* ; $($m:ident $g:path,)*) => {
        $(
            std::arch::global_asm!(
                ".text",
                concat!(".globl ", stringify!($n)),
                concat!(".hidden ", stringify!($n)),
                concat!(".type ", stringify!($n), ",@function"),
                concat!(stringify!($n), ":"),
                "sub rsp, 152",
                "mov [rsp], rax",
                "mov [rsp+8], rdx",
                "mov [rsp+16], rcx",
                "mov [rsp+24], rbx",
                "mov [rsp+32], rsi",
                "mov [rsp+40], rdi",
                "mov [rsp+48], rbp",
                "lea rcx, [rsp+160]",
                "mov [rsp+56], rcx",
                "mov [rsp+64], r8",
                "mov [rsp+72], r9",
                "mov [rsp+80], r10",
                "mov [rsp+88], r11",
                "mov [rsp+96], r12",
                "mov [rsp+104], r13",
                "mov [rsp+112], r14",
                "mov [rsp+120], r15",
                "mov rcx, [rsp+152]",
                "mov [rsp+128], rcx",
                "mov rcx, rsp",
                "call {f}",
                "add rsp, 152",
                "ret",
                concat!(".size ", stringify!($n), ", .-", stringify!($n)),
                f = sym $f
            );
        )*
        $(
            std::arch::global_asm!(
                ".text",
                concat!(".globl ", stringify!($m)),
                concat!(".hidden ", stringify!($m)),
                concat!(".type ", stringify!($m), ",@function"),
                concat!(stringify!($m), ": jmp {f}"),
                concat!(".size ", stringify!($m), ", .-", stringify!($m)),
                f = sym $g
            );
        )*

        #[allow(clashing_extern_declarations)]
        mod all {
            extern "C" {
                $(pub fn $n();)*
                $(pub fn $m();)*
            }
        }

        pub fn list(v: &mut HashMap<&'static str, usize>) {
            $(v.insert(stringify!($n), all::$n as *const () as usize);)*
            $(v.insert(stringify!($m), all::$m as *const () as usize);)*
            v.insert("__register_frame", register_frame as *const () as usize);
            v.insert("__deregister_frame", deregister_frame as *const () as usize);
        }
    };
}
names! {
    _Unwind_RaiseException raise,
    _Unwind_Resume resume,
    _Unwind_Resume_or_Rethrow rethrow,
    _Unwind_ForcedUnwind force,
    _Unwind_Backtrace backtrace,
    ;
    _Unwind_DeleteException delete,
    _Unwind_GetGR get_gr,
    _Unwind_SetGR set_gr,
    _Unwind_GetIP get_ip,
    _Unwind_GetIPInfo get_ip_info,
    _Unwind_SetIP set_ip,
    _Unwind_GetCFA get_cfa,
    _Unwind_GetLanguageSpecificData get_lsda,
    _Unwind_GetRegionStart get_start,
    _Unwind_GetDataRelBase no_base,
    _Unwind_GetTextRelBase no_base,
    _Unwind_FindEnclosingFunction enclosing,
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::sys;

    fn rss() -> usize {
        std::fs::read_to_string("/proc/self/statm")
            .unwrap()
            .split(' ')
            .nth(1)
            .unwrap()
            .parse::<usize>()
            .unwrap()
            * 4
    }

    #[test]
    fn both_searches_agree() {
        unsafe {
            let find = loader_function();
            if find == 0 {
                return;
            }
            for name in ["malloc", "sin", "dlopen", "_Unwind_Resume"] {
                let pc = crate::mac::native(name) + 4;
                let object = search_objects(pc);
                assert!(object.is_some() && object == ask_loader(find, pc), "{name}");
            }
            let own = both_searches_agree as *const () as usize;
            assert_eq!(search_objects(own), ask_loader(find, own));
            assert_eq!(search_objects(8), None);
        }
    }

    #[test]
    #[ignore]
    fn cost() {
        unsafe {
            let (f, i) =
                crate::mac::parse(std::path::Path::new(&std::env::var("YX_FILE").unwrap()))
                    .unwrap();
            let (lo, hi) = (
                i.segs
                    .iter()
                    .filter(|s| s.prot != 0)
                    .map(|s| s.address)
                    .min()
                    .unwrap(),
                i.segs
                    .iter()
                    .map(|s| s.address + s.memory_size)
                    .max()
                    .unwrap(),
            );
            let base = sys::mmap(
                std::ptr::null_mut(),
                hi - lo,
                sys::PROT_RW,
                sys::MAP_PRIVATE_ANON,
                -1,
                0,
            ) as usize;
            for s in i.segs.iter().filter(|s| s.prot != 0) {
                f.place(s, s.address - lo + base).unwrap();
            }
            let sect = |n: &str| {
                i.sects
                    .iter()
                    .find(|s| s.name == n)
                    .map(|s| (s.addr - lo + base, s.size))
            };
            let text = sect("__text").unwrap();
            let mut sum = 0u64;
            for (a, n) in [sect("__unwind_info").unwrap(), sect("__eh_frame").unwrap()] {
                for p in (a..a + n).step_by(4096) {
                    sum += read_at::<u8>(p) as u64;
                }
            }
            let r = rss();
            let t = Instant::now();
            register(
                base,
                base + hi - lo,
                sect("__unwind_info"),
                sect("__eh_frame"),
            );
            println!("register {:?}, {} KB more ({sum})", t.elapsed(), rss() - r);
            for _ in 0..3 {
                let t = Instant::now();
                let f = find(text.0 + text.1 / 2);
                println!(
                    "look up {:?} {}, {} KB more",
                    t.elapsed(),
                    f.is_some(),
                    rss() - r
                );
            }
            let (mut n, mut k, mut x) = (0, 0, 12345usize);
            let t = Instant::now();
            for _ in 0..1_000_000 {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1);
                n += 1;
                k += find(text.0 + (x >> 20) % text.1).is_some() as usize;
            }
            println!("{n} places, {k} described, {:?} each", t.elapsed() / n);
            if let Ok(o) = std::env::var("YX_DUMP") {
                let mut l = String::new();
                let mut a = text.0;
                while a < text.0 + text.1 {
                    match find(a) {
                        Some(f) => {
                            let (e, d) = match f.how {
                                How::Compact(e) => (e, 0),
                                How::Dwarf(_) => (0x400_0000, f.end),
                            };
                            if f.start == a || a == text.0 {
                                l += &format!(
                                    "{:x} {:x} {:x} {:x}\n",
                                    f.start - base + lo,
                                    e,
                                    if f.lsda != 0 { f.lsda - base + lo } else { 0 },
                                    if d != 0 { d - base + lo } else { 0 }
                                );
                            }
                        }
                        None => {}
                    }
                    a += 1;
                }
                std::fs::write(o, l).unwrap();
            }
        }
    }
}
