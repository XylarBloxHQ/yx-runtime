use std::collections::HashMap;

pub mod op {
    pub const UNDEF: u32 = 1;
    pub const EXT: u32 = 12;
    pub const VARIABLE: u32 = 59;
    pub const LOAD: u32 = 61;
    pub const STORE: u32 = 62;
    pub const CHAIN: u32 = 65;
    pub const DECORATE: u32 = 71;
    pub const MEMBER: u32 = 72;
    pub const VEC_DYN: u32 = 77;
    pub const VEC_PUT: u32 = 78;
    pub const SHUFFLE: u32 = 79;
    pub const CONSTRUCT: u32 = 80;
    pub const PICK: u32 = 81;
    pub const PUT: u32 = 82;
    pub const BITCAST: u32 = 124;
    pub const SELECT: u32 = 169;
    pub const PHI: u32 = 245;
    pub const LABEL: u32 = 248;
}

pub mod class {
    pub const CONST: u32 = 0;
    pub const INPUT: u32 = 1;
    pub const UNIFORM: u32 = 2;
    pub const OUTPUT: u32 = 3;
    pub const SHARED: u32 = 4;
    pub const PRIVATE: u32 = 6;
    pub const FUNCTION: u32 = 7;
    pub const PUSH: u32 = 9;
    pub const PHYSICAL: u32 = 5349;
}

#[derive(Default)]
pub struct Spv {
    next: u32,
    caps: Vec<u32>,
    exts: Vec<&'static str>,
    modes: Vec<u32>,
    deco: Vec<u32>,
    decl: Vec<u32>,
    known: HashMap<Vec<u32>, u32>,
    pub vars: Vec<u32>,
    pub locals: Vec<u32>,
    pub code: Vec<u32>,
    glsl: u32,
    keep: Vec<u32>,
    pub main: u32,
}

fn words(text: &str) -> Vec<u32> {
    let mut bytes = text.as_bytes().to_vec();
    bytes.push(0);
    while bytes.len() % 4 != 0 {
        bytes.push(0);
    }
    bytes
        .chunks(4)
        .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
        .collect()
}

fn put(v: &mut Vec<u32>, op: u32, w: &[u32]) {
    v.push((w.len() as u32 + 1) << 16 | op);
    v.extend_from_slice(w);
}

impl Spv {
    pub fn new() -> Spv {
        let mut spv = Spv {
            next: 1,
            ..Default::default()
        };
        spv.cap(1);
        spv.glsl = spv.new_id();
        spv.main = spv.new_id();
        spv
    }

    pub fn new_id(&mut self) -> u32 {
        self.next += 1;
        self.next - 1
    }

    pub fn cap(&mut self, c: u32) {
        if !self.caps.contains(&c) {
            self.caps.push(c);
        }
    }

    pub fn type_id(&mut self, op: u32, w: &[u32]) -> u32 {
        let mut k = vec![op];
        k.extend_from_slice(w);
        if let Some(i) = self.known.get(&k) {
            return *i;
        }
        let i = self.new_id();
        self.known.insert(k, i);
        self.decl.push((w.len() as u32 + 2) << 16 | op);
        self.decl.push(i);
        self.decl.extend_from_slice(w);
        i
    }

    pub fn own(&mut self, tag: &[u32], op: u32, w: &[u32]) -> (u32, bool) {
        let mut k = vec![!op];
        k.extend_from_slice(tag);
        k.push(u32::MAX);
        k.extend_from_slice(w);
        if let Some(i) = self.known.get(&k) {
            return (*i, false);
        }
        let i = self.new_id();
        self.known.insert(k, i);
        self.decl.push((w.len() as u32 + 2) << 16 | op);
        self.decl.push(i);
        self.decl.extend_from_slice(w);
        (i, true)
    }

    pub fn f32(&mut self) -> u32 {
        self.type_id(22, &[32])
    }

    pub fn u32(&mut self) -> u32 {
        self.type_id(21, &[32, 0])
    }

    pub fn i32(&mut self) -> u32 {
        self.type_id(21, &[32, 1])
    }

    pub fn bool(&mut self) -> u32 {
        self.type_id(20, &[])
    }

    pub fn u64(&mut self) -> u32 {
        self.cap(11);
        self.type_id(21, &[64, 0])
    }

    pub fn vec(&mut self, t: u32, count: u32) -> u32 {
        if count < 2 {
            t
        } else {
            self.type_id(23, &[t, count])
        }
    }

