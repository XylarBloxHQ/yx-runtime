use std::collections::HashMap;

use super::flow::Cfg;
use super::ir::*;
use super::spv::{class, op, Spv};
use super::{Kind, Stage};

#[derive(Clone, Debug)]
pub enum Rep {
    One(u32, [u32; 4]),
    Many(Vec<Rep>),
    Ptr(Pointer),
}

#[derive(Clone, Debug)]
pub struct Pointer {
    pub root: Root,
    pub base: u32,
    pub terms: Vec<Step>,
    pub off: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Step {
    pub value: u32,
    pub wide: bool,
    pub signed: bool,
    pub by: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Root {
    Buf(u32),
    Any,
    Var(u32),
    Tex(u32),
    Smp(u32),
    None,
}

#[derive(Clone, Copy, Debug)]
pub struct Abs {
    pub root: Root,
    pub step: u64,
    pub off: i64,
    moves: bool,
}

pub struct Buf {
    pub index: u32,
    pub constant: bool,
    pub size: u32,
    pub used: bool,
    pub writes: bool,
    pub uniform: bool,
    pub slot: u32,
    pub addr: u32,
}

pub struct Tex {
    pub index: u32,
    pub count: u32,
    pub dim: super::Dim,
    pub kind: Kind,
    pub array: bool,
    pub multisampled: bool,
    pub depth: bool,
    pub storage: bool,
    pub writes: bool,
    pub used: bool,
    pub binding: u32,
    pub ty: u32,
    pub var: u32,
    pub val: u32,
}

pub struct Smp {
    pub index: u32,
    pub fixed: Option<super::SamplerInfo>,
    pub used: bool,
    pub binding: u32,
    pub ty: u32,
    pub var: u32,
    pub val: u32,
}

#[derive(Clone, Debug)]
pub enum Arg {
    None,
    Buf(u32),
    Tex(u32),
    Smp(u32),
    In { location: u32, deco: Vec<u32> },
    Builtin(String),
}

#[derive(Clone, Debug)]
pub enum Out {
    Place(u32),
    Color(u32, u32),
    Position(bool),
    PointSize,
    Clip,
    Layer,
    Viewport,
    Depth(u32),
    Mask,
}

pub struct Var {
    space: u32,
    pub size: u64,
    init: u32,
    raw: Option<Vec<u8>>,
    unit: u64,
    seen: Vec<Seen>,
    period: u64,
    pub parts: Vec<Part>,
}

#[derive(Clone, Copy, Debug)]
pub struct Seen {
    off: i64,
    step: u64,
    w: u64,
    count: u32,
    float: bool,
    atomic: bool,
}

pub struct Part {
    low: u64,
    high: u64,
    w: u64,
    cell: u32,
    pub var: u32,
    pub ty: u32,
    ptr: u32,
    float: bool,
    single: bool,
    pub aty: u32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What {
    If,
    Switch,
    Loop(usize),
}

pub struct Label {
    id: u32,
    what: What,
    target: u32,
    edges: Vec<Edge>,
}

#[derive(Clone)]
pub struct Edge {
    from: u32,
    to: u32,
    args: Vec<u32>,
}

pub struct Emitter<'a> {
    pub module: &'a mut Module,
    pub body: Body,
    flow: Cfg,
    pub spirv: Spv,
    pub stage: Stage,
    pub bufs: Vec<Buf>,
    pub texs: Vec<Tex>,
    pub smps: Vec<Smp>,
    pub args: Vec<Arg>,
    pub outs: Vec<Out>,
    pub out_vars: Vec<(u32, u32)>,
    pub size: [u32; 4],
    pub lazy: Vec<bool>,
    heads: Vec<(u32, u32, usize, usize, Vec<usize>)>,
    pub reps: Vec<Option<Rep>>,
    abs: Vec<Option<Abs>>,
    pub vars: Vec<Var>,
    globals: HashMap<u32, u32>,
    kids: Vec<Vec<u32>>,
    sigs: Vec<Option<Vec<u32>>>,
    labels: Vec<Label>,
    stack: Vec<usize>,
    cur: u32,
    near: HashMap<(Root, u32, Vec<Step>), u32>,
    views: HashMap<(u32, u64, u64, u64, u32), (u32, u32, bool)>,
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

impl<'a> Emitter<'a> {
    pub fn new(
        module: &'a mut Module,
        body: Body,
        settings: Cfg,
        stage: Stage,
        bufs: Vec<Buf>,
        texs: Vec<Tex>,
        smps: Vec<Smp>,
        args: Vec<Arg>,
        outs: Vec<Out>,
    ) -> Emitter<'a> {
        let (n, k) = (body.vals.len(), body.blocks.len());
        let mut kids = vec![vec![]; k];

        for x in settings.order.iter().skip(1) {
            kids[settings.idom[*x as usize] as usize].push(*x);
        }
        Emitter {
            module: module,
            body: body,
            flow: settings,
            spirv: Spv::new(),
            stage,
            bufs,
            texs,
            smps,
            args,
            outs,
            out_vars: vec![],
            size: [0; 4],
            lazy: vec![false; n],
            heads: vec![],
            reps: vec![None; n],
            abs: vec![None; n],
            vars: vec![],
            globals: HashMap::new(),
            kids,
            sigs: vec![None; k],
            labels: vec![],
            stack: vec![],
            cur: 0,
            near: HashMap::new(),
            views: HashMap::new(),
        }
    }

    pub fn scalar(&mut self, t: u32) -> Fallible<u32> {
        Ok(match *self.module.type_at(t) {
            Type::Float | Type::Half => self.spirv.f32(),
            Type::Int(1) => self.spirv.bool(),
            Type::Int(n) if n <= 32 => self.spirv.u32(),
            Type::Int(n) if n <= 64 => self.spirv.u64(),
            Type::Double => {
                self.spirv.cap(10);
                self.spirv.type_id(22, &[64])
            }
            _ => return Err(format!("a value of type {:?}", self.module.type_at(t))),
        })
    }

    pub fn type_id(&mut self, t: u32) -> Fallible<u32> {
        let (e, n) = self.module.shape(t);
        if n > 4 {
            return Err(format!("vectors of {n}"));
        }
        let e = self.scalar(e)?;
        Ok(self.spirv.vec(e, n))
    }

    pub fn is_float(&self, t: u32) -> bool {
        matches!(
            self.module.type_at(self.module.shape(t).0),
            Type::Float | Type::Half | Type::Double
        )
    }

    pub fn bits(&self, t: u32) -> u32 {
        match self.module.type_at(self.module.shape(t).0) {
            Type::Int(n) => *n,
            Type::Half => 16,
            Type::Float => 32,
            _ => 64,
        }
    }

    pub fn value_type(&self, v: u32) -> u32 {
        self.body.vals[v as usize].ty
    }

    pub fn count(&self, v: u32) -> u32 {
        self.module.shape(self.value_type(v)).1
    }

    pub fn is_ptr(&self, t: u32) -> bool {
        matches!(self.module.type_at(t), Type::Ptr { .. })
    }

    pub fn leaves(&self, t: u32, at: u64, out: &mut Vec<(u64, u32, u32)>) {
        match self.module.type_at(t) {
            Type::Array(n, e) => {
                let s = self.module.layout(*e).0;
                for i in 0..*n as u64 {
                    self.leaves(*e, at + i * s, out);
                }
            }
            Type::Struct { fields, .. } => {
                for (i, f) in fields.iter().enumerate() {
                    let o = self.module.field(t, i).map_or(0, |x| x.0);
                    self.leaves(*f, at + o, out);
                }
            }
            Type::Vec(n, e) => out.push((at, *e, *n)),
            Type::Void => {}
            _ => out.push((at, t, 1)),
        }
    }

    pub fn var(&mut self, space: u32, ty: u32, init: u32) -> u32 {
        let size = self.module.layout(ty).0;
        self.vars.push(Var {
            space,
            size,
            init,
            raw: None,
            unit: 0,
            seen: vec![],
            period: 0,
            parts: vec![],
        });
        self.vars.len() as u32 - 1
    }

    pub fn gep(&self, e: u32, idx: &[u32]) -> Fallible<(Vec<(u32, u64)>, i64)> {
        let (mut terms, mut off, mut t) = (vec![], 0i64, e);
        for (k, i) in idx.iter().enumerate() {
            let c = self.body.int(*i).map(|value| {
                let n = self.bits(self.value_type(*i));
                if n < 64 {
                    (value << (64 - n)) as i64 >> (64 - n)
                } else {
                    value as i64
                }
            });
            if k > 0 {
                if let Type::Struct { .. } = self.module.type_at(t) {
                    let (o, f) = self
                        .module
                        .field(t, c.ok_or("a struct field chosen at run time")? as usize)?;
                    off += o as i64;
                    t = f;
                    continue;
                }
                t = match self.module.type_at(t) {
                    Type::Array(_, x) => *x,
                    Type::Vec(_, x) => *x,
                    _ => return Err("an address calculation into something simple".into()),
                };
            }
            let s = self.module.layout(t).0;
            match c {
                Some(c) => off += c * s as i64,
                None if s > 0 => terms.push((*i, s)),
                _ => {}
            }
        }
        Ok((terms, off))
    }

    pub fn trace(&mut self, value: u32) -> Fallible<Abs> {
        if let Some(a) = self.abs[value as usize] {
            return Ok(a);
        }
        let a = |root| Abs {
            root,
            step: 0,
            off: 0,
            moves: false,
        };
        let place = match self.body.vals[value as usize].kind.clone() {
            ValueKind::Arg(i) => a(match self.args.get(i as usize) {
                Some(Arg::Buf(b)) => Root::Buf(*b),
                Some(Arg::Tex(t)) => Root::Tex(*t),
                Some(Arg::Smp(s)) => Root::Smp(*s),
                _ => return Err(format!("the use of argument {i} is not known")),
            }),
            ValueKind::Global(g) => {
                if let Some(x) = self.globals.get(&g) {
                    a(Root::Var(*x))
                } else {
                    let (space, ty, init) = {
                        let g = &self.module.globals[g as usize];
                        (g.space, g.ty, g.init)
                    };
                    let x = self.var(space, ty, init);
                    self.vars[x as usize].raw = self.module.globals[g as usize].raw.clone();
                    self.globals.insert(g, x);
                    a(Root::Var(x))
                }
            }
            ValueKind::Alloca(t, _) => a(Root::Var(self.var(0, t, NONE))),
            ValueKind::Cast(Cast::Bit | Cast::Space, x, _) | ValueKind::Freeze(x) => {
                self.trace(x)?
            }
            ValueKind::Gep(e, x, idx) => {
                let mut trace = self.trace(x)?;
                let (terms, off) = self.gep(e, &idx)?;
                for t in &terms {
                    trace.step = gcd(trace.step, t.1);
                }
                trace.off += off;
                if let Root::Var(x) = trace.root {
                    let unit = &mut self.vars[x as usize].unit;
                    for t in &terms {
                        *unit = gcd(*unit, t.1);
                    }
                    *unit = gcd(*unit, off.unsigned_abs());
                }
                trace
            }
            ValueKind::Phi(_) | ValueKind::Select(..) => {
                self.abs[value as usize] = Some(a(Root::None));
                let mut list = vec![];
                if let ValueKind::Select(_, x, y) = self.body.vals[value as usize].kind {
                    list = vec![x, y];
                } else if let ValueKind::Phi(p) = &self.body.vals[value as usize].kind {
                    list.extend(p.iter().map(|x| x.0));
                }
                let mut root = Root::None;
                for x in list {
                    let r = self.trace(x)?.root;
                    root = match (root, r) {
                        (a, Root::None) => a,
                        (Root::None, b) => b,
                        (a, b) if a == b && !matches!(a, Root::Buf(_)) => a,
                        (Root::Buf(_) | Root::Any, Root::Buf(_) | Root::Any) => Root::Any,
                        _ => {
                            return Err(
                                "a pointer that is chosen between different kinds of memory".into(),
                            )
                        }
                    };
                }
                if let Root::Buf(_) = root {
                    root = Root::Any;
                }
                let p = Abs {
                    root,
                    step: 0,
                    off: 0,
                    moves: true,
                };
                if root != Root::None {
                    self.abs[value as usize] = Some(p);
                }
                p
            }
            ValueKind::Undef | ValueKind::Null => a(Root::None),
            ValueKind::Load(p, _) => {
                let root = self.trace(p)?.root;
                a(if matches!(root, Root::Tex(_) | Root::Smp(_)) {
                    root
                } else {
                    Root::Any
                })
            }
            _ => a(Root::Any),
        };
        self.abs[value as usize] = Some(place);
        Ok(place)
    }

    pub fn study(&mut self) -> Fallible<()> {
        let code: Vec<u32> = self
            .body
            .blocks
            .iter()
            .flat_map(|x| x.code.iter().copied())
            .collect();

        for _ in 0..3 {
            for value in &code {
                if self.is_ptr(self.value_type(*value)) {
                    if matches!(
                        self.body.vals[*value as usize].kind,
                        ValueKind::Phi(_) | ValueKind::Select(..)
                    ) || self.abs[*value as usize].is_some_and(|a| a.root == Root::None)
                    {
                        self.abs[*value as usize] = None;
                    }
                    self.trace(*value)?;
                }
            }
            if !code.iter().any(|v| {
                matches!(self.body.vals[*v as usize].kind, ValueKind::Phi(_))
                    && self.is_ptr(self.value_type(*v))
            }) {
                break;
            }
        }
        for value in &code {
            let v = *value;
            let mut mem: Vec<(u32, u32, bool, bool)> = vec![];
            let val = self.body.vals[v as usize].kind.clone();
            match &val {
                ValueKind::Load(p, _) => mem.push((*p, self.value_type(v), false, false)),
                ValueKind::Store(p, x, _) => {
                    mem.push((*p, self.value_type(*x), true, false));
                    if self.is_ptr(self.value_type(*x)) {
                        self.address_of(*x)?;
                    }
                }
                ValueKind::Rmw(_, p, x) => mem.push((*p, self.value_type(*x), true, true)),
                ValueKind::Phi(list) if self.is_ptr(self.value_type(v)) => {
                    if !matches!(self.trace(v)?.root, Root::Var(_)) {
                        for x in list {
                            self.address_of(x.0)?;
                        }
                    }
                }
                ValueKind::Select(_, x, y) if self.is_ptr(self.value_type(v)) => {
                    if !matches!(self.trace(v)?.root, Root::Var(_)) {
                        self.address_of(*x)?;
                        self.address_of(*y)?;
                    }
                }
                ValueKind::Cast(Cast::PtrToInt, x, _) => self.address_of(*x)?,
                ValueKind::Cmp(_, x, y, _) if self.is_ptr(self.value_type(*x)) => {
                    self.address_of(*x)?;
                    self.address_of(*y)?;
                }
                ValueKind::InsertVal(_, x, _) if self.is_ptr(self.value_type(*x)) => {
                    self.address_of(*x)?
                }
                ValueKind::Call(f, a, _) => {
                    let name = self.callee(*f)?;
                    self.study_call(&name, a, v, &mut mem)?;
                }
                _ => {}
            }
            for (p, t, writes, atomic) in mem {
                let trace = self.trace(p)?;
                let mut list = vec![];
                self.leaves(t, 0, &mut list);
                match trace.root {
                    Root::Buf(b) => {
                        let end = list
                            .iter()
                            .map(|x| x.0 + self.module.layout(x.1).0 * x.2 as u64)
                            .max()
                            .unwrap_or(0) as i64;
                        let buffer = &mut self.bufs[b as usize];
                        buffer.writes |= writes;
                        if atomic || writes || trace.off < 0 || trace.off + end > buffer.size as i64
                        {
                            buffer.uniform = false;
                        }
                    }
                    Root::Var(x) => {
                        let step = if trace.moves {
                            gcd(trace.step, self.vars[x as usize].unit)
                        } else {
                            trace.step
                        };
                        for (o, t, number) in list {
                            let w = self.module.layout(t).0;
                            let float = self.is_float(t);
                            if self.is_ptr(t) {
                                return Err("pointers in the shader's own memory".into());
                            }
                            self.vars[x as usize].seen.push(Seen {
                                off: trace.off + o as i64,
                                step,
                                w,
                                count: number,
                                float,
                                atomic,
                            });
                        }
                    }
                    Root::Tex(_) | Root::Smp(_) if !writes && self.is_ptr(t) => {}
                    Root::Tex(_) | Root::Smp(_) => return Err("textures in memory".into()),
                    _ => {
                        if writes {
                            for b in &mut self.bufs {
                                b.writes |= !b.constant;
                            }
                        }
                    }
                }
            }
        }
        for x in 0..self.vars.len() {
            self.place(x)?;
        }
        Ok(())
    }

    pub fn callee(&self, f: u32) -> Fallible<String> {
        if let ValueKind::Func(f) = self.body.vals[f as usize].kind {
            Ok(self.module.funs[f as usize].name.clone())
        } else {
            Err("a call through a pointer".into())
        }
    }

    pub fn address_of(&mut self, p: u32) -> Fallible<()> {
        match self.trace(p)?.root {
            Root::Buf(b) => {
                self.bufs[b as usize].uniform = false;
                Ok(())
            }
            Root::Any | Root::None => Ok(()),
            _ => Err("the address of something that is not in a buffer".into()),
        }
    }

    pub fn place(&mut self, x: usize) -> Fallible<()> {
        let (size, seen) = (self.vars[x].size, std::mem::take(&mut self.vars[x].seen));
        let mut g = seen.iter().fold(0, |g, s| gcd(g, s.step));
        if g == 0 {
            g = size.max(1);
        }
        let mut runs: Vec<(u64, u64)> = vec![];
        for s in &seen {
            let off = s.off.rem_euclid(g as i64) as u64;
            let e = off + s.w * s.count as u64;
            if e > g {
                runs = vec![(0, g)];
                break;
            }
            runs.push((off, e));
        }
        runs.sort();
        let mut all: Vec<(u64, u64)> = vec![];
        for r in runs {
            if let Some(last) = all.last_mut() {
                if r.0 < last.1 {
                    last.1 = last.1.max(r.1);
                    continue;
                }
            }
            all.push(r);
        }
        let count = size.div_ceil(g).max(1);
        let space = self.vars[x].space;
        let init = self.vars[x].init;
        let bytes = if let Some(mut r) = self.vars[x].raw.take() {
            r.resize(size as usize, 0);
            Some(r)
        } else if init != NONE && space != 3 {
            let mut b = vec![0u8; size as usize];
            self.bytes(init, 0, &mut b)?;
            Some(b)
        } else {
            None
        };
        for (lo, hi) in all {
            let mine: Vec<&Seen> = seen
                .iter()
                .filter(|s| {
                    let r = s.off.rem_euclid(g as i64) as u64;
                    r < hi && r + s.w * s.count as u64 > lo
                })
                .collect();
            let (w, number) = (mine[0].w, mine[0].count);
            let same = mine.iter().all(|s| {
                s.w == w
                    && s.count == number
                    && s.off.rem_euclid(g as i64) as u64 == lo
                    && lo + w * number as u64 == hi
            });
            if mine
                .iter()
                .any(|s| s.w != w || (s.off.rem_euclid(g as i64) as u64 - lo) % w != 0)
                || (hi - lo) % w != 0
                || (w < 4 && mine.iter().any(|s| s.float != mine[0].float))
            {
                return Err(
                    "the shader's own memory is used with numbers of different sizes".into(),
                );
            }
            let float = mine.iter().all(|s| s.float) && !mine.iter().any(|s| s.atomic) && w < 8;
            let st = if w == 8 {
                self.spirv.u64()
            } else if float {
                self.spirv.f32()
            } else {
                self.spirv.u32()
            };
            let cell = if same { number } else { 1 };
            let ty = self.spirv.vec(st, cell);
            let per = if same { 1 } else { (hi - lo) / w };
            let total = count * per;
            let single = total == 1;
            let aty = if single {
                ty
            } else {
                let c = self.spirv.uint(total as u32);
                self.spirv.type_id(28, &[ty, c])
            };
            let k = match space {
                0 => class::FUNCTION,
                3 => class::SHARED,
                _ => class::PRIVATE,
            };
            let init = if let Some(data) = &bytes {
                let mut list = vec![];
                for i in 0..count {
                    for j in 0..per {
                        let mut c = vec![];
                        for q in 0..cell as u64 {
                            let o = (i * g + lo + (j + q) * w) as usize;
                            let mut v = [0u8; 8];
                            if let Some(s) = data.get(o..o + w as usize) {
                                v[..w as usize].copy_from_slice(s);
                            }
                            let value = u64::from_le_bytes(v);
                            let v = if w == 2 && float {
                                half(value as u16).to_bits() as u64
                            } else {
                                value
                            };
                            c.push(if w == 8 {
                                self.spirv.con(43, st, &[v as u32, (v >> 32) as u32])
                            } else {
                                self.spirv.con(43, st, &[v as u32])
                            });
                        }
                        list.push(if cell == 1 {
                            c[0]
                        } else {
                            self.spirv.con(44, ty, &c)
                        });
                    }
                }
                Some(if single {
                    list[0]
                } else {
                    self.spirv.con(44, aty, &list)
                })
            } else {
                None
            };
            let var = self.spirv.var(k, aty, init);
            if k == class::PRIVATE {
                self.spirv.deco(var, 24, &[]);
            }
            let ptr = self.spirv.ptr(k, ty);
            self.vars[x].parts.push(Part {
                low: lo,
                high: hi,
                w,
                cell,
                var,
                ty,
                ptr,
                float,
                single,
                aty,
            });
        }
        self.vars[x].period = g;
        Ok(())
    }

    pub fn bytes(&self, value: u32, at: usize, out: &mut [u8]) -> Fallible<()> {
        let x = &self.body.vals[value as usize];
        let mut set = |o: usize, n: u64, w: u64| {
            if let Some(s) = out.get_mut(o..o + w as usize) {
                s.copy_from_slice(&n.to_le_bytes()[..w as usize]);
            }
        };
        match &x.kind {
            ValueKind::Null | ValueKind::Undef => {}
            ValueKind::Int(n) | ValueKind::Bits(n) => set(at, *n, self.module.layout(x.ty).0),
            ValueKind::Data(d) => {
                let e = match self.module.type_at(x.ty) {
                    Type::Array(_, e) | Type::Vec(_, e) => *e,
                    _ => x.ty,
                };
                let w = self.module.layout(e).0;
                for (i, n) in d.iter().enumerate() {
                    set(at + i * w as usize, *n, w);
                }
            }
            ValueKind::Agg(list) => {
                for (i, e) in list.iter().enumerate() {
                    let o = match self.module.type_at(x.ty) {
                        Type::Array(_, e) => self.module.layout(*e).0 * i as u64,
                        Type::Vec(_, e) => self.module.layout(*e).0 * i as u64,
                        _ => self.module.field(x.ty, i)?.0,
                    };
                    self.bytes(*e, at + o as usize, out)?;
                }
            }
            _ => return Err("a table with values that are not constant".into()),
        }
        Ok(())
    }

    pub fn elem(&self, value: u32, i: usize) -> Option<(u32, Option<u64>)> {
        let x = &self.body.vals[value as usize];
        let e = self.module.shape(x.ty).0;
        match &x.kind {
            ValueKind::Null => Some((e, Some(0))),
            ValueKind::Undef => Some((e, None)),
            ValueKind::Int(n) | ValueKind::Bits(n) => Some((e, Some(*n))),
            ValueKind::Data(d) => Some((e, d.get(i).copied())),
            ValueKind::Agg(l) => self.elem(*l.get(i)?, 0),
            _ => None,
        }
    }

    pub fn konst(&mut self, t: u32, bits: Option<u64>) -> Fallible<u32> {
        let scalar = self.scalar(t)?;
        let Some(n) = bits else {
            return Ok(self.spirv.undef(scalar));
        };
        Ok(match *self.module.type_at(t) {
            Type::Int(1) => self.spirv.flag(n & 1 != 0),
            Type::Half => self.spirv.float(half(n as u16)),
            Type::Int(33..) | Type::Double => {
                self.spirv.con(43, scalar, &[n as u32, (n >> 32) as u32])
            }
            _ => self.spirv.con(43, scalar, &[n as u32]),
        })
    }

    pub fn zero(&mut self, t: u32, undef: bool) -> Fallible<Rep> {
        Ok(match self.module.type_at(t).clone() {
            Type::Array(n, e) => {
                let r = self.zero(e, undef)?;
                Rep::Many(vec![r; n as usize])
            }
            Type::Struct { fields, .. } => Rep::Many(
                fields
                    .iter()
                    .map(|f| self.zero(*f, undef))
                    .collect::<Fallible<_>>()?,
            ),
            Type::Ptr { .. } => Rep::Ptr(Pointer {
                root: Root::None,
                base: 0,
                terms: vec![],
                off: 0,
            }),
            _ => {
                let (e, number) = self.module.shape(t);
                let type_id = self.type_id(t)?;
                let constant = self.konst(e, if undef { None } else { Some(0) })?;
                let mut p = [0; 4];
                p.iter_mut()
                    .take(number as usize)
                    .for_each(|x| *x = constant);
                Rep::One(
                    if number == 1 {
                        constant
                    } else if undef {
                        self.spirv.undef(type_id)
                    } else {
                        self.spirv.splat_of(type_id, constant, number)
                    },
                    p,
                )
            }
        })
    }

    pub fn rep(&mut self, value: u32) -> Fallible<Rep> {
        if let Some(r) = &self.reps[value as usize] {
            return Ok(r.clone());
        }
        let (t, x) = (
            self.value_type(value),
            self.body.vals[value as usize].kind.clone(),
        );
        let rep = match &x {
            ValueKind::Null => self.zero(t, false)?,
            ValueKind::Undef => self.zero(t, true)?,
            ValueKind::Agg(l) if !matches!(self.module.type_at(t), Type::Vec(..)) => {
                Rep::Many(l.iter().map(|x| self.rep(*x)).collect::<Fallible<_>>()?)
            }
            ValueKind::Data(d) if !matches!(self.module.type_at(t), Type::Vec(..)) => {
                let Type::Array(_, e) = *self.module.type_at(t) else {
                    return Err("a constant of an unknown kind".into());
                };
                Rep::Many(
                    d.iter()
                        .map(|n| Ok(Rep::One(self.konst(e, Some(*n))?, [0; 4])))
                        .collect::<Fallible<_>>()?,
                )
            }
            ValueKind::Int(_) | ValueKind::Bits(_) | ValueKind::Agg(_) | ValueKind::Data(_) => {
                let count = self.module.shape(t).1;
                let mut p = [0; 4];
                for i in 0..count.min(4) {
                    let (e, b) = self
                        .elem(value, i as usize)
                        .ok_or("a vector with values that are not constant")?;
                    p[i as usize] = self.konst(e, b)?;
                }
                let ty = self.type_id(t)?;
                Rep::One(
                    if count == 1 {
                        p[0]
                    } else {
                        self.spirv.con(44, ty, &p[..count as usize])
                    },
                    p,
                )
            }
            ValueKind::Global(_) => {
                let Root::Var(x) = self.trace(value)?.root else {
                    return Err("an unknown global".into());
                };
                Rep::Ptr(Pointer {
                    root: Root::Var(x),
                    base: 0,
                    terms: vec![],
                    off: 0,
                })
            }
            ValueKind::Func(_) => return Err("the address of a function".into()),
            ValueKind::Arg(i) => return Err(format!("argument {i} has no meaning here")),

            _ => return self.value(value),
        };
        self.reps[value as usize] = Some(rep.clone());
        Ok(rep)
    }

    pub fn value_id(&mut self, value: u32) -> Fallible<u32> {
        match self.rep(value)? {
            Rep::One(0, p) => {
                let value_type = self.value_type(value);
                let t = self.type_id(value_type)?;
                let n = self.count(value) as usize;
                Ok(self.spirv.emit(op::CONSTRUCT, t, &p[..n]))
            }
            Rep::One(i, _) => Ok(i),
            Rep::Ptr(p) => self.address(&p),
            Rep::Many(_) => Err("a group of values where one was expected".into()),
        }
    }

    pub fn part(&mut self, value: u32, i: u32) -> Fallible<u32> {
        if self.count(value) == 1 {
            return self.value_id(value);
        }
        if let Rep::One(_, p) = self.rep(value)? {
            if p[i as usize & 3] != 0 {
                return Ok(p[i as usize & 3]);
            }
        }
        let value_type = self.value_type(value);
        let t = self.scalar(self.module.shape(value_type).0)?;
        let x = self.value_id(value)?;
        Ok(self.spirv.emit(op::PICK, t, &[x, i]))
    }

    pub fn all(&mut self, value: u32, count: u32) -> u32 {
        let t = self.spirv.u32();
        let c = self.spirv.uint(value);
        self.spirv.splat(t, c, count)
    }

    pub fn floats(&mut self, value: f32, count: u32) -> u32 {
        let t = self.spirv.f32();
        let c = self.spirv.float(value);
        self.spirv.splat(t, c, count)
    }

    pub fn number(&mut self, t: u32, value: u64) -> Fallible<u32> {
        let (e, n) = self.module.shape(t);
        let s = self.scalar(e)?;
        let c = self.konst(e, Some(value))?;
        Ok(self.spirv.splat(s, c, n))
    }

    pub fn wrap(&mut self, t: u32, value: u32) -> Fallible<u32> {
        let bits = self.bits(t);
        if bits >= 64 || bits == 32 || bits == 1 {
            return Ok(value);
        }
        let ty = self.type_id(t)?;
        let m = self.number(t, (1u64 << bits) - 1)?;
        Ok(self.spirv.emit(199, ty, &[value, m]))
    }

    pub fn spread(&mut self, value: u32) -> Fallible<u32> {
        let value_type = self.value_type(value);
        let bits = self.bits(value_type);
        let x = self.value_id(value)?;
        if bits == 32 || bits == 64 {
            return Ok(x);
        }
        let ty = self.type_id(value_type)?;
        let z = self.spirv.uint(0);
        let n = self.spirv.uint(bits);
        if bits > 32 {
            let s = self.number(value_type, 64 - bits as u64)?;
            let y = self.spirv.emit(196, ty, &[x, s]);
            return Ok(self.spirv.emit(195, ty, &[y, s]));
        }
        Ok(self.spirv.emit(202, ty, &[x, z, n]))
    }

    pub fn step(&mut self, value: u32, by: u64) -> Fallible<Step> {
        let value_type = self.value_type(value);
        Ok(match self.body.vals[value as usize].kind {
            ValueKind::Cast(Cast::ZExt, x, _)
                if self.bits(self.value_type(x)) <= 32 && self.bits(self.value_type(x)) > 1 =>
            {
                Step {
                    value: self.value_id(x)?,
                    wide: false,
                    signed: false,
                    by,
                }
            }
            ValueKind::Cast(Cast::SExt, x, _)
                if self.bits(self.value_type(x)) <= 32 && self.bits(self.value_type(x)) > 1 =>
            {
                Step {
                    value: self.spread(x)?,
                    wide: false,
                    signed: true,
                    by,
                }
            }
            _ if self.bits(value_type) <= 32 => Step {
                value: self.spread(value)?,
                wide: false,
                signed: true,
                by,
            },
            _ => Step {
                value: self.value_id(value)?,
                wide: true,
                signed: false,
                by,
            },
        })
    }

    pub fn index(&mut self, pointer: &Pointer, unit: u64) -> u32 {
        let u = self.spirv.u32();
        let mut sum = 0;
        for term in &pointer.terms {
            let mut value = term.value;
            if term.wide {
                value = self.spirv.emit(113, u, &[value]);
            }
            let k = term.by / unit;
            if k != 1 {
                let c = self.spirv.uint(k as u32);
                value = self.spirv.emit(132, u, &[value, c]);
            }
            sum = if sum == 0 {
                value
            } else {
                self.spirv.emit(128, u, &[sum, value])
            };
        }
        let c = pointer.off.div_euclid(unit as i64) as u32;
        if sum == 0 {
            self.spirv.uint(c)
        } else if c != 0 {
            let c = self.spirv.uint(c);
            self.spirv.emit(128, u, &[sum, c])
        } else {
            sum
        }
    }

    pub fn address(&mut self, pointer: &Pointer) -> Fallible<u32> {
        let l = self.spirv.u64();
        let base = match pointer.root {
            Root::Buf(b) => self.bufs[b as usize].addr,
            Root::Any => pointer.base,
            Root::None => return Ok(self.spirv.undef(l)),
            _ => return Err("the address of something that is not in a buffer".into()),
        };
        let key = (pointer.root, pointer.base, pointer.terms.clone());
        let mut a = if pointer.terms.is_empty() {
            base
        } else if let Some(a) = self.near.get(&key) {
            *a
        } else {
            let mut a = base;
            for term in &pointer.terms {
                let mut value = term.value;
                if !term.wide {
                    value = self
                        .spirv
                        .emit(if term.signed { 114 } else { 113 }, l, &[value]);
                }
                if term.by != 1 {
                    let c = self.spirv.wide(term.by);
                    value = self.spirv.emit(132, l, &[value, c]);
                }
                a = self.spirv.emit(128, l, &[a, value]);
            }
            self.near.insert(key, a);
            a
        };
        if pointer.off != 0 {
            let c = self.spirv.wide(pointer.off as u64);
            a = self.spirv.emit(128, l, &[a, c]);
        }
        Ok(a)
    }

    pub fn stored(&mut self, t: u32, count: u32, uniform: bool) -> Fallible<(u32, bool)> {
        let c = if uniform { 1 } else { 0 };
        let (s, conv) = match *self.module.type_at(t) {
            Type::Half => {
                self.spirv.cap(4433 + c);
                (self.spirv.type_id(22, &[16]), true)
            }
            Type::Int(b) if b <= 8 => {
                self.spirv.cap(4448 + c);
                (self.spirv.type_id(21, &[8, 0]), true)
            }
            Type::Int(b) if b <= 16 => {
                self.spirv.cap(4433 + c);
                (self.spirv.type_id(21, &[16, 0]), true)
            }
            Type::Int(b) if b != 32 && b != 64 => return Err(format!("{b}-bit numbers in memory")),
            Type::Ptr { .. } => (self.spirv.u64(), false),
            _ => (self.scalar(t)?, false),
        };
        Ok((self.spirv.vec(s, count), conv))
    }

    pub fn from_store(&mut self, t: u32, count: u32, value: u32) -> Fallible<u32> {
        let scalar = self.scalar(t)?;
        let r = self.spirv.vec(scalar, count);
        Ok(match *self.module.type_at(t) {
            Type::Half => self.spirv.emit(115, r, &[value]),
            Type::Int(1) => {
                let u = self.spirv.u32();
                let u = self.spirv.vec(u, count);
                let x = self.spirv.emit(113, u, &[value]);
                let z = self.all(0, count);
                self.spirv.emit(171, r, &[x, z])
            }
            _ => self.spirv.emit(113, r, &[value]),
        })
    }

    pub fn read(&mut self, pointer: &Pointer, t: u32, count: u32, align: u32) -> Fallible<u32> {
        let w = self.module.layout(t).0;
        let rt = if self.is_ptr(t) {
            self.spirv.u64()
        } else {
            self.scalar(t)?
        };
        let r = self.spirv.vec(rt, count);
        match pointer.root {
            Root::None => Ok(self.spirv.undef(r)),
            Root::Tex(_) | Root::Smp(_) => Err("a read from a texture as if it were memory".into()),
            Root::Var(x) => {
                let (g, r0) = {
                    let v = &self.vars[x as usize];
                    (v.period, pointer.off.rem_euclid(v.period as i64) as u64)
                };
                let parts = self.vars[x as usize]
                    .parts
                    .iter()
                    .position(|q| r0 >= q.low && r0 < q.high)
                    .ok_or("a read of memory that was not foreseen")?;
                let (lo, hi, pw, cell, var, ty, ptr, float, single) = {
                    let part = &self.vars[x as usize].parts[parts];
                    (
                        part.low,
                        part.high,
                        part.w,
                        part.cell,
                        part.var,
                        part.ty,
                        part.ptr,
                        part.float,
                        part.single,
                    )
                };
                let same = lo + pw * cell as u64 == hi && (cell > 1 || count == 1);
                let mut list = vec![];
                let flt = self.is_float(t);
                if same {
                    let a = if single {
                        var
                    } else {
                        let i = self.index(pointer, g);
                        self.spirv.emit(op::CHAIN, ptr, &[var, i])
                    };
                    let v = self.spirv.emit(op::LOAD, ty, &[a]);
                    return self.cast_cell(v, t, count, float, flt);
                }
                let per = ((hi - lo) / pw) as u32;
                let i = self.index(pointer, g);
                let u = self.spirv.u32();
                let first = if per == 1 {
                    i
                } else {
                    let c = self.spirv.uint(per);
                    self.spirv.emit(132, u, &[i, c])
                };
                let add = ((r0 - lo) / pw) as u32;
                for j in 0..count {
                    let i = if add + j == 0 {
                        first
                    } else {
                        let c = self.spirv.uint(add + j);
                        self.spirv.emit(128, u, &[first, c])
                    };
                    let a = if single {
                        var
                    } else {
                        self.spirv.emit(op::CHAIN, ptr, &[var, i])
                    };
                    let v = self.spirv.emit(op::LOAD, ty, &[a]);
                    list.push(self.cast_cell(v, t, 1, float, flt)?);
                }
                Ok(if count == 1 {
                    list[0]
                } else {
                    self.spirv.emit(op::CONSTRUCT, r, &list)
                })
            }
            Root::Buf(b) if self.bufs[b as usize].uniform => {
                let size = w * count as u64;
                let steps: Vec<u64> = pointer.terms.iter().map(|t| t.by).collect();
                let g = steps.iter().fold(0, |a, b| gcd(a, *b));
                let fits =
                    |s: u64, n: u32| s >= w * n as u64 && s % w == 0 && pointer.off as u64 % w == 0;
                let nat = if count == 3 { w * 4 } else { size };
                let s = if g == 0 { nat } else { g };
                if !fits(s, count) {
                    if count == 1 {
                        return Err("an unaligned constant".into());
                    }
                    let list = (0..count)
                        .map(|j| {
                            let q = Pointer {
                                off: pointer.off + (j as u64 * w) as i64,
                                ..pointer.clone()
                            };
                            self.read(&q, t, 1, align)
                        })
                        .collect::<Fallible<Vec<_>>>()?;
                    return Ok(self.spirv.emit(op::CONSTRUCT, r, &list));
                }
                let (var, ptr, single) = self.view(b, s, pointer.off as u64 % s, t, count)?;
                let z = self.spirv.uint(0);
                let a = if single {
                    self.spirv.emit(op::CHAIN, ptr, &[var, z])
                } else {
                    let i = self.index(pointer, s);
                    self.spirv.emit(op::CHAIN, ptr, &[var, z, i])
                };
                let (st, conv) = self.stored(t, count, true)?;
                if conv {
                    let v = self.spirv.emit(op::LOAD, st, &[a]);
                    self.from_store(t, count, v)
                } else if matches!(self.module.type_at(t), Type::Int(32)) {
                    let f = self.spirv.f32();
                    let f = self.spirv.vec(f, count);
                    let v = self.spirv.emit(op::LOAD, f, &[a]);
                    Ok(self.spirv.emit(op::BITCAST, r, &[v]))
                } else {
                    Ok(self.spirv.emit(op::LOAD, st, &[a]))
                }
            }
            _ => {
                let address = self.address(pointer)?;
                let (st, conv) = self.stored(t, count, false)?;
                let pt = self.spirv.ptr(class::PHYSICAL, st);
                let a = self.spirv.emit(120, pt, &[address]);
                let value = self.spirv.emit(
                    op::LOAD,
                    st,
                    &[a, 2, align.max(1).max(w as u32 * (align == 0) as u32)],
                );
                if conv {
                    self.from_store(t, count, value)
                } else {
                    Ok(value)
                }
            }
        }
    }

    pub fn cast_cell(
        &mut self,
        value: u32,
        t: u32,
        count: u32,
        float: bool,
        want: bool,
    ) -> Fallible<u32> {
        let scalar = self.scalar(t)?;
        let r = self.spirv.vec(scalar, count);
        Ok(if let Type::Int(1) = self.module.type_at(t) {
            let z = self.all(0, count);
            self.spirv.emit(171, r, &[value, z])
        } else if float != want {
            self.spirv.emit(op::BITCAST, r, &[value])
        } else {
            value
        })
    }

    pub fn write(
        &mut self,
        pointer: &Pointer,
        t: u32,
        count: u32,
        value: u32,
        align: u32,
    ) -> Fallible<()> {
        let w = self.module.layout(t).0;
        match pointer.root {
            Root::None => Ok(()),
            Root::Tex(_) | Root::Smp(_) => Err("a write to a texture as if it were memory".into()),
            Root::Var(x) => {
                let (g, r0) = {
                    let v = &self.vars[x as usize];
                    (v.period, pointer.off.rem_euclid(v.period as i64) as u64)
                };
                let parts = self.vars[x as usize]
                    .parts
                    .iter()
                    .position(|q| r0 >= q.low && r0 < q.high)
                    .ok_or("a write to memory that was not foreseen")?;
                let (lo, hi, pw, cell, var, ptr, float, single) = {
                    let q = &self.vars[x as usize].parts[parts];
                    (q.low, q.high, q.w, q.cell, q.var, q.ptr, q.float, q.single)
                };
                let same = lo + pw * cell as u64 == hi && (cell > 1 || count == 1);
                let flt = self.is_float(t);
                let st = if pw == 8 {
                    self.spirv.u64()
                } else if float {
                    self.spirv.f32()
                } else {
                    self.spirv.u32()
                };
                let vt = self.spirv.vec(st, count);
                let v = if let Type::Int(1) = self.module.type_at(t) {
                    let (a, b) = (self.all(1, count), self.all(0, count));
                    self.spirv.emit(op::SELECT, vt, &[value, a, b])
                } else if flt != float {
                    self.spirv.emit(op::BITCAST, vt, &[value])
                } else {
                    value
                };
                if same {
                    let a = if single {
                        var
                    } else {
                        let i = self.index(pointer, g);
                        self.spirv.emit(op::CHAIN, ptr, &[var, i])
                    };
                    self.spirv.act(op::STORE, &[a, v]);
                    return Ok(());
                }
                let per = ((hi - lo) / pw) as u32;
                let i = self.index(pointer, g);
                let u = self.spirv.u32();
                let first = if per == 1 {
                    i
                } else {
                    let c = self.spirv.uint(per);
                    self.spirv.emit(132, u, &[i, c])
                };
                let add = ((r0 - lo) / pw) as u32;
                for j in 0..count {
                    let i = if add + j == 0 {
                        first
                    } else {
                        let c = self.spirv.uint(add + j);
                        self.spirv.emit(128, u, &[first, c])
                    };
                    let a = if single {
                        var
                    } else {
                        self.spirv.emit(op::CHAIN, ptr, &[var, i])
                    };
                    let x = if count == 1 {
                        v
                    } else {
                        self.spirv.emit(op::PICK, st, &[v, j])
                    };
                    self.spirv.act(op::STORE, &[a, x]);
                }
                Ok(())
            }
            _ => {
                let address = self.address(pointer)?;
                let (st, conv) = self.stored(t, count, false)?;
                let v = if let Type::Int(1) = self.module.type_at(t) {
                    let u = self.spirv.u32();
                    let u = self.spirv.vec(u, count);
                    let (o, z) = (self.all(1, count), self.all(0, count));
                    self.spirv.emit(op::SELECT, u, &[value, o, z])
                } else {
                    value
                };
                let v = if conv {
                    self.spirv.emit(
                        if let Type::Half = self.module.type_at(t) {
                            115
                        } else {
                            113
                        },
                        st,
                        &[v],
                    )
                } else {
                    v
                };
                let pt = self.spirv.ptr(class::PHYSICAL, st);
                let a = self.spirv.emit(120, pt, &[address]);
                self.spirv.act(
                    op::STORE,
                    &[a, v, 2, align.max(1).max(w as u32 * (align == 0) as u32)],
                );
                Ok(())
            }
        }
    }

    pub fn cell(&mut self, pointer: &Pointer) -> Fallible<u32> {
        let u = self.spirv.u32();
        if let Root::Var(x) = pointer.root {
            let off = pointer.off.rem_euclid(self.vars[x as usize].period as i64) as u64;
            let (g, part) = {
                let var = &self.vars[x as usize];
                (
                    var.period,
                    var.parts
                        .iter()
                        .find(|q| off >= q.low && off < q.high)
                        .ok_or("memory that was not foreseen")?,
                )
            };
            let (lo, hi, w, var, ptr, single, cell) = (
                part.low,
                part.high,
                part.w,
                part.var,
                part.ptr,
                part.single,
                part.cell,
            );
            if cell != 1 {
                return Err("an atomic operation inside a vector".into());
            }
            if single {
                return Ok(var);
            }
            let per = ((hi - lo) / w) as u32;
            let mut i = self.index(pointer, g);
            if per > 1 {
                let c = self.spirv.uint(per);
                i = self.spirv.emit(132, u, &[i, c]);
                let c = self.spirv.uint(((off - lo) / w) as u32);
                i = self.spirv.emit(128, u, &[i, c]);
            }
            return Ok(self.spirv.emit(op::CHAIN, ptr, &[var, i]));
        }
        let a = self.address(pointer)?;
        let pt = self.spirv.ptr(class::PHYSICAL, u);
        Ok(self.spirv.emit(120, pt, &[a]))
    }

    pub fn view(
        &mut self,
        b: u32,
        stride: u64,
        at: u64,
        t: u32,
        n: u32,
    ) -> Fallible<(u32, u32, bool)> {
        let w = self.module.layout(t).0;
        let size = self.bufs[b as usize].size as u64;
        let count = (size - at - w * n as u64) / stride + 1;
        let plain = matches!(self.module.type_at(t), Type::Float | Type::Int(32));
        let (st, _) = if plain {
            let f = self.spirv.f32();
            (self.spirv.vec(f, n), false)
        } else {
            self.stored(t, n, true)?
        };
        let key = (b, stride, at, st as u64, n);
        if let Some(v) = self.views.get(&key) {
            return Ok(*v);
        }
        let single = count == 1;
        let inner = if single {
            st
        } else {
            let c = self.spirv.uint(count as u32);
            let (a, new) = self.spirv.own(&[stride as u32], 28, &[st, c]);
            if new {
                self.spirv.deco(a, 6, &[stride as u32]);
            }
            a
        };
        let (block, new) = self.spirv.own(&[at as u32], 30, &[inner]);
        if new {
            self.spirv.deco(block, 2, &[]);
            self.spirv.member(block, 0, 35, &[at as u32]);
        }
        let var = self.spirv.var(class::UNIFORM, block, None);
        self.spirv
            .deco(var, 34, &[(self.stage == Stage::Fragment) as u32]);
        self.spirv
            .deco(var, 33, &[64 + self.bufs[b as usize].index]);
        let p = self.spirv.ptr(class::UNIFORM, st);
        let r = (var, p, single);
        self.views.insert(key, r);
        Ok(r)
    }

    pub fn ptr(&mut self, value: u32) -> Fallible<Pointer> {
        match self.rep(value)? {
            Rep::Ptr(p) => Ok(p),
            Rep::One(i, _) if i != 0 => Ok(Pointer {
                root: Root::Any,
                base: i,
                terms: vec![],
                off: 0,
            }),
            _ => Err("a pointer that is none".into()),
        }
    }

    pub fn load(&mut self, pointer: &Pointer, t: u32, align: u32) -> Fallible<Rep> {
        Ok(match self.module.type_at(t).clone() {
            Type::Array(count, e) => {
                let s = self.module.layout(e).0;
                Rep::Many(
                    (0..count as u64)
                        .map(|i| {
                            self.load(
                                &Pointer {
                                    off: pointer.off + (i * s) as i64,
                                    ..pointer.clone()
                                },
                                e,
                                if i == 0 {
                                    align
                                } else {
                                    part_align(align, i * s)
                                },
                            )
                        })
                        .collect::<Fallible<_>>()?,
                )
            }
            Type::Struct { fields, .. } => {
                let mut reps = vec![];
                for (i, f) in fields.iter().enumerate() {
                    let o = self.module.field(t, i)?.0;
                    reps.push(self.load(
                        &Pointer {
                            off: pointer.off + o as i64,
                            ..pointer.clone()
                        },
                        *f,
                        part_align(align, o),
                    )?);
                }
                Rep::Many(reps)
            }
            Type::Ptr { .. } => {
                let i = self.read(pointer, t, 1, align)?;
                Rep::Ptr(Pointer {
                    root: Root::Any,
                    base: i,
                    terms: vec![],
                    off: 0,
                })
            }
            _ => {
                let (e, n) = self.module.shape(t);
                Rep::One(self.read(pointer, e, n, align)?, [0; 4])
            }
        })
    }

    pub fn store(&mut self, pointer: &Pointer, t: u32, rep: &Rep, align: u32) -> Fallible<()> {
        match (self.module.type_at(t).clone(), rep) {
            (Type::Array(_, e), Rep::Many(l)) => {
                let s = self.module.layout(e).0;
                for (i, r) in l.iter().enumerate() {
                    let o = i as u64 * s;
                    self.store(
                        &Pointer {
                            off: pointer.off + o as i64,
                            ..pointer.clone()
                        },
                        e,
                        r,
                        part_align(align, o),
                    )?;
                }
                Ok(())
            }
            (Type::Struct { fields, .. }, Rep::Many(l)) => {
                for (i, (f, r)) in fields.iter().zip(l).enumerate() {
                    let o = self.module.field(t, i)?.0;
                    self.store(
                        &Pointer {
                            off: pointer.off + o as i64,
                            ..pointer.clone()
                        },
                        *f,
                        r,
                        part_align(align, o),
                    )?;
                }
                Ok(())
            }
            (Type::Ptr { .. }, Rep::Ptr(q)) => {
                let a = self.address(q)?;
                self.write(pointer, t, 1, a, align)
            }
            (_, Rep::One(i, c)) => {
                let (e, n) = self.module.shape(t);
                let i = if *i == 0 {
                    let ty = self.type_id(t)?;
                    self.spirv.emit(op::CONSTRUCT, ty, &c[..n as usize])
                } else {
                    *i
                };
                self.write(pointer, e, n, i, align)
            }
            _ => Err("a store of an unknown kind".into()),
        }
    }

    pub fn find_lazy(&mut self) {
        for x in &self.body.blocks {
            for v in &x.code {
                self.lazy[*v as usize] =
                    matches!(self.body.vals[*v as usize].kind, ValueKind::Insert(..));
            }
        }
        for x in &self.body.blocks {
            if let Some(u) = x.term.used() {
                self.lazy[u as usize] = false;
            }
            for value in &x.code {
                let y = &self.body.vals[*value as usize].kind;
                let part = if let ValueKind::Insert(a, ..) | ValueKind::Extract(a, _) = y {
                    *a
                } else {
                    NONE
                };
                y.uses(|u| {
                    if u != part {
                        self.lazy[u as usize] = false;
                    }
                });
            }
        }
    }

    pub fn value(&mut self, value: u32) -> Fallible<Rep> {
        let value_type = self.value_type(value);
        let one = |i: u32| Rep::One(i, [0; 4]);
        let x = self.body.vals[value as usize].kind.clone();
        Ok(match x {
            ValueKind::Bin(bin, a, b, flags) => {
                let ty = self.type_id(value_type)?;
                if self.is_float(value_type) {
                    if bin == Bin::Sub
                        && (0..self.count(a) as usize).all(|i| {
                            self.elem(a, i).is_some_and(|e| {
                                e.1.is_some_and(|b| {
                                    let neg = if self.bits(value_type) == 16 {
                                        0x8000
                                    } else {
                                        0x8000_0000
                                    };
                                    b == neg || b == 0 && flags & (FAST | NSZ) != 0
                                })
                            })
                        })
                    {
                        let y = self.value_id(b)?;
                        return Ok(one(self.spirv.emit(127, ty, &[y])));
                    }
                    let o = match bin {
                        Bin::Add => 129,
                        Bin::Sub => 131,
                        Bin::Mul => 133,
                        Bin::SDiv | Bin::UDiv => 136,
                        Bin::SRem | Bin::URem => 140,
                        _ => return Err("an unknown calculation".into()),
                    };
                    let (p, q) = (self.value_id(a)?, self.value_id(b)?);
                    let i = self.spirv.emit(o, ty, &[p, q]);
                    if flags & (FAST | CONTRACT) == 0 && matches!(o, 129 | 131 | 133) {
                        self.spirv.deco(i, 42, &[]);
                    }
                    return Ok(one(i));
                }
                let bits = self.bits(value_type);
                if bits == 1 {
                    let o = match bin {
                        Bin::And | Bin::Mul => 167,
                        Bin::Or => 166,
                        Bin::Xor | Bin::Add | Bin::Sub => 165,
                        _ => return Err("an unknown calculation with truth values".into()),
                    };
                    let (p, q) = (self.value_id(a)?, self.value_id(b)?);
                    return Ok(one(self.spirv.emit(o, ty, &[p, q])));
                }
                let signed = matches!(bin, Bin::SDiv | Bin::SRem | Bin::AShr);
                let (p, q) = if signed {
                    (
                        self.spread(a)?,
                        if bin == Bin::AShr {
                            self.value_id(b)?
                        } else {
                            self.spread(b)?
                        },
                    )
                } else {
                    (self.value_id(a)?, self.value_id(b)?)
                };

                if bin == Bin::SRem {
                    let d = self.spirv.emit(135, ty, &[p, q]);
                    let m = self.spirv.emit(132, ty, &[d, q]);
                    let i = self.spirv.emit(130, ty, &[p, m]);
                    return Ok(one(self.wrap(value_type, i)?));
                }
                let o = match bin {
                    Bin::Add => 128,
                    Bin::Sub => 130,
                    Bin::Mul => 132,
                    Bin::UDiv => 134,
                    Bin::SDiv => 135,
                    Bin::URem => 137,
                    Bin::SRem => 138,
                    Bin::Shl => 196,
                    Bin::LShr => 194,
                    Bin::AShr => 195,
                    Bin::And => 199,
                    Bin::Or => 197,
                    Bin::Xor => 198,
                };
                let i = self.spirv.emit(o, ty, &[p, q]);
                one(
                    if signed
                        || matches!(bin, Bin::Add | Bin::Sub | Bin::Mul | Bin::Shl)
                            && flags & NUW == 0
                    {
                        self.wrap(value_type, i)?
                    } else {
                        i
                    },
                )
            }
            ValueKind::Neg(a, _) => {
                let ty = self.type_id(value_type)?;
                let p = self.value_id(a)?;
                one(self.spirv.emit(127, ty, &[p]))
            }
            ValueKind::Cast(k, a, _) => self.cast(k, a, value_type)?,
            ValueKind::Freeze(a) => self.rep(a)?,
            ValueKind::Cmp(k, a, b, _) => {
                let ty = self.type_id(value_type)?;
                let number = self.count(a);
                if self.is_ptr(self.value_type(a)) {
                    let (p, q) = (self.value_id(a)?, self.value_id(b)?);
                    return Ok(one(self.spirv.emit(
                        if k == 33 { 171 } else { 170 },
                        ty,
                        &[p, q],
                    )));
                }
                if k < 32 {
                    let (p, q) = (self.value_id(a)?, self.value_id(b)?);
                    let yes = |spv: &mut Spv, v: bool| {
                        let b = spv.bool();
                        let c = spv.flag(v);
                        spv.splat(b, c, number)
                    };
                    return Ok(one(match k {
                        0 => yes(&mut self.spirv, false),
                        15 => yes(&mut self.spirv, true),
                        7 | 8 => {
                            let (x, y) = (
                                self.spirv.emit(156, ty, &[p]),
                                self.spirv.emit(156, ty, &[q]),
                            );
                            let r = self.spirv.emit(166, ty, &[x, y]);
                            if k == 7 {
                                self.spirv.emit(168, ty, &[r])
                            } else {
                                r
                            }
                        }
                        _ => {
                            let o = [
                                0, 180, 186, 190, 184, 188, 182, 0, 0, 181, 187, 191, 185, 189, 183,
                            ][k as usize % 15];
                            self.spirv.emit(o, ty, &[p, q])
                        }
                    }));
                }
                if self.bits(self.value_type(a)) == 1 {
                    let (p, q) = (self.value_id(a)?, self.value_id(b)?);
                    return Ok(one(match k {
                        32 => self.spirv.emit(164, ty, &[p, q]),
                        33 => self.spirv.emit(165, ty, &[p, q]),
                        _ => return Err("an order of truth values".into()),
                    }));
                }
                let (p, q) = if k >= 38 {
                    (self.spread(a)?, self.spread(b)?)
                } else {
                    (self.value_id(a)?, self.value_id(b)?)
                };
                let o = *[170, 171, 172, 174, 176, 178, 173, 175, 177, 179]
                    .get((k as usize).wrapping_sub(32))
                    .ok_or("an unknown comparison")?;
                one(self.spirv.emit(o, ty, &[p, q]))
            }
            ValueKind::Select(c, a, b) => {
                if self.is_ptr(value_type) {
                    let root = self.trace(value)?.root;
                    let unit = self.unit(root);
                    let ty = if unit == 0 {
                        self.spirv.u64()
                    } else {
                        self.spirv.u32()
                    };
                    let (pointer, q) = (self.ptr(a)?, self.ptr(b)?);
                    let (p, q) = if unit == 0 {
                        (self.address(&pointer)?, self.address(&q)?)
                    } else {
                        (self.index(&pointer, unit), self.index(&q, unit))
                    };
                    let k = self.value_id(c)?;
                    let i = self.spirv.emit(op::SELECT, ty, &[k, p, q]);
                    return Ok(self.pointer(root, i));
                }
                let (rep, q) = (self.rep(a)?, self.rep(b)?);
                if let (Rep::Many(_), Rep::Many(_)) = (&rep, &q) {
                    let k = self.value_id(c)?;
                    return self.choose(k, &rep, &q, value_type);
                }
                let ty = self.type_id(value_type)?;
                let (k, p, q) = (self.value_id(c)?, self.value_id(a)?, self.value_id(b)?);
                one(self.spirv.emit(op::SELECT, ty, &[k, p, q]))
            }
            ValueKind::Gep(e, a, idx) => {
                let mut pointer = self.ptr(a)?;
                if let (Root::Tex(_), true) = (pointer.root, !idx.is_empty()) {
                    pointer.terms.clear();
                    if let Some(i) = idx.last().filter(|i| self.body.int(**i) != Some(0)) {
                        let s = self.step(*i, 8)?;
                        pointer.terms.push(s);
                    }
                    return Ok(Rep::Ptr(pointer));
                }
                let (terms, off) = self.gep(e, &idx)?;
                for (i, by) in terms {
                    let s = self.step(i, by)?;
                    pointer.terms.push(s);
                }
                pointer.off += off;
                Rep::Ptr(pointer)
            }
            ValueKind::Extract(a, i) => {
                let i = if let Some(k) = self.body.int(i) {
                    let k = k as u32;
                    if k >= self.count(a) {
                        let t = self.type_id(value_type)?;
                        self.spirv.undef(t)
                    } else {
                        self.part(a, k)?
                    }
                } else {
                    let ty = self.type_id(value_type)?;
                    let (p, i) = (self.value_id(a)?, self.value_id(i)?);
                    self.spirv.emit(op::VEC_DYN, ty, &[p, i])
                };
                Rep::One(i, [i, 0, 0, 0])
            }
            ValueKind::Insert(a, e, i) => {
                let ty = self.type_id(value_type)?;
                let count = self.count(value) as usize;
                let x = self.value_id(e)?;
                let Some(k) = self.body.int(i) else {
                    let (p, i) = (self.value_id(a)?, self.value_id(i)?);
                    return Ok(one(self.spirv.emit(op::VEC_PUT, ty, &[p, x, i])));
                };
                let index = k as usize;
                if count == 1 {
                    return Ok(one(x));
                }
                let Rep::One(old, mut p) = self.rep(a)? else {
                    return Err("a vector that is none".into());
                };
                let known = p[..count].iter().all(|x| *x != 0);
                if index < 4 {
                    p[index] = x;
                }
                if known {
                    Rep::One(0, p)
                } else {
                    let i = self.spirv.emit(op::PUT, ty, &[x, old, index as u32]);
                    Rep::One(i, p)
                }
            }
            ValueKind::Shuffle(a, b, mask) => {
                let ty = self.type_id(value_type)?;
                let number = self.count(a);
                let mut p = [0; 4];
                let (Rep::One(ia, pa), Rep::One(ib, pb)) = (self.rep(a)?, self.rep(b)?) else {
                    return Err("a vector that is none".into());
                };
                let e = {
                    let e = self.module.shape(value_type).0;
                    self.scalar(e)?
                };
                for (i, m) in mask.iter().enumerate().take(4) {
                    p[i] = if *m == NONE {
                        0
                    } else if *m < number {
                        if number == 1 {
                            ia
                        } else {
                            pa[*m as usize]
                        }
                    } else if number == 1 {
                        ib
                    } else {
                        pb.get((*m - number) as usize).copied().unwrap_or(0)
                    };
                }
                if mask.len() == number as usize
                    && mask
                        .iter()
                        .enumerate()
                        .all(|(i, m)| *m == i as u32 || *m == NONE)
                {
                    return self.rep(a);
                }
                if mask.len() == 1 {
                    let k = mask[0];
                    let i = if k == NONE {
                        self.spirv.undef(e)
                    } else if k < number {
                        self.part(a, k)?
                    } else {
                        self.part(b, k - number)?
                    };
                    return Ok(one(i));
                }
                if mask.iter().zip(&p).all(|(m, p)| *p != 0 || *m == NONE)
                    && (number == 1 || ia == 0 || mask.iter().all(|m| *m == mask[0] || *m == NONE))
                {
                    let u = self.spirv.undef(e);
                    for (i, m) in mask.iter().enumerate() {
                        if *m == NONE {
                            p[i] = u;
                        }
                    }
                    let i = self.spirv.emit(op::CONSTRUCT, ty, &p[..mask.len()]);
                    return Ok(Rep::One(i, p));
                }
                let (x, y) = (
                    self.value_id(a)?,
                    if mask.iter().any(|m| *m != NONE && *m >= number) {
                        self.value_id(b)?
                    } else {
                        self.value_id(a)?
                    },
                );
                let w: Vec<u32> = [x, y].into_iter().chain(mask.iter().copied()).collect();
                let i = self.spirv.emit(op::SHUFFLE, ty, &w);
                Rep::One(i, p)
            }
            ValueKind::ExtractVal(a, list) => {
                let mut rep = self.rep(a)?;
                for i in list {
                    rep = if let Rep::Many(mut reps) = rep {
                        if i as usize >= reps.len() {
                            return Err("a member that does not exist".into());
                        }
                        reps.swap_remove(i as usize)
                    } else {
                        return Err("a member of something simple".into());
                    };
                }
                rep
            }
            ValueKind::InsertVal(a, e, l) => {
                let mut rep = self.rep(a)?;
                let e = self.rep(e)?;
                {
                    let mut x = &mut rep;
                    for i in l {
                        x = if let Rep::Many(m) = x {
                            m.get_mut(i as usize)
                                .ok_or("a member that does not exist")?
                        } else {
                            return Err("a member of something simple".into());
                        };
                    }
                    *x = e;
                }
                rep
            }
            ValueKind::Alloca(..) => {
                let root = self.trace(value)?.root;
                Rep::Ptr(Pointer {
                    root: root,
                    base: 0,
                    terms: vec![],
                    off: 0,
                })
            }
            ValueKind::Load(p, a) => {
                let pointer = self.ptr(p)?;
                if matches!(pointer.root, Root::Tex(_) | Root::Smp(_)) {
                    return Ok(Rep::Ptr(pointer));
                }
                self.load(&pointer, value_type, a)?
            }
            ValueKind::Store(p, x, a) => {
                let pointer = self.ptr(p)?;
                let rep = self.rep(x)?;
                let t = self.value_type(x);
                self.store(&pointer, t, &rep, a)?;
                Rep::Many(vec![])
            }
            ValueKind::Rmw(k, p, x) => {
                let pointer = self.ptr(p)?;
                let (c, x) = (self.cell(&pointer)?, self.value_id(x)?);
                let o = *[229, 234, 235, 240, 0, 241, 242, 238, 236, 239, 237]
                    .get(k as usize)
                    .filter(|x| **x != 0)
                    .ok_or("an atomic operation that is not supported")?;
                one(self.atomic(o, &pointer, c, &[x]))
            }
            ValueKind::Call(f, a, _) => {
                let n = self.callee(f)?;
                self.call(&n, &a, value)?
            }
            ValueKind::Fence => Rep::Many(vec![]),
            _ => return Err("an instruction that is not supported".into()),
        })
    }

    pub fn atomic(&mut self, o: u32, pointer: &Pointer, cell: u32, x: &[u32]) -> u32 {
        let u = self.spirv.u32();
        let shared = matches!(pointer.root, Root::Var(_));
        let (s, z) = (
            self.spirv.uint(if shared { 2 } else { 1 }),
            self.spirv.uint(0),
        );
        let mut w = vec![cell, s, z];
        if o == 230 {
            w.push(z);
        }
        w.extend_from_slice(x);
        if o == 228 {
            self.spirv.act(o, &w);
            0
        } else {
            self.spirv.emit(o, u, &w)
        }
    }

    pub fn choose(&mut self, k: u32, rep: &Rep, q: &Rep, t: u32) -> Fallible<Rep> {
        Ok(match (rep, q) {
            (Rep::Many(a), Rep::Many(b)) => {
                let f = match self.module.type_at(t).clone() {
                    Type::Array(n, e) => vec![e; n as usize],
                    Type::Struct { fields, .. } => fields,
                    _ => vec![],
                };
                Rep::Many(
                    a.iter()
                        .zip(b)
                        .zip(f)
                        .map(|((a, b), t)| self.choose(k, a, b, t))
                        .collect::<Fallible<_>>()?,
                )
            }
            (Rep::One(a, _), Rep::One(b, _)) if *a != 0 && *b != 0 => {
                let t = self.type_id(t)?;
                Rep::One(self.spirv.emit(op::SELECT, t, &[k, *a, *b]), [0; 4])
            }
            _ => return Err("a choice between groups with pointers".into()),
        })
    }

    pub fn cast(&mut self, cast: Cast, a: u32, t: u32) -> Fallible<Rep> {
        let (from, number) = (self.value_type(a), self.count(a));
        let one = |i: u32| Rep::One(i, [0; 4]);
        if self.is_ptr(t) {
            return Ok(match cast {
                Cast::IntToPtr => {
                    let i = self.value_id(a)?;
                    Rep::Ptr(Pointer {
                        root: Root::Any,
                        base: i,
                        terms: vec![],
                        off: 0,
                    })
                }
                _ => self.rep(a)?,
            });
        }
        let ty = self.type_id(t)?;
        let (fb, tb) = (self.bits(from), self.bits(t));
        Ok(match cast {
            Cast::PtrToInt => {
                let i = self.value_id(a)?;
                if tb == 64 {
                    one(i)
                } else {
                    let u = self.spirv.emit(113, ty, &[i]);
                    one(self.wrap(t, u)?)
                }
            }
            Cast::Trunc => {
                let i = self.value_id(a)?;
                if tb == 1 {
                    let type_id = self.type_id(from)?;
                    let (o, z) = (self.number(from, 1)?, self.number(from, 0)?);
                    let x = self.spirv.emit(199, type_id, &[i, o]);
                    one(self.spirv.emit(171, ty, &[x, z]))
                } else {
                    let i = if fb > 32 && tb <= 32 {
                        self.spirv.emit(113, ty, &[i])
                    } else {
                        i
                    };
                    one(self.wrap(t, i)?)
                }
            }
            Cast::ZExt | Cast::SExt if fb == 1 => {
                let c = self.value_id(a)?;
                let (o, z) = (
                    self.number(
                        t,
                        if cast == Cast::ZExt {
                            1
                        } else if tb == 64 {
                            !0
                        } else {
                            (1u64 << tb) - 1
                        },
                    )?,
                    self.number(t, 0)?,
                );
                one(self.spirv.emit(op::SELECT, ty, &[c, o, z]))
            }
            Cast::ZExt => {
                let i = self.value_id(a)?;
                one(if fb <= 32 && tb > 32 {
                    self.spirv.emit(113, ty, &[i])
                } else {
                    i
                })
            }
            Cast::SExt => {
                let i = self.spread(a)?;
                let i = if fb <= 32 && tb > 32 {
                    self.spirv.emit(114, ty, &[i])
                } else {
                    i
                };
                one(self.wrap(t, i)?)
            }
            Cast::UToF | Cast::SToF => one(self.to_float(a, cast == Cast::SToF, ty, number)?),
            Cast::FToU | Cast::FToS => {
                let i = self.value_id(a)?;
                one(self.to_int(i, cast == Cast::FToS, t, number)?)
            }
            Cast::FTrunc | Cast::FExt => self.rep(a)?,
            Cast::Bit | Cast::Space => {
                let shape = self.module.shape(from);
                let tt = self.module.shape(t);
                let (hf, ht) = (
                    matches!(self.module.type_at(shape.0), Type::Half),
                    matches!(self.module.type_at(tt.0), Type::Half),
                );
                let small = |b: u32| b < 32;
                if from == t || hf && ht && shape.1 == tt.1 {
                    return self.rep(a);
                }
                if !small(fb) && !small(tb) {
                    let i = self.value_id(a)?;
                    return Ok(one(self.spirv.emit(op::BITCAST, ty, &[i])));
                }

                let words = self.pack(a)?;
                one(self.unpack(&words, t)?)
            }
            Cast::IntToPtr => return Err("a cast that is not supported".into()),
        })
    }

    pub fn to_float(&mut self, a: u32, signed: bool, ty: u32, count: u32) -> Fallible<u32> {
        let bits = self.bits(self.value_type(a));
        Ok(if bits == 1 {
            let i = self.value_id(a)?;
            let (o, z) = (
                self.floats(if signed { -1.0 } else { 1.0 }, count),
                self.floats(0.0, count),
            );
            self.spirv.emit(op::SELECT, ty, &[i, o, z])
        } else {
            let i = if signed {
                self.spread(a)?
            } else {
                self.value_id(a)?
            };
            self.spirv.emit(if signed { 111 } else { 112 }, ty, &[i])
        })
    }

    pub fn to_int(&mut self, i: u32, signed: bool, t: u32, count: u32) -> Fallible<u32> {
        if self.bits(t) == 1 {
            let ty = self.type_id(t)?;
            let z = self.floats(0.0, count);
            return Ok(self.spirv.emit(183, ty, &[i, z]));
        }
        let ty = self.type_id(t)?;
        let i = self.spirv.emit(if signed { 110 } else { 109 }, ty, &[i]);
        self.wrap(t, i)
    }

    pub fn pack(&mut self, a: u32) -> Fallible<Vec<u32>> {
        let value_type = self.value_type(a);
        let (e, count) = self.module.shape(value_type);
        let bits = self.bits(value_type);
        let u = self.spirv.u32();
        let float = self.is_float(value_type);
        if bits == 64 {
            let i = self.value_id(a)?;
            let two = self.spirv.vec(u, 2 * count);
            if count > 2 {
                return Err("a cast of long vectors".into());
            }
            let value = self.spirv.emit(op::BITCAST, two, &[i]);
            return Ok((0..2 * count)
                .map(|k| self.spirv.emit(op::PICK, u, &[value, k]))
                .collect());
        }
        if bits == 32 {
            return (0..count)
                .map(|k| {
                    let i = self.part(a, k)?;
                    Ok(if float {
                        self.spirv.emit(op::BITCAST, u, &[i])
                    } else {
                        i
                    })
                })
                .collect();
        }
        if bits == 1 {
            return Err("a cast of truth values".into());
        }
        let _ = e;
        let per = 32 / bits;
        let mut list = vec![];
        for w in 0..count.div_ceil(per) {
            if float {
                let v2 = {
                    let f = self.spirv.f32();
                    self.spirv.vec(f, 2)
                };
                let x = self.part(a, w * 2)?;
                let y = if w * 2 + 1 < count {
                    self.part(a, w * 2 + 1)?
                } else {
                    self.spirv.float(0.0)
                };
                let v = self.spirv.emit(op::CONSTRUCT, v2, &[x, y]);
                list.push(self.spirv.glsl(58, u, &[v]));
                continue;
            }
            let mut sum = 0;
            for k in 0..per.min(count - w * per) {
                let mut x = self.part(a, w * per + k)?;
                if k > 0 {
                    let s = self.spirv.uint(k * bits);
                    x = self.spirv.emit(196, u, &[x, s]);
                }
                sum = if sum == 0 {
                    x
                } else {
                    self.spirv.emit(197, u, &[sum, x])
                };
            }
            list.push(sum);
        }
        Ok(list)
    }

    pub fn unpack(&mut self, w: &[u32], t: u32) -> Fallible<u32> {
        let (_, count) = self.module.shape(t);
        let bits = self.bits(t);
        let (u, ty, f) = (self.spirv.u32(), self.type_id(t)?, self.is_float(t));
        let mut list = vec![];
        let z = self.spirv.uint(0);
        let get = |i: usize| w.get(i).copied().unwrap_or(z);
        if bits == 64 {
            let value = self.spirv.vec(u, 2 * count);
            if count > 2 {
                return Err("a cast of long vectors".into());
            }
            let l: Vec<u32> = (0..2 * count as usize).map(get).collect();
            let x = self.spirv.emit(op::CONSTRUCT, value, &l);
            return Ok(self.spirv.emit(op::BITCAST, ty, &[x]));
        }
        for k in 0..count {
            let s = self.spirv.f32();
            list.push(if bits == 32 {
                let i = get(k as usize);
                if f {
                    self.spirv.emit(op::BITCAST, s, &[i])
                } else {
                    i
                }
            } else if f {
                let v2 = self.spirv.vec(s, 2);
                let i = get(k as usize / 2);
                let glsl = self.spirv.glsl(62, v2, &[i]);
                if count == 2 {
                    return Ok(glsl);
                }
                self.spirv.emit(op::PICK, s, &[glsl, k & 1])
            } else {
                let per = 32 / bits;
                let i = get((k / per) as usize);
                let (o, c) = (self.spirv.uint(k % per * bits), self.spirv.uint(bits));
                self.spirv.emit(203, u, &[i, o, c])
            });
        }
        Ok(if count == 1 {
            list[0]
        } else {
            self.spirv.emit(op::CONSTRUCT, ty, &list)
        })
    }

    pub fn unit(&self, root: Root) -> u64 {
        if let Root::Var(x) = root {
            self.vars[x as usize].unit.max(1)
        } else {
            0
        }
    }

    pub fn pointer(&self, root: Root, i: u32) -> Rep {
        let unit = self.unit(root);
        Rep::Ptr(if unit == 0 {
            Pointer {
                root: Root::Any,
                base: i,
                terms: vec![],
                off: 0,
            }
        } else {
            Pointer {
                root,
                base: 0,
                terms: vec![Step {
                    value: i,
                    wide: false,
                    signed: true,
                    by: unit,
                }],
                off: 0,
            }
        })
    }

    pub fn flat_types(&mut self, t: u32, value: u32, out: &mut Vec<u32>) -> Fallible<()> {
        match self.module.type_at(t).clone() {
            Type::Array(n, e) => {
                for _ in 0..n {
                    self.flat_types(e, value, out)?;
                }
            }
            Type::Struct { fields, .. } => {
                for f in fields {
                    self.flat_types(f, value, out)?;
                }
            }
            Type::Ptr { .. } => {
                let root = if t == self.value_type(value) {
                    self.trace(value)?.root
                } else {
                    Root::Any
                };
                if matches!(root, Root::Tex(_) | Root::Smp(_)) {
                    return Err("a texture that is chosen at run time".into());
                }
                let i = if self.unit(root) == 0 {
                    self.spirv.u64()
                } else {
                    self.spirv.u32()
                };
                out.push(i);
            }
            _ => {
                let i = self.type_id(t)?;
                out.push(i);
            }
        }
        Ok(())
    }

    pub fn sig(&mut self, x: u32) -> Fallible<Vec<u32>> {
        if let Some(s) = &self.sigs[x as usize] {
            return Ok(s.clone());
        }
        let mut list = vec![];
        for v in self.body.phis(x).collect::<Vec<_>>() {
            let t = self.value_type(v);
            self.flat_types(t, v, &mut list)?;
        }
        self.sigs[x as usize] = Some(list.clone());
        Ok(list)
    }

    pub fn flatten(&mut self, rep: &Rep, t: u32, unit: u64, out: &mut Vec<u32>) -> Fallible<()> {
        match rep {
            Rep::Many(reps) => {
                let f = match self.module.type_at(t).clone() {
                    Type::Array(n, e) => vec![e; n as usize],
                    Type::Struct { fields, .. } => fields,
                    _ => vec![],
                };
                for (r, t) in reps.iter().zip(f) {
                    self.flatten(r, t, 0, out)?;
                }
            }
            Rep::Ptr(pointer) if unit > 0 => {
                let i = if pointer.root == Root::None {
                    self.spirv.uint(0)
                } else {
                    self.index(pointer, unit)
                };
                out.push(i);
            }
            Rep::Ptr(p) => {
                let i = self.address(p)?;
                out.push(i);
            }
            Rep::One(0, c) => {
                let n = self.module.shape(t).1;
                let ty = self.type_id(t)?;
                let i = self.spirv.emit(op::CONSTRUCT, ty, &c[..n as usize]);
                out.push(i);
            }
            Rep::One(i, _) => out.push(*i),
        }
        Ok(())
    }

    pub fn rebuild(
        &mut self,
        t: u32,
        value: u32,
        l: &mut impl Iterator<Item = u32>,
    ) -> Fallible<Rep> {
        Ok(match self.module.type_at(t).clone() {
            Type::Array(n, e) => Rep::Many(
                (0..n)
                    .map(|_| self.rebuild(e, value, l))
                    .collect::<Fallible<_>>()?,
            ),
            Type::Struct { fields, .. } => Rep::Many(
                fields
                    .iter()
                    .map(|f| self.rebuild(*f, value, l))
                    .collect::<Fallible<_>>()?,
            ),
            Type::Ptr { .. } => {
                let root = if t == self.value_type(value) {
                    self.trace(value)?.root
                } else {
                    Root::Any
                };
                let i = l.next().ok_or("a phi without values")?;
                self.pointer(root, i)
            }
            _ => Rep::One(l.next().ok_or("a phi without values")?, [0; 4]),
        })
    }

    pub fn bring(&mut self, x: u32, to: u32) -> Fallible<Vec<u32>> {
        let mut list = vec![];
        for value in self.body.phis(to).collect::<Vec<_>>() {
            let ValueKind::Phi(p) = &self.body.vals[value as usize].kind else {
                continue;
            };
            let a = p
                .iter()
                .find(|p| p.1 == x)
                .ok_or("a phi without a value for one way")?
                .0;
            let rep = self.rep(a)?;
            let value_type = self.value_type(value);
            let u = if self.is_ptr(value_type) {
                let r = self.trace(value)?.root;
                self.unit(r)
            } else {
                0
            };
            self.flatten(&rep, value_type, u, &mut list)?;
        }
        Ok(list)
    }

    pub fn open(&mut self, id: u32) {
        self.spirv.act(op::LABEL, &[id]);
        self.cur = id;
        self.near.clear();
    }

    pub fn label(&mut self, what: What, target: u32) -> usize {
        let id = self.spirv.new_id();
        self.labels.push(Label {
            id,
            what,
            target,
            edges: vec![],
        });
        self.labels.len() - 1
    }

    pub fn way(&self, to: u32) -> Fallible<usize> {
        let mut out = None;
        for (i, l) in self.stack.iter().rev().enumerate() {
            let x = &self.labels[*l];
            match x.what {
                What::If => {
                    if x.target == to {
                        if i == 0 {
                            return Ok(*l);
                        }
                        break;
                    }
                }
                What::Switch => {
                    if out.is_none() {
                        if x.target == to {
                            return Ok(*l);
                        }
                        out = Some(*l);
                    }
                }
                What::Loop(c) => {
                    if self.labels[c].target == to {
                        return Ok(c);
                    }
                    if x.target == to {
                        return Ok(*l);
                    }
                    break;
                }
            }
        }
        out.or(self.stack.last().copied())
            .ok_or("a jump out of the shader".into())
    }

    pub fn jump(&mut self, to: u32, args: Vec<u32>) -> Fallible<u32> {
        let way = self.way(to)?;
        let from = self.cur;
        self.labels[way].edges.push(Edge { from, to, args });
        Ok(self.labels[way].id)
    }

    pub fn fork(
        &mut self,
        c: u32,
        a: (u32, Vec<u32>),
        b: (u32, Vec<u32>),
        merge: Option<u32>,
    ) -> Fallible<()> {
        if self.way(a.0)? != self.way(b.0)? {
            let (x, y) = (self.jump(a.0, a.1)?, self.jump(b.0, b.1)?);
            if let Some(m) = merge {
                self.spirv.act(247, &[m, 0]);
            }
            self.spirv.act(250, &[c, x, y]);
            return Ok(());
        }

        let stub = self.spirv.new_id();
        let y = self.jump(b.0, b.1)?;
        if let Some(m) = merge {
            self.spirv.act(247, &[m, 0]);
        }
        self.spirv.act(250, &[c, stub, y]);
        self.open(stub);
        let x = self.jump(a.0, a.1)?;
        self.spirv.act(249, &[x]);
        Ok(())
    }

    pub fn merge_args(&mut self, edges: &[Edge], to: u32) -> Fallible<Vec<u32>> {
        let types = self.sig(to)?;
        let mine: Vec<&Edge> = edges.iter().filter(|e| e.to == to).collect();
        if mine.len() == 1 && edges.len() == 1 {
            return Ok(mine[0].args.clone());
        }
        let mut out = vec![];
        for (index, t) in types.iter().enumerate() {
            let mut w = vec![];
            for edge in edges {
                w.push(if edge.to == to {
                    edge.args[index]
                } else {
                    self.spirv.undef(*t)
                });
                w.push(edge.from);
            }
            out.push(self.spirv.emit(op::PHI, *t, &w));
        }
        Ok(out)
    }

    pub fn enter(&mut self, id: u32, x: u32, edges: Vec<Edge>) -> Fallible<()> {
        self.open(id);
        let head = self.flow.loops.iter().any(|l| l.head == x);
        let args = if head {
            self.head(x, edges)?
        } else {
            self.merge_args(&edges, x)?
        };
        let mut list = args.into_iter();
        for value in self.body.phis(x).collect::<Vec<_>>() {
            let t = self.value_type(value);
            let r = self.rebuild(t, value, &mut list)?;
            self.reps[value as usize] = Some(r);
        }
        Ok(())
    }

    pub fn head(&mut self, x: u32, edges: Vec<Edge>) -> Fallible<Vec<u32>> {
        let loops = self.flow.loops.iter().find(|l| l.head == x).unwrap();
        let out = loops.exits.first().copied().unwrap_or(NONE);
        let types = self.sig(x)?;
        let next = self.label(What::If, x);
        let end = self.label(What::Loop(next), out);
        let back = self.labels[next].id;
        let mut args = vec![];
        let mut holes = vec![];
        for (index, t) in types.iter().enumerate() {
            let mut w = vec![];
            for e in &edges {
                w.push(e.args[index]);
                w.push(e.from);
            }
            w.push(0);
            w.push(back);
            args.push(self.spirv.emit(op::PHI, *t, &w));
            holes.push(self.spirv.code.len() - 2);
        }
        let body = self.spirv.new_id();
        let m = self.labels[end].id;
        self.spirv.act(246, &[m, back, 0]);
        self.spirv.act(249, &[body]);
        self.heads.push((x, self.cur, end, next, holes));
        self.open(body);
        Ok(args)
    }

    pub fn joins(&self, x: u32) -> Vec<u32> {
        self.kids[x as usize]
            .iter()
            .copied()
            .filter(|k| !self.leaves_loop(x, *k) && self.ways(*k) > 1)
            .collect()
    }

    pub fn ways(&self, k: u32) -> usize {
        self.flow.preds[k as usize]
            .iter()
            .filter(|p| self.flow.pos[**p as usize] != NONE && !self.flow.dom(k, **p))
            .count()
    }

    pub fn leaves_loop(&self, x: u32, k: u32) -> bool {
        let mut l = self.flow.inner[x as usize];
        while l != NONE {
            let run_loop = &self.flow.loops[l as usize];
            if !run_loop.has[k as usize] {
                return true;
            }
            l = run_loop.up;
        }
        false
    }

    pub fn inline(&self, x: u32, k: u32) -> bool {
        self.flow.idom[k as usize] == x && self.ways(k) == 1 && !self.leaves_loop(x, k)
    }

    pub fn run(&mut self, mut x: u32) -> Fallible<()> {
        loop {
            let next = if self.heads.last().is_some_and(|h| h.0 == x) {
                let (_, start, end, next, holes) = self.heads.pop().unwrap();
                self.stack.push(end);
                let mut y = self.block(x)?;
                while let Some(z) = y {
                    y = if self.heads.last().is_some_and(|h| h.0 == z) {
                        self.run(z)?;
                        None
                    } else {
                        self.block(z)?
                    };
                }
                self.stack.pop();

                let edges = std::mem::take(&mut self.labels[next].edges);
                let id = self.labels[next].id;
                self.open(id);
                let args = self.merge_args(&edges, x)?;
                self.spirv.act(249, &[start]);
                for (h, a) in holes.iter().zip(args) {
                    self.spirv.code[*h] = a;
                    self.spirv.keep(a);
                }
                let out = self.labels[end].target;
                let mine = out != NONE && {
                    let d = self.flow.idom[out as usize];
                    let mut l = self.flow.inner[d as usize];
                    let mut top = NONE;
                    while l != NONE {
                        if !self.flow.loops[l as usize].has[out as usize] {
                            top = l;
                        }
                        l = self.flow.loops[l as usize].up;
                    }
                    top != NONE && self.flow.loops[top as usize].head == x
                };
                self.land(end, if mine { Some(out) } else { None })?
            } else {
                self.block(x)?
            };
            match next {
                Some(y) => x = y,
                None => return Ok(()),
            }
        }
    }

    pub fn land(&mut self, l: usize, main: Option<u32>) -> Fallible<Option<u32>> {
        let edges = std::mem::take(&mut self.labels[l].edges);
        let id = self.labels[l].id;
        if edges.is_empty() {
            self.open(id);
            self.spirv.act(255, &[]);
            return Ok(None);
        }
        let mut to: Vec<u32> = vec![];
        for edge in &edges {
            if !to.contains(&edge.to) {
                to.push(edge.to);
            }
        }
        if let (Some(m), 1) = (main, to.len()) {
            if to[0] == m {
                self.enter(id, m, edges)?;
                return Ok(Some(m));
            }
        }
        to.sort_by_key(|t| (Some(*t) == main, self.flow.pos[*t as usize]));
        self.open(id);
        let mut args = vec![];
        for t in &to {
            args.push(self.merge_args(&edges, *t)?);
        }
        if to.len() == 1 {
            let i = self.jump(to[0], args.remove(0))?;
            self.spirv.act(249, &[i]);
            return Ok(None);
        }
        let two = to.len() == 2;
        let t = if two {
            self.spirv.bool()
        } else {
            self.spirv.u32()
        };
        let mut w = vec![];
        for edge in &edges {
            let k = to.iter().position(|t| *t == edge.to).unwrap();
            w.push(if two {
                self.spirv.flag(k == 0)
            } else {
                self.spirv.uint(k as u32)
            });
            w.push(edge.from);
        }
        let sel = self.spirv.emit(op::PHI, t, &w);
        for index in 0..to.len() - 1 {
            let c = if two {
                sel
            } else {
                let (b, i) = (self.spirv.bool(), self.spirv.uint(index as u32));
                self.spirv.emit(170, b, &[sel, i])
            };
            let a = std::mem::take(&mut args[index]);
            if index + 2 == to.len() {
                let z = std::mem::take(&mut args[index + 1]);
                if main == Some(to[index + 1]) {
                    let inner = self.spirv.new_id();
                    let i = self.jump(to[index], a)?;
                    self.spirv.act(250, &[c, i, inner]);
                    let edge = Edge {
                        from: self.cur,
                        to: to[index + 1],
                        args: z,
                    };
                    self.enter(inner, to[index + 1], vec![edge])?;
                    return Ok(main);
                }
                self.fork(c, (to[index], a), (to[index + 1], z), None)?;
            } else {
                let inner = self.spirv.new_id();
                let i = self.jump(to[index], a)?;
                self.spirv.act(250, &[c, i, inner]);
                self.open(inner);
            }
        }
        Ok(None)
    }

    pub fn block(&mut self, x: u32) -> Fallible<Option<u32>> {
        for value in self.body.blocks[x as usize].code.clone() {
            if matches!(self.body.vals[value as usize].kind, ValueKind::Phi(_)) {
                continue;
            }
            let rep = self.value(value)?;
            let r = match rep {
                Rep::One(0, p) if !self.lazy[value as usize] => {
                    let value_type = self.value_type(value);
                    let n = self.count(value) as usize;
                    let t = self.type_id(value_type)?;
                    Rep::One(self.spirv.emit(op::CONSTRUCT, t, &p[..n]), p)
                }
                r => r,
            };
            self.reps[value as usize] = Some(r);
        }
        let joins = self.joins(x);
        let term = self.body.blocks[x as usize].term.clone();
        match &term {
            Term::Ret(r) => {
                self.finish_outputs(*r)?;
                self.spirv.act(253, &[]);
                return Ok(None);
            }
            Term::Unreachable => {
                self.spirv.act(255, &[]);
                return Ok(None);
            }
            Term::Br(t) if self.inline(x, *t) => {
                let args = self.bring(x, *t)?;
                let edge = Edge {
                    from: self.cur,
                    to: *t,
                    args,
                };
                let id = self.spirv.new_id();
                self.spirv.act(249, &[id]);
                self.enter(id, *t, vec![edge])?;
                return Ok(Some(*t));
            }
            Term::Br(t) => {
                let a = self.bring(x, *t)?;
                let i = self.jump(*t, a)?;
                self.spirv.act(249, &[i]);
                return Ok(None);
            }
            _ => {}
        }
        let c = self.value_id(term.used().unwrap())?;
        let succ = term.succ();
        let mut args = vec![];
        for s in &succ {
            args.push(self.bring(x, *s)?);
        }

        let mut around = vec![];
        for y in joins.iter().skip(1).rev() {
            let label = self.label(What::Switch, *y);
            around.push(label);
            let (m, z, inner) = (
                self.labels[label].id,
                self.spirv.uint(0),
                self.spirv.new_id(),
            );
            self.spirv.act(247, &[m, 0]);
            self.spirv.act(251, &[z, inner]);
            self.open(inner);
            self.stack.push(label);
        }
        let first = joins.first().copied();
        let into: Vec<u32> = succ
            .iter()
            .copied()
            .filter(|s| self.inline(x, *s))
            .collect();
        let sw = matches!(term, Term::Switch(..));
        let mut next = None;
        if !sw && first.is_none() && into.len() < 2 {
            let (a, b) = (std::mem::take(&mut args[0]), std::mem::take(&mut args[1]));
            if into.is_empty() {
                self.fork(c, (succ[0], a), (succ[1], b), None)?;
            } else {
                let index = (into[0] == succ[1]) as usize;
                let (mine, other) = if index == 0 { (a, b) } else { (b, a) };
                let id = self.spirv.new_id();
                let o = self.jump(succ[1 - index], other)?;
                if index == 0 {
                    self.spirv.act(250, &[c, id, o]);
                } else {
                    self.spirv.act(250, &[c, o, id]);
                }
                let edge = Edge {
                    from: self.cur,
                    to: succ[index],
                    args: mine,
                };
                self.enter(id, succ[index], vec![edge])?;
                next = Some(succ[index]);
            }
            return Ok(next);
        }
        let label = self.label(
            if sw { What::Switch } else { What::If },
            first.unwrap_or(NONE),
        );
        let m = self.labels[label].id;
        self.stack.push(label);
        let from = self.cur;
        if sw {
            let Term::Switch(_, d, list) = &term else {
                unreachable!()
            };
            let ids: Vec<u32> = succ.iter().map(|_| self.spirv.new_id()).collect();
            let id_of = |t: u32| ids[succ.iter().position(|s| *s == t).unwrap()];
            let sel = term.used().unwrap();
            let wide = self.bits(self.value_type(sel)) > 32;
            let mut w = vec![c, id_of(*d)];
            for (k, t) in list {
                w.push(*k as u32);
                if wide {
                    w.push((*k >> 32) as u32);
                }
                w.push(id_of(*t));
            }
            self.spirv.act(247, &[m, 0]);
            self.spirv.act(251, &w);
            for (index, s) in succ.iter().enumerate() {
                let a = std::mem::take(&mut args[index]);
                if self.inline(x, *s) {
                    self.enter(
                        ids[index],
                        *s,
                        vec![Edge {
                            from,
                            to: *s,
                            args: a,
                        }],
                    )?;
                    self.run(*s)?;
                } else {
                    self.open(ids[index]);
                    let i = self.jump(*s, a)?;
                    self.spirv.act(249, &[i]);
                }
            }
        } else if into.is_empty() {
            let (a, b) = (std::mem::take(&mut args[0]), std::mem::take(&mut args[1]));
            self.fork(c, (succ[0], a), (succ[1], b), Some(m))?;
        } else {
            let mut ids = [0; 2];
            for index in 0..2 {
                ids[index] = if self.inline(x, succ[index]) {
                    self.spirv.new_id()
                } else {
                    let a = std::mem::take(&mut args[index]);
                    self.jump(succ[index], a)?
                };
            }
            self.spirv.act(247, &[m, 0]);
            self.spirv.act(250, &[c, ids[0], ids[1]]);
            for index in 0..2 {
                if self.inline(x, succ[index]) {
                    let a = std::mem::take(&mut args[index]);
                    self.enter(
                        ids[index],
                        succ[index],
                        vec![Edge {
                            from,
                            to: succ[index],
                            args: a,
                        }],
                    )?;
                    self.run(succ[index])?;
                }
            }
        }
        self.stack.pop();
        next = self.land(label, first)?;
        for (y, l) in joins.iter().skip(1).zip(around.into_iter().rev()) {
            if let Some(n) = next {
                self.run(n)?;
            }
            self.stack.pop();
            next = self.land(l, Some(*y))?;
        }
        Ok(next)
    }
}

fn part_align(a: u32, o: u64) -> u32 {
    if o == 0 || a == 0 {
        a
    } else {
        a.min(1 << o.trailing_zeros().min(16))
    }
}

pub fn half(h: u16) -> f32 {
    let s = (h as u32 >> 15) << 31;
    let (e, m) = (h as u32 >> 10 & 31, h as u32 & 1023);
    f32::from_bits(match e {
        0 => {
            return f32::from_bits(s)
                + if s != 0 { -1.0 } else { 1.0 } * m as f32 * (1.0 / 16777216.0)
        }
        31 => s | 0x7f80_0000 | m << 13,
        _ => s | (e + 112) << 23 | m << 13,
    })
}

pub fn to_half(f: f64) -> u16 {
    let b = f.to_bits();
    let s = (b >> 48 & 0x8000) as u16;
    let a = f.abs();
    if a.is_nan() {
        return s | 0x7e00;
    }
    if a >= 65520.0 {
        return s | 0x7c00;
    }
    if a < 2f64.powi(-14) {
        return s | (a * 2f64.powi(24)).round_ties_even() as u16;
    }
    let e = (b >> 52 & 2047) as i32 - 1023;
    let m = (a / 2f64.powi(e) * 1024.0).round_ties_even() as u32;
    s | ((((e + 15) as u32) << 10) + (m - 1024)) as u16
}

#[test]
fn halves() {
    for h in 0..=0xffffu16 {
        let f = half(h);
        if f.is_nan() {
            assert!(half(to_half(f as f64)).is_nan());
        } else {
            assert_eq!(to_half(f as f64), h);
        }
    }
    for (f, h) in [
        (1e9, 0x7c00),
        (-65520.0, 0xfc00),
        (65519.9, 0x7bff),
        (0.333_333_34, 0x3555),
        (4095.0 / 4096.0, 0x3c00),
        (1.0 + 1.0 / 2048.0, 0x3c00),
        (1.0 + 1.0 / 2048.0 + 1e-12, 0x3c01),
        (1e-9, 0),
    ] {
        assert_eq!(to_half(f), h, "{f}");
    }
}
