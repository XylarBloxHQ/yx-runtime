use std::collections::HashMap;

use super::ir::*;
use super::{Entry, Library, Stage};

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
enum Scalar {
    Bool,
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    I64,
    U64,
    F16,
    F32,
}

use Scalar::*;

impl Scalar {
    fn float(self) -> bool {
        self >= F16
    }

    fn signed(self) -> bool {
        matches!(self, I8 | I16 | I32 | I64)
    }

    fn bits(self) -> u32 {
        match self {
            Bool => 1,
            I8 | U8 => 8,
            I16 | U16 | F16 => 16,
            I32 | U32 | F32 => 32,
            I64 | U64 => 64,
        }
    }

    fn name(self) -> &'static str {
        [
            "bool", "char", "uchar", "short", "ushort", "int", "uint", "long", "ulong", "half",
            "float",
        ][self as usize]
    }
}

#[derive(Clone, PartialEq, Debug)]
enum MetalType {
    Void,
    Num(Scalar, u32, bool),
    Mat(u32, u32),
    Struct(usize),
    Array(Box<MetalType>, u32),
    Ptr(Box<MetalType>, u32),
    Tex(String, Scalar, String),
    Smp,
    Opt(bool),
}

const BOOL: MetalType = MetalType::Num(Bool, 1, false);
const INT: MetalType = MetalType::Num(I32, 1, false);
const UINT: MetalType = MetalType::Num(U32, 1, false);
const FLOAT: MetalType = MetalType::Num(F32, 1, false);

#[derive(Clone, PartialEq, Debug)]
enum TokenKind {
    Id(String),
    Num(Scalar, f64, u64),
    P(&'static str),
    End,
}

#[derive(Clone)]
struct Tok {
    kind: TokenKind,
    line: usize,
}

const SIGNS: [&str; 45] = [
    "<<=", ">>=", "->", "++", "--", "<<", ">>", "<=", ">=", "==", "!=", "&&", "||", "+=", "-=",
    "*=", "/=", "%=", "&=", "|=", "^=", "+", "-", "*", "/", "%", "<", ">", "=", "!", "~", "&", "|",
    "^", "?", ":", ";", ",", ".", "(", ")", "[", "]", "{", "}",
];

fn lex(text: &str) -> Fallible<Vec<Tok>> {
    let text = text.replace("\\\r\n", " ").replace("\\\n", " ");
    let bytes = text.as_bytes();
    let (mut place, mut line, mut out) = (0, 1, vec![]);
    let mut macros: HashMap<String, Option<Vec<TokenKind>>> = HashMap::new();
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut start = true;
    while place < bytes.len() {
        let letter = bytes[place];
        let bad = |w: &str| Err(format!("program_source:{line}: error: {w}"));
        if letter == b'\n' {
            line += 1;
            place += 1;
            start = true;
            continue;
        }
        if letter.is_ascii_whitespace() {
            place += 1;
            continue;
        }
        if bytes[place..].starts_with(b"//") {
            while place < bytes.len() && bytes[place] != b'\n' {
                place += 1;
            }
            continue;
        }
        if bytes[place..].starts_with(b"/*") {
            while place < bytes.len() && !bytes[place..].starts_with(b"*/") {
                line += (bytes[place] == b'\n') as usize;
                place += 1;
            }
            place += 2;
            continue;
        }
        if letter == b'#' && start {
            let end = bytes[place..]
                .iter()
                .position(|c| *c == b'\n')
                .map_or(bytes.len(), |n| place + n);
            let l = text[place + 1..end]
                .split("//")
                .next()
                .unwrap()
                .trim()
                .to_string();
            place = end;
            let (d, rest) = l.split_at(
                l.find(|c: char| !c.is_ascii_alphabetic())
                    .unwrap_or(l.len()),
            );
            let r = rest.trim_start();
            match d {
                "include" | "pragma" | "import" | "line" | "" => {}
                "undef" => {
                    macros.remove(r.trim());
                }
                "define" => {
                    let n = r.bytes().take_while(|c| word(*c)).count();
                    let (name, value) = r.split_at(n);
                    macros.insert(
                        name.into(),
                        if value.starts_with('(') {
                            None
                        } else {
                            let mut token_kinds = vec![];
                            for token in lex(value)? {
                                match &token.kind {
                                    TokenKind::Id(i) => match macros.get(i) {
                                        Some(Some(m)) => token_kinds.extend(m.clone()),
                                        Some(None) => {
                                            return bad("macros with arguments are not supported")
                                        }
                                        None => token_kinds.push(token.kind),
                                    },
                                    TokenKind::End => {}
                                    _ => token_kinds.push(token.kind),
                                }
                            }
                            Some(token_kinds)
                        },
                    );
                }
                _ => return bad(&format!("#{d} is not supported")),
            }
            continue;
        }
        start = false;
        if letter.is_ascii_digit()
            || letter == b'.' && bytes.get(place + 1).is_some_and(|c| c.is_ascii_digit())
        {
            let b = place;
            let hex = bytes[place..].starts_with(b"0x") || bytes[place..].starts_with(b"0X");
            if hex {
                place += 2;
                while place < bytes.len() && bytes[place].is_ascii_hexdigit() {
                    place += 1;
                }
            } else {
                while place < bytes.len()
                    && (bytes[place].is_ascii_digit()
                        || bytes[place] == b'.'
                        || matches!(bytes[place], b'e' | b'E')
                        || matches!(bytes[place], b'+' | b'-')
                            && matches!(bytes[place - 1], b'e' | b'E'))
                {
                    place += 1;
                }
            }
            let t = &text[b..place];
            let mut f = !hex && t.contains(['.', 'e', 'E']);
            let (mut half, mut un, mut long) = (false, false, false);
            while place < bytes.len() && word(bytes[place]) {
                match bytes[place] {
                    b'f' | b'F' => f = true,
                    b'h' | b'H' => {
                        f = true;
                        half = true;
                    }
                    b'u' | b'U' => un = true,
                    b'l' | b'L' => long = true,
                    _ => return bad("a number that makes no sense"),
                }
                place += 1;
            }
            let token_kind = if f {
                let Ok(value) = t.parse::<f64>() else {
                    return bad("a number that makes no sense");
                };
                TokenKind::Num(if half { F16 } else { F32 }, value, 0)
            } else {
                let v = if hex {
                    u64::from_str_radix(&t[2..], 16)
                } else if t.len() > 1 && t.starts_with('0') {
                    u64::from_str_radix(t, 8)
                } else {
                    t.parse()
                };
                let Ok(value) = v else {
                    return bad("a number that makes no sense");
                };
                TokenKind::Num(
                    match (un, long || value > u32::MAX as u64) {
                        (true, true) => U64,
                        (false, true) => I64,
                        (true, false) => U32,
                        _ => {
                            if value > i32::MAX as u64 {
                                if hex {
                                    U32
                                } else {
                                    I64
                                }
                            } else {
                                I32
                            }
                        }
                    },
                    value as f64,
                    value,
                )
            };
            out.push(Tok {
                kind: token_kind,
                line,
            });
            continue;
        }
        if word(letter) {
            let b = place;
            while place < bytes.len()
                && (word(bytes[place])
                    || bytes[place..].starts_with(b"::")
                        && bytes.get(place + 2).is_some_and(|c| word(*c)))
            {
                place += if bytes[place] == b':' { 2 } else { 1 };
            }
            let rest = text[b..place].trim_start_matches("metal::").to_string();
            match macros.get(&rest) {
                Some(Some(m)) => out.extend(m.iter().map(|k| Tok {
                    kind: k.clone(),
                    line,
                })),
                Some(None) => return bad("macros with arguments are not supported"),
                None => out.push(Tok {
                    kind: TokenKind::Id(rest),
                    line,
                }),
            }
            continue;
        }
        let Some(x) = SIGNS
            .iter()
            .find(|x| bytes[place..].starts_with(x.as_bytes()))
        else {
            return bad(&format!(
                "the character {:?}",
                text[place..].chars().next().unwrap_or(' ')
            ));
        };
        place += x.len();
        out.push(Tok {
            kind: TokenKind::P(x),
            line,
        });
    }
    out.push(Tok {
        kind: TokenKind::End,
        line,
    });
    Ok(out)
}

type Attrs = Vec<(String, String)>;

struct Member {
    name: String,
    ty: MetalType,
    attrs: Attrs,
}

struct Struct {
    name: String,
    ty: u32,
    members: Vec<Member>,
}

struct Param {
    name: String,
    ty: MetalType,
    by_ref: bool,
    attrs: Attrs,
}

struct Helper {
    name: String,
    ret: MetalType,
    args: Vec<(MetalType, bool)>,
    val: u32,
}

#[derive(Clone)]
enum Bind {
    At(MetalType, u32),
    Is(MetalType, u32),
}

#[derive(Clone)]
enum Pick {
    All,
    Parts(Vec<u32>),
    One(u32),
}

#[derive(Clone)]
struct Expr {
    ty: MetalType,
    value: u32,
    at: Option<(MetalType, Pick)>,
}

pub(super) struct Program {
    pub module: Module,
    pub bodies: Vec<Option<Body>>,
}

const BASE: usize = 1024;

struct Compiler {
    tokens: Vec<Tok>,
    place: usize,
    module: Module,
    bodies: Vec<Option<Body>>,
    list: Vec<Entry>,
    structs: Vec<Struct>,
    helpers: Vec<Helper>,
    consts: HashMap<String, (MetalType, usize)>,
    ints: HashMap<u64, u32>,
    airs: HashMap<String, u32>,
    body: Body,
    cur: usize,
    closed: bool,
    names: Vec<HashMap<String, Bind>>,
    loops: Vec<(u32, u32)>,
    ret: MetalType,
}

pub fn compile(text: &str) -> Fallible<Library> {
    let mut compiler = Compiler {
        tokens: lex(text)?,
        place: 0,
        module: Module::default(),
        bodies: vec![],
        list: vec![],
        structs: vec![],
        helpers: vec![],
        consts: HashMap::new(),
        ints: HashMap::new(),
        airs: HashMap::new(),
        body: Body::default(),
        cur: 0,
        closed: false,
        names: vec![],
        loops: vec![],
        ret: MetalType::Void,
    };
    compiler.module.types.push(Type::Void);
    for n in ["air.kernel", "air.vertex", "air.fragment"] {
        compiler.module.named.push((n.into(), vec![]));
    }
    while compiler.tokens[compiler.place].kind != TokenKind::End {
        compiler.top()?;
    }
    if compiler.module.vals.len() > BASE {
        return Err("program_source: error: too many different functions and numbers".into());
    }
    compiler.module.vals.resize(
        BASE,
        Val {
            ty: 0,
            kind: ValueKind::Undef,
        },
    );
    for b in compiler.bodies.iter_mut().flatten() {
        b.vals[..BASE].clone_from_slice(&compiler.module.vals);
    }
    Ok(Library {
        data: vec![],
        list: compiler.list,
        text: Some(Program {
            module: compiler.module,
            bodies: compiler.bodies,
        }),
    })
}

fn number(name: &str) -> Option<MetalType> {
    let (packed, n) = name
        .strip_prefix("packed_")
        .map_or((false, name), |n| (true, n));
    let kind = |text: &str| {
        Some(match text {
            "bool" => Bool,
            "char" | "int8_t" => I8,
            "uchar" | "uint8_t" => U8,
            "short" | "int16_t" => I16,
            "ushort" | "uint16_t" => U16,
            "int" | "int32_t" | "atomic_int" => I32,
            "uint" | "uint32_t" | "atomic_uint" => U32,
            "long" | "int64_t" | "ptrdiff_t" => I64,
            "ulong" | "uint64_t" | "size_t" => U64,
            "half" => F16,
            "float" => F32,
            _ => return None,
        })
    };
    if let Some(k) = kind(n) {
        return (!packed).then_some(MetalType::Num(k, 1, false));
    }
    let d = n.find(|c: char| c.is_ascii_digit())?;
    let (b, d) = n.split_at(d);
    let scalar = kind(b)?;
    let size = |s: &str| s.parse::<u32>().ok().filter(|n| (2..=4).contains(n));
    if let Some((c, r)) = d.split_once('x') {
        return (scalar == F32 && !packed).then_some(MetalType::Mat(size(c)?, size(r)?));
    }
    Some(MetalType::Num(scalar, size(d)?, packed))
}

fn loose(metal_type: &MetalType) -> MetalType {
    if let MetalType::Num(n, k, _) = metal_type {
        MetalType::Num(*n, *k, false)
    } else {
        metal_type.clone()
    }
}

impl Compiler {
    fn bad<X>(&self, display: impl std::fmt::Display) -> Fallible<X> {
        Err(format!(
            "program_source:{}: error: {display}",
            self.tokens[self.place.min(self.tokens.len() - 1)].line
        ))
    }

    fn next_is(&self, s: &str) -> bool {
        self.ahead(0, s)
    }

    fn ahead(&self, count: usize, text: &str) -> bool {
        match self.tokens.get(self.place + count).map(|t| &t.kind) {
            Some(TokenKind::P(x)) => *x == text,
            Some(TokenKind::Id(x)) => x == text,
            _ => false,
        }
    }

    fn eat(&mut self, text: &str) -> bool {
        let r = self.next_is(text);
        self.place += r as usize;
        r
    }

    fn want(&mut self, text: &str) -> Fallible<()> {
        if self.eat(text) {
            Ok(())
        } else {
            self.bad(format!("expected '{text}' before {}", self.here()))
        }
    }

