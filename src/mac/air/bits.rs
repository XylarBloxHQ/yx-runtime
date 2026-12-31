use std::rc::Rc;

use super::ir::*;

#[derive(Clone, Copy)]
enum Enc {
    Lit(u64),
    Fixed(u32),
    Vbr(u32),
    Array,
    Char6,
    Blob,
}

type Abbrev = Rc<Vec<Enc>>;

#[derive(Clone)]
struct Bits<'a> {
    data: &'a [u8],
    place: usize,
    info: Vec<(u32, Vec<Abbrev>)>,
    ops: Vec<u64>,
    blob: &'a [u8],
}

struct Scope {
    id: u32,
    width: u32,
    abbrevs: Vec<Abbrev>,
}

enum Item {
    End,
    Block(u32),
    Record(u64),
}

const CUT: &str = "the shader's bitcode is cut off or damaged";

impl<'a> Bits<'a> {
    fn fixed(&mut self, count: u32) -> u64 {
        if count == 0 {
            return 0;
        }
        let i = self.place / 8;
        let s = self.place % 8;
        self.place += count as usize;
        let w = if let Some(b) = self.data.get(i..i + 8) {
            u64::from_le_bytes(b.try_into().unwrap())
        } else {
            let mut b = [0; 8];
            if i < self.data.len() {
                let r = &self.data[i..];
                b[..r.len()].copy_from_slice(r);
            }
            u64::from_le_bytes(b)
        };
        let mut value = w >> s;
        if s as u32 + count > 64 {
            value |= (self.data.get(i + 8).copied().unwrap_or(0) as u64) << (64 - s);
        }
        if count < 64 {
            value & ((1 << count) - 1)
        } else {
            value
        }
    }

    fn vbr(&mut self, count: u32) -> u64 {
        let top = 1u64 << (count - 1);
        let (mut value, mut s) = (0u64, 0);
        loop {
            let x = self.fixed(count);
            if s < 64 {
                value |= (x & (top - 1)) << s;
            }
            s += count - 1;
            if x & top == 0 || s > 70 {
                return value;
            }
        }
    }

    fn align(&mut self) {
        self.place = self.place.next_multiple_of(32);
    }

    fn enter(&mut self, id: u32) -> Fallible<Scope> {
        let width = self.vbr(4) as u32;
        self.align();
        self.fixed(32);
        if !(2..=32).contains(&width) {
            return Err(CUT.into());
        }
        Ok(Scope {
            id,
            width,
            abbrevs: self
                .info
                .iter()
                .find(|x| x.0 == id)
                .map(|x| x.1.clone())
                .unwrap_or_default(),
        })
    }

    fn skip(&mut self) -> Fallible<()> {
        self.vbr(4);
        self.align();
        let n = self.fixed(32) as usize;
        self.place += n * 32;
        if self.place > self.data.len() * 8 {
            return Err(CUT.into());
        }
        Ok(())
    }

    fn abbrev(&mut self) -> Fallible<Abbrev> {
        let mut vbr = self.vbr(5);
        let mut encodings = vec![];
        while vbr > 0 {
            vbr -= 1;
            encodings.push(if self.fixed(1) == 1 {
                Enc::Lit(self.vbr(8))
            } else {
                match self.fixed(3) {
                    1 => Enc::Fixed(self.vbr(5) as u32),
                    2 => {
                        let w = self.vbr(5) as u32;
                        if w == 0 {
                            Enc::Lit(0)
                        } else {
                            Enc::Vbr(w)
                        }
                    }
                    3 => Enc::Array,
                    4 => Enc::Char6,
                    5 => Enc::Blob,
                    _ => return Err(CUT.into()),
                }
            });
        }
        if encodings
            .iter()
            .any(|e| matches!(e, Enc::Fixed(65..) | Enc::Vbr(1 | 33..)))
            || matches!(encodings.last(), Some(Enc::Array))
        {
            return Err(CUT.into());
        }
        Ok(Rc::new(encodings))
    }

    fn one(&mut self, encoding: Enc) -> u64 {
        match encoding {
            Enc::Lit(v) => v,
            Enc::Fixed(n) => self.fixed(n),
            Enc::Vbr(n) => self.vbr(n),
            Enc::Char6 => {
                b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._"
                    [self.fixed(6) as usize] as u64
            }
            _ => 0,
        }
    }

