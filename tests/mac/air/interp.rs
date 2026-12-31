use std::collections::HashMap;

use crate::air::bits::Reader;
use crate::air::ir::*;
use crate::air::Kind;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sp {
    Buf(usize),
    Priv(usize),
    Shared(usize),
    Table(usize),
    Tex(usize),
    Smp,
    Nil,
}

#[derive(Clone, Debug)]
pub enum X {
    V([u64; 4]),
    P(Sp, i64),
    A(Vec<X>),
    None,
}

#[derive(Clone, Debug)]
pub enum Src {
    Buf(u32, bool),
    Tex(TexInfo),
    Smp,
    In(u32, Kind, u32),
    Sys(String),
}

#[derive(Clone, Copy, Debug)]
pub struct TexInfo {
    pub index: u32,
    pub dim: u8,
    pub array: bool,
    pub ms: bool,
    pub kind: Kind,
    pub size: [i32; 3],
    pub layers: i32,
}

pub struct World {
    pub mem: Vec<Vec<u8>>,
    pub known: Vec<Vec<bool>>,
    pub writer: HashMap<(usize, usize), (usize, u32, bool)>,
    pub texels: HashMap<(usize, i32), [u32; 4]>,
    pub mixed: HashMap<(usize, i32), bool>,
    seed: u64,
    some: u64,
    pub limit: Vec<usize>,
    pub wild: bool,
    pub steps: u64,
    shared: HashMap<usize, Vec<u8>>,
}

pub struct Prog {
    pub m: Module,
    pub b: Body,
    pub src: Vec<Src>,
    pub outs: Vec<String>,
    first: Vec<X>,
    floats: std::collections::HashSet<u32>,
    tables: HashMap<usize, Vec<u8>>,
}

pub struct Lane {
    vals: Vec<X>,
    block: usize,
    prev: usize,
    pc: usize,
    privs: Vec<Vec<u8>>,
    pub dead: bool,
    pub ret: Option<X>,
    n: usize,
    pub odd: bool,
    pub noise: u64,
    pub dir: u32,
}

pub const SIZE: usize = 65536;

pub fn rnd(s: &mut u64) -> u32 {
    *s = s
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    ((*s ^ (*s >> 22)) >> 24) as u32
}

pub fn texel(t: usize, kind: Kind, i: i32) -> [u32; 4] {
    let mut s = (t as u64) << 32 ^ i as u64 ^ 0x5bd1e995;
    rnd(&mut s);
    std::array::from_fn(|_| {
        let r = rnd(&mut s);
        if kind == Kind::Float {
            ((r % 1000) as f32 / 1000.0).to_bits()
        } else {
            r % 4
        }
    })
}

fn f(x: u64) -> f32 {
    let v = f32::from_bits(x as u32);
    if v.is_subnormal() {
        0.0
    } else {
        v
    }
}

fn b(x: f32) -> u64 {
    x.to_bits() as u64
}

impl World {
    pub fn new(n: usize, seed: u64) -> World {
        World {
            mem: vec![vec![0; SIZE]; n],
            known: vec![vec![false; SIZE / 4]; n],
            writer: HashMap::new(),
            texels: HashMap::new(),
            mixed: HashMap::new(),
            seed,
            some: seed,
            limit: vec![SIZE; n],
            wild: false,
            steps: 0,
            shared: HashMap::new(),
        }
    }