    fn here(&self) -> String {
        match &self.tokens[self.place].kind {
            TokenKind::Id(s) => format!("'{s}'"),
            TokenKind::P(s) => format!("'{s}'"),
            TokenKind::Num(_, v, _) => v.to_string(),
            TokenKind::End => "the end".into(),
        }
    }

    fn identifier(&mut self) -> Fallible<String> {
        if let TokenKind::Id(text) = &self.tokens[self.place].kind {
            let s = text.clone();
            self.place += 1;
            Ok(s)
        } else {
            self.bad(format!("expected a name before {}", self.here()))
        }
    }

    fn whole(&mut self) -> Fallible<u64> {
        let r = match &self.tokens[self.place].kind {
            TokenKind::Num(n, _, v) if !n.float() => *v,
            _ => return self.bad("expected a whole number"),
        };
        self.place += 1;
        Ok(r)
    }

    fn attrs(&mut self) -> Fallible<Attrs> {
        let mut list = vec![];
        while self.next_is("[") && self.ahead(1, "[") {
            self.place += 2;
            loop {
                let identifier = self.identifier()?;
                let mut value = String::new();
                if self.eat("(") {
                    let mut deep = 1;
                    loop {
                        match &self.tokens[self.place].kind {
                            TokenKind::P("(") => deep += 1,
                            TokenKind::P(")") => {
                                deep -= 1;
                                if deep == 0 {
                                    break;
                                }
                            }
                            TokenKind::Num(_, _, x) => value += &x.to_string(),
                            TokenKind::Id(x) => value += x,
                            TokenKind::P(x) => value += x,
                            TokenKind::End => return self.bad("an attribute that does not end"),
                        }
                        self.place += 1;
                    }
                    self.place += 1;
                }
                list.push((identifier, value));
                if !self.eat(",") {
                    break;
                }
            }
            self.want("]")?;
            self.want("]")?;
        }
        Ok(list)
    }

    fn typed(&self) -> bool {
        let TokenKind::Id(text) = &self.tokens[self.place].kind else {
            return false;
        };
        matches!(
            text.as_str(),
            "const"
                | "constexpr"
                | "device"
                | "constant"
                | "thread"
                | "threadgroup"
                | "struct"
                | "unsigned"
                | "signed"
                | "void"
                | "auto"
                | "vec"
                | "atomic"
                | "sampler"
                | "static"
                | "volatile"
        ) || number(text).is_some()
            || self.structs.iter().any(|x| x.name == *text)
            || ["texture", "depth"].iter().any(|p| {
                text.strip_prefix(p)
                    .is_some_and(|r| r.starts_with(['1', '2', '3', 'c', '_']))
            }) && self.ahead(1, "<")
    }

    fn decl(&mut self) -> Fallible<(Option<MetalType>, Option<u32>, bool)> {
        let mut space = None;
        let mut fixed = false;
        loop {
            let TokenKind::Id(text) = &self.tokens[self.place].kind else {
                break;
            };
            match text.as_str() {
                "const" | "volatile" | "static" | "struct" => {}
                "constexpr" => fixed = true,
                "device" => space = Some(1),
                "constant" => space = Some(2),
                "threadgroup" => space = Some(3),
                "thread" => space = Some(0),
                _ => break,
            }
            self.place += 1;
        }
        let identifier = self.identifier()?;
        let mut metal_type = match identifier.as_str() {
            "auto" => None,
            "void" => Some(MetalType::Void),
            "sampler" => {
                if fixed {
                    return self.bad("samplers written into the shader are not supported");
                }
                Some(MetalType::Smp)
            }
            "unsigned" | "signed" => {
                let u = identifier == "unsigned";
                let k = if let TokenKind::Id(text) = &self.tokens[self.place].kind {
                    match text.as_str() {
                        "char" => Some((I8, U8)),
                        "short" => Some((I16, U16)),
                        "int" => Some((I32, U32)),
                        "long" => Some((I64, U64)),
                        _ => None,
                    }
                } else {
                    None
                };
                self.place += k.is_some() as usize;
                let k = k.unwrap_or((I32, U32));
                Some(MetalType::Num(if u { k.1 } else { k.0 }, 1, false))
            }
            "vec" => {
                self.want("<")?;
                let TokenKind::Id(e) = self.tokens[self.place].kind.clone() else {
                    return self.bad("expected a type");
                };
                self.place += 1;
                self.want(",")?;
                let k = self.whole()?;
                self.want(">")?;
                number(&format!("{e}{k}"))
            }
            "atomic" => {
                self.want("<")?;
                let e = self.identifier()?;
                self.want(">")?;
                number(&e)
            }
            _ if self.next_is("<")
                && (identifier.starts_with("texture") || identifier.starts_with("depth")) =>
            {
                self.place += 1;
                let e = self.identifier()?;
                let Some(MetalType::Num(scalar, _, _)) = number(&e) else {
                    return self.bad(format!("a texture of {e}"));
                };
                let a = if self.eat(",") {
                    self.identifier()?.replace("access::", "")
                } else {
                    "sample".into()
                };
                self.want(">")?;
                Some(MetalType::Tex(identifier, scalar, a))
            }
            _ => match number(&identifier) {
                Some(t) => Some(t),
                None => match self.structs.iter().position(|s| s.name == identifier) {
                    Some(i) => Some(MetalType::Struct(i)),
                    None => return self.bad(format!("unknown type name '{identifier}'")),
                },
            },
        };
        let mut by_ref = false;
        loop {
            if self.eat("const") || self.eat("volatile") || self.eat("restrict") {
                continue;
            }
            if self.eat("*") {
                let Some(x) = metal_type else {
                    return self.bad("a pointer to an unknown type");
                };
                metal_type = Some(MetalType::Ptr(Box::new(x), space.unwrap_or(0)));
                continue;
            }
            if self.eat("&") {
                by_ref = true;
                continue;
            }

            let after = [
                ("device", 1),
                ("constant", 2),
                ("threadgroup", 3),
                ("thread", 0),
            ]
            .iter()
            .find(|x| self.next_is(x.0))
            .map(|x| x.1);
            if let (Some(s), None) = (after, space) {
                space = Some(s);
                self.place += 1;
                continue;
            }
            break;
        }
        Ok((metal_type, space, by_ref))
    }

    fn sizes(&mut self, metal_type: MetalType) -> Fallible<MetalType> {
        if self.next_is("[") && self.ahead(1, "]") {
            self.place += 2;
            let sizes = self.sizes(metal_type)?;
            let mut place = self.place;
            while self.tokens[place].kind != TokenKind::P("{") {
                if matches!(
                    self.tokens[place].kind,
                    TokenKind::P(";" | ",") | TokenKind::End
                ) {
                    return self.bad("this array needs a size");
                }
                place += 1;
            }
            let (mut deep, mut number, mut some) = (0, 0, false);
            loop {
                match self.tokens[place].kind {
                    TokenKind::P("{" | "(" | "[") => {
                        some |= deep > 0;
                        deep += 1;
                    }
                    TokenKind::P("}" | ")" | "]") => {
                        deep -= 1;
                        if deep == 0 {
                            break;
                        }
                    }
                    TokenKind::P(",") if deep == 1 => {
                        number += some as u32;
                        some = false;
                    }
                    TokenKind::End => return self.bad("a list that does not end"),
                    _ => some = true,
                }
                place += 1;
            }
            return Ok(MetalType::Array(Box::new(sizes), number + some as u32));
        }
        if self.next_is("[") && !self.ahead(1, "[") {
            self.place += 1;
            let n = self.fixed()?;
            self.want("]")?;
            let t = self.sizes(metal_type)?;
            return Ok(MetalType::Array(Box::new(t), n as u32));
        }
        Ok(metal_type)
    }

    fn fixed(&mut self) -> Fallible<u64> {
        if let TokenKind::Id(name) = &self.tokens[self.place].kind {
            if let Some((_, at)) = self.consts.get(name) {
                if let TokenKind::Num(scalar, _, value) = self.tokens[*at].kind {
                    if !scalar.float() && matches!(self.tokens[*at + 1].kind, TokenKind::P(";")) {
                        self.place += 1;
                        return Ok(value);
                    }
                }
            }
        }
        self.whole()
    }

    fn top(&mut self) -> Fallible<()> {
        if self.eat(";") {
            return Ok(());
        }
        if self.eat("using") {
            while !self.eat(";") {
                if self.tokens[self.place].kind == TokenKind::End {
                    return self.bad("expected ';'");
                }
                self.place += 1;
            }
            return Ok(());
        }
        if self.next_is("struct") && self.ahead(2, "{") {
            self.place += 1;
            let name = self.identifier()?;
            self.place += 1;
            let mut members = vec![];
            while !self.eat("}") {
                let (metal_type, space, by_ref) = self.decl()?;
                let Some(t) = metal_type else {
                    return self.bad("a member needs a type");
                };
                if by_ref
                    || space.is_some()
                    || matches!(t, MetalType::Ptr(..) | MetalType::Tex(..) | MetalType::Smp)
                {
                    return self.bad("pointers and textures in structs are not supported");
                }
                loop {
                    let identifier = self.identifier()?;
                    let sizes = self.sizes(t.clone())?;
                    let attrs = self.attrs()?;
                    members.push(Member {
                        name: identifier,
                        ty: sizes,
                        attrs,
                    });
                    if !self.eat(",") {
                        break;
                    }
                }
                self.want(";")?;
            }
            self.want(";")?;
            let fields = members.iter().map(|m| self.lower_type(&m.ty)).collect();
            let ty = self.module.find(Type::Struct {
                fields,
                packed: false,
                name: name.clone(),
            });
            self.structs.push(Struct {
                name,
                ty,
                members: members,
            });
            return Ok(());
        }
        let mut extra = self.attrs()?;
        let mut stage = None;
        loop {
            let key = match &self.tokens[self.place].kind {
                TokenKind::Id(s) => s.as_str(),
                _ => "",
            };
            match key {
                "kernel" => stage = Some(Stage::Compute),
                "vertex" => stage = Some(Stage::Vertex),
                "fragment" => stage = Some(Stage::Fragment),
                "inline" | "static" => {}
                _ => break,
            }
            self.place += 1;
        }
        extra.extend(self.attrs()?);
        let (metal_type, space, by_ref) = self.decl()?;
        let Some(t) = metal_type else {
            return self.bad("a function needs a type");
        };
        let name = self.identifier()?;
        if !self.next_is("(") {
            if space != Some(2) && space.is_some() || by_ref {
                return self.bad("only constants can stand outside of functions");
            }
            let sizes = self.sizes(t)?;
            if !self.attrs()?.is_empty() {
                return self.bad("function constants are not supported");
            }
            self.want("=")?;
            self.consts.insert(name, (sizes, self.place));
            while !self.eat(";") {
                if self.tokens[self.place].kind == TokenKind::End {
                    return self.bad("expected ';'");
                }
                self.place += 1;
            }
            return Ok(());
        }
        self.place += 1;
        let mut params = vec![];
        if self.next_is("void") && self.ahead(1, ")") {
            self.place += 1;
        }
        while !self.eat(")") {
            let (t, space, mut by_ref) = self.decl()?;
            let Some(mut t) = t else {
                return self.bad("an argument needs a type");
            };
            let n = if matches!(self.tokens[self.place].kind, TokenKind::Id(_)) {
                self.identifier()?
            } else {
                String::new()
            };
            if self.next_is("[") && !self.ahead(1, "[") {
                if self.ahead(1, "]") {
                    self.place += 2;
                    t = MetalType::Ptr(Box::new(t), space.unwrap_or(0));
                } else {
                    t = self.sizes(t)?;
                }
            }
            if matches!(t, MetalType::Tex(..) | MetalType::Smp) {
                by_ref = false;
            }
            if by_ref {
                t = MetalType::Ptr(Box::new(t), space.unwrap_or(0));
            }
            let attrs = self.attrs()?;
            params.push(Param {
                name: n,
                ty: t,
                by_ref,
                attrs,
            });
            if !self.next_is(")") {
                self.want(",")?;
            }
        }
        extra.extend(self.attrs()?);
        if self.eat(";") {
            return Ok(());
        }
        self.function(stage, t, name, params, extra)
    }

    fn string(&mut self, s: &str) -> u32 {
        self.module.metadata.push(Meta::Str(s.into()));
        self.module.metadata.len() as u32 - 1
    }

    fn value(&mut self, count: u64) -> u32 {
        let value = match self.ints.get(&count) {
            Some(v) => *v,
            None => {
                let module = self.module.find(Type::Int(32));
                self.module.vals.push(Val {
                    ty: module,
                    kind: ValueKind::Int(count),
                });
                let v = self.module.vals.len() as u32 - 1;
                self.ints.insert(count, v);
                v
            }
        };
        self.module.metadata.push(Meta::Val(value));
        self.module.metadata.len() as u32 - 1
    }

    fn node(&mut self, l: Vec<u32>) -> u32 {
        self.module.metadata.push(Meta::Node(l));
        self.module.metadata.len() as u32 - 1
    }

    fn spell(&self, metal_type: &MetalType) -> String {
        match metal_type {
            MetalType::Void => "void".into(),
            MetalType::Num(n, 1, _) => n.name().into(),
            MetalType::Num(n, k, p) => {
                format!("{}{}{k}", if *p { "packed_" } else { "" }, n.name())
            }
            MetalType::Mat(c, r) => format!("float{c}x{r}"),
            MetalType::Struct(i) => self.structs[*i].name.clone(),
            MetalType::Array(t, n) => format!("{}[{n}]", self.spell(t)),
            MetalType::Ptr(t, _) => format!("{} *", self.spell(t)),
            MetalType::Tex(n, k, a) => format!("{n}<{}, {a}>", k.name()),
            MetalType::Smp => "sampler".into(),
            MetalType::Opt(_) => "sample option".into(),
        }
    }