    fn next(&mut self, scope: &mut Scope) -> Fallible<Item> {
        loop {
            if self.place + scope.width as usize > self.data.len() * 8 {
                return Err(CUT.into());
            }
            match self.fixed(scope.width) {
                0 => {
                    self.align();
                    return Ok(Item::End);
                }
                1 => return Ok(Item::Block(self.vbr(8) as u32)),
                2 => {
                    let a = self.abbrev()?;
                    scope.abbrevs.push(a);
                }
                3 => {
                    let vbr = self.vbr(6);
                    let count = self.vbr(6) as usize;
                    if count > self.data.len() * 8 {
                        return Err(CUT.into());
                    }
                    self.ops.clear();
                    for _ in 0..count {
                        let v = self.vbr(6);
                        self.ops.push(v);
                    }
                    return Ok(Item::Record(vbr));
                }
                fixed => {
                    let abbrevs = scope.abbrevs.get(fixed as usize - 4).ok_or(CUT)?.clone();
                    let mut code = None;
                    self.ops.clear();
                    let mut i = 0;
                    while i < abbrevs.len() {
                        match abbrevs[i] {
                            Enc::Array => {
                                let vbr = self.vbr(6) as usize;
                                if vbr > self.data.len() * 8 {
                                    return Err(CUT.into());
                                }
                                let encoding = abbrevs[i + 1];
                                if let (Enc::Fixed(8), 0) = (encoding, self.place % 8) {
                                    let q = self.place / 8;
                                    let b = self.data.get(q..q + vbr).ok_or(CUT)?;
                                    self.ops.extend(b.iter().map(|c| *c as u64));
                                    self.place += vbr * 8;
                                } else {
                                    for _ in 0..vbr {
                                        let v = self.one(encoding);
                                        self.ops.push(v);
                                    }
                                }
                                i += 1;
                            }
                            Enc::Blob => {
                                let n = self.vbr(6) as usize;
                                self.align();
                                let q = self.place / 8;
                                self.blob =
                                    self.data.get(q..q.checked_add(n).ok_or(CUT)?).ok_or(CUT)?;
                                self.place += n * 8;
                                self.align();
                            }
                            encoding => {
                                let value = self.one(encoding);
                                if code.is_none() {
                                    code = Some(value);
                                } else {
                                    self.ops.push(value);
                                }
                            }
                        }
                        i += 1;
                    }
                    return Ok(Item::Record(code.ok_or(CUT)?));
                }
            }
        }
    }

    fn blockinfo(&mut self) -> Fallible<()> {
        let mut scope = self.enter(0)?;
        let mut cur = 0;
        loop {
            if self.place + scope.width as usize > self.data.len() * 8 {
                return Err(CUT.into());
            }
            let fixed = self.fixed(scope.width);
            match fixed {
                0 => {
                    self.align();
                    return Ok(());
                }
                2 => {
                    let abbrev = self.abbrev()?;
                    match self.info.iter_mut().find(|x| x.0 == cur) {
                        Some(x) => x.1.push(abbrev),
                        None => self.info.push((cur, vec![abbrev])),
                    }
                }
                3 => {
                    let vbr = self.vbr(6);
                    let n = self.vbr(6);
                    for i in 0..n.min(1 << 16) {
                        let value = self.vbr(6);
                        if vbr == 1 && i == 0 {
                            cur = value as u32;
                        }
                    }
                }
                1 => {
                    self.vbr(8);
                    self.skip()?;
                }
                _ => {
                    scope.id = 0;
                    return Err(CUT.into());
                }
            }
        }
    }
}

fn signed(value: u64) -> i64 {
    if value & 1 == 0 {
        (value >> 1) as i64
    } else if value == 1 {
        i64::MIN
    } else {
        -((value >> 1) as i64)
    }
}

fn text(o: &[u64]) -> String {
    String::from_utf8_lossy(&o.iter().map(|c| *c as u8).collect::<Vec<_>>()).into()
}

pub struct Reader<'a> {
    bits: Bits<'a>,
    pub module: Module,
    relative: bool,
    bodies: Vec<usize>,
    loose: Vec<u32>,
}