    fn touch(&mut self, k: usize, o: i64, float: bool) -> usize {
        if o < 0 || o as usize + 4 > self.limit[k] {
            self.wild = true;
            return 0;
        }
        let w = o as usize / 4;
        if !self.known[k][w] {
            self.known[k][w] = true;
            let r = rnd(&mut self.seed);
            let v = if float {
                ((r % 4000) as f32 / 2000.0 + 0.01).to_bits()
            } else if self.some > 2 {
                16 * (r % 3 + 1)
            } else if self.some == 2 {
                r % 3 + 1
            } else {
                r % 4
            };
            self.mem[k][w * 4..w * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        o as usize
    }
}

impl Prog {
    pub fn new(mut r: Reader, name: &str) -> R<Prog> {
        let k =
            r.m.funs
                .iter()
                .position(|f| f.name == name)
                .ok_or("no function")?;
        let mut b = r.body(k)?;

        b.vals.iter().for_each(|_| {});
        let m = r.m;
        if b.blocks.iter().flat_map(|x| &x.code).any(|v| matches!(&b.vals[*v as usize].v, V::Call(f, ..) if matches!(b.vals[*f as usize].v, V::Func(g) if !m.funs[g as usize].proto))) { return Err("calls inside".into()); }
        let e = m
            .named
            .iter()
            .find(|n| matches!(n.0.as_str(), "air.vertex" | "air.fragment" | "air.kernel"))
            .ok_or("no entry")?
            .1[0];
        let l = m.node(e).to_vec();
        let txt = |n: &[u32]| -> Vec<String> {
            n.iter()
                .map(|x| {
                    m.text(*x)
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| m.number(*x).map_or("-".into(), |v| v.to_string()))
                })
                .collect()
        };
        let kind = |s: &str| {
            if s.starts_with("int") {
                Kind::Int
            } else if s.starts_with("uint") {
                Kind::Uint
            } else {
                Kind::Float
            }
        };
        let mut src = vec![];
        for x in m.node(l[2]) {
            let t = txt(m.node(*x));
            let at = |s: &str| t.iter().position(|x| x == s).map(|i| t[i + 1].clone());
            let num = |s: &str| at(s).and_then(|x| x.parse::<u32>().ok()).unwrap_or(0);
            let ty = at("air.arg_type_name").unwrap_or_default();
            src.push(match t[1].as_str() {
                "air.buffer" => Src::Buf(
                    num("air.location_index"),
                    t.iter().any(|x| x == "air.read_write"),
                ),
                "air.sampler" => Src::Smp,
                "air.texture" => {
                    let (h, r) = ty.split_once('<').unwrap();
                    let dim = if h.contains("cube") {
                        3
                    } else if h.contains("3d") {
                        2
                    } else if h.contains("1d") {
                        0
                    } else {
                        1
                    };
                    let array = h.contains("array");
                    Src::Tex(TexInfo {
                        index: num("air.location_index"),
                        dim,
                        array,
                        ms: h.contains("_ms"),
                        kind: kind(r),
                        size: match dim {
                            0 => [8, 1, 1],
                            1 => [8, 8, 1],
                            2 => [4, 4, 4],
                            _ => [4, 4, 1],
                        },
                        layers: if dim == 3 {
                            6
                        } else if array {
                            4
                        } else {
                            1
                        },
                    })
                }
                "air.vertex_input" => Src::In(num("air.location_index"), kind(&ty), 0),
                "air.fragment_input" => Src::In(
                    t[2].trim_start_matches("user(locn")
                        .trim_end_matches(')')
                        .parse()
                        .map_err(|_| "varying name")?,
                    kind(&ty),
                    0,
                ),
                s => Src::Sys(s[4..].into()),
            });
        }
        let outs = m
            .node(l[1])
            .iter()
            .map(|x| {
                let t = txt(m.node(*x));
                let k = t
                    .iter()
                    .position(|x| x == "air.arg_type_name")
                    .map_or("", |i| &t[i + 1]);
                format!("{} {} {k}", t[0], t[1])
            })
            .collect();
        for (i, s) in src.iter_mut().enumerate() {
            if let Src::In(_, _, n) = s {
                *n = m.shape(b.vals[b.args as usize + i].ty).1;
            }
        }
        let mut p = Prog {
            m,
            b,
            src,
            outs,
            first: vec![],
            floats: Default::default(),
            tables: HashMap::new(),
        };
        p.first = vec![X::None; p.b.vals.len()];
        let as_float: Vec<u32> =
            p.b.vals
                .iter()
                .filter_map(|v| match v.v {
                    V::Cast(Cast::Bit, x, _) if *p.m.t(p.m.shape(v.ty).0) == Ty::Float => Some(x),
                    _ => None,
                })
                .collect();
        p.floats.extend(as_float);
        for i in 0..p.b.vals.len() {
            if let Some(x) = p.constant(i) {
                p.first[i] = x;
            }
        }
        for (i, g) in p.m.globals.iter().enumerate() {
            if g.space == 2 && g.init != NONE {
                let mut o = vec![0u8; p.m.layout(g.ty).0 as usize + 8];
                let x = p.constant(g.init as usize).ok_or("table")?;
                p.put(&mut o, 0, g.ty, &x);
                p.tables.insert(i, o);
            }
        }
        Ok(p)
    }

    fn zero(&self, t: u32) -> X {
        match self.m.t(t) {
            Ty::Array(n, e) => X::A(vec![self.zero(*e); *n as usize]),
            Ty::Struct { fields, .. } => X::A(fields.iter().map(|f| self.zero(*f)).collect()),
            Ty::Ptr { .. } => X::P(Sp::Nil, 0),
            _ => X::V([0; 4]),
        }
    }

    fn constant(&self, i: usize) -> Option<X> {
        let v = &self.b.vals[i];
        Some(match &v.v {
            V::Undef | V::Null => self.zero(v.ty),
            V::Int(n) | V::Bits(n) => X::V([*n, 0, 0, 0]),
            V::Global(g) => X::P(
                if self.m.globals[*g as usize].space == 3 {
                    Sp::Shared(*g as usize)
                } else {
                    Sp::Table(*g as usize)
                },
                0,
            ),
            V::Data(d) => {
                if let Ty::Vec(..) = self.m.t(v.ty) {
                    let mut x = [0; 4];
                    for (a, b) in x.iter_mut().zip(d) {
                        *a = *b;
                    }
                    X::V(x)
                } else {
                    X::A(d.iter().map(|n| X::V([*n, 0, 0, 0])).collect())
                }
            }
            V::Agg(l) => {
                let c: Vec<X> = l
                    .iter()
                    .map(|x| self.constant(*x as usize))
                    .collect::<Option<_>>()?;
                if let Ty::Vec(..) = self.m.t(v.ty) {
                    let mut x = [0; 4];
                    for (a, b) in x.iter_mut().zip(&c) {
                        if let X::V(b) = b {
                            *a = b[0];
                        }
                    }
                    X::V(x)
                } else {
                    X::A(c)
                }
            }
            _ => return None,
        })
    }

    fn put(&self, o: &mut [u8], at: usize, t: u32, x: &X) {
        match (self.m.t(t), x) {
            (Ty::Array(_, e), X::A(l)) => {
                let s = self.m.layout(*e).0 as usize;
                for (i, x) in l.iter().enumerate() {
                    self.put(o, at + i * s, *e, x);
                }
            }
            (Ty::Struct { .. }, X::A(l)) => {
                for (i, x) in l.iter().enumerate() {
                    let (q, f) = self.m.field(t, i).unwrap();
                    self.put(o, at + q as usize, f, x);
                }
            }
            (_, X::V(v)) => {
                let (e, n) = self.m.shape(t);
                let w = self.m.layout(e).0 as usize;
                for i in 0..n as usize {
                    o[at + i * w..at + i * w + w].copy_from_slice(&v[i].to_le_bytes()[..w]);
                }
            }
            _ => {}
        }
    }

    fn get(&self, o: &[u8], at: usize, t: u32) -> X {
        match self.m.t(t) {
            Ty::Array(n, e) => {
                let s = self.m.layout(*e).0 as usize;
                X::A(
                    (0..*n as usize)
                        .map(|i| self.get(o, at + i * s, *e))
                        .collect(),
                )
            }
            Ty::Struct { fields, .. } => X::A(
                (0..fields.len())
                    .map(|i| {
                        let (q, f) = self.m.field(t, i).unwrap();
                        self.get(o, at + q as usize, f)
                    })
                    .collect(),
            ),
            _ => {
                let (e, n) = self.m.shape(t);
                let w = self.m.layout(e).0 as usize;
                let mut v = [0; 4];
                for i in 0..n as usize {
                    let mut q = [0; 8];
                    q[..w].copy_from_slice(&o[at + i * w..at + i * w + w]);
                    v[i] = u64::from_le_bytes(q);
                }
                X::V(v)
            }
        }
    }

    fn words(&self, t: u32, at: i64, out: &mut Vec<(i64, bool)>) {
        match self.m.t(t) {
            Ty::Array(n, e) => {
                let s = self.m.layout(*e).0 as i64;
                for i in 0..*n as i64 {
                    self.words(*e, at + i * s, out);
                }
            }
            Ty::Struct { fields, .. } => {
                for i in 0..fields.len() {
                    let (q, f) = self.m.field(t, i).unwrap();
                    self.words(f, at + q as i64, out);
                }
            }
            _ => {
                let (e, n) = self.m.shape(t);
                let w = self.m.layout(e).0 as i64;
                for i in 0..n as i64 * w / 4.max(1) {
                    out.push((at + i * 4, !matches!(self.m.t(e), Ty::Int(_))));
                }
                if w < 4 {
                    out.push((at, false));
                }
            }
        }
    }

    fn load(&self, l: &Lane, w: &mut World, p: &X, t: u32, fl: bool) -> R<X> {
        let X::P(s, o) = p else {
            return Err("load".into());
        };
        let n = self.m.layout(t).0 as usize;
        Ok(match s {
            Sp::Buf(k) => {
                let mut q = vec![];
                self.words(t, *o, &mut q);
                for (a, f) in q {
                    w.touch(*k, a, f || fl);
                    if let Some(x) = w.writer.get_mut(&(*k, a as usize / 4)) {
                        if x.0 != l.n {
                            x.2 = true;
                        }
                    }
                }
                if *o < 0 || *o as usize + n > SIZE {
                    self.zero(t)
                } else {
                    self.get(&w.mem[*k], *o as usize, t)
                }
            }
            Sp::Priv(k) if *o >= 0 && *o as usize + n <= l.privs[*k].len() => {
                self.get(&l.privs[*k], *o as usize, t)
            }
            Sp::Table(k) if *o >= 0 && *o as usize + n <= self.tables[k].len() => {
                self.get(&self.tables[k], *o as usize, t)
            }
            Sp::Shared(k)
                if *o >= 0
                    && *o as usize + n <= self.m.layout(self.m.globals[*k].ty).0 as usize =>
            {
                let sz = self.m.layout(self.m.globals[*k].ty).0 as usize;
                let q = w.shared.entry(*k).or_insert_with(|| vec![0; sz]);
                self.get(q, *o as usize, t)
            }
            _ => {
                w.wild = true;
                self.zero(t)
            }
        })
    }

    fn store(&self, l: &mut Lane, w: &mut World, p: &X, t: u32, x: &X) -> R<()> {
        let X::P(s, o) = p else {
            return Err("store".into());
        };
        let n = self.m.layout(t).0 as usize;
        match s {
            Sp::Buf(k) => {
                if l.dead {
                    return Ok(());
                }
                if *o < 0 || *o as usize + n > SIZE {
                    w.wild = true;
                    return Ok(());
                }
                let mut q = vec![];
                self.words(t, *o, &mut q);
                self.put(&mut w.mem[*k], *o as usize, t, x);
                for (a, _) in q {
                    let i = a as usize / 4;
                    w.known[*k][i] = true;
                    let v = u32::from_le_bytes(w.mem[*k][i * 4..i * 4 + 4].try_into().unwrap());
                    let e = w.writer.entry((*k, i)).or_insert((l.n, v, false));
                    if e.0 != l.n && e.1 != v {
                        e.2 = true;
                    }
                    *e = (l.n, v, e.2);
                }
            }
            Sp::Priv(k) if *o >= 0 && *o as usize + n <= l.privs[*k].len() => {
                self.put(&mut l.privs[*k], *o as usize, t, x)
            }
            Sp::Shared(k)
                if *o >= 0
                    && *o as usize + n <= self.m.layout(self.m.globals[*k].ty).0 as usize =>
            {
                let sz = self.m.layout(self.m.globals[*k].ty).0 as usize;
                let mut q = w.shared.remove(k).unwrap_or_else(|| vec![0; sz]);
                self.put(&mut q, *o as usize, t, x);
                w.shared.insert(*k, q);
            }
            _ => w.wild = true,
        }
        Ok(())
    }

    pub fn lane(&self, n: usize, args: Vec<X>) -> Lane {
        let mut vals = self.first.clone();
        for (i, a) in args.into_iter().enumerate() {
            vals[self.b.args as usize + i] = a;
        }
        Lane {
            vals,
            block: 0,
            prev: 0,
            pc: 0,
            privs: vec![],
            dead: false,
            ret: None,
            n,
            odd: false,
            noise: 0,
            dir: 0,
        }
    }

    fn val(&self, l: &Lane, w: &mut World, v: u32) -> R<X> {
        match &l.vals[v as usize] {
            X::None => {
                if matches!(self.b.vals[v as usize].v, V::Cast(..) | V::Gep(..)) {
                    let mut q = Lane {
                        vals: vec![],
                        block: 0,
                        prev: 0,
                        pc: 0,
                        privs: vec![],
                        dead: false,
                        ret: None,
                        n: 0,
                        odd: false,
                        noise: 0,
                        dir: 0,
                    };
                    std::mem::swap(&mut q.vals, &mut l.vals.clone());
                    q.vals = l.vals.clone();
                    return self.step(&mut q, w, v);
                }
                Err(format!("value {v} is not there"))
            }
            x => Ok(x.clone()),
        }
    }

    pub fn run(&self, l: &mut Lane, w: &mut World) -> R<bool> {
        let mut left = 400_000;
        loop {
            let k = &self.b.blocks[l.block];
            if l.pc == 0 {
                let mut new = vec![];
                for v in self.b.phis(l.block as u32) {
                    let V::Phi(p) = &self.b.vals[v as usize].v else {
                        continue;
                    };
                    let a = p.iter().find(|x| x.1 as usize == l.prev).ok_or("phi")?.0;
                    new.push((v, self.val(l, w, a)?));
                }
                l.pc = new.len();
                for (v, x) in new {
                    l.vals[v as usize] = x;
                }
            }
            while l.pc < k.code.len() {
                let v = k.code[l.pc];
                l.pc += 1;
                w.steps += 1;
                left -= 1;
                if left == 0 {
                    return Err("runs too long".into());
                }
                if let V::Call(g, ..) = &self.b.vals[v as usize].v {
                    if self.name(*g).contains("barrier") {
                        return Ok(true);
                    }
                }
                let mut x = self.step(l, w, v)?;
                let (e, n) = self.m.shape(self.b.vals[v as usize].ty);

                if let (X::V(x), true, V::Bin(..) | V::Call(..)) = (
                    &mut x,
                    *self.m.t(e) == Ty::Float,
                    &self.b.vals[v as usize].v,
                ) {
                    for q in x.iter_mut().take(n as usize) {
                        if !f(*q).is_finite() {
                            l.odd = true;
                        } else if l.noise != 0 {
                            let r = rnd(&mut l.noise) % 7;
                            *q = b(f(*q) * (1.0 + (r as f32 - 3.0) * 2.4e-7));
                        }
                    }
                }
                l.vals[v as usize] = x;
            }
            let c = |s: &Self, l: &Lane, w: &mut World, v: u32| -> R<u64> {
                if let X::V(x) = s.val(l, w, v)? {
                    Ok(x[0])
                } else {
                    Err("cond".into())
                }
            };
            let to = match &k.term {
                Term::Br(t) => *t,
                Term::If(q, x, y) => {
                    if c(self, l, w, *q)? & 1 != 0 {
                        *x
                    } else {
                        *y
                    }
                }
                Term::Switch(q, d, t) => {
                    let q = c(self, l, w, *q)?;
                    t.iter().find(|x| x.0 == q).map_or(*d, |x| x.1)
                }
                Term::Ret(r) => {
                    l.ret = Some(match r {
                        Some(r) => self.val(l, w, *r)?,
                        None => X::None,
                    });
                    return Ok(false);
                }
                Term::Unreachable => return Err("unreachable reached".into()),
            };
            l.prev = l.block;
            l.block = to as usize;
            l.pc = 0;
            left -= 1;
            if left <= 0 {
                return Err("runs too long".into());
            }
        }
    }

    fn name(&self, g: u32) -> &str {
        if let V::Func(f) = self.b.vals[g as usize].v {
            &self.m.funs[f as usize].name
        } else {
            ""
        }
    }

    fn step(&self, l: &mut Lane, w: &mut World, v: u32) -> R<X> {
        let t = self.b.vals[v as usize].ty;
        let (e, n) = self.m.shape(t);
        let n = n as usize;
        let bits = |t: u32| match self.m.t(self.m.shape(t).0) {
            Ty::Int(n) => *n,
            Ty::Half => 16,
            _ => 32,
        };
        let mask = |b: u32| if b >= 64 { !0u64 } else { (1 << b) - 1 };
        let sx = |x: u64, b: u32| ((x << (64 - b)) as i64) >> (64 - b);
        let ty = |v: u32| self.b.vals[v as usize].ty;

        macro_rules! g {
            ($v:expr) => {
                match self.val(l, w, $v)? {
                    X::V(x) => x,
                    _ => return Err("a plain value".into()),
                }
            };
        }
        let float = matches!(self.m.t(e), Ty::Float | Ty::Half);
        let hf = |x: u64, t: u32| if bits(t) == 16 { half(x as u16) } else { f(x) };
        let each = |f: &dyn Fn(usize) -> u64| {
            let mut r = [0; 4];
            for i in 0..n {
                r[i] = f(i);
            }
            X::V(r)
        };
        Ok(match &self.b.vals[v as usize].v {
            V::Bin(k, x, y, _) => {
                let (x, y) = (g!(*x), g!(*y));
                let q = bits(t);
                if float {
                    if q == 16 {
                        return Err("half".into());
                    }
                    each(&|i| {
                        let (x, y) = (f(x[i]), f(y[i]));
                        b(match k {
                            Bin::Add => x + y,
                            Bin::Sub => x - y,
                            Bin::Mul => x * y,
                            Bin::SDiv => x / y,
                            _ => x % y,
                        })
                    })
                } else {
                    if matches!(k, Bin::UDiv | Bin::SDiv | Bin::URem | Bin::SRem)
                        && (0..n).any(|i| y[i] == 0)
                    {
                        w.wild = true;
                        return Ok(X::V([0; 4]));
                    }
                    each(&|i| {
                        let (x, y) = (x[i], y[i]);
                        let s = y as u32 % q.max(1);
                        (match k {
                            Bin::Add => x.wrapping_add(y),
                            Bin::Sub => x.wrapping_sub(y),
                            Bin::Mul => x.wrapping_mul(y),
                            Bin::UDiv => x / y,
                            Bin::URem => x % y,
                            Bin::SDiv => sx(x, q).wrapping_div(sx(y, q)) as u64,
                            Bin::SRem => sx(x, q).wrapping_rem(sx(y, q)) as u64,
                            Bin::Shl => x << s,
                            Bin::LShr => x >> s,
                            Bin::AShr => (sx(x, q) >> s) as u64,
                            Bin::And => x & y,
                            Bin::Or => x | y,
                            Bin::Xor => x ^ y,
                        }) & mask(q)
                    })
                }
            }
            V::Neg(x, _) => {
                let x = g!(*x);
                each(&|i| b(-f(x[i])))
            }
            V::Freeze(x) => self.val(l, w, *x)?,
            V::Cast(k, x, _) => {
                if matches!(self.m.t(t), Ty::Ptr { .. }) {
                    return self.val(l, w, *x);
                }
                let ft = ty(*x);
                let x = g!(*x);
                let (p, q) = (bits(ft), bits(t));
                if *k == Cast::Bit && p != q {
                    let fb = self.m.shape(ft).1;
                    let mut all = 0u128;
                    for i in 0..fb as usize {
                        all |= (x[i] as u128 & mask(p) as u128) << (i as u32 * p);
                    }
                    return Ok(each(&|i| (all >> (i as u32 * q)) as u64 & mask(q)));
                }
                each(&|i| {
                    let y = x[i];
                    match k {
                        Cast::Trunc => y & mask(q),
                        Cast::ZExt | Cast::Bit => y,
                        Cast::SExt => sx(y, p) as u64 & mask(q),
                        Cast::FToU => hf(y, ft) as u32 as u64,
                        Cast::FToS => hf(y, ft) as i32 as u32 as u64,
                        Cast::UToF => b(y as f32),
                        Cast::SToF => b(sx(y, p) as f32),
                        _ => b(hf(y, ft)),
                    }
                })
            }
            V::Cmp(k, x, y, _) => {
                let q = bits(ty(*x));
                let (x, y) = (g!(*x), g!(*y));
                each(&|i| {
                    (if *k < 32 {
                        let (x, y) = (f(x[i]), f(y[i]));
                        let u = x.is_nan() || y.is_nan();
                        k & 8 != 0 && u
                            || k & 4 != 0 && x < y
                            || k & 2 != 0 && x > y
                            || k & 1 != 0 && x == y
                    } else {
                        let (x, y, p, r) = (x[i], y[i], sx(x[i], q), sx(y[i], q));
                        match k {
                            32 => x == y,
                            33 => x != y,
                            34 => x > y,
                            35 => x >= y,
                            36 => x < y,
                            37 => x <= y,
                            38 => p > r,
                            39 => p >= r,
                            40 => p < r,
                            _ => p <= r,
                        }
                    }) as u64
                })
            }
            V::Select(c, x, y) => {
                let cn = self.m.shape(ty(*c)).1;
                let c = g!(*c);
                if cn == 1 {
                    return self.val(l, w, if c[0] & 1 != 0 { *x } else { *y });
                }
                let (x, y) = (g!(*x), g!(*y));
                each(&|i| if c[i] & 1 != 0 { x[i] } else { y[i] })
            }
            V::Gep(e, x, idx) => {
                let X::P(s, mut o) = self.val(l, w, *x)? else {
                    return Err("gep".into());
                };
                let mut t = *e;
                for (k, i) in idx.iter().enumerate() {
                    let q = bits(ty(*i));
                    let c = sx(g!(*i)[0], q);
                    if k > 0 {
                        if let Ty::Struct { .. } = self.m.t(t) {
                            let (a, f) = self.m.field(t, c as usize)?;
                            o += a as i64;
                            t = f;
                            continue;
                        }
                        t = match self.m.t(t) {
                            Ty::Array(_, e) | Ty::Vec(_, e) => *e,
                            _ => return Err("gep".into()),
                        };
                    }
                    o = o.wrapping_add(c.wrapping_mul(self.m.layout(t).0 as i64));
                }
                X::P(s, o)
            }
            V::Extract(x, i) => {
                let (x, i) = (g!(*x), g!(*i));
                X::V([x[i[0] as usize & 3], 0, 0, 0])
            }
            V::Insert(x, e, i) => {
                let (mut x, e, i) = (g!(*x), g!(*e), g!(*i));
                x[i[0] as usize & 3] = e[0];
                X::V(x)
            }
            V::Shuffle(x, y, m) => {
                let c = self.m.shape(ty(*x)).1;
                let (x, y) = (g!(*x), g!(*y));
                each(&|i| {
                    if m[i] == NONE {
                        0
                    } else if m[i] < c {
                        x[m[i] as usize]
                    } else {
                        y[(m[i] - c) as usize]
                    }
                })
            }
            V::ExtractVal(x, p) => {
                let mut x = self.val(l, w, *x)?;
                for i in p {
                    let X::A(mut q) = x else {
                        return Err("member".into());
                    };
                    x = q.swap_remove(*i as usize);
                }
                x
            }
            V::InsertVal(x, e, p) => {
                let mut x = self.val(l, w, *x)?;
                let e = self.val(l, w, *e)?;
                {
                    let mut q = &mut x;
                    for i in p {
                        let X::A(a) = q else {
                            return Err("member".into());
                        };
                        q = &mut a[*i as usize];
                    }
                    *q = e;
                }
                x
            }
            V::Alloca(t, _) => {
                l.privs.push(vec![0; self.m.layout(*t).0 as usize]);
                X::P(Sp::Priv(l.privs.len() - 1), 0)
            }
            V::Load(p, _) => {
                let p = self.val(l, w, *p)?;
                self.load(l, w, &p, t, self.floats.contains(&v))?
            }
            V::Store(p, x, _) => {
                let (p, y) = (self.val(l, w, *p)?, self.val(l, w, *x)?);
                self.store(l, w, &p, ty(*x), &y)?;
                X::None
            }
            V::Call(g, a, _) => {
                let name = self.name(*g).to_string();
                self.call(l, w, &name, a, t)?
            }
            x => return Err(format!("{x:?}")),
        })
    }

    fn call(&self, l: &mut Lane, w: &mut World, name: &str, a: &[u32], t: u32) -> R<X> {
        let n = self.m.shape(t).1 as usize;
        let mut x = vec![];
        for v in a {
            x.push(self.val(l, w, *v)?);
        }
        let g = |i: usize| if let X::V(v) = &x[i] { *v } else { [0; 4] };
        let s = name.trim_start_matches("air.").trim_start_matches("fast_");
        let p: Vec<&str> = s.split('.').collect();
        let each = |h: &dyn Fn(usize) -> u64| {
            let mut r = [0; 4];
            for i in 0..n {
                r[i] = h(i);
            }
            Ok(X::V(r))
        };
        let f1 = |h: &dyn Fn(f32) -> f32| each(&|i| b(h(f(g(0)[i]))));
        let f2 = |h: &dyn Fn(f32, f32) -> f32| each(&|i| b(h(f(g(0)[i]), f(g(1)[i]))));
        let f3 =
            |h: &dyn Fn(f32, f32, f32) -> f32| each(&|i| b(h(f(g(0)[i]), f(g(1)[i]), f(g(2)[i]))));
        let cnt = |i: usize| self.m.shape(self.b.vals[a[i] as usize].ty).1 as usize;
        let i32s = |h: &dyn Fn(i32) -> i32| each(&|i| h(g(0)[i] as i32) as u32 as u64);
        let clamp = |x: f32, a: f32, b: f32| x.max(a).min(b);
        if name.starts_with("llvm.memset") {
            let X::P(Sp::Priv(k), o) = x[0] else {
                return Err("memset".into());
            };
            let c = g(2)[0] as usize;
            l.privs[k][o as usize..o as usize + c].fill(0);
            return Ok(X::None);
        }
        if name.starts_with("llvm.memcpy") {
            let c = g(2)[0] as i64 / 4;
            let mut u = NONE;
            for (i, t) in self.m.types.iter().enumerate() {
                if *t == Ty::Int(32) {
                    u = i as u32;
                }
            }
            for i in 0..c {
                let q = |x: &X| {
                    if let X::P(s, o) = x {
                        X::P(*s, o + i * 4)
                    } else {
                        X::None
                    }
                };
                let y = self.load(l, w, &q(&x[1]), u, false)?;
                self.store(l, w, &q(&x[0]), u, &y)?;
            }
            return Ok(X::None);
        }
        if let Some((op, r)) = [
            "sample_",
            "gather_",
            "read_",
            "write_",
            "get_width_",
            "get_height_",
        ]
        .iter()
        .find_map(|k| p[0].strip_prefix(k).map(|r| (*k, r)))
        {
            let X::P(Sp::Tex(k), _) = x[0] else {
                return Err("texture".into());
            };
            let Src::Tex(ti) = self.src[k] else {
                return Err("texture".into());
            };
            let sz = ti.size;
            let _ = r;
            if op == "get_width_" {
                return each(&|_| sz[0] as u64);
            }
            if op == "get_height_" {
                return each(&|_| sz[1] as u64);
            }
            let at = |x: i32, y: i32, z: i32, layer: i32| {
                (layer.clamp(0, 9) * sz[2] + z.clamp(0, 9)) * sz[0] * sz[1]
                    + y.clamp(0, 99) * sz[0]
                    + x.clamp(0, 99)
            };
            let fetch = |i: i32| -> X {
                let c = if ti.ms {
                    texel(k, ti.kind, 0)
                } else {
                    texel(k, ti.kind, i)
                };
                X::V(c.map(|x| x as u64))
            };
            if op == "read_" || op == "write_" {
                let c = g(1).map(|x| x as u32 as i32);
                let d = if ti.dim == 2 {
                    3
                } else if ti.dim == 0 {
                    1
                } else {
                    2
                };
                let ly = if ti.array { g(2)[0] as i32 } else { 0 };
                let lod = if ti.ms {
                    0
                } else {
                    g(2 + ti.array as usize + (op == "write_") as usize)[0] as i32
                };
                let out = (0..d).any(|i| c[i] < 0 || c[i] >= sz[i])
                    || ly < 0
                    || ly >= ti.layers
                    || lod != 0;
                let i = at(
                    c[0],
                    if d > 1 { c[1] } else { 0 },
                    if d > 2 { c[2] } else { 0 },
                    ly,
                );
                if op == "read_" {
                    return Ok(if out { X::V([0; 4]) } else { fetch(i) });
                }
                if !out && !l.dead {
                    let v = g(2 + ti.array as usize).map(|x| x as u32);
                    if let Some(o) = w.texels.insert((k, i), v) {
                        if o != v {
                            w.mixed.insert((k, i), true);
                        }
                    }
                }
                return Ok(X::None);
            }
            let mut c = g(2).map(f);
            if l.dir != 0 {
                let e = |k: u32| {
                    if l.dir >> k & 1 != 0 {
                        0.006f32
                    } else {
                        -0.006
                    }
                };
                if ti.dim == 3 {
                    let m = c[0].abs().max(c[1].abs()).max(c[2].abs());
                    for k in 0..3 {
                        if c[k].abs() < m {
                            c[k] += e(k as u32) * m / 2.0;
                        }
                    }
                } else {
                    for k in 0..3 {
                        c[k] += e(k as u32) / sz[k] as f32;
                    }
                }
            }
            let wrap = |u: f32, n: i32| {
                ((u - u.floor()) * n as f32)
                    .floor()
                    .clamp(0.0, n as f32 - 1.0) as i32
            };
            if ti.dim == 3 {
                let m = c.map(f32::abs);
                let (face, sc, tc, ma) = if m[2] >= m[0] && m[2] >= m[1] {
                    if c[2] >= 0.0 {
                        (4, c[0], -c[1], m[2])
                    } else {
                        (5, -c[0], -c[1], m[2])
                    }
                } else if m[1] >= m[0] {
                    if c[1] >= 0.0 {
                        (2, c[0], c[2], m[1])
                    } else {
                        (3, c[0], -c[2], m[1])
                    }
                } else if c[0] >= 0.0 {
                    (0, -c[2], -c[1], m[0])
                } else {
                    (1, c[2], -c[1], m[0])
                };
                let q = |s: f32| (((s / ma + 1.0) * 0.5 * 4.0).floor()).clamp(0.0, 3.0) as i32;
                return Ok(fetch(at(q(sc), q(tc), 0, face)));
            }
            let ly = if ti.array {
                (g(3)[0] as u32 as f32).min(ti.layers as f32 - 1.0) as i32
            } else {
                0
            };
            if op == "gather_" {
                let comp = g(x.len() - 1)[0] as usize;
                let q = |u: f32, n: i32, d: i32| {
                    (((u.clamp(-1e6, 1e6) * n as f32 - 0.5).floor() as i32).wrapping_add(d))
                        .rem_euclid(n)
                };
                return each(&|i| {
                    let (dx, dy) = [(0, 1), (1, 1), (1, 0), (0, 0)][i];
                    if let X::V(v) = fetch(at(q(c[0], sz[0], dx), q(c[1], sz[1], dy), 0, ly)) {
                        v[comp]
                    } else {
                        0
                    }
                });
            }
            return Ok(fetch(at(
                wrap(c[0], sz[0]),
                if ti.dim > 0 { wrap(c[1], sz[1]) } else { 0 },
                if ti.dim == 2 { wrap(c[2], sz[2]) } else { 0 },
                ly,
            )));
        }
        match p[0] {
            "dot" => {
                let mut r = 0f32;
                for i in 0..cnt(0) {
                    r += f(g(0)[i]) * f(g(1)[i]);
                }
                each(&|_| b(r))
            }
            "fmax" => f2(&f32::max),
            "fmin" => f2(&f32::min),
            "clamp" => match p[1] {
                "s" => each(&|i| {
                    (g(0)[i] as i32).max(g(1)[i] as i32).min(g(2)[i] as i32) as u32 as u64
                }),
                "u" => each(&|i| g(0)[i].max(g(1)[i]).min(g(2)[i])),
                _ => f3(&clamp),
            },
            "mix" => f3(&|a, b, t| a + (b - a) * t),
            "fma" => f3(&|a, b, c| a * b + c),
            "rsqrt" => f1(&|x| 1.0 / x.sqrt()),
            "sqrt" => f1(&f32::sqrt),
            "fabs" => f1(&f32::abs),
            "exp2" => f1(&f32::exp2),
            "exp" => f1(&f32::exp),
            "log2" => f1(&f32::log2),
            "log" => f1(&f32::ln),
            "floor" => f1(&f32::floor),
            "ceil" => f1(&f32::ceil),
            "trunc" => f1(&f32::trunc),
            "fract" => f1(&|x| x - x.floor()),
            "round" => f1(&f32::round),
            "rint" => f1(&|x| x.round_ties_even()),
            "sin" => f1(&f32::sin),
            "cos" => f1(&f32::cos),
            "atan" => f1(&f32::atan),
            "atan2" => f2(&f32::atan2),
            "pow" => f2(&|x, y| (y * x.log2()).exp2()),
            "sign" => f1(&|x| {
                if x > 0.0 {
                    1.0
                } else if x < 0.0 {
                    -1.0
                } else {
                    0.0
                }
            }),
            "fwidth" | "dfdx" | "dfdy" => Ok(X::V([0; 4])),
            "any" => each(&|_| (0..cnt(0)).any(|i| g(0)[i] & 1 != 0) as u64),
            "all" => each(&|_| (0..cnt(0)).all(|i| g(0)[i] & 1 != 0) as u64),
            "abs" => i32s(&i32::wrapping_abs),
            "max" => {
                if p[1] == "s" {
                    each(&|i| (g(0)[i] as i32).max(g(1)[i] as i32) as u32 as u64)
                } else {
                    each(&|i| g(0)[i].max(g(1)[i]))
                }
            }
            "min" => {
                if p[1] == "s" {
                    each(&|i| (g(0)[i] as i32).min(g(1)[i] as i32) as u32 as u64)
                } else {
                    each(&|i| g(0)[i].min(g(1)[i]))
                }
            }
            "clz" => each(&|i| (g(0)[i] as u32).leading_zeros() as u64),
            "ctz" => each(&|i| (g(0)[i] as u32).trailing_zeros() as u64),
            "popcount" => each(&|i| (g(0)[i] as u32).count_ones() as u64),
            "discard_fragment" => {
                l.dead = true;
                Ok(X::None)
            }
            "convert" => {
                let q = matches!(p[4], "f16");
                each(&|i| {
                    let y = g(0)[i];
                    match (p[1], p[3]) {
                        ("f", "f") => {
                            if q {
                                b(half(y as u16))
                            } else {
                                y
                            }
                        }
                        ("f", "u") => b(y as f32),
                        ("f", _) => b(y as i32 as f32),
                        ("u", "f") => f(y) as u32 as u64,
                        (_, "f") => f(y) as i32 as u32 as u64,
                        _ => y,
                    }
                })
            }
            "atomic" => {
                let mut u = NONE;
                for (i, t) in self.m.types.iter().enumerate() {
                    if *t == Ty::Int(32) {
                        u = i as u32;
                    }
                }
                let X::V(o) = self.load(l, w, &x[0], u, false)? else {
                    return Err("atomic".into());
                };
                if p[2] != "add" {
                    return Err("atomic".into());
                }
                self.store(
                    l,
                    w,
                    &x[0],
                    u,
                    &X::V([(o[0] + g(1)[0]) & 0xffff_ffff, 0, 0, 0]),
                )?;
                Ok(X::V(o))
            }
            _ => Err(format!("{name} on the CPU")),
        }
    }
}

fn half(h: u16) -> f32 {
    let (s, e, m) = (h >> 15, h >> 10 & 31, (h & 1023) as f32);
    let v = match e {
        0 => m / 16777216.0,
        31 => {
            if m == 0.0 {
                f32::INFINITY
            } else {
                f32::NAN
            }
        }
        _ => (1.0 + m / 1024.0) * 2f32.powi(e as i32 - 15),
    };
    if s != 0 {
        -v
    } else {
        v
    }
}