    fn function(
        &mut self,
        stage: Option<Stage>,
        ret: MetalType,
        name: String,
        params: Vec<Param>,
        extra: Attrs,
    ) -> Fallible<()> {
        self.want("{")?;
        self.body = Body {
            vals: vec![
                Val {
                    ty: 0,
                    kind: ValueKind::Undef
                };
                BASE
            ],
            args: BASE as u32,
            blocks: vec![],
        };
        let first = self.block();
        self.enter(first);
        self.names = vec![HashMap::new()];
        self.loops.clear();
        self.ret = ret.clone();

        let mut types = vec![];
        let mut inputs: Vec<(u32, MetalType, Attrs, String)> = vec![];
        let mut put = |compiler: &mut Compiler, metal_type: &MetalType| {
            let ty = compiler.lower_type(metal_type);
            types.push(ty);
            compiler
                .body
                .add(ty, ValueKind::Arg(types.len() as u32 - 1))
        };
        let mut bind = vec![];
        let mut parts = vec![];
        for param in &params {
            if stage.is_some() && param.attrs.iter().any(|a| a.0 == "stage_in") {
                let MetalType::Struct(i) = param.ty else {
                    return self.bad("[[stage_in]] needs a struct");
                };
                let members: Vec<(MetalType, Attrs, String)> = self.structs[i]
                    .members
                    .iter()
                    .map(|m| (m.ty.clone(), m.attrs.clone(), m.name.clone()))
                    .collect();
                let mut list = vec![];
                for (metal_type, a, n) in members {
                    let x = put(self, &metal_type);
                    inputs.push((x, metal_type.clone(), a, n));
                    list.push((metal_type, x));
                }
                parts.push((param, list));
                continue;
            }
            let x = put(self, &param.ty);
            if stage.is_some() {
                inputs.push((x, param.ty.clone(), param.attrs.clone(), param.name.clone()));
            }
            bind.push((param, x));
        }
        let fields = self.lower_type(&ret);
        let ty = self.module.find(Type::Func {
            ret: fields,
            args: types,
        });
        let me = self.module.funs.len();
        self.module.funs.push(Fun {
            name: name.clone(),
            ty,
            proto: false,
            body: 0,
        });
        self.bodies.push(None);
        self.module.vals.push(Val {
            ty,
            kind: ValueKind::Func(me as u32),
        });
        let val = self.module.vals.len() as u32 - 1;
        if stage.is_none() {
            self.helpers.push(Helper {
                name: name.clone(),
                ret: ret.clone(),
                args: params.iter().map(|p| (p.ty.clone(), p.by_ref)).collect(),
                val,
            });
        }
        for (param, x) in bind {
            let b = match &param.ty {
                MetalType::Ptr(t, _) if param.by_ref => Bind::At((**t).clone(), x),
                MetalType::Ptr(..) | MetalType::Tex(..) | MetalType::Smp => {
                    Bind::Is(param.ty.clone(), x)
                }
                metal_type => {
                    let a = self.room(metal_type);
                    self.store(a, metal_type, x)?;
                    Bind::At(metal_type.clone(), a)
                }
            };
            self.names[0].insert(param.name.clone(), b);
        }
        for (param, list) in parts {
            let a = self.room(&param.ty);
            for (i, (metal_type, x)) in list.into_iter().enumerate() {
                let (z, i) = (self.int(0), self.int(i as i64));
                let q = self.gep(&param.ty, a, vec![z, i], &metal_type);
                self.store(q, &metal_type, x)?;
            }
            self.names[0].insert(param.name.clone(), Bind::At(param.ty.clone(), a));
        }
        while !self.eat("}") {
            self.stmt()?;
        }
        if ret == MetalType::Void {
            self.end(Term::Ret(None));
        } else if !self.closed {
            let t = self.lower_type(&ret);
            let u = self.body.add(t, ValueKind::Undef);
            self.end(Term::Ret(Some(u)));
        }
        self.bodies[me] = Some(std::mem::take(&mut self.body));
        let Some(stage) = stage else { return Ok(()) };

        let mut ins = vec![];
        for (i, (_, metal_type, attrs, name)) in inputs.iter().enumerate() {
            let has = |n: &str| attrs.iter().find(|a| a.0 == n).map(|a| a.1.clone());
            let num = |s: String| {
                s.parse::<u64>()
                    .map_err(|_| format!("program_source: error: the number of '{name}'"))
            };
            let mut list = vec![self.value(i as u64)];
            match metal_type {
                MetalType::Ptr(e, space) => {
                    let Some(n) = has("buffer") else {
                        return self.bad(format!("'{name}' needs [[buffer(n)]]"));
                    };
                    let ty = self.lower_type(e);
                    let size = self.module.layout(ty).0;
                    list.push(self.string("air.buffer"));
                    if params.iter().any(|p| p.name == *name && p.by_ref) {
                        list.push(self.string("air.buffer_size"));
                        list.push(self.value(size));
                    }
                    for (key, value) in [
                        ("air.location_index", num(n)?),
                        ("air.address_space", *space as u64),
                        ("air.arg_type_size", size),
                    ] {
                        list.push(self.string(key));
                        list.push(self.value(value));
                    }
                }
                MetalType::Tex(_, _, a) => {
                    let Some(n) = has("texture") else {
                        return self.bad(format!("'{name}' needs [[texture(n)]]"));
                    };
                    for s in ["air.texture", "air.location_index"] {
                        list.push(self.string(s));
                    }
                    list.push(self.value(num(n)?));
                    list.push(self.value(1));
                    list.push(self.string(&format!("air.{a}")));
                }
                MetalType::Smp => {
                    let Some(n) = has("sampler") else {
                        return self.bad(format!("'{name}' needs [[sampler(n)]]"));
                    };
                    for s in ["air.sampler", "air.location_index"] {
                        list.push(self.string(s));
                    }
                    list.push(self.value(num(n)?));
                }
                MetalType::Num(..) => {
                    if let Some(n) = has("attribute") {
                        for s in ["air.vertex_input", "air.location_index"] {
                            list.push(self.string(s));
                        }
                        list.push(self.value(num(n)?));
                    } else if let Some(a) = attrs.iter().find(|a| {
                        !matches!(
                            a.0.as_str(),
                            "user"
                                | "flat"
                                | "centroid_perspective"
                                | "sample_perspective"
                                | "center_no_perspective"
                                | "center_perspective"
                                | "invariant"
                        )
                    }) {
                        list.push(self.string(&format!("air.{}", a.0)));
                    } else if stage == Stage::Fragment {
                        list.push(self.string("air.fragment_input"));
                        list.push(self.string(&place(attrs, name)));
                        for (a, text) in [
                            ("flat", "air.flat"),
                            ("centroid_perspective", "air.centroid"),
                            ("sample_perspective", "air.sample"),
                            ("center_no_perspective", "air.no_perspective"),
                        ] {
                            if has(a).is_some() {
                                list.push(self.string(text));
                            }
                        }
                    } else {
                        return self.bad(format!("'{name}' needs an attribute"));
                    }
                }
                _ => return self.bad(format!("'{name}' cannot be given to a shader")),
            }
            for text in [
                "air.arg_type_name".to_string(),
                self.spell(metal_type),
                "air.arg_name".into(),
                name.clone(),
            ] {
                list.push(self.string(&text));
            }
            ins.push(self.node(list));
        }
        let members: Vec<(MetalType, Attrs, String)> = match &ret {
            MetalType::Void => vec![],
            MetalType::Struct(i) => self.structs[*i]
                .members
                .iter()
                .map(|m| (m.ty.clone(), m.attrs.clone(), m.name.clone()))
                .collect(),
            metal_type => vec![(
                metal_type.clone(),
                vec![(
                    if stage == Stage::Vertex {
                        "position"
                    } else {
                        "color"
                    }
                    .into(),
                    "0".into(),
                )],
                String::new(),
            )],
        };
        let mut outs = vec![];
        for (metal_type, attrs, name) in members {
            let a = attrs
                .iter()
                .find(|a| {
                    !matches!(
                        a.0.as_str(),
                        "user"
                            | "flat"
                            | "invariant"
                            | "centroid_perspective"
                            | "center_no_perspective"
                            | "sample_perspective"
                            | "center_perspective"
                    )
                })
                .cloned();
            let mut list = vec![];
            match a {
                Some((key, n)) if key == "color" => {
                    list.push(self.string("air.render_target"));
                    list.push(self.value(n.parse().unwrap_or(0)));
                    list.push(self.value(0));
                }
                Some((k, n)) => {
                    list.push(self.string(&format!("air.{k}")));
                    if k == "depth" {
                        list.push(self.string(&format!("air.{n}")));
                    }
                    if attrs.iter().any(|a| a.0 == "invariant") {
                        list.push(self.string("air.invariant"));
                    }
                }
                None => {
                    list.push(self.string("air.vertex_output"));
                    list.push(self.string(&place(&attrs, &name)));
                }
            }
            for s in ["air.arg_type_name".to_string(), self.spell(&metal_type)] {
                list.push(self.string(&s));
            }
            outs.push(self.node(list));
        }
        self.module.metadata.push(Meta::Val(val));
        let mut n = vec![
            self.module.metadata.len() as u32 - 1,
            self.node(outs),
            self.node(ins),
        ];
        for a in extra {
            n.push(self.string(&format!("air.{}", a.0)));
        }
        let node = self.node(n);
        self.module.named[match stage {
            Stage::Compute => 0,
            Stage::Vertex => 1,
            Stage::Fragment => 2,
        }]
        .1
        .push(node);
        self.list.push(Entry {
            name,
            stage,
            at: me,
            len: 0,
        });
        Ok(())
    }

    fn lower_type(&mut self, metal_type: &MetalType) -> u32 {
        let t = match metal_type {
            MetalType::Void | MetalType::Opt(_) => Type::Void,
            MetalType::Num(scalar, k, packed) => {
                let e = match scalar {
                    F32 => Type::Float,
                    F16 => Type::Half,
                    n => Type::Int(n.bits()),
                };
                if *k == 1 {
                    e
                } else {
                    let module = self.module.find(e);
                    if *packed {
                        Type::Array(*k, module)
                    } else {
                        Type::Vec(*k, module)
                    }
                }
            }
            MetalType::Mat(c, r) => {
                let v = self.lower_type(&MetalType::Num(F32, *r, false));
                Type::Array(*c, v)
            }
            MetalType::Struct(i) => return self.structs[*i].ty,
            MetalType::Array(e, n) => {
                let e = self.lower_type(e);
                Type::Array(*n, e)
            }
            MetalType::Ptr(e, s) => Type::Ptr {
                to: self.lower_type(e),
                space: *s,
            },
            MetalType::Tex(..) => Type::Ptr {
                to: self.module.find(Type::Opaque("texture".into())),
                space: 1,
            },
            MetalType::Smp => Type::Ptr {
                to: self.module.find(Type::Opaque("sampler".into())),
                space: 2,
            },
        };
        self.module.find(t)
    }

    fn block(&mut self) -> u32 {
        self.body.blocks.push(Block {
            code: vec![],
            term: Term::Unreachable,
        });
        self.body.blocks.len() as u32 - 1
    }

    fn enter(&mut self, b: u32) {
        self.cur = b as usize;
        self.closed = false;
    }

    fn end(&mut self, term: Term) {
        if !self.closed {
            self.body.blocks[self.cur].term = term;
            self.closed = true;
        }
    }

    fn emit(&mut self, ty: u32, value_kind: ValueKind) -> u32 {
        if self.closed {
            let b = self.block();
            self.enter(b);
        }
        let i = self.body.add(ty, value_kind);
        self.body.blocks[self.cur].code.push(i);
        i
    }

    fn does(&mut self, t: &MetalType, v: ValueKind) -> u32 {
        let ty = self.lower_type(t);
        self.emit(ty, v)
    }

    fn int(&mut self, n: i64) -> u32 {
        let t = self.lower_type(&INT);
        self.body.add(t, ValueKind::Int(n as u32 as u64))
    }

    fn con(&mut self, scalar: Scalar, f: f64, i: u64) -> u32 {
        let t = self.lower_type(&MetalType::Num(scalar, 1, false));
        self.body.add(
            t,
            match scalar {
                F32 => ValueKind::Bits((f as f32).to_bits() as u64),
                F16 => ValueKind::Bits(super::emit::to_half(f) as u64),
                n => ValueKind::Int(if n.bits() == 64 {
                    i
                } else {
                    i & ((1 << n.bits()) - 1)
                }),
            },
        )
    }

    fn zero(&mut self, t: &MetalType) -> u32 {
        let ty = self.lower_type(t);
        self.body.add(ty, ValueKind::Null)
    }

    fn room(&mut self, metal_type: &MetalType) -> u32 {
        let e = self.lower_type(metal_type);
        let p = self.lower_type(&MetalType::Ptr(Box::new(metal_type.clone()), 0));
        let one = self.int(1);
        let i = self.body.add(p, ValueKind::Alloca(e, one));
        self.body.blocks[0].code.insert(0, i);
        i
    }

    fn gep(&mut self, of: &MetalType, p: u32, idx: Vec<u32>, to: &MetalType) -> u32 {
        let e = self.lower_type(of);
        let space =
            if let Type::Ptr { space, .. } = self.module.type_at(self.body.vals[p as usize].ty) {
                *space
            } else {
                0
            };
        self.does(
            &MetalType::Ptr(Box::new(to.clone()), space),
            ValueKind::Gep(e, p, idx),
        )
    }