impl<'a> Reader<'a> {
    pub fn open(bytes: &'a [u8]) -> Fallible<Reader<'a>> {
        let word = |o: usize| {
            bytes
                .get(o..o + 4)
                .map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize)
                .ok_or(CUT.to_string())
        };
        let data = if word(0)? == 0x0b17_c0de {
            let (o, n) = (word(8)?, word(12)?);
            bytes
                .get(o..o.checked_add(n).ok_or(CUT)?.min(bytes.len()))
                .ok_or(CUT)?
        } else {
            bytes
        };
        if data.get(..4) != Some(&[0x42, 0x43, 0xc0, 0xde]) {
            return Err("no LLVM bitcode in this shader".into());
        }
        let mut reader = Reader {
            bits: Bits {
                data: data,
                place: 32,
                info: vec![],
                ops: vec![],
                blob: &[],
            },
            module: Module::default(),
            relative: false,
            bodies: vec![],
            loose: vec![],
        };
        let mut strings: &[u8] = &[];
        let mut at = None;

        while reader.bits.place + 32 <= data.len() * 8 {
            if reader.bits.fixed(2) != 1 {
                break;
            }
            match reader.bits.vbr(8) as u32 {
                8 if at.is_none() => {
                    at = Some(reader.bits.place);
                    reader.bits.skip()?;
                }
                23 => {
                    let mut scope = reader.bits.enter(23)?;
                    loop {
                        match reader.bits.next(&mut scope)? {
                            Item::End => break,
                            Item::Block(_) => reader.bits.skip()?,
                            Item::Record(1) => strings = reader.bits.blob,
                            _ => {}
                        }
                    }
                }
                _ => reader.bits.skip()?,
            }
        }
        reader.bits.place = at.ok_or("no module in this shader's bitcode")?;
        reader.module(strings)?;
        Ok(reader)
    }

    fn module(&mut self, strings: &[u8]) -> Fallible<()> {
        let mut scope = self.bits.enter(8)?;
        let mut names = false;
        let mut symbols: Vec<(u32, bool, usize)> = vec![];
        loop {
            match self.bits.next(&mut scope)? {
                Item::End => break,
                Item::Block(0) => self.bits.blockinfo()?,
                Item::Block(17) => self.types()?,
                Item::Block(11) => {
                    let mut values = std::mem::take(&mut self.module.vals);
                    let r = self.constants(&mut values);
                    self.module.vals = values;
                    r?;
                }
                Item::Block(15) => self.metadata()?,
                Item::Block(12) => {
                    self.bodies.push(self.bits.place);
                    self.bits.skip()?;
                }
                Item::Block(14) => {
                    let mut v = self.bits.enter(14)?;
                    loop {
                        match self.bits.next(&mut v)? {
                            Item::End => break,
                            Item::Block(_) => self.bits.skip()?,
                            Item::Record(c) => {
                                let ops = &self.bits.ops;
                                let skip = match c {
                                    1 => 1,
                                    3 => 2,
                                    _ => continue,
                                };
                                if ops.len() < skip {
                                    continue;
                                }
                                let (id, name) = (ops[0] as u32, text(&ops[skip..]));
                                if let Some((_, fun, i)) = symbols.iter().find(|x| x.0 == id) {
                                    if *fun {
                                        self.module.funs[*i].name = name;
                                    } else {
                                        self.module.globals[*i].name = name;
                                    }
                                }
                            }
                        }
                    }
                }
                Item::Block(_) => self.bits.skip()?,
                Item::Record(c) => {
                    let mut o = std::mem::take(&mut self.bits.ops);
                    let id = self.module.vals.len() as u32;
                    match c {
                        1 => {
                            let v = o.first().copied().unwrap_or(0);
                            self.relative = v >= 1;
                            names = v >= 2;
                        }
                        7 | 8 | 9 | 14 => {
                            let mut name = String::new();
                            if names {
                                if o.len() < 2 {
                                    return Err(CUT.into());
                                }
                                let (a, n) = (o[0] as usize, o[1] as usize);
                                name = String::from_utf8_lossy(
                                    strings.get(a..a.saturating_add(n)).unwrap_or(&[]),
                                )
                                .into();
                                o.drain(..2);
                            }
                            if o.len() < 4 {
                                return Err(CUT.into());
                            }
                            let t = o[0] as u32;
                            if c == 8 {
                                let f = if let Type::Ptr { to, .. } = self.module.type_at(t) {
                                    *to
                                } else {
                                    t
                                };
                                symbols.push((id, true, self.module.funs.len()));
                                self.module.vals.push(Val {
                                    ty: t,
                                    kind: ValueKind::Func(self.module.funs.len() as u32),
                                });
                                self.module.funs.push(Fun {
                                    name,
                                    ty: f,
                                    proto: o[2] != 0,
                                    body: 0,
                                });
                            } else if c == 7 {
                                let (ty, space) = if o[1] & 2 != 0 {
                                    (t, (o[1] >> 2) as u32)
                                } else if let Type::Ptr { to, space } = self.module.type_at(t) {
                                    (*to, *space)
                                } else {
                                    (t, 0)
                                };
                                symbols.push((id, false, self.module.globals.len()));
                                let p = if o[1] & 2 != 0 {
                                    self.module.find(Type::Ptr { to: ty, space })
                                } else {
                                    t
                                };
                                self.module.vals.push(Val {
                                    ty: p,
                                    kind: ValueKind::Global(self.module.globals.len() as u32),
                                });
                                self.module.globals.push(Global {
                                    name,
                                    ty,
                                    space,
                                    init: if o[2] == 0 { NONE } else { o[2] as u32 - 1 },
                                    raw: None,
                                });
                            } else {
                                self.module.vals.push(Val {
                                    ty: t,
                                    kind: ValueKind::Undef,
                                });
                            }
                        }
                        _ => {}
                    }
                    self.bits.ops = o;
                }
            }
        }
        let mut n = 0;
        for fun in self.module.funs.iter_mut() {
            if !fun.proto {
                fun.body = n;
                n += 1;
            }
        }
        if n > self.bodies.len() {
            return Err(CUT.into());
        }

        let base = self.module.metadata.len() as u32;
        let low = NONE - self.loose.len() as u32;
        for meta in &mut self.module.metadata {
            if let Meta::Node(list) = meta {
                for x in list.iter_mut() {
                    if *x >= low && *x != NONE {
                        *x = base + (NONE - *x - 1);
                    }
                }
            }
        }
        for v in std::mem::take(&mut self.loose) {
            self.module.metadata.push(Meta::Val(v));
        }
        for (i, function) in self.module.funs.iter().enumerate() {
            if function.proto && function.name.is_empty() {
                return Err(format!("function {i} of the shader has no name"));
            }
        }
        Ok(())
    }

