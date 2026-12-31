pub type Fallible<T> = Result<T, String>;

pub const NONE: u32 = u32::MAX;

#[derive(Clone, Debug, PartialEq)]
pub enum Type {
    Void,
    Half,
    Float,
    Double,
    Int(u32),
    Ptr {
        to: u32,
        space: u32,
    },
    Vec(u32, u32),
    Array(u32, u32),
    Struct {
        fields: Vec<u32>,
        packed: bool,
        name: String,
    },
    Func {
        ret: u32,
        args: Vec<u32>,
    },
    Opaque(String),
    Label,
    Meta,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bin {
    Add,
    Sub,
    Mul,
    UDiv,
    SDiv,
    URem,
    SRem,
    Shl,
    LShr,
    AShr,
    And,
    Or,
    Xor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cast {
    Trunc,
    ZExt,
    SExt,
    FToU,
    FToS,
    UToF,
    SToF,
    FTrunc,
    FExt,
    PtrToInt,
    IntToPtr,
    Bit,
    Space,
}

pub const FAST: u32 = 1;
pub const NSZ: u32 = 8;
pub const CONTRACT: u32 = 32;

pub const NUW: u32 = 1;

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub enum ValueKind {
    Undef,
    Null,
    Int(u64),
    Bits(u64),
    Data(Vec<u64>),
    Agg(Vec<u32>),
    Global(u32),
    Func(u32),
    Arg(u32),
    Bin(Bin, u32, u32, u32),
    Neg(u32, u32),
    Cast(Cast, u32, u32),
    Cmp(u32, u32, u32, u32),
    Select(u32, u32, u32),
    Gep(u32, u32, Vec<u32>),
    Extract(u32, u32),
    Insert(u32, u32, u32),
    Shuffle(u32, u32, Vec<u32>),
    ExtractVal(u32, Vec<u32>),
    InsertVal(u32, u32, Vec<u32>),
    Phi(Vec<(u32, u32)>),
    Alloca(u32, u32),
    Load(u32, u32),
    Store(u32, u32, u32),
    Call(u32, Vec<u32>, u32),
    Rmw(u32, u32, u32),
    Fence,
    Freeze(u32),
}

#[derive(Clone, Debug)]
pub struct Val {
    pub ty: u32,
    pub kind: ValueKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Term {
    Br(u32),
    If(u32, u32, u32),
    Switch(u32, u32, Vec<(u64, u32)>),
    Ret(Option<u32>),
    Unreachable,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub code: Vec<u32>,
    pub term: Term,
}

#[derive(Clone, Debug, Default)]
pub struct Body {
    pub vals: Vec<Val>,
    pub args: u32,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug)]
pub struct Global {
    pub name: String,
    pub ty: u32,
    pub space: u32,
    pub init: u32,
    pub raw: Option<Vec<u8>>,
}

#[derive(Clone, Debug)]
pub struct Fun {
    pub name: String,
    pub ty: u32,
    pub proto: bool,
    pub body: usize,
}

#[derive(Clone, Debug)]
pub enum Meta {
    Null,
    Str(String),
    Val(u32),
    Node(Vec<u32>),
}

#[derive(Clone, Default)]
pub struct Module {
    pub types: Vec<Type>,
    pub vals: Vec<Val>,
    pub globals: Vec<Global>,
    pub funs: Vec<Fun>,
    pub metadata: Vec<Meta>,
    pub named: Vec<(String, Vec<u32>)>,
}

impl ValueKind {
    pub fn uses(&self, mut f: impl FnMut(u32)) {
        match self {
            ValueKind::Agg(v) => v.iter().for_each(|x| f(*x)),
            ValueKind::Bin(_, a, b, _)
            | ValueKind::Cmp(_, a, b, _)
            | ValueKind::Extract(a, b)
            | ValueKind::Shuffle(a, b, _)
            | ValueKind::InsertVal(a, b, _)
            | ValueKind::Store(a, b, _)
            | ValueKind::Rmw(_, a, b) => {
                f(*a);
                f(*b);
            }
            ValueKind::Neg(a, _)
            | ValueKind::Cast(_, a, _)
            | ValueKind::ExtractVal(a, _)
            | ValueKind::Load(a, _)
            | ValueKind::Freeze(a)
            | ValueKind::Alloca(_, a) => f(*a),
            ValueKind::Select(a, b, c) | ValueKind::Insert(a, b, c) => {
                f(*a);
                f(*b);
                f(*c);
            }
            ValueKind::Gep(_, a, i) => {
                f(*a);
                i.iter().for_each(|x| f(*x));
            }
            ValueKind::Phi(p) => p.iter().for_each(|x| f(x.0)),
            ValueKind::Call(g, a, _) => {
                f(*g);
                a.iter().for_each(|x| f(*x));
            }
            ValueKind::Undef
            | ValueKind::Null
            | ValueKind::Int(_)
            | ValueKind::Bits(_)
            | ValueKind::Data(_)
            | ValueKind::Global(_)
            | ValueKind::Func(_)
            | ValueKind::Arg(_)
            | ValueKind::Fence => {}
        }
    }

    pub fn map(&mut self, mut f: impl FnMut(u32) -> u32) {
        match self {
            ValueKind::Agg(v) => v.iter_mut().for_each(|x| *x = f(*x)),
            ValueKind::Bin(_, a, b, _)
            | ValueKind::Cmp(_, a, b, _)
            | ValueKind::Extract(a, b)
            | ValueKind::Shuffle(a, b, _)
            | ValueKind::InsertVal(a, b, _)
            | ValueKind::Store(a, b, _)
            | ValueKind::Rmw(_, a, b) => {
                *a = f(*a);
                *b = f(*b);
            }
            ValueKind::Neg(a, _)
            | ValueKind::Cast(_, a, _)
            | ValueKind::ExtractVal(a, _)
            | ValueKind::Load(a, _)
            | ValueKind::Freeze(a)
            | ValueKind::Alloca(_, a) => *a = f(*a),
            ValueKind::Select(a, b, c) | ValueKind::Insert(a, b, c) => {
                *a = f(*a);
                *b = f(*b);
                *c = f(*c);
            }
            ValueKind::Gep(_, a, i) => {
                *a = f(*a);
                i.iter_mut().for_each(|x| *x = f(*x));
            }
            ValueKind::Phi(p) => p.iter_mut().for_each(|x| x.0 = f(x.0)),
            ValueKind::Call(g, a, _) => {
                *g = f(*g);
                a.iter_mut().for_each(|x| *x = f(*x));
            }
            ValueKind::Undef
            | ValueKind::Null
            | ValueKind::Int(_)
            | ValueKind::Bits(_)
            | ValueKind::Data(_)
            | ValueKind::Global(_)
            | ValueKind::Func(_)
            | ValueKind::Arg(_)
            | ValueKind::Fence => {}
        }
    }
}

impl Term {
    pub fn succ(&self) -> Vec<u32> {
        let mut list = match self {
            Term::Br(a) => vec![*a],
            Term::If(_, a, b) => vec![*a, *b],
            Term::Switch(_, d, c) => std::iter::once(*d).chain(c.iter().map(|x| x.1)).collect(),
            _ => vec![],
        };
        let mut seen = vec![];
        list.retain(|x| {
            !seen.contains(x) && {
                seen.push(*x);
                true
            }
        });
        list
    }

    pub fn retarget(&mut self, mut f: impl FnMut(u32) -> u32) {
        match self {
            Term::Br(a) => *a = f(*a),
            Term::If(_, a, b) => {
                *a = f(*a);
                *b = f(*b);
            }
            Term::Switch(_, d, c) => {
                *d = f(*d);
                c.iter_mut().for_each(|x| x.1 = f(x.1));
            }
            _ => {}
        }
    }

    pub fn used(&self) -> Option<u32> {
        match self {
            Term::If(c, ..) | Term::Switch(c, ..) => Some(*c),
            Term::Ret(r) => *r,
            _ => None,
        }
    }

    pub fn used_mut(&mut self) -> Option<&mut u32> {
        match self {
            Term::If(c, ..) | Term::Switch(c, ..) => Some(c),
            Term::Ret(Some(r)) => Some(r),
            _ => None,
        }
    }
}

impl Module {
    pub fn type_at(&self, i: u32) -> &Type {
        self.types.get(i as usize).unwrap_or(&Type::Other)
    }

    pub fn layout(&self, t: u32) -> (u64, u64) {
        match self.type_at(t) {
            Type::Half => (2, 2),
            Type::Float => (4, 4),
            Type::Double | Type::Ptr { .. } => (8, 8),
            Type::Int(n) => {
                let b = (*n as u64).div_ceil(8).next_power_of_two();
                (b, b)
            }
            Type::Vec(n, e) => {
                let b = (self.layout(*e).0 * *n as u64).next_power_of_two();
                (b, b)
            }
            Type::Array(n, e) => {
                let (s, a) = self.layout(*e);
                (s * *n as u64, a)
            }
            Type::Struct { fields, packed, .. } => {
                let (mut o, mut m) = (0u64, 1u64);
                for field in fields {
                    let (s, a) = self.layout(*field);
                    let a = if *packed { 1 } else { a };
                    o = o.next_multiple_of(a) + s;
                    m = m.max(a);
                }
                (o.next_multiple_of(m), m)
            }
            _ => (0, 1),
        }
    }

    pub fn field(&self, t: u32, i: usize) -> Fallible<(u64, u32)> {
        let Type::Struct { fields, packed, .. } = self.type_at(t) else {
            return Err("a field of something that is no struct".into());
        };
        let mut o = 0u64;
        for (k, f) in fields.iter().enumerate() {
            let (s, a) = self.layout(*f);
            o = o.next_multiple_of(if *packed { 1 } else { a });
            if k == i {
                return Ok((o, *f));
            }
            o += s;
        }
        Err("a struct field that does not exist".into())
    }

    pub fn shape(&self, t: u32) -> (u32, u32) {
        if let Type::Vec(n, e) = self.type_at(t) {
            (*e, *n)
        } else {
            (t, 1)
        }
    }

    pub fn find(&mut self, t: Type) -> u32 {
        if let Some(i) = self.types.iter().position(|x| *x == t) {
            i as u32
        } else {
            self.types.push(t);
            self.types.len() as u32 - 1
        }
    }

    pub fn text(&self, i: u32) -> Option<&str> {
        if let Some(Meta::Str(s)) = self.metadata.get(i as usize) {
            Some(s)
        } else {
            None
        }
    }

    pub fn node(&self, i: u32) -> &[u32] {
        if let Some(Meta::Node(n)) = self.metadata.get(i as usize) {
            n
        } else {
            &[]
        }
    }

    pub fn number(&self, i: u32) -> Option<u64> {
        if let Some(Meta::Val(value)) = self.metadata.get(i as usize) {
            match self.vals.get(*value as usize)?.kind {
                ValueKind::Int(n) => Some(n),
                ValueKind::Null => Some(0),
                _ => None,
            }
        } else {
            None
        }
    }
}

impl Body {
    pub fn add(&mut self, ty: u32, v: ValueKind) -> u32 {
        self.vals.push(Val { ty, kind: v });
        self.vals.len() as u32 - 1
    }

    pub fn int(&self, value: u32) -> Option<u64> {
        match self.vals[value as usize].kind {
            ValueKind::Int(n) => Some(n),
            ValueKind::Null => Some(0),
            _ => None,
        }
    }

    pub fn preds(&self) -> Vec<Vec<u32>> {
        let mut p = vec![vec![]; self.blocks.len()];
        for (i, block) in self.blocks.iter().enumerate() {
            for s in block.term.succ() {
                p[s as usize].push(i as u32);
            }
        }
        p
    }

    pub fn phis(&self, b: u32) -> impl Iterator<Item = u32> + '_ {
        self.blocks[b as usize]
            .code
            .iter()
            .copied()
            .take_while(|v| matches!(self.vals[*v as usize].kind, ValueKind::Phi(_)))
    }
}