    fn align(&mut self, t: &MetalType) -> u32 {
        let t = self.lower_type(t);
        self.module.layout(t).1 as u32
    }

    fn load(&mut self, p: u32, metal_type: &MetalType) -> u32 {
        if let MetalType::Num(scalar, k, true) = *metal_type {
            let e = MetalType::Num(scalar, 1, false);
            let r = MetalType::Num(scalar, k, false);
            let ty = self.lower_type(&r);
            let mut body = self.body.add(ty, ValueKind::Undef);
            for i in 0..k {
                let (z, i) = (self.int(0), self.int(i as i64));
                let q = self.gep(metal_type, p, vec![z, i], &e);
                let x = self.load(q, &e);
                body = self.emit(ty, ValueKind::Insert(body, x, i));
            }
            return body;
        }
        let a = self.align(metal_type);
        self.does(metal_type, ValueKind::Load(p, a))
    }

    fn store(&mut self, p: u32, metal_type: &MetalType, value: u32) -> Fallible<()> {
        if let MetalType::Num(scalar, k, true) = *metal_type {
            let e = MetalType::Num(scalar, 1, false);
            for i in 0..k {
                let x = self.part(value, &loose(metal_type), i);
                let (z, i) = (self.int(0), self.int(i as i64));
                let q = self.gep(metal_type, p, vec![z, i], &e);
                self.store(q, &e, x)?;
            }
            return Ok(());
        }
        let a = self.align(metal_type);
        self.emit(0, ValueKind::Store(p, value, a));
        Ok(())
    }

    fn part(&mut self, value: u32, metal_type: &MetalType, i: u32) -> u32 {
        let MetalType::Num(scalar, k, _) = *metal_type else {
            return value;
        };
        if k == 1 {
            return value;
        }
        let i = self.int(i as i64);
        self.does(
            &MetalType::Num(scalar, 1, false),
            ValueKind::Extract(value, i),
        )
    }

    fn gather(&mut self, scalar: Scalar, list: &[u32]) -> u32 {
        if list.len() == 1 {
            return list[0];
        }
        let ty = self.lower_type(&MetalType::Num(scalar, list.len() as u32, false));
        let mut body = self.body.add(ty, ValueKind::Undef);
        for (i, x) in list.iter().enumerate() {
            let i = self.int(i as i64);
            body = self.emit(ty, ValueKind::Insert(body, *x, i));
        }
        body
    }

    fn val(&mut self, expr: &Expr) -> u32 {
        match &expr.at {
            None => expr.value,
            Some((t, Pick::All)) => self.load(expr.value, t),
            Some((metal_type, Pick::Parts(list))) => {
                let v = self.load(expr.value, metal_type);
                let ty = self.lower_type(&expr.ty);
                self.emit(ty, ValueKind::Shuffle(v, v, list.clone()))
            }
            Some((t, Pick::One(i))) => {
                let v = self.load(expr.value, t);
                self.does(&expr.ty, ValueKind::Extract(v, *i))
            }
        }
    }

    fn set(&mut self, expr: &Expr, value: u32) -> Fallible<()> {
        match expr.at.clone() {
            None => self.bad("this cannot be assigned to"),
            Some((t, Pick::All)) => self.store(expr.value, &t, value),
            Some((metal_type, pick)) => {
                let mut x = self.load(expr.value, &metal_type);
                let ty = self.lower_type(&loose(&metal_type));
                match pick {
                    Pick::Parts(list) => {
                        for (i, k) in list.iter().enumerate() {
                            let y = self.part(value, &expr.ty, i as u32);
                            let k = self.int(*k as i64);
                            x = self.emit(ty, ValueKind::Insert(x, y, k));
                        }
                    }
                    Pick::One(i) => x = self.emit(ty, ValueKind::Insert(x, value, i)),
                    Pick::All => {}
                }
                self.store(expr.value, &metal_type, x)
            }
        }
    }

    fn give(metal_type: MetalType, value: u32) -> Expr {
        Expr {
            ty: loose(&metal_type),
            value: value,
            at: None,
        }
    }

    fn conv(&mut self, value: u32, from: &MetalType, to: &MetalType) -> Fallible<u32> {
        let (from, to) = (&loose(from), &loose(to));
        if from == to {
            return Ok(value);
        }
        let (MetalType::Num(scalar, j, _), MetalType::Num(b, k, _)) = (from.clone(), to.clone())
        else {
            if let (MetalType::Ptr(x, s), MetalType::Ptr(y, q)) = (from, to) {
                if x == y && s == q {
                    return Ok(value);
                }
            }
            return self.bad(format!(
                "cannot convert '{}' to '{}'",
                self.spell(from),
                self.spell(to)
            ));
        };
        if j == 1 && k > 1 {
            let x = self.conv(value, from, &MetalType::Num(b, 1, false))?;
            let ty = self.lower_type(to);
            let body = self.body.add(ty, ValueKind::Undef);
            let z = self.int(0);
            let x = self.emit(ty, ValueKind::Insert(body, x, z));
            return Ok(self.emit(ty, ValueKind::Shuffle(x, x, vec![0; k as usize])));
        }
        if j != k {
            return self.bad(format!(
                "cannot convert '{}' to '{}'",
                self.spell(from),
                self.spell(to)
            ));
        }
        let metal_type = &MetalType::Num(b, k, false);
        let how = if b == Bool {
            let z = self.zero(from);
            return Ok(self.does(
                metal_type,
                ValueKind::Cmp(if scalar.float() { 14 } else { 33 }, value, z, 0),
            ));
        } else if scalar.float() && b.float() {
            if scalar.bits() < b.bits() {
                Cast::FExt
            } else {
                Cast::FTrunc
            }
        } else if scalar.float() {
            if b.signed() {
                Cast::FToS
            } else {
                Cast::FToU
            }
        } else if b.float() {
            if scalar.signed() {
                Cast::SToF
            } else {
                Cast::UToF
            }
        } else if scalar.bits() == b.bits() {
            return Ok(value);
        } else if scalar.bits() > b.bits() {
            Cast::Trunc
        } else if scalar.signed() {
            Cast::SExt
        } else {
            Cast::ZExt
        };
        Ok(self.does(metal_type, ValueKind::Cast(how, value, 0)))
    }

    fn as_(&mut self, expr: &Expr, to: &MetalType) -> Fallible<u32> {
        if let (MetalType::Array(x, _), MetalType::Ptr(y, _), Some((_, Pick::All))) =
            (&expr.ty, to, &expr.at)
        {
            let (z, first) = (self.int(0), self.int(0));
            let p = self.gep(&expr.ty, expr.value, vec![z, first], x);
            if x == y {
                return self.conv(p, &self.pointer(p, x), to);
            }
        }
        let v = self.val(expr);
        self.conv(v, &expr.ty, to)
    }

    fn pointer(&self, value: u32, metal_type: &MetalType) -> MetalType {
        MetalType::Ptr(
            Box::new(metal_type.clone()),
            if let Type::Ptr { space, .. } = self.module.type_at(self.body.vals[value as usize].ty)
            {
                *space
            } else {
                0
            },
        )
    }

    fn common(&self, metal_types: &[&MetalType]) -> Fallible<MetalType> {
        let mut r: Option<(Scalar, u32)> = None;
        for metal_type in metal_types {
            let MetalType::Num(scalar, k, _) = **metal_type else {
                return self.bad(format!("'{}' in a calculation", self.spell(metal_type)));
            };
            r = Some(match r {
                None => (scalar, k),
                Some((a, j)) if j == k && j > 1 => {
                    if a == scalar {
                        (a, j)
                    } else {
                        return self.bad(format!(
                            "vectors of different types ('{}' and '{}')",
                            a.name(),
                            scalar.name()
                        ));
                    }
                }
                Some((a, j)) if j > 1 && k == 1 => (a, j),
                Some((_, 1)) if k > 1 => (scalar, k),
                Some((a, 1)) => (
                    if a.float() || scalar.float() {
                        a.max(scalar)
                    } else {
                        let (a, n) = (a.max(I32), scalar.max(I32));
                        a.max(n)
                    },
                    1,
                ),
                Some(_) => return self.bad("vectors of different sizes"),
            });
        }
        let (n, k) = r.unwrap_or((I32, 1));
        Ok(MetalType::Num(n, k, false))
    }

    fn stmt(&mut self) -> Fallible<()> {
        if self.eat("{") {
            self.names.push(HashMap::new());
            while !self.eat("}") {
                self.stmt()?;
            }
            self.names.pop();
            return Ok(());
        }
        if self.eat(";") {
            return Ok(());
        }
        if self.eat("if") {
            self.eat("constexpr");
            self.want("(")?;
            let c = self.truth()?;
            self.want(")")?;
            let (a, b) = (self.block(), self.block());
            self.end(Term::If(c, a, b));
            self.enter(a);
            self.inner()?;
            if self.eat("else") {
                let e = self.block();
                self.end(Term::Br(e));
                self.enter(b);
                self.inner()?;
                self.end(Term::Br(e));
                self.enter(e);
            } else {
                self.end(Term::Br(b));
                self.enter(b);
            }
            return Ok(());
        }
        if self.eat("while") {
            self.want("(")?;
            let (h, b, e) = (self.block(), self.block(), self.block());
            self.end(Term::Br(h));
            self.enter(h);
            let c = self.truth()?;
            self.want(")")?;
            self.end(Term::If(c, b, e));
            self.enter(b);
            self.loops.push((e, h));
            self.inner()?;
            self.loops.pop();
            self.end(Term::Br(h));
            self.enter(e);
            return Ok(());
        }
        if self.eat("do") {
            let (b, h, e) = (self.block(), self.block(), self.block());
            self.end(Term::Br(b));
            self.enter(b);
            self.loops.push((e, h));
            self.inner()?;
            self.loops.pop();
            self.end(Term::Br(h));
            self.enter(h);
            self.want("while")?;
            self.want("(")?;
            let c = self.truth()?;
            self.want(")")?;
            self.want(";")?;
            self.end(Term::If(c, b, e));
            self.enter(e);
            return Ok(());
        }
        if self.eat("for") {
            self.want("(")?;
            self.names.push(HashMap::new());
            if !self.eat(";") {
                if self.typed() {
                    self.variables()?;
                } else {
                    self.expr()?;
                    self.want(";")?;
                }
            }
            let (h, b, s, e) = (self.block(), self.block(), self.block(), self.block());
            self.end(Term::Br(h));
            self.enter(h);
            if self.next_is(";") {
                self.end(Term::Br(b));
            } else {
                let c = self.truth()?;
                self.end(Term::If(c, b, e));
            }
            self.want(";")?;

            let step = self.place;
            let mut deep = 0;
            while deep > 0 || !self.next_is(")") {
                match self.tokens[self.place].kind {
                    TokenKind::P("(") => deep += 1,
                    TokenKind::P(")") => deep -= 1,
                    TokenKind::End => return self.bad("expected ')'"),
                    _ => {}
                }
                self.place += 1;
            }
            self.place += 1;
            self.enter(b);
            self.loops.push((e, s));
            self.inner()?;
            self.loops.pop();
            self.end(Term::Br(s));
            self.enter(s);
            let after = std::mem::replace(&mut self.place, step);
            if !self.next_is(")") {
                self.expr()?;
            }
            self.place = after;
            self.end(Term::Br(h));
            self.enter(e);
            self.names.pop();
            return Ok(());
        }
        if self.eat("return") {
            let metal_type = self.ret.clone();
            if self.eat(";") {
                if metal_type != MetalType::Void {
                    return self.bad("a value is missing");
                }
                self.end(Term::Ret(None));
                return Ok(());
            }
            if metal_type == MetalType::Void {
                return self.bad("this function gives no value");
            }
            let value = if self.next_is("{") {
                let p = self.room(&metal_type);
                self.braces(&metal_type, p)?;
                self.load(p, &metal_type)
            } else {
                let e = self.expr()?;
                self.as_(&e, &metal_type)?
            };
            let v = if let MetalType::Num(scalar, k, true) = metal_type {
                let p = self.room(&metal_type);
                self.store(p, &MetalType::Num(scalar, k, true), value)?;
                let ty = self.lower_type(&metal_type);
                self.emit(ty, ValueKind::Load(p, 4))
            } else {
                value
            };
            self.want(";")?;
            if self.closed {
                let b = self.block();
                self.enter(b);
            }
            self.end(Term::Ret(Some(v)));
            return Ok(());
        }
        for (w, k) in [("break", 0), ("continue", 1)] {
            if self.eat(w) {
                self.want(";")?;
                let Some(loops) = self.loops.last().copied() else {
                    return self.bad(format!("'{w}' outside of a loop"));
                };
                self.end(Term::Br(if k == 0 { loops.0 } else { loops.1 }));
                return Ok(());
            }
        }
        for w in [
            "switch", "goto", "case", "default", "typedef", "using", "struct", "asm",
        ] {
            if self.next_is(w) {
                return self.bad(format!("'{w}' is not supported here"));
            }
        }
        if self.typed() && !self.ahead(1, "(") {
            return self.variables();
        }
        self.expr()?;
        self.want(";")
    }

    fn inner(&mut self) -> Fallible<()> {
        self.names.push(HashMap::new());
        let r = self.stmt();
        self.names.pop();
        r
    }

    fn truth(&mut self) -> Fallible<u32> {
        let e = self.expr()?;
        self.as_(&e, &BOOL)
    }