    fn types(&mut self) -> Fallible<()> {
        let mut scope = self.bits.enter(17)?;
        let mut name = String::new();
        loop {
            match self.bits.next(&mut scope)? {
                Item::End => return Ok(()),
                Item::Block(_) => self.bits.skip()?,
                Item::Record(c) => {
                    let ops = &self.bits.ops;
                    let g = |i: usize| ops.get(i).map(|v| *v as u32).ok_or(CUT.to_string());
                    let rest = |i: usize| {
                        ops.get(i..)
                            .unwrap_or(&[])
                            .iter()
                            .map(|x| *x as u32)
                            .collect::<Vec<_>>()
                    };
                    let t = match c {
                        1 => continue,
                        19 => {
                            name = text(ops);
                            continue;
                        }
                        2 => Type::Void,
                        3 => Type::Float,
                        4 => Type::Double,
                        5 => Type::Label,
                        6 => Type::Opaque(std::mem::take(&mut name)),
                        7 => Type::Int(g(0)?),
                        8 => Type::Ptr {
                            to: g(0)?,
                            space: g(1).unwrap_or(0),
                        },
                        10 => Type::Half,
                        11 => Type::Array(g(0)?, g(1)?),
                        12 => Type::Vec(g(0)?, g(1)?),
                        16 => Type::Meta,
                        18 => Type::Struct {
                            packed: g(0)? != 0,
                            fields: rest(1),
                            name: String::new(),
                        },
                        20 => Type::Struct {
                            packed: g(0)? != 0,
                            fields: rest(1),
                            name: std::mem::take(&mut name),
                        },
                        21 => Type::Func {
                            ret: g(1)?,
                            args: rest(2),
                        },
                        25 => Type::Ptr {
                            to: NONE,
                            space: g(0)?,
                        },
                        _ => Type::Other,
                    };
                    self.module.types.push(t);
                }
            }
        }
    }

    fn constants(&mut self, vals: &mut Vec<Val>) -> Fallible<()> {
        let mut scope = self.bits.enter(11)?;
        let mut ty = 0;
        loop {
            match self.bits.next(&mut scope)? {
                Item::End => return Ok(()),
                Item::Block(_) => self.bits.skip()?,
                Item::Record(c) => {
                    let o = std::mem::take(&mut self.bits.ops);
                    let g = |i: usize| o.get(i).copied().ok_or(CUT.to_string());
                    if c == 1 {
                        ty = g(0)? as u32;
                        self.bits.ops = o;
                        continue;
                    }
                    let mut t = ty;
                    let value_kind = match c {
                        2 => ValueKind::Null,
                        3 | 26 => ValueKind::Undef,
                        4 => {
                            let n = if let Type::Int(n) = self.module.type_at(ty) {
                                *n
                            } else {
                                64
                            };
                            ValueKind::Int(
                                signed(g(0)?) as u64 & if n < 64 { (1 << n) - 1 } else { !0 },
                            )
                        }
                        6 => ValueKind::Bits(g(0)?),
                        7 => ValueKind::Agg(o.iter().map(|x| *x as u32).collect()),
                        8 | 9 | 22 => {
                            let mut list = o.clone();
                            if c == 9 {
                                list.push(0);
                            }
                            ValueKind::Data(list)
                        }
                        10 => {
                            let k = bin(g(0)?)?;
                            ValueKind::Bin(k, g(1)? as u32, g(2)? as u32, 0)
                        }
                        11 => ValueKind::Cast(cast(g(0)?)?, g(2)? as u32, 0),
                        12 | 20 | 24 => {
                            let mut i = 0;
                            let mut e = NONE;
                            if o.len() % 2 == 1 || c == 24 {
                                e = g(0)? as u32;
                                i = 1;
                            }
                            if (c == 24 || c == 12) && o.len() % 2 == 0 && i == 1 {
                                i = 2;
                            }
                            let ids: Vec<u32> = o[i..]
                                .chunks(2)
                                .filter(|p| p.len() == 2)
                                .map(|p| p[1] as u32)
                                .collect();
                            if ids.is_empty() {
                                return Err(CUT.into());
                            }
                            if e == NONE {
                                if let Type::Ptr { to, .. } = self.module.type_at(o[i] as u32) {
                                    e = *to;
                                }
                            }
                            ValueKind::Gep(e, ids[0], ids[1..].to_vec())
                        }
                        13 => ValueKind::Select(g(0)? as u32, g(1)? as u32, g(2)? as u32),
                        17 => ValueKind::Cmp(g(3)? as u32, g(1)? as u32, g(2)? as u32, 0),
                        _ => {
                            t = ty;
                            ValueKind::Undef
                        }
                    };
                    vals.push(Val {
                        ty: t,
                        kind: value_kind,
                    });
                    self.bits.ops = o;
                }
            }
        }
    }