    pub fn ptr(&mut self, class: u32, t: u32) -> u32 {
        self.type_id(32, &[class, t])
    }

    pub fn con(&mut self, op: u32, t: u32, w: &[u32]) -> u32 {
        let mut k = vec![op, t];
        k.extend_from_slice(w);
        if let Some(i) = self.known.get(&k) {
            return *i;
        }
        let i = self.new_id();
        self.known.insert(k, i);
        put(&mut self.decl, op, &[&[t, i], w].concat());
        i
    }

    pub fn uint(&mut self, v: u32) -> u32 {
        let t = self.u32();
        self.con(43, t, &[v])
    }

    pub fn sint(&mut self, v: i32) -> u32 {
        let t = self.i32();
        self.con(43, t, &[v as u32])
    }

    pub fn float(&mut self, v: f32) -> u32 {
        let t = self.f32();
        self.con(43, t, &[v.to_bits()])
    }

    pub fn wide(&mut self, v: u64) -> u32 {
        let t = self.u64();
        self.con(43, t, &[v as u32, (v >> 32) as u32])
    }

    pub fn flag(&mut self, v: bool) -> u32 {
        let t = self.bool();
        self.con(if v { 41 } else { 42 }, t, &[])
    }

    pub fn splat(&mut self, t: u32, c: u32, count: u32) -> u32 {
        if count < 2 {
            c
        } else {
            let v = self.vec(t, count);
            self.con(44, v, &vec![c; count as usize])
        }
    }

    pub fn undef(&mut self, t: u32) -> u32 {
        self.con(op::UNDEF, t, &[])
    }

    pub fn splat_of(&mut self, v: u32, c: u32, n: u32) -> u32 {
        self.con(44, v, &vec![c; n as usize])
    }

    pub fn deco(&mut self, id: u32, d: u32, w: &[u32]) {
        put(&mut self.deco, op::DECORATE, &[&[id, d], w].concat());
    }

    pub fn member(&mut self, id: u32, m: u32, d: u32, w: &[u32]) {
        put(&mut self.deco, op::MEMBER, &[&[id, m, d], w].concat());
    }

    pub fn mode(&mut self, m: u32, w: &[u32]) {
        let f = self.main;
        put(&mut self.modes, 16, &[&[f, m], w].concat());
    }

    pub fn mode_ids(&mut self, m: u32, w: &[u32]) {
        let f = self.main;
        put(&mut self.modes, 331, &[&[f, m], w].concat());
    }

    pub fn spec(&mut self, op: u32, t: u32, w: &[u32]) -> u32 {
        let i = self.new_id();
        put(&mut self.decl, op, &[&[t, i], w].concat());
        i
    }

    pub fn var(&mut self, class: u32, t: u32, init: Option<u32>) -> u32 {
        let p = self.ptr(class, t);
        let i = self.new_id();
        let w: Vec<u32> = [p, i, class].into_iter().chain(init).collect();
        if class == class::FUNCTION {
            put(&mut self.locals, op::VARIABLE, &w);
        } else {
            put(&mut self.decl, op::VARIABLE, &w);
            self.vars.push(i);
        }
        i
    }

    pub fn emit(&mut self, op: u32, t: u32, w: &[u32]) -> u32 {
        let i = self.new_id();
        self.code.push((w.len() as u32 + 3) << 16 | op);
        self.code.push(t);
        self.code.push(i);
        self.code.extend_from_slice(w);
        i
    }

    pub fn act(&mut self, op: u32, w: &[u32]) {
        put(&mut self.code, op, w);
    }

    pub fn glsl(&mut self, f: u32, t: u32, w: &[u32]) -> u32 {
        let g = self.glsl;
        self.emit(op::EXT, t, &[&[g, f], w].concat())
    }

    pub fn keep(&mut self, id: u32) {
        self.keep.push(id);
    }