    fn variables(&mut self) -> Fallible<()> {
        let (metal_type, space, by_ref) = self.decl()?;
        loop {
            let identifier = self.identifier()?;
            let bind = if let Some(t) = &metal_type {
                let sizes = self.sizes(t.clone())?;
                if by_ref {
                    self.want("=")?;
                    let expr = self.assign()?;
                    let Some((x, Pick::All)) = expr.at else {
                        return self.bad("a reference to something that has no place");
                    };
                    if x != sizes {
                        return self.bad("a reference of another type");
                    }
                    Bind::At(sizes, expr.value)
                } else if matches!(
                    sizes,
                    MetalType::Ptr(..) | MetalType::Tex(..) | MetalType::Smp
                ) {
                    self.want("=")?;
                    let e = self.assign()?;
                    let v = self.as_(&e, &sizes)?;
                    Bind::Is(sizes, v)
                } else if space == Some(3) {
                    let ty = self.lower_type(&sizes);
                    self.module.globals.push(Global {
                        name: identifier.clone(),
                        ty,
                        space: 3,
                        init: NONE,
                        raw: None,
                    });
                    let p = self.lower_type(&MetalType::Ptr(Box::new(sizes.clone()), 3));
                    self.module.vals.push(Val {
                        ty: p,
                        kind: ValueKind::Global(self.module.globals.len() as u32 - 1),
                    });
                    if self.module.vals.len() <= BASE {
                        let i = self.module.vals.len() - 1;
                        self.body.vals[i] = self.module.vals[i].clone();
                    }
                    Bind::At(sizes, self.module.vals.len() as u32 - 1)
                } else {
                    let p = self.room(&sizes);
                    if self.next_is("{") || self.next_is("=") && self.ahead(1, "{") {
                        self.eat("=");
                        self.braces(&sizes, p)?;
                    } else if self.eat("=") {
                        let e = self.assign()?;
                        let v = self.as_(&e, &sizes)?;
                        self.store(p, &sizes, v)?;
                    } else if self.eat("(") {
                        let l = self.args()?;
                        let e = self.build(&sizes, l)?;
                        self.store(p, &sizes, e.value)?;
                    }
                    Bind::At(sizes, p)
                }
            } else {
                self.want("=")?;
                let expr = self.assign()?;
                let value = self.val(&expr);
                if matches!(
                    expr.ty,
                    MetalType::Ptr(..) | MetalType::Tex(..) | MetalType::Smp
                ) {
                    Bind::Is(expr.ty, value)
                } else {
                    let p = self.room(&expr.ty);
                    self.store(p, &expr.ty, value)?;
                    Bind::At(expr.ty, p)
                }
            };
            self.names.last_mut().unwrap().insert(identifier, bind);
            if !self.eat(",") {
                break;
            }
        }
        self.want(";")
    }

    fn braces(&mut self, metal_type: &MetalType, p: u32) -> Fallible<()> {
        self.want("{")?;
        let z = self.zero(&loose(metal_type));
        self.store(p, metal_type, z)?;
        if let MetalType::Num(..) | MetalType::Mat(..) = metal_type {
            let mut exprs = vec![];
            while !self.eat("}") {
                exprs.push(self.assign()?);
                if !self.next_is("}") {
                    self.want(",")?;
                }
            }
            if !exprs.is_empty() {
                let e = self.build(metal_type, exprs)?;
                self.store(p, metal_type, e.value)?;
            }
            return Ok(());
        }
        let mut i = 0;
        while !self.eat("}") {
            let e = match metal_type {
                MetalType::Struct(s) => self.structs[*s].members.get(i).map(|m| m.ty.clone()),
                MetalType::Array(e, n) if i < *n as usize => Some((**e).clone()),
                _ => None,
            };
            let Some(e) = e else {
                return self.bad("too many values");
            };
            let (z, k) = (self.int(0), self.int(i as i64));
            let q = self.gep(metal_type, p, vec![z, k], &e);
            if self.next_is("{") {
                self.braces(&e, q)?;
            } else {
                let x = self.assign()?;
                let v = self.as_(&x, &e)?;
                self.store(q, &e, v)?;
            }
            i += 1;
            if !self.next_is("}") {
                self.want(",")?;
            }
        }
        Ok(())
    }

    fn expr(&mut self) -> Fallible<Expr> {
        let mut expr = self.assign()?;
        while self.eat(",") {
            expr = self.assign()?;
        }
        Ok(expr)
    }

    fn args(&mut self) -> Fallible<Vec<Expr>> {
        let mut exprs = vec![];
        while !self.eat(")") {
            exprs.push(self.assign()?);
            if !self.next_is(")") {
                self.want(",")?;
            }
        }
        Ok(exprs)
    }

    fn assign(&mut self) -> Fallible<Expr> {
        let expr = self.choice()?;
        if self.eat("=") {
            let b = self.assign()?;
            let v = self.as_(&b, &expr.ty)?;
            self.set(&expr, v)?;
            return Ok(expr);
        }
        for (text, out) in [
            ("+=", "+"),
            ("-=", "-"),
            ("*=", "*"),
            ("/=", "/"),
            ("%=", "%"),
            ("&=", "&"),
            ("|=", "|"),
            ("^=", "^"),
            ("<<=", "<<"),
            (">>=", ">>"),
        ] {
            if self.eat(text) {
                let b = self.assign()?;
                let r = self.calc(out, &expr, &b)?;
                let v = self.as_(&r, &expr.ty)?;
                self.set(&expr, v)?;
                return Ok(expr);
            }
        }
        Ok(expr)
    }

    fn choice(&mut self) -> Fallible<Expr> {
        let binary = self.binary(0)?;
        if !self.eat("?") {
            return Ok(binary);
        }
        let c = self.as_(&binary, &BOOL)?;
        let (a, b, e) = (self.block(), self.block(), self.block());
        self.end(Term::If(c, a, b));
        self.enter(a);
        let x = self.expr()?;
        let vx = self.val(&x);
        let current = self.cur;
        self.want(":")?;
        self.enter(b);
        let y = self.assign()?;
        let vy = self.val(&y);
        let b = self.cur;
        let metal_type = if loose(&x.ty) == loose(&y.ty) {
            loose(&x.ty)
        } else {
            self.common(&[&x.ty, &y.ty])?
        };
        if matches!(metal_type, MetalType::Ptr(..)) {
            return self.bad("a choice between pointers is not supported");
        }
        let p = self.room(&metal_type);
        for (at, value, f) in [(current, vx, &x.ty), (b, vy, &y.ty)] {
            self.enter(at as u32);
            let v = self.conv(value, f, &metal_type)?;
            self.store(p, &metal_type, v)?;
            self.end(Term::Br(e));
        }
        self.enter(e);
        let v = self.load(p, &metal_type);
        Ok(Self::give(metal_type, v))
    }

    fn binary(&mut self, level: usize) -> Fallible<Expr> {
        const LEVELS: [&[&str]; 10] = [
            &["||"],
            &["&&"],
            &["|"],
            &["^"],
            &["&"],
            &["==", "!="],
            &["<", ">", "<=", ">="],
            &["<<", ">>"],
            &["+", "-"],
            &["*", "/", "%"],
        ];
        if level == LEVELS.len() {
            return self.unary();
        }
        let mut binary = self.binary(level + 1)?;
        while let Some(out) = LEVELS[level].iter().copied().find(|o| self.next_is(o)) {
            self.place += 1;
            if level < 2 {
                let value = self.as_(&binary, &BOOL)?;
                let p = self.room(&BOOL);
                self.store(p, &BOOL, value)?;
                let (r, e) = (self.block(), self.block());
                self.end(if level == 0 {
                    Term::If(value, e, r)
                } else {
                    Term::If(value, r, e)
                });
                self.enter(r);
                let expr = self.binary(level + 1)?;
                let v = self.as_(&expr, &BOOL)?;
                self.store(p, &BOOL, v)?;
                self.end(Term::Br(e));
                self.enter(e);
                let v = self.load(p, &BOOL);
                binary = Self::give(BOOL, v);
                continue;
            }
            let b = self.binary(level + 1)?;
            binary = self.calc(out, &binary, &b)?;
        }
        Ok(binary)
    }

    fn calc(&mut self, out: &str, expr: &Expr, b: &Expr) -> Fallible<Expr> {
        if let MetalType::Ptr(metal_type, _) = &expr.ty {
            let MetalType::Num(scalar, 1, _) = b.ty else {
                return self.bad("only whole numbers can be added to pointers");
            };
            if scalar.float() || !matches!(out, "+" | "-") {
                return self.bad("only whole numbers can be added to pointers");
            }
            let p = self.val(expr);
            let mut i = self.as_(b, &MetalType::Num(I64, 1, false))?;
            if out == "-" {
                let constant = self.con(I64, 0.0, 0);
                i = self.does(
                    &MetalType::Num(I64, 1, false),
                    ValueKind::Bin(Bin::Sub, constant, i, 0),
                );
            }
            let value = self.gep(metal_type, p, vec![i], metal_type);
            return Ok(Expr {
                ty: expr.ty.clone(),
                value: value,
                at: None,
            });
        }
        if matches!(expr.ty, MetalType::Mat(..)) || matches!(b.ty, MetalType::Mat(..)) {
            return self.matrix(out, expr, b);
        }
        let metal_type = if matches!(out, "<<" | ">>") {
            let MetalType::Num(scalar, k, _) = expr.ty else {
                return self.bad("a shift of something that is no number");
            };
            MetalType::Num(if k == 1 { scalar.max(I32) } else { scalar }, k, false)
        } else {
            self.common(&[&expr.ty, &b.ty])?
        };
        let MetalType::Num(mut scalar, k, _) = metal_type else {
            unreachable!()
        };
        let logic = matches!(out, "&" | "|" | "^" | "==" | "!=");
        if scalar == Bool && !logic {
            scalar = I32;
        }
        let t = MetalType::Num(scalar, k, false);
        let (x, y) = (self.as_(expr, &t)?, self.as_(b, &t)?);
        let float = scalar.float();
        if let Some(i) = ["==", "!=", ">", ">=", "<", "<="]
            .iter()
            .position(|x| *x == out)
        {
            let c = if float {
                [1, 14, 2, 3, 4, 5][i]
            } else if i < 2 {
                32 + i as u32
            } else {
                32 + i as u32 + if scalar.signed() { 4 } else { 0 }
            };
            let r = MetalType::Num(Bool, k, false);
            let v = self.does(&r, ValueKind::Cmp(c, x, y, float as u32));
            return Ok(Self::give(r, v));
        }
        if float && !matches!(out, "+" | "-" | "*" | "/") {
            return self.bad(format!("'{out}' with '{}'", self.spell(&t)));
        }
        let signed = scalar.signed();
        let bin = match out {
            "+" => Bin::Add,
            "-" => Bin::Sub,
            "*" => Bin::Mul,
            "/" => {
                if signed || float {
                    Bin::SDiv
                } else {
                    Bin::UDiv
                }
            }
            "%" => {
                if signed {
                    Bin::SRem
                } else {
                    Bin::URem
                }
            }
            "<<" => Bin::Shl,
            ">>" => {
                if signed {
                    Bin::AShr
                } else {
                    Bin::LShr
                }
            }
            "&" => Bin::And,
            "|" => Bin::Or,
            _ => Bin::Xor,
        };
        let v = self.does(&t, ValueKind::Bin(bin, x, y, if float { FAST } else { 0 }));
        Ok(Self::give(t, v))
    }

    fn column(&mut self, m: u32, r: u32, i: u32) -> u32 {
        self.does(
            &MetalType::Num(F32, r, false),
            ValueKind::ExtractVal(m, vec![i]),
        )
    }

    fn columns(&mut self, metal_type: &MetalType, list: &[u32]) -> u32 {
        let ty = self.lower_type(metal_type);
        let mut body = self.body.add(ty, ValueKind::Undef);
        for (i, c) in list.iter().enumerate() {
            body = self.emit(ty, ValueKind::InsertVal(body, *c, vec![i as u32]));
        }
        body
    }

    fn matrix(&mut self, out: &str, expr: &Expr, b: &Expr) -> Fallible<Expr> {
        let (x, y) = (self.val(expr), self.val(b));
        let fast = |c: &mut Compiler, t: &MetalType, k: Bin, p: u32, q: u32| {
            c.does(t, ValueKind::Bin(k, p, q, FAST))
        };
        Ok(match (&expr.ty, &b.ty) {
            (MetalType::Mat(c, r), MetalType::Num(n, k, _))
                if out == "*" && k == c && n.float() =>
            {
                let value = self.conv(y, &b.ty, &MetalType::Num(F32, *c, false))?;
                let r = self.turn(x, *c, *r, value)?;
                let MetalType::Mat(_, r_) = expr.ty else {
                    unreachable!()
                };
                Self::give(MetalType::Num(F32, r_, false), r)
            }
            (MetalType::Num(n, k, _), MetalType::Mat(c, r))
                if out == "*" && k == r && n.float() =>
            {
                let value = self.conv(x, &expr.ty, &MetalType::Num(F32, *r, false))?;
                let mut list = vec![];
                for i in 0..*c {
                    let column = self.column(y, *r, i);
                    list.push(self.air(
                        "dot",
                        &MetalType::Num(F32, *r, false),
                        "",
                        &FLOAT,
                        vec![value, column],
                    ));
                }
                let v = self.gather(F32, &list);
                Self::give(MetalType::Num(F32, *c, false), v)
            }
            (MetalType::Mat(c, r), MetalType::Mat(d, s)) if out == "*" && c == s => {
                let mut list = vec![];
                for i in 0..*d {
                    let q = self.column(y, *s, i);
                    list.push(self.turn(x, *c, *r, q)?);
                }
                let t = MetalType::Mat(*d, *r);
                let v = self.columns(&t, &list);
                Self::give(t, v)
            }
            (MetalType::Mat(c, r), MetalType::Mat(..))
                if expr.ty == b.ty && matches!(out, "+" | "-") =>
            {
                let metal_type = MetalType::Num(F32, *r, false);
                let mut list = vec![];
                for i in 0..*c {
                    let (p, q) = (self.column(x, *r, i), self.column(y, *r, i));
                    list.push(fast(
                        self,
                        &metal_type,
                        if out == "+" { Bin::Add } else { Bin::Sub },
                        p,
                        q,
                    ));
                }
                let v = self.columns(&expr.ty, &list);
                Self::give(expr.ty.clone(), v)
            }
            (MetalType::Mat(c, r), MetalType::Num(_, 1, _))
            | (MetalType::Num(_, 1, _), MetalType::Mat(c, r))
                if out == "*" =>
            {
                let metal_type = MetalType::Num(F32, *r, false);
                let (m, s, st, mt) = if matches!(expr.ty, MetalType::Mat(..)) {
                    (x, y, &b.ty, &expr.ty)
                } else {
                    (y, x, &expr.ty, &b.ty)
                };
                let s = self.conv(s, st, &metal_type)?;
                let mut list = vec![];
                for i in 0..*c {
                    let p = self.column(m, *r, i);
                    list.push(fast(self, &metal_type, Bin::Mul, p, s));
                }
                let v = self.columns(mt, &list);
                Self::give(mt.clone(), v)
            }
            _ => {
                return self.bad(format!(
                    "'{}' {out} '{}'",
                    self.spell(&expr.ty),
                    self.spell(&b.ty)
                ))
            }
        })
    }