    fn metadata(&mut self) -> Fallible<()> {
        let mut scope = self.bits.enter(15)?;
        let mut name = String::new();
        loop {
            match self.bits.next(&mut scope)? {
                Item::End => return Ok(()),
                Item::Block(_) => self.bits.skip()?,
                Item::Record(c) => {
                    let ops = &self.bits.ops;
                    let x = match c {
                        1 => Meta::Str(text(ops)),
                        2 => Meta::Val(ops.get(1).copied().unwrap_or(0) as u32),
                        3 | 5 => {
                            Meta::Node(ops.iter().map(|v| (*v as u32).wrapping_sub(1)).collect())
                        }

                        8 | 9 => {
                            let mut list = vec![];
                            let o = ops.clone();
                            for p in o.chunks_exact(2) {
                                match self.module.type_at(p[0] as u32) {
                                    Type::Meta => list.push(p[1] as u32),
                                    Type::Void => list.push(NONE),
                                    _ => {
                                        self.loose.push(p[1] as u32);
                                        list.push(NONE - self.loose.len() as u32);
                                    }
                                }
                            }
                            Meta::Node(list)
                        }
                        4 => {
                            name = text(ops);
                            continue;
                        }
                        10 => {
                            self.module.named.push((
                                std::mem::take(&mut name),
                                ops.iter().map(|v| *v as u32).collect(),
                            ));
                            continue;
                        }
                        35 => {
                            let (count, at) = (
                                ops.first().copied().unwrap_or(0),
                                ops.get(1).copied().unwrap_or(0) as usize,
                            );
                            let mut bits = Bits {
                                data: self.bits.blob,
                                place: 0,
                                info: vec![],
                                ops: vec![],
                                blob: &[],
                            };
                            let mut at = at;
                            for _ in 0..count {
                                if bits.place > bits.data.len() * 8 {
                                    return Err(CUT.into());
                                }
                                let vbr = bits.vbr(6) as usize;
                                self.module.metadata.push(Meta::Str(
                                    String::from_utf8_lossy(
                                        bits.data.get(at..at + vbr).ok_or(CUT)?,
                                    )
                                    .into(),
                                ));
                                at += vbr;
                            }
                            continue;
                        }

                        7 | 12..=34 | 37 | 40..=47 => Meta::Null,
                        _ => continue,
                    };
                    self.module.metadata.push(x);
                }
            }
        }
    }