    pub fn finish(mut self, model: u32) -> Vec<u32> {
        let next = self.next as usize;
        let mut used = vec![false; next];
        for i in &self.keep {
            used[*i as usize] = true;
        }
        let mut at = vec![];
        let mut place = 0;
        while place < self.code.len() {
            at.push(place);
            place += (self.code[place] >> 16) as usize;
        }
        for p in &at {
            if self.code[*p] & 0xffff == op::PHI {
                let l = (self.code[*p] >> 16) as usize;
                for k in (3..l).step_by(2) {
                    used[self.code[p + k] as usize] = true;
                }
            }
        }
        let mut dead = vec![false; at.len()];
        for (index, p) in at.iter().enumerate().rev() {
            let (o, l) = (self.code[*p] & 0xffff, (self.code[*p] >> 16) as usize);
            let w = &self.code[*p + 1..*p + l];
            let pure = matches!(
                o,
                12 | 61 | 65 | 77..=83 | 86..=91 | 95..=97 | 100..=107 | 109..=120 | 124 | 126..=205
                    | 207..=215 | 1
            );
            if pure && !used[w[1] as usize] {
                dead[index] = true;
                continue;
            }

            let from = match o {
                12 => 4,
                99 => 0,
                61 | 65 | 77..=120 | 124..=215 => 2,
                _ => 0,
            };
            for x in w.get(from..).unwrap_or(&[]) {
                if (*x as usize) < next {
                    used[*x as usize] = true;
                }
            }
        }
        let mut code = Vec::with_capacity(self.code.len());
        for (index, p) in at.iter().enumerate() {
            if !dead[index] {
                code.extend_from_slice(&self.code[*p..*p + (self.code[*p] >> 16) as usize]);
            }
        }
        let mut list = vec![];
        let mut p = 0;
        while p < self.locals.len() {
            let k = (self.locals[p] >> 16) as usize;
            if used[self.locals[p + 2] as usize] {
                list.extend_from_slice(&self.locals[p..p + k]);
            }
            p += k;
        }
        self.locals = list;

        let mut has = vec![false; next];
        for w in [&code, &self.locals, &self.modes] {
            for x in w.iter() {
                if (*x as usize) < next {
                    has[*x as usize] = true;
                }
            }
        }
        let mut drop = vec![false; next];
        let mut decl = vec![];
        let mut at = vec![];
        let mut p = 0;
        while p < self.decl.len() {
            at.push(p);
            p += (self.decl[p] >> 16) as usize;
        }
        for p in at.iter().rev() {
            let (o, l) = (self.decl[*p] & 0xffff, (self.decl[*p] >> 16) as usize);
            let w = &self.decl[*p + 1..*p + l];
            let (id, rest) = if matches!(o, 19..=39) {
                (w[0], &w[1..])
            } else {
                (w[1], &w[2..])
            };
            if !has[id as usize] {
                drop[id as usize] = true;
                continue;
            }
            if !matches!(o, 19..=39) {
                has[w[0] as usize] = true;
            }
            for x in rest {
                if (*x as usize) < next {
                    has[*x as usize] = true;
                }
            }
        }
        for p in &at {
            let l = (self.decl[*p] >> 16) as usize;
            let o = self.decl[*p] & 0xffff;
            let id = self.decl[*p + if matches!(o, 19..=39) { 1 } else { 2 }];
            if !drop[id as usize] {
                decl.extend_from_slice(&self.decl[*p..*p + l]);
            }
        }
        let mut deco = vec![];
        let mut p = 0;
        while p < self.deco.len() {
            let l = (self.deco[p] >> 16) as usize;
            let id = self.deco[p + 1] as usize;
            if !drop[id] && (has[id] || used[id]) {
                deco.extend_from_slice(&self.deco[p..p + l]);
            }
            p += l;
        }
        let void = self.next;
        let ft = void + 1;
        let mut v = vec![0x0723_0203, 0x0001_0600, 0, self.next + 3, 0];
        self.caps.sort();
        for c in &self.caps {
            put(&mut v, 17, &[*c]);
        }
        for e in &self.exts {
            put(&mut v, 10, &words(e));
        }
        put(
            &mut v,
            11,
            &[&[self.glsl][..], &words("GLSL.std.450")].concat(),
        );
        put(
            &mut v,
            14,
            &[if self.caps.contains(&5347) { 5348 } else { 0 }, 1],
        );
        let vars: Vec<u32> = self
            .vars
            .iter()
            .copied()
            .filter(|x| !drop[*x as usize])
            .collect();
        put(
            &mut v,
            15,
            &[&[model, self.main][..], &words("main"), &vars].concat(),
        );
        v.extend(self.modes);
        v.extend(deco);
        put(&mut v, 19, &[void]);
        put(&mut v, 33, &[ft, void]);
        v.extend(decl);
        put(&mut v, 54, &[void, self.main, 0, ft]);
        let first = (code[0] >> 16) as usize;
        v.extend_from_slice(&code[..first]);
        v.extend(self.locals);
        v.extend_from_slice(&code[first..]);
        put(&mut v, 56, &[]);
        v
    }
}