    fn turn(&mut self, m: u32, c: u32, r: u32, value: u32) -> Fallible<u32> {
        let metal_type = MetalType::Num(F32, r, false);
        let vt = MetalType::Num(F32, c, false);
        let mut sum = None;
        for i in 0..c {
            let x = self.part(value, &vt, i);
            let x = self.conv(x, &FLOAT, &metal_type)?;
            let column = self.column(m, r, i);
            let y = self.does(&metal_type, ValueKind::Bin(Bin::Mul, column, x, FAST));
            sum = Some(match sum {
                None => y,
                Some(s) => self.does(&metal_type, ValueKind::Bin(Bin::Add, s, y, FAST)),
            });
        }
        Ok(sum.unwrap())
    }

    fn unary(&mut self) -> Fallible<Expr> {
        if self.next_is("(") {
            let place = self.place;
            self.place += 1;
            if self.typed() {
                let (metal_type, _, _) = self.decl()?;
                if let (Some(t), true) = (metal_type, self.eat(")")) {
                    let expr = self.unary()?;
                    if let (MetalType::Ptr(..), MetalType::Ptr(..)) = (&t, &expr.ty) {
                        let value = self.val(&expr);
                        let v = self.does(&t, ValueKind::Cast(Cast::Bit, value, 0));
                        return Ok(Expr {
                            ty: t,
                            value: v,
                            at: None,
                        });
                    }
                    return self.build(&t, vec![expr]);
                }
            }
            self.place = place;
        }
        for out in ["++", "--"] {
            if self.eat(out) {
                let expr = self.unary()?;
                let one = Expr {
                    ty: INT,
                    value: self.int(1),
                    at: None,
                };
                let r = self.calc(&out[..1], &expr, &one)?;
                let v = self.as_(&r, &expr.ty)?;
                self.set(&expr, v)?;
                return Ok(expr);
            }
        }
        if self.eat("+") {
            return self.unary();
        }
        if self.eat("*") {
            let expr = self.unary()?;
            let MetalType::Ptr(metal_type, _) = &expr.ty else {
                return self.bad("'*' needs a pointer");
            };
            let value = self.val(&expr);
            return Ok(Expr {
                ty: loose(metal_type),
                value: value,
                at: Some(((**metal_type).clone(), Pick::All)),
            });
        }
        if self.eat("&") {
            let expr = self.unary()?;
            let Some((metal_type, Pick::All)) = expr.at else {
                return self.bad("'&' needs something that has a place");
            };
            let space = if let Type::Ptr { space, .. } =
                self.module.type_at(self.body.vals[expr.value as usize].ty)
            {
                *space
            } else {
                0
            };
            return Ok(Expr {
                ty: MetalType::Ptr(Box::new(metal_type), space),
                value: expr.value,
                at: None,
            });
        }
        if self.eat("-") {
            let expr = self.unary()?;
            let MetalType::Num(scalar, k, _) = expr.ty else {
                return self.bad("'-' needs a number");
            };
            let metal_type =
                MetalType::Num(if k == 1 { scalar.max(I32) } else { scalar }, k, false);
            let value = self.as_(&expr, &metal_type)?;
            let v = if scalar.float() {
                self.does(&metal_type, ValueKind::Neg(value, FAST))
            } else {
                let z = self.zero(&metal_type);
                self.does(&metal_type, ValueKind::Bin(Bin::Sub, z, value, 0))
            };
            return Ok(Self::give(metal_type, v));
        }
        if self.eat("!") {
            let expr = self.unary()?;
            let MetalType::Num(_, k, _) = expr.ty else {
                return self.bad("'!' needs a number");
            };
            let metal_type = MetalType::Num(Bool, k, false);
            let value = self.as_(&expr, &metal_type)?;
            let z = self.zero(&metal_type);
            let v = self.does(&metal_type, ValueKind::Cmp(32, value, z, 0));
            return Ok(Self::give(metal_type, v));
        }
        if self.eat("~") {
            let expr = self.unary()?;
            let MetalType::Num(scalar, k, _) = expr.ty else {
                return self.bad("'~' needs a number");
            };
            if scalar.float() {
                return self.bad("'~' needs a whole number");
            }
            let n = if k == 1 { scalar.max(I32) } else { scalar };
            let metal_type = MetalType::Num(n, k, false);
            let value = self.as_(&expr, &metal_type)?;
            let constant = self.con(n, 0.0, !0);
            let m = self.conv(constant, &MetalType::Num(n, 1, false), &metal_type)?;
            let v = self.does(&metal_type, ValueKind::Bin(Bin::Xor, value, m, 0));
            return Ok(Self::give(metal_type, v));
        }
        self.postfix()
    }

    fn postfix(&mut self) -> Fallible<Expr> {
        let mut expr = self.primary()?;
        loop {
            if self.eat("[") {
                let i = self.expr()?;
                self.want("]")?;
                let MetalType::Num(scalar, 1, _) = i.ty else {
                    return self.bad("an index needs a whole number");
                };
                if scalar.float() {
                    return self.bad("an index needs a whole number");
                }
                expr = match expr.ty.clone() {
                    MetalType::Ptr(metal_type, _) => {
                        let p = self.val(&expr);
                        let i = self.as_(
                            &i,
                            &MetalType::Num(if scalar.signed() { I64 } else { U64 }, 1, false),
                        )?;
                        let value = self.gep(&metal_type, p, vec![i], &metal_type);
                        Expr {
                            ty: loose(&metal_type),
                            value: value,
                            at: Some((*metal_type, Pick::All)),
                        }
                    }
                    MetalType::Array(..) | MetalType::Mat(..) => {
                        let x = if let MetalType::Array(x, _) = &expr.ty {
                            (**x).clone()
                        } else if let MetalType::Mat(_, r) = expr.ty {
                            MetalType::Num(F32, r, false)
                        } else {
                            unreachable!()
                        };
                        let p = if let Some((_, Pick::All)) = expr.at {
                            expr.value
                        } else {
                            let p = self.room(&expr.ty);
                            let v = self.val(&expr);
                            self.store(p, &expr.ty, v)?;
                            p
                        };
                        let i = self.as_(
                            &i,
                            &MetalType::Num(if scalar.signed() { I32 } else { U32 }, 1, false),
                        )?;
                        let z = self.int(0);
                        let value = self.gep(&expr.ty, p, vec![z, i], &x);
                        Expr {
                            ty: loose(&x),
                            value: value,
                            at: Some((x, Pick::All)),
                        }
                    }
                    MetalType::Num(n, k, _) if k > 1 => {
                        let i = self.as_(&i, &UINT)?;
                        let metal_type = MetalType::Num(n, 1, false);
                        if let Some((b, Pick::All)) = &expr.at {
                            Expr {
                                ty: metal_type,
                                value: expr.value,
                                at: Some((b.clone(), Pick::One(i))),
                            }
                        } else {
                            let value = self.val(&expr);
                            let v = self.does(&metal_type, ValueKind::Extract(value, i));
                            Expr {
                                ty: metal_type,
                                value: v,
                                at: None,
                            }
                        }
                    }
                    t => return self.bad(format!("an index into '{}'", self.spell(&t))),
                };
                continue;
            }
            let arrow = self.eat("->");
            if arrow || self.eat(".") {
                if arrow {
                    let MetalType::Ptr(metal_type, _) = &expr.ty else {
                        return self.bad("'->' needs a pointer");
                    };
                    let value = self.val(&expr);
                    expr = Expr {
                        ty: loose(metal_type),
                        value: value,
                        at: Some(((**metal_type).clone(), Pick::All)),
                    };
                }
                let identifier = self.identifier()?;
                expr = match expr.ty.clone() {
                    MetalType::Struct(s) => {
                        let Some(i) = self.structs[s]
                            .members
                            .iter()
                            .position(|m| m.name == identifier)
                        else {
                            return self.bad(format!(
                                "no member '{identifier}' in '{}'",
                                self.structs[s].name
                            ));
                        };
                        let metal_type = self.structs[s].members[i].ty.clone();
                        if expr.at.is_some() {
                            let (z, i) = (self.int(0), self.int(i as i64));
                            let value = self.gep(&expr.ty, expr.value, vec![z, i], &metal_type);
                            Expr {
                                ty: loose(&metal_type),
                                value: value,
                                at: Some((metal_type, Pick::All)),
                            }
                        } else {
                            let p = self.room(&expr.ty);
                            self.store(p, &expr.ty, expr.value)?;
                            let (z, i) = (self.int(0), self.int(i as i64));
                            let value = self.gep(&expr.ty, p, vec![z, i], &metal_type);
                            Expr {
                                ty: loose(&metal_type),
                                value: value,
                                at: Some((metal_type, Pick::All)),
                            }
                        }
                    }
                    MetalType::Num(scalar, c, _) => {
                        let list: Option<Vec<u32>> = identifier
                            .chars()
                            .map(|x| {
                                "xyzw"
                                    .find(x)
                                    .or("rgba".find(x))
                                    .map(|i| i as u32)
                                    .filter(|i| *i < c)
                            })
                            .collect();
                        let Some(l) = list.filter(|l| (1..=4).contains(&l.len())) else {
                            return self.bad(format!(
                                "no part '{identifier}' in '{}'",
                                self.spell(&expr.ty)
                            ));
                        };
                        let metal_type = MetalType::Num(scalar, l.len() as u32, false);
                        let from = match &expr.at {
                            Some((b, Pick::All)) => Some((b.clone(), l.clone())),
                            Some((b, Pick::Parts(p))) => {
                                Some((b.clone(), l.iter().map(|i| p[*i as usize]).collect()))
                            }
                            _ => None,
                        };
                        if let Some((b, l)) = from {
                            if let (1, MetalType::Num(_, k, _)) = (l.len(), &b) {
                                if *k == 1 {
                                    continue;
                                }
                                let i = self.int(l[0] as i64);
                                Expr {
                                    ty: metal_type,
                                    value: expr.value,
                                    at: Some((b, Pick::One(i))),
                                }
                            } else {
                                Expr {
                                    ty: metal_type,
                                    value: expr.value,
                                    at: Some((b, Pick::Parts(l))),
                                }
                            }
                        } else {
                            let value = self.val(&expr);
                            if l.len() == 1 {
                                let v = self.part(value, &expr.ty, l[0]);
                                Expr {
                                    ty: metal_type,
                                    value: v,
                                    at: None,
                                }
                            } else {
                                let v = if c == 1 {
                                    let w = MetalType::Num(scalar, 2, false);
                                    self.conv(value, &expr.ty, &w)?
                                } else {
                                    value
                                };
                                let v = self.does(&metal_type, ValueKind::Shuffle(v, v, l));
                                Expr {
                                    ty: metal_type,
                                    value: v,
                                    at: None,
                                }
                            }
                        }
                    }
                    MetalType::Tex(..) => {
                        self.want("(")?;
                        let l = self.args()?;
                        self.texture(&expr, &identifier, l)?
                    }
                    t => return self.bad(format!("'.{identifier}' of '{}'", self.spell(&t))),
                };
                continue;
            }
            let out = if self.eat("++") {
                "+"
            } else if self.eat("--") {
                "-"
            } else {
                break;
            };
            let old = self.val(&expr);
            let old = Expr {
                ty: expr.ty.clone(),
                value: old,
                at: None,
            };
            let one = Expr {
                ty: INT,
                value: self.int(1),
                at: None,
            };
            let r = self.calc(out, &old, &one)?;
            let v = self.as_(&r, &expr.ty)?;
            self.set(&expr, v)?;
            expr = old;
        }
        Ok(expr)
    }