    #[allow(unused_assignments)]
    pub fn body(&mut self, count: usize) -> Fallible<Body> {
        let fun = &self.module.funs[count];
        let Type::Func { args, .. } = self.module.type_at(fun.ty).clone() else {
            return Err(CUT.into());
        };
        self.bits.place = self.bodies[fun.body];
        let mut y = Body {
            vals: self.module.vals.clone(),
            args: self.module.vals.len() as u32,
            blocks: vec![],
        };
        for (i, a) in args.iter().enumerate() {
            y.add(*a, ValueKind::Arg(i as u32));
        }
        let mut scope = self.bits.enter(12)?;
        let mut ids: Vec<u32> = (0..y.vals.len() as u32).collect();
        let mut first = y.vals.len();
        let mut cur = 0usize;
        let mut done = vec![];
        loop {
            let c = match self.bits.next(&mut scope)? {
                Item::End => break,
                Item::Block(11) => {
                    let constants = self.constants(&mut y.vals);
                    constants?;
                    ids.extend(ids.len() as u32..y.vals.len() as u32);
                    first = y.vals.len();
                    continue;
                }
                Item::Block(_) => {
                    self.bits.skip()?;
                    continue;
                }
                Item::Record(c) => c,
            };
            let o = std::mem::take(&mut self.bits.ops);
            let mut place = 0usize;
            let next = ids.len() as u32;
            let rel = self.relative;
            let g = |i: usize| o.get(i).copied().ok_or(CUT.to_string());
            let abs = |value: u64| {
                if rel {
                    next.wrapping_sub(value as u32)
                } else {
                    value as u32
                }
            };

            macro_rules! val {
                () => {{
                    let v = abs(g(place)?);
                    place += 1;
                    if v < next {
                        (v, y.vals[ids[v as usize] as usize].ty)
                    } else {
                        let t = g(place)? as u32;
                        place += 1;
                        (v, t)
                    }
                }};
            }

            macro_rules! same {
                () => {{
                    let v = abs(g(place)?);
                    place += 1;
                    v
                }};
            }
            let push = |y: &mut Body,
                        ids: &mut Vec<u32>,
                        ty: u32,
                        value_kind: ValueKind,
                        named: bool|
             -> Fallible<()> {
                let i = y.add(ty, value_kind);
                if named {
                    ids.push(i);
                }
                y.blocks.get_mut(cur).ok_or(CUT)?.code.push(i);
                Ok(())
            };
            let mut end = None;
            let void = 0;
            match c {
                1 => {
                    let n = g(0)? as usize;
                    if n > self.bits.data.len() * 8 {
                        return Err(CUT.into());
                    }
                    y.blocks = vec![
                        Block {
                            code: vec![],
                            term: Term::Unreachable
                        };
                        n
                    ];
                }
                2 => {
                    let (a, t) = val!();
                    let b = same!();
                    let k = bin(g(place)?)?;
                    push(
                        &mut y,
                        &mut ids,
                        t,
                        ValueKind::Bin(k, a, b, g(place + 1).unwrap_or(0) as u32),
                        true,
                    )?;
                }
                56 => {
                    let (a, t) = val!();
                    push(
                        &mut y,
                        &mut ids,
                        t,
                        ValueKind::Neg(a, g(place + 1).unwrap_or(0) as u32),
                        true,
                    )?;
                }
                3 => {
                    let (a, _) = val!();
                    let t = g(place)? as u32;
                    push(
                        &mut y,
                        &mut ids,
                        t,
                        ValueKind::Cast(cast(g(place + 1)?)?, a, g(place + 2).unwrap_or(0) as u32),
                        true,
                    )?;
                }
                4 | 30 | 43 => {
                    let mut e = NONE;
                    if c == 43 {
                        e = g(1)? as u32;
                        place = 2;
                    }
                    let (a, t) = val!();
                    let space = if let Type::Ptr { to, space } = self.module.type_at(t) {
                        if e == NONE {
                            e = *to;
                        }
                        *space
                    } else {
                        return Err("an address calculation on something that is no pointer".into());
                    };
                    let mut idx = vec![];
                    let mut e2 = e;
                    while place < o.len() {
                        let (i, _) = val!();
                        idx.push(i);
                    }
                    for i in idx.iter().skip(1) {
                        e2 = match self.module.type_at(e2) {
                            Type::Array(_, e) | Type::Vec(_, e) => *e,
                            Type::Struct { fields, .. } => {
                                let k = if let ValueKind::Int(n) =
                                    y.vals[*ids.get(*i as usize).ok_or(CUT)? as usize].kind
                                {
                                    n
                                } else {
                                    0
                                };
                                *fields.get(k as usize).ok_or(CUT)?
                            }
                            _ => return Err(CUT.into()),
                        };
                    }
                    let t = if let Type::Ptr { to: NONE, .. } = self.module.type_at(t) {
                        t
                    } else {
                        self.module.find(Type::Ptr { to: e2, space })
                    };
                    push(&mut y, &mut ids, t, ValueKind::Gep(e, a, idx), true)?;
                }
                5 => {
                    let (a, t) = val!();
                    let b = same!();
                    let q = same!();
                    push(&mut y, &mut ids, t, ValueKind::Select(q, a, b), true)?;
                }
                29 => {
                    let (a, t) = val!();
                    let b = same!();
                    let (q, _) = val!();
                    push(&mut y, &mut ids, t, ValueKind::Select(q, a, b), true)?;
                }
                6 => {
                    let (a, t) = val!();
                    let (i, _) = val!();
                    let e = self.module.shape(t).0;
                    push(&mut y, &mut ids, e, ValueKind::Extract(a, i), true)?;
                }
                7 => {
                    let (a, t) = val!();
                    let e = same!();
                    let (i, _) = val!();
                    push(&mut y, &mut ids, t, ValueKind::Insert(a, e, i), true)?;
                }
                8 => {
                    let (a, t) = val!();
                    let b = same!();
                    let (m, mt) = val!();
                    let (e, number) = (self.module.shape(t).0, self.module.shape(mt).1);
                    let mask = match &y.vals[ids[m as usize] as usize].kind {
                        ValueKind::Null => vec![0; number as usize],
                        ValueKind::Undef => vec![NONE; number as usize],
                        ValueKind::Data(d) => d.iter().map(|x| *x as u32).collect(),
                        ValueKind::Agg(list) => list
                            .iter()
                            .map(|x| match y.vals[*x as usize].kind {
                                ValueKind::Int(n) => n as u32,
                                ValueKind::Null => 0,
                                _ => NONE,
                            })
                            .collect(),
                        _ => return Err(CUT.into()),
                    };
                    let t = self.module.find(Type::Vec(number, e));
                    push(&mut y, &mut ids, t, ValueKind::Shuffle(a, b, mask), true)?;
                }
                9 | 28 => {
                    let (a, t) = val!();
                    let b = same!();
                    let k = g(place)? as u32;
                    let number = self.module.shape(t).1;
                    let module = self.module.find(Type::Int(1));
                    let t = if matches!(self.module.type_at(t), Type::Vec(..)) {
                        self.module.find(Type::Vec(number, module))
                    } else {
                        module
                    };
                    push(
                        &mut y,
                        &mut ids,
                        t,
                        ValueKind::Cmp(k, a, b, g(place + 1).unwrap_or(0) as u32),
                        true,
                    )?;
                }
                10 => {
                    end = Some(Term::Ret(if o.is_empty() { None } else { Some(val!().0) }));
                }
                11 => {
                    end = Some(if o.len() < 3 {
                        Term::Br(g(0)? as u32)
                    } else {
                        Term::If(abs(g(2)?), g(0)? as u32, g(1)? as u32)
                    });
                }
                12 => {
                    let value = abs(g(1)?);
                    let mut list = vec![];
                    for q in o.get(3..).unwrap_or(&[]).chunks_exact(2) {
                        let ValueKind::Int(k) = (match &y.vals.get(q[0] as usize).ok_or(CUT)?.kind {
                            ValueKind::Null => &ValueKind::Int(0),
                            v => v,
                        }) else {
                            return Err(CUT.into());
                        };
                        list.push((*k, q[1] as u32));
                    }
                    end = Some(Term::Switch(value, g(2)? as u32, list));
                }
                15 => {
                    end = Some(Term::Unreachable);
                }
                16 => {
                    let t = g(0)? as u32;
                    let mut list = vec![];
                    for q in o[1..].chunks_exact(2) {
                        list.push((
                            if rel {
                                next.wrapping_sub(signed(q[0]) as u32)
                            } else {
                                q[0] as u32
                            },
                            q[1] as u32,
                        ));
                    }
                    push(&mut y, &mut ids, t, ValueKind::Phi(list), true)?;
                }
                19 => {
                    let t = g(0)? as u32;
                    let e = if g(3)? & 64 != 0 {
                        t
                    } else if let Type::Ptr { to, .. } = self.module.type_at(t) {
                        *to
                    } else {
                        t
                    };
                    let pt = if e == t {
                        self.module.find(Type::Ptr { to: t, space: 0 })
                    } else {
                        t
                    };
                    push(
                        &mut y,
                        &mut ids,
                        pt,
                        ValueKind::Alloca(e, g(2)? as u32),
                        true,
                    )?;
                }
                20 | 41 => {
                    let (a, t) = val!();
                    let e = if o.len() >= place + 3 + 2 * (c == 41) as usize {
                        place += 1;
                        g(place - 1)? as u32
                    } else if let Type::Ptr { to, .. } = self.module.type_at(t) {
                        *to
                    } else {
                        return Err(CUT.into());
                    };
                    push(
                        &mut y,
                        &mut ids,
                        e,
                        ValueKind::Load(a, align(g(place)?)),
                        true,
                    )?;
                }
                24 | 44 | 45 | 42 => {
                    let (a, _) = val!();
                    let value = if c == 44 || c == 45 {
                        val!().0
                    } else {
                        same!()
                    };
                    push(
                        &mut y,
                        &mut ids,
                        void,
                        ValueKind::Store(a, value, align(g(place)?)),
                        false,
                    )?;
                }
                26 => {
                    let (a, mut t) = val!();
                    let list: Vec<u32> = o[place..].iter().map(|x| *x as u32).collect();
                    for i in &list {
                        t = self.part(t, *i)?;
                    }
                    push(&mut y, &mut ids, t, ValueKind::ExtractVal(a, list), true)?;
                }
                27 => {
                    let (a, t) = val!();
                    let (e, _) = val!();
                    push(
                        &mut y,
                        &mut ids,
                        t,
                        ValueKind::InsertVal(a, e, o[place..].iter().map(|x| *x as u32).collect()),
                        true,
                    )?;
                }
                34 => {
                    let cc = g(1)?;
                    place = 2;
                    let mut fast = 0;
                    if cc >> 17 & 1 != 0 {
                        fast = g(place)? as u32;
                        place += 1;
                    }
                    let mut ft = NONE;
                    if cc >> 15 & 1 != 0 {
                        ft = g(place)? as u32;
                        place += 1;
                    }
                    let (f, t) = val!();
                    if ft == NONE {
                        ft = if let Type::Ptr { to, .. } = self.module.type_at(t) {
                            *to
                        } else {
                            t
                        };
                    }
                    let Type::Func { ret, args } = self.module.type_at(ft).clone() else {
                        return Err("a call of something that is no function".into());
                    };
                    let mut list = vec![];
                    for a in &args {
                        if *self.module.type_at(*a) == Type::Label {
                            place += 1;
                        } else if *self.module.type_at(*a) == Type::Meta {
                            place += 1;
                            list.push(0);
                        } else {
                            list.push(same!());
                        }
                    }
                    while place < o.len() {
                        list.push(val!().0);
                    }
                    let named = *self.module.type_at(ret) != Type::Void;
                    push(&mut y, &mut ids, ret, ValueKind::Call(f, list, fast), named)?;
                }
                38 | 59 => {
                    let (a, _) = val!();
                    let (value, t) = if c == 59 {
                        val!()
                    } else {
                        let v = same!();
                        (v, y.vals[ids[v as usize] as usize].ty)
                    };
                    push(
                        &mut y,
                        &mut ids,
                        t,
                        ValueKind::Rmw(g(place)? as u32, a, value),
                        true,
                    )?;
                }
                36 => push(&mut y, &mut ids, void, ValueKind::Fence, false)?,
                58 => {
                    let (a, t) = val!();
                    push(&mut y, &mut ids, t, ValueKind::Freeze(a), true)?;
                }
                33 | 35 | 55 | 60 => {}
                _ => return Err(format!("LLVM instruction {c} is not supported")),
            }
            if let Some(term) = end {
                y.blocks.get_mut(cur).ok_or(CUT)?.term = term;
                done.push(cur);
                cur += 1;
            }
            self.bits.ops = o;
        }
        if done.len() != y.blocks.len() {
            return Err(CUT.into());
        }
        let mut bad = false;
        let mut fix = |value: u32| {
            ids.get(value as usize).copied().unwrap_or_else(|| {
                bad = true;
                0
            })
        };
        for v in &mut y.vals[first..] {
            v.kind.map(&mut fix);
        }
        let blocks = y.blocks.len() as u32;
        for block in &mut y.blocks {
            if let Some(u) = block.term.used_mut() {
                *u = fix(*u);
            }
            if block.term.succ().iter().any(|s| *s >= blocks) {
                return Err(CUT.into());
            }
        }
        if bad
            || y.vals
                .iter()
                .any(|v| matches!(&v.kind, ValueKind::Phi(l) if l.iter().any(|x| x.1 >= blocks)))
        {
            return Err(CUT.into());
        }
        Ok(y)
    }

    fn part(&self, t: u32, i: u32) -> Fallible<u32> {
        match self.module.type_at(t) {
            Type::Array(_, e) => Ok(*e),
            Type::Struct { fields, .. } => fields.get(i as usize).copied().ok_or(CUT.into()),
            _ => Err(CUT.into()),
        }
    }
}

fn align(value: u64) -> u32 {
    let k = value & 31;
    if k == 0 {
        0
    } else {
        1 << (k - 1).min(16)
    }
}

fn bin(k: u64) -> Fallible<Bin> {
    use Bin::*;
    [
        Add, Sub, Mul, UDiv, SDiv, URem, SRem, Shl, LShr, AShr, And, Or, Xor,
    ]
    .get(k as usize)
    .copied()
    .ok_or(CUT.into())
}

fn cast(k: u64) -> Fallible<Cast> {
    use Cast::*;
    [
        Trunc, ZExt, SExt, FToU, FToS, UToF, SToF, FTrunc, FExt, PtrToInt, IntToPtr, Bit, Space,
    ]
    .get(k as usize)
    .copied()
    .ok_or(CUT.into())
}