    fn build(&mut self, metal_type: &MetalType, exprs: Vec<Expr>) -> Fallible<Expr> {
        let t = loose(metal_type);
        if exprs.is_empty() {
            let v = self.zero(&t);
            return Ok(Self::give(t, v));
        }
        match t {
            MetalType::Num(scalar, k, _) => {
                if exprs.len() == 1 {
                    let v = self.as_(&exprs[0], &t)?;
                    return Ok(Self::give(t, v));
                }
                let mut c = vec![];
                let one = MetalType::Num(scalar, 1, false);
                for expr in &exprs {
                    let MetalType::Num(m, j, _) = expr.ty else {
                        return self.bad(format!("'{}' in a vector", self.spell(&expr.ty)));
                    };
                    let value = self.val(expr);
                    for i in 0..j {
                        let x = self.part(value, &expr.ty, i);
                        c.push(self.conv(x, &MetalType::Num(m, 1, false), &one)?);
                    }
                }
                if c.len() != k as usize {
                    return self.bad(format!("'{}' from {} numbers", self.spell(&t), c.len()));
                }
                let v = self.gather(scalar, &c);
                Ok(Self::give(t, v))
            }
            MetalType::Mat(c, r) => {
                if exprs.len() == 1 && exprs[0].ty == t {
                    let v = self.val(&exprs[0]);
                    return Ok(Self::give(t, v));
                }
                let mut n = vec![];
                for expr in &exprs {
                    let MetalType::Num(scalar, j, _) = expr.ty else {
                        return self.bad("a matrix is built from numbers or columns");
                    };
                    let value = self.val(expr);
                    for i in 0..j {
                        let x = self.part(value, &expr.ty, i);
                        n.push(self.conv(x, &MetalType::Num(scalar, 1, false), &FLOAT)?);
                    }
                }
                if n.len() == 1 {
                    let constant = self.con(F32, 0.0, 0);
                    let d = n[0];
                    n = (0..c * r)
                        .map(|i| if i / r == i % r { d } else { constant })
                        .collect();
                }
                if n.len() != (c * r) as usize {
                    return self.bad(format!("'{}' from {} numbers", self.spell(&t), n.len()));
                }
                let l: Vec<u32> = n.chunks(r as usize).map(|x| self.gather(F32, x)).collect();
                let v = self.columns(&t, &l);
                Ok(Self::give(t, v))
            }
            _ => {
                if exprs.len() == 1 {
                    let v = self.as_(&exprs[0], &t)?;
                    Ok(Self::give(t, v))
                } else {
                    self.bad(format!("'{}' cannot be built like this", self.spell(&t)))
                }
            }
        }
    }

    fn primary(&mut self) -> Fallible<Expr> {
        if let TokenKind::Num(scalar, f, i) = self.tokens[self.place].kind {
            self.place += 1;
            let v = self.con(scalar, f, i);
            return Ok(Self::give(MetalType::Num(scalar, 1, false), v));
        }
        if self.eat("(") {
            let e = self.expr()?;
            self.want(")")?;
            return Ok(e);
        }
        if !matches!(self.tokens[self.place].kind, TokenKind::Id(_)) {
            return self.bad(format!("expected an expression before {}", self.here()));
        }
        if self.next_is("as_type") {
            self.place += 1;
            self.want("<")?;
            let (metal_type, _, _) = self.decl()?;
            self.want(">")?;
            self.want("(")?;
            let expr = self.expr()?;
            self.want(")")?;
            let (Some(t @ MetalType::Num(scalar, j, _)), MetalType::Num(b, k, _)) =
                (metal_type, &expr.ty)
            else {
                return self.bad("as_type needs numbers");
            };
            if scalar.bits() * j != b.bits() * k {
                return self.bad("as_type needs types of the same size");
            }
            let v = self.val(&expr);
            let v = self.does(&t, ValueKind::Cast(Cast::Bit, v, 0));
            return Ok(Self::give(t, v));
        }
        let identifier = self.identifier()?;
        let bound = self
            .names
            .iter()
            .rev()
            .find_map(|s| s.get(&identifier))
            .cloned();
        if let Some(bind) = bound {
            return Ok(match bind {
                Bind::At(metal_type, p) => Expr {
                    ty: loose(&metal_type),
                    value: p,
                    at: Some((metal_type, Pick::All)),
                },
                Bind::Is(metal_type, value) => Expr {
                    ty: metal_type,
                    value: value,
                    at: None,
                },
            });
        }
        if let Some((metal_type, at)) = self.consts.get(&identifier).cloned() {
            let after = std::mem::replace(&mut self.place, at);
            let p = self.room(&metal_type);
            if self.next_is("{") {
                self.braces(&metal_type, p)?;
            } else {
                let e = self.assign()?;
                let v = self.as_(&e, &metal_type)?;
                self.store(p, &metal_type, v)?;
            }
            self.place = after;
            return Ok(Expr {
                ty: loose(&metal_type),
                value: p,
                at: Some((metal_type, Pick::All)),
            });
        }
        match identifier.as_str() {
            "true" | "false" => {
                let v = self.con(Bool, 0.0, (identifier == "true") as u64);
                return Ok(Self::give(BOOL, v));
            }
            _ => {}
        }
        let f = match identifier.as_str() {
            "M_PI_F" => std::f64::consts::PI,
            "M_PI_2_F" => std::f64::consts::FRAC_PI_2,
            "M_1_PI_F" => std::f64::consts::FRAC_1_PI,
            "M_E_F" => std::f64::consts::E,
            "M_SQRT2_F" => std::f64::consts::SQRT_2,
            "INFINITY" | "HUGE_VALF" => f64::INFINITY,
            "NAN" => f64::NAN,
            "FLT_MAX" | "MAXFLOAT" => f32::MAX as f64,
            "FLT_MIN" => f32::MIN_POSITIVE as f64,
            "FLT_EPSILON" => f32::EPSILON as f64,
            _ => 0.0,
        };
        if f != 0.0 {
            let v = self.con(F32, f, 0);
            return Ok(Self::give(FLOAT, v));
        }
        let k = match identifier.as_str() {
            "mem_flags::mem_none" | "memory_order_relaxed" => 0,
            "mem_flags::mem_device" => 1,
            "mem_flags::mem_threadgroup" => 2,
            "mem_flags::mem_texture" => 4,
            "UINT_MAX" => u32::MAX,
            "INT_MAX" => i32::MAX as u32,
            _ => NONE - 1,
        };
        if k != NONE - 1 {
            let v = self.con(U32, 0.0, k as u64);
            return Ok(Self::give(UINT, v));
        }
        self.place -= 1;
        if self.typed() {
            let (metal_type, _, _) = self.decl()?;
            let Some(t) = metal_type else {
                return self.bad("'auto' is no value");
            };
            if self.next_is("{") {
                let p = self.room(&t);
                self.braces(&t, p)?;
                let v = self.load(p, &t);
                return Ok(Self::give(t, v));
            }
            self.want("(")?;
            let l = self.args()?;
            return self.build(&t, l);
        }
        self.place += 1;
        if !self.eat("(") {
            self.place -= 1;
            return self.bad(format!("use of undeclared identifier '{identifier}'"));
        }
        let exprs = self.args()?;
        let mine: Vec<usize> = (0..self.helpers.len())
            .filter(|i| {
                self.helpers[*i].name == identifier && self.helpers[*i].args.len() == exprs.len()
            })
            .collect();
        let exact: Vec<usize> = mine
            .iter()
            .copied()
            .filter(|i| {
                self.helpers[*i].args.iter().zip(&exprs).all(|(a, expr)| {
                    if let (MetalType::Ptr(t, _), true) = a {
                        loose(t) == loose(&expr.ty)
                    } else {
                        loose(&a.0) == loose(&expr.ty)
                    }
                })
            })
            .collect();
        let pick = if exact.len() == 1 { exact } else { mine };
        if pick.len() > 1 {
            return self.bad(format!("call to '{identifier}' is ambiguous"));
        }
        if let Some(i) = pick.first() {
            let (ret, args, f) = {
                let h = &self.helpers[*i];
                (h.ret.clone(), h.args.clone(), h.val)
            };
            let mut list = vec![];
            for ((metal_type, by_ref), expr) in args.iter().zip(&exprs) {
                if *by_ref {
                    let Some((x, Pick::All)) = &expr.at else {
                        return self.bad("a reference to something that has no place");
                    };
                    let MetalType::Ptr(y, _) = metal_type else {
                        unreachable!()
                    };
                    if x != &**y {
                        return self.bad("a reference to another type");
                    }
                    list.push(expr.value);
                } else {
                    list.push(self.as_(expr, metal_type)?);
                }
            }
            let r = self.does(&ret, ValueKind::Call(f, list, 0));
            if let MetalType::Num(scalar, k, true) = ret {
                let p = self.room(&ret);
                let _ = (scalar, k);
                self.emit(0, ValueKind::Store(p, r, 4));
                return Ok(Expr {
                    ty: loose(&ret),
                    value: p,
                    at: Some((ret, Pick::All)),
                });
            }
            return Ok(Self::give(ret, r));
        }
        self.metal(&identifier, exprs)
    }

    fn air(
        &mut self,
        name: &str,
        of: &MetalType,
        more: &str,
        ret: &MetalType,
        args: Vec<u32>,
    ) -> u32 {
        let suffix = match of {
            MetalType::Num(scalar, k, _) => format!(
                ".{}{}{}",
                if *k > 1 {
                    format!("v{k}")
                } else {
                    String::new()
                },
                if scalar.float() { 'f' } else { 'i' },
                scalar.bits()
            ),
            _ => String::new(),
        };
        let full = format!("air.{name}{more}{suffix}");
        let f = match self.airs.get(&full) {
            Some(f) => *f,
            None => {
                let r = self.lower_type(ret);
                let ty = self.module.find(Type::Func {
                    ret: r,
                    args: vec![],
                });
                self.module.funs.push(Fun {
                    name: full.clone(),
                    ty,
                    proto: true,
                    body: 0,
                });
                self.bodies.push(None);
                self.module.vals.push(Val {
                    ty,
                    kind: ValueKind::Func(self.module.funs.len() as u32 - 1),
                });
                let v = self.module.vals.len() as u32 - 1;
                self.airs.insert(full, v);
                v
            }
        };
        self.does(ret, ValueKind::Call(f, args, FAST))
    }

    fn metal(&mut self, name: &str, exprs: Vec<Expr>) -> Fallible<Expr> {
        let rest = name
            .trim_start_matches("fast::")
            .trim_start_matches("precise::")
            .trim_start_matches("simd::");
        let need = |compiler: &Compiler, n: usize| {
            if exprs.len() == n {
                Ok(())
            } else {
                compiler.bad(format!("'{rest}' takes {n} arguments"))
            }
        };
        match rest {
            "level" | "bias" => {
                need(self, 1)?;
                let value = self.as_(&exprs[0], &FLOAT)?;
                return Ok(Expr {
                    ty: MetalType::Opt(rest == "level"),
                    value: value,
                    at: None,
                });
            }
            "threadgroup_barrier" | "simdgroup_barrier" => {
                need(self, 1)?;
                let k = self.as_(&exprs[0], &UINT)?;
                let air = self.air(
                    if rest.starts_with('s') {
                        "simdgroup.barrier"
                    } else {
                        "wg.barrier"
                    },
                    &MetalType::Void,
                    "",
                    &MetalType::Void,
                    vec![k],
                );
                return Ok(Self::give(MetalType::Void, air));
            }
            "discard_fragment" => {
                need(self, 0)?;
                let v = self.air(rest, &MetalType::Void, "", &MetalType::Void, vec![]);
                return Ok(Self::give(MetalType::Void, v));
            }
            "transpose" => {
                need(self, 1)?;
                let MetalType::Mat(c, r) = exprs[0].ty else {
                    return self.bad("transpose needs a matrix");
                };
                let m = self.val(&exprs[0]);
                let cols: Vec<u32> = (0..c).map(|i| self.column(m, r, i)).collect();
                let metal_type = MetalType::Num(F32, r, false);
                let mut rows = vec![];
                for i in 0..r {
                    let x: Vec<u32> = cols.iter().map(|v| self.part(*v, &metal_type, i)).collect();
                    rows.push(self.gather(F32, &x));
                }
                let t = MetalType::Mat(r, c);
                let v = self.columns(&t, &rows);
                return Ok(Self::give(t, v));
            }
            "select" => {
                need(self, 3)?;
                let common = self.common(&[&exprs[0].ty, &exprs[1].ty])?;
                let (a, b) = (self.as_(&exprs[0], &common)?, self.as_(&exprs[1], &common)?);
                let MetalType::Num(_, k, _) = exprs[2].ty else {
                    return self.bad("select needs a truth value");
                };
                let c = self.as_(&exprs[2], &MetalType::Num(Bool, k, false))?;
                let v = self.does(&common, ValueKind::Select(c, b, a));
                return Ok(Self::give(common, v));
            }
            "any" | "all" => {
                need(self, 1)?;
                let MetalType::Num(_, k, _) = exprs[0].ty else {
                    return self.bad(format!("'{rest}' needs truth values"));
                };
                let metal_type = MetalType::Num(Bool, k, false);
                let x = self.as_(&exprs[0], &metal_type)?;
                let v = self.air(rest, &metal_type, "", &BOOL, vec![x]);
                return Ok(Self::give(BOOL, v));
            }
            _ => {}
        }
        if let Some(out) = rest
            .strip_prefix("atomic_")
            .and_then(|f| f.strip_suffix("_explicit"))
        {
            let Some(MetalType::Ptr(metal_type, space)) = exprs.first().map(|e| e.ty.clone())
            else {
                return self.bad("an atomic function needs a pointer");
            };
            let MetalType::Num(scalar @ (I32 | U32), 1, _) = *metal_type else {
                return self.bad("atomic functions work with int and uint");
            };
            let o = out.trim_start_matches("fetch_");
            if !matches!(
                o,
                "load"
                    | "store"
                    | "exchange"
                    | "add"
                    | "sub"
                    | "min"
                    | "max"
                    | "and"
                    | "or"
                    | "xor"
            ) {
                return self.bad(format!("'{rest}' is not supported"));
            }
            let want = if o == "load" { 2 } else { 3 };
            need(self, want)?;
            let mut list = vec![self.val(&exprs[0])];
            if o != "load" {
                list.push(self.as_(&exprs[1], &metal_type)?);
            }
            let r = if o == "store" {
                MetalType::Void
            } else {
                (*metal_type).clone()
            };
            let more = format!(
                ".{}.{}",
                if o == "exchange" { "xchg" } else { o },
                if scalar == I32 { "s" } else { "u" }
            );
            let air = self.air(
                if space == 3 {
                    "atomic.local"
                } else {
                    "atomic.global"
                },
                &metal_type,
                &more,
                &r,
                list,
            );
            return Ok(Self::give(r, air));
        }
        if let Some(key) = rest.strip_prefix("pack_float_to_") {
            need(self, 1)?;
            let metal_type = MetalType::Num(F32, if key.ends_with("4x8") { 4 } else { 2 }, false);
            let x = self.as_(&exprs[0], &metal_type)?;
            let v = self.air("pack", &metal_type, &format!(".{key}"), &UINT, vec![x]);
            return Ok(Self::give(UINT, v));
        }
        if let Some(key) = rest
            .strip_prefix("unpack_")
            .and_then(|f| f.strip_suffix("_to_float"))
        {
            need(self, 1)?;
            let metal_type = MetalType::Num(F32, if key.ends_with("4x8") { 4 } else { 2 }, false);
            let x = self.as_(&exprs[0], &UINT)?;
            let v = self.air(
                "unpack",
                &metal_type,
                &format!(".{key}"),
                &metal_type,
                vec![x],
            );
            return Ok(Self::give(metal_type, v));
        }
        let count = match rest {
            "abs" | "fabs" | "sign" | "saturate" | "floor" | "ceil" | "trunc" | "round"
            | "rint" | "fract" | "sqrt" | "rsqrt" | "exp" | "exp2" | "exp10" | "log" | "log2"
            | "log10" | "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "sinh" | "cosh"
            | "tanh" | "asinh" | "acosh" | "atanh" | "sinpi" | "cospi" | "tanpi" | "length"
            | "length_squared" | "normalize" | "dfdx" | "dfdy" | "fwidth" | "isnan" | "isinf"
            | "isfinite" | "popcount" | "clz" | "ctz" | "reverse_bits" => 1,
            "min" | "max" | "fmin" | "fmax" | "pow" | "powr" | "fmod" | "atan2" | "step"
            | "dot" | "distance" | "distance_squared" | "cross" | "reflect" | "copysign"
            | "fdim" | "rotate" | "mul_hi" | "abs_diff" => 2,
            "clamp" | "mix" | "smoothstep" | "fma" | "faceforward" => 3,
            _ => return self.bad(format!("use of undeclared identifier '{rest}'")),
        };
        need(self, count)?;
        let whole = matches!(
            rest,
            "abs"
                | "min"
                | "max"
                | "clamp"
                | "popcount"
                | "clz"
                | "ctz"
                | "reverse_bits"
                | "rotate"
                | "mul_hi"
                | "abs_diff"
        );
        let only = matches!(
            rest,
            "popcount" | "clz" | "ctz" | "reverse_bits" | "rotate" | "mul_hi" | "abs_diff"
        );
        let mut common = self.common(&exprs.iter().map(|e| &e.ty).collect::<Vec<_>>())?;
        let MetalType::Num(n, k, _) = common else {
            unreachable!()
        };
        if n == Bool || only && n.float() {
            return self.bad(format!("'{rest}' with '{}'", self.spell(&common)));
        }
        if !n.float() && !whole {
            common = MetalType::Num(F32, k, false);
        }
        let float = !whole || n.float();
        let mut list = vec![];
        for e in &exprs {
            list.push(self.as_(e, &common)?);
        }
        if !float {
            let s = if n.signed() { ".s" } else { ".u" };
            let v = self.air(rest, &common, s, &common, list);
            return Ok(Self::give(common, v));
        }
        let MetalType::Num(n, ..) = common else {
            unreachable!()
        };
        let scalar = MetalType::Num(n, 1, false);
        if rest == "length_squared" {
            let y = list[0];
            let v = self.air("dot", &common, "", &scalar, vec![y, y]);
            return Ok(Self::give(scalar, v));
        }
        if rest == "distance_squared" {
            let d = self.does(&common, ValueKind::Bin(Bin::Sub, list[0], list[1], FAST));
            let v = self.air("dot", &common, "", &scalar, vec![d, d]);
            return Ok(Self::give(scalar, v));
        }
        let metal_type = match rest {
            "length" | "distance" | "dot" => scalar,
            "isnan" | "isinf" | "isfinite" => MetalType::Num(Bool, k, false),
            _ => common.clone(),
        };
        if k == 1 && rest == "normalize" {
            return self.bad("'normalize' needs a vector");
        }
        if rest == "cross" && k != 3 {
            return self.bad("'cross' needs vectors of three");
        }

        let f = match rest {
            "abs" => "fabs",
            "min" => "fmin",
            "max" => "fmax",
            f => f,
        };
        let quick = !matches!(
            f,
            "dot"
                | "cross"
                | "mix"
                | "fma"
                | "step"
                | "isnan"
                | "isinf"
                | "isfinite"
                | "sign"
                | "copysign"
        ) && !name.starts_with("precise::");
        let air = self.air(
            &format!("{}{f}", if quick { "fast_" } else { "" }),
            &common,
            "",
            &metal_type,
            list,
        );
        Ok(Self::give(metal_type, air))
    }

    fn texture(&mut self, expr: &Expr, f: &str, exprs: Vec<Expr>) -> Fallible<Expr> {
        let MetalType::Tex(head, scalar, access) = expr.ty.clone() else {
            unreachable!()
        };
        let depth = head.starts_with("depth");
        let kind = if let Some(r) = head.strip_prefix("texture_") {
            format!("texture_{r}")
        } else if depth {
            format!("depth_{}", &head[5..])
        } else {
            format!("texture_{}", &head[7..])
        };
        let cube = head.contains("cube");
        let dims = if head.contains("1d") || head.contains("buffer") {
            1
        } else if head.contains("3d") || cube {
            3
        } else {
            2
        };
        let array = head.contains("_array");
        let tex = self.val(expr);
        let give = MetalType::Num(scalar, if depth { 1 } else { 4 }, false);
        let four = MetalType::Num(scalar, 4, false);
        if f.starts_with("get_") {
            if !matches!(
                f,
                "get_width"
                    | "get_height"
                    | "get_depth"
                    | "get_array_size"
                    | "get_num_mip_levels"
                    | "get_num_samples"
            ) {
                return self.bad(format!("'{f}' of a texture is not supported"));
            }
            let mut list = vec![tex];
            if let Some(x) = exprs.first() {
                list.push(self.as_(x, &UINT)?);
            }
            let v = self.air(&format!("{f}_{kind}"), &MetalType::Void, "", &UINT, list);
            return Ok(Self::give(UINT, v));
        }
        let need = |compiler: &Compiler, a: usize, b: usize| {
            if (a..=b).contains(&exprs.len()) {
                Ok(())
            } else {
                compiler.bad(format!("wrong number of arguments for '{f}'"))
            }
        };
        let at = MetalType::Num(U32, dims, false);
        let extra = array as usize;
        match f {
            "write" => {
                if !access.contains("write") {
                    return self.bad("this texture cannot be written");
                }
                need(self, 2 + extra, 3 + extra)?;
                let c = self.as_(&exprs[1], &at)?;
                let mut list = vec![tex, c];
                if array {
                    list.push(self.as_(&exprs[2], &UINT)?);
                }
                list.push(self.as_(&exprs[0], &four)?);
                let v = self.air(&format!("write_{kind}"), &four, "", &MetalType::Void, list);
                Ok(Self::give(MetalType::Void, v))
            }
            "read" => {
                need(self, 1 + extra, 2 + extra)?;
                let mut list = vec![tex, self.as_(&exprs[0], &at)?];
                for x in &exprs[1..] {
                    list.push(self.as_(x, &UINT)?);
                }
                let v = self.air(&format!("read_{kind}"), &give, "", &give, list);
                Ok(Self::give(give, v))
            }
            "sample" | "sample_compare" | "gather" => {
                let cmp = f == "sample_compare";
                if cmp && !depth {
                    return self.bad("'sample_compare' needs a depth texture");
                }
                let plain = 2 + extra + cmp as usize;
                need(self, plain, plain + 1)?;
                if exprs[0].ty != MetalType::Smp {
                    return self.bad("the first argument must be a sampler");
                }
                let s = self.val(&exprs[0]);
                let mut list = vec![
                    tex,
                    s,
                    self.as_(&exprs[1], &MetalType::Num(F32, dims, false))?,
                ];
                if array {
                    list.push(self.as_(&exprs[2], &UINT)?);
                }
                if cmp {
                    list.push(self.as_(&exprs[2 + extra], &FLOAT)?);
                }
                if !cube {
                    list.push(self.con(Bool, 0.0, 1));
                    list.push(self.zero(&MetalType::Num(I32, dims, false)));
                }
                if f != "gather" {
                    let (level, x) = match exprs.get(plain) {
                        None => (false, self.con(F32, 0.0, 0)),
                        Some(Expr {
                            ty: MetalType::Opt(level),
                            value: v,
                            ..
                        }) => (*level, *v),
                        Some(_) => return self.bad("this option of 'sample' is not supported"),
                    };
                    list.push(self.con(Bool, 0.0, level as u64));
                    list.push(x);
                } else if exprs.len() > plain {
                    return self.bad("'gather' with a component is not supported");
                }
                let r = if f == "gather" { four } else { give };
                let v = self.air(&format!("{f}_{kind}"), &r, "", &r, list);
                Ok(Self::give(r, v))
            }
            _ => self.bad(format!("'{f}' of a texture is not supported")),
        }
    }
}

fn place(attrs: &Attrs, name: &str) -> String {
    attrs
        .iter()
        .find(|a| a.0 == "user")
        .map_or(format!("generated({name})"), |a| format!("user({})", a.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrong(t: &str) -> String {
        match compile(t).and_then(|l| {
            let n = l.names();
            for (n, _) in &n {
                l.translate(n, &super::super::Options::default())?;
            }
            Ok(n.len())
        }) {
            Ok(n) => format!("{n} fine"),
            Err(e) => e,
        }
    }

    #[test]
    fn errors_name_the_line() {
        assert_eq!(
            wrong(
                "#include <metal_stdlib>\nusing namespace metal;\nkernel void a(device float *b \
                 [[buffer(0)]], uint i [[thread_position_in_grid]]) {\n  b[i] = c;\n}"
            ),
            "program_source:4: error: use of undeclared identifier 'c'"
        );
        assert_eq!(
            wrong("kernel void a(device float *b [[buffer(0)]]) { b[0] = float3(1) + float2(1); }"),
            "program_source:1: error: vectors of different sizes"
        );
        assert_eq!(
            wrong("kernel void a() {"),
            "program_source:1: error: expected an expression before the end"
        );
        assert_eq!(
            wrong("\nint x"),
            "program_source:2: error: expected '=' before the end"
        );
        assert_eq!(
            wrong("kernel void a(device int *b [[buffer(0)]]) { switch (b[0]) {} }"),
            "program_source:1: error: 'switch' is not supported here"
        );
        for t in [
            "",
            ";",
            "kernel",
            "struct",
            "struct A {",
            "#define X(",
            "kernel void a(",
            "constant float a = ",
            "\"",
            "0x",
            "float4 a(float4 b) { return b",
            "/*",
        ] {
            wrong(t);
        }
    }

    #[test]
    fn whole_programs() {
        assert_eq!(
            wrong(
                "struct V { float4 p [[position]]; float2 uv; }; struct I \
                 { packed_float3 p [[attribute(0)]]; }; struct U { float4x4 m; }; vertex V v(uint \
                 i [[vertex_id]], constant U &u [[buffer(0)]], const device packed_float3 *q \
                 [[buffer(1)]]) \
                 { V o; o.p = u.m * float4(float3(q[i]), 1); o.uv = q[i].xy * 0.5f + 0.5f; return \
                 o; } fragment half4 f(V in [[stage_in]], texture2d<half> t [[texture(0)]], \
                 sampler s [[sampler(0)]]) \
                 { half4 c = t.sample(s, in.uv, level(1)); if (c.a < 0.5h) discard_fragment(); return \
                 c; }"
            ),
            "2 fine"
        );
        assert_eq!(
            wrong(
                "constant int N = 4; constant float K[N] = { 1, 2, 3, 4 }; static float \
                 sum(thread const float *p, int n) \
                 { float s = 0; for (int i = 0; i < n; ++i) s += p[i]; return s; } kernel void \
                 k(device atomic_uint *c [[buffer(0)]], device float *o [[buffer(1)]], uint3 g \
                 [[thread_position_in_grid]], uint l [[thread_index_in_threadgroup]]) \
                 { threadgroup float t[16]; float a[4]; int i = 0; while (true) { if (i >= N) break; \
                 a[i] = K[i] * g.x; i++; } t[l & 15] = a[0]; \
                 threadgroup_barrier(mem_flags::mem_threadgroup); do { i--; } while (i > 0 && \
                 a[i] > 2.0); uint old = atomic_fetch_add_explicit(&c[0], 1u, \
                 memory_order_relaxed); o[old] = sum(a, N) + t[0] + (g.y > 2 ? 1 : 0.5f); }"
            ),
            "1 fine"
        );
    }
}
