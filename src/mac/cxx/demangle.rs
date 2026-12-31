use crate::util::*;

#[derive(Clone, Default)]
struct Part {
    left: String,
    right: String,
    kind: Kind,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Kind {
    #[default]
    Plain,
    Function,
    Array,
}

impl Part {
    fn new(s: impl Into<String>) -> Part {
        Part {
            left: s.into(),
            ..Part::default()
        }
    }

    fn show(&self) -> String {
        if self.kind == Kind::Function {
            format!("{} {}", self.left, self.right)
        } else {
            format!("{}{}", self.left, self.right)
        }
    }

    fn point(self, text: &str) -> Part {
        if self.kind == Kind::Plain {
            Part {
                left: self.left + text,
                ..self
            }
        } else {
            Part {
                left: format!("{} ({text}", self.left),
                right: format!("){}", self.right),
                kind: Kind::Plain,
            }
        }
    }
}

struct Reader<'a> {
    text: &'a [u8],
    place: usize,
    subs: Vec<(Part, Option<usize>)>,
    args: Vec<Vec<Part>>,
    depth: usize,
    pack: Option<usize>,
    pack_len: Option<usize>,
    packed: bool,
    no_args: bool,
}

type Maybe<X> = Option<X>;

const BASIC: &[(u8, &str)] = &[
    (b'v', "void"),
    (b'w', "wchar_t"),
    (b'b', "bool"),
    (b'c', "char"),
    (b'a', "signed char"),
    (b'h', "unsigned char"),
    (b's', "short"),
    (b't', "unsigned short"),
    (b'i', "int"),
    (b'j', "unsigned int"),
    (b'l', "long"),
    (b'm', "unsigned long"),
    (b'x', "long long"),
    (b'y', "unsigned long long"),
    (b'n', "__int128"),
    (b'o', "unsigned __int128"),
    (b'f', "float"),
    (b'd', "double"),
    (b'e', "long double"),
    (b'g', "__float128"),
    (b'z', "..."),
];

const OPS: &[(&str, &str)] = &[
    ("nw", " new"),
    ("na", " new[]"),
    ("dl", " delete"),
    ("da", " delete[]"),
    ("ps", "+"),
    ("ng", "-"),
    ("ad", "&"),
    ("de", "*"),
    ("co", "~"),
    ("pl", "+"),
    ("mi", "-"),
    ("ml", "*"),
    ("dv", "/"),
    ("rm", "%"),
    ("an", "&"),
    ("or", "|"),
    ("eo", "^"),
    ("aS", "="),
    ("pL", "+="),
    ("mI", "-="),
    ("mL", "*="),
    ("dV", "/="),
    ("rM", "%="),
    ("aN", "&="),
    ("oR", "|="),
    ("eO", "^="),
    ("ls", "<<"),
    ("rs", ">>"),
    ("lS", "<<="),
    ("rS", ">>="),
    ("eq", "=="),
    ("ne", "!="),
    ("lt", "<"),
    ("gt", ">"),
    ("le", "<="),
    ("ge", ">="),
    ("ss", "<=>"),
    ("nt", "!"),
    ("aa", "&&"),
    ("oo", "||"),
    ("pp", "++"),
    ("mm", "--"),
    ("cm", ","),
    ("pm", "->*"),
    ("pt", "->"),
    ("cl", "()"),
    ("ix", "[]"),
    ("qu", "?"),
    ("aw", " co_await"),
];

const LONG: [(&str, &str); 4] = [
    (
        "std::string",
        "std::basic_string<char, std::char_traits<char>, std::allocator<char>>",
    ),
    (
        "std::istream",
        "std::basic_istream<char, std::char_traits<char>>",
    ),
    (
        "std::ostream",
        "std::basic_ostream<char, std::char_traits<char>>",
    ),
    (
        "std::iostream",
        "std::basic_iostream<char, std::char_traits<char>>",
    ),
];

impl Reader<'_> {
    fn peek(&self) -> u8 {
        self.text.get(self.place).copied().unwrap_or(0)
    }

    fn has(&mut self, text: &str) -> bool {
        let r = self.text[self.place.min(self.text.len())..].starts_with(text.as_bytes());
        if r {
            self.place += text.len();
        }
        r
    }

    fn number(&mut self) -> Maybe<usize> {
        let place = self.place;
        while self.peek().is_ascii_digit() {
            self.place += 1;
        }
        std::str::from_utf8(&self.text[place..self.place])
            .ok()?
            .parse()
            .ok()
    }

    fn seq(&mut self) -> Maybe<usize> {
        if self.has("_") {
            return Some(0);
        }
        let mut v = 0usize;
        while !self.has("_") {
            v = v
                .checked_mul(36)?
                .checked_add((self.peek() as char).to_digit(36)? as usize)?;
            self.place += 1;
        }
        Some(v + 1)
    }

    fn deeper<X>(&mut self, f: impl FnOnce(&mut Self) -> Maybe<X>) -> Maybe<X> {
        if self.depth > 150 {
            return None;
        }
        self.depth += 1;
        let r = f(self);
        self.depth -= 1;
        r
    }

    fn encoding(&mut self) -> Maybe<String> {
        for (path, text) in [
            ("TV", "vtable for "),
            ("TT", "VTT for "),
            ("TI", "typeinfo for "),
            ("TS", "typeinfo name for "),
        ] {
            if self.has(path) {
                return Some(format!("{text}{}", self.parse_type()?.show()));
            }
        }
        for (path, text) in [
            ("TW", "thread-local wrapper routine for "),
            ("TH", "thread-local initialization routine for "),
            ("GV", "guard variable for "),
        ] {
            if self.has(path) {
                return Some(format!("{text}{}", self.name()?.0));
            }
        }
        if self.has("GR") {
            let n = self.name()?.0;
            let _ = self.seq();
            return Some(format!("reference temporary for {n}"));
        }
        if self.has("TC") {
            let a = self.parse_type()?.show();
            self.number()?;
            if !self.has("_") {
                return None;
            }
            return Some(format!(
                "construction vtable for {}-in-{a}",
                self.parse_type()?.show()
            ));
        }
        if self.has("Tc") {
            self.offset()?;
            self.offset()?;
            return Some(format!(
                "covariant return thunk to {}",
                self.deeper(Self::encoding)?
            ));
        }
        if self.text[self.place..].starts_with(b"Th") || self.text[self.place..].starts_with(b"Tv")
        {
            let v = self.text[self.place + 1] == b'v';
            self.place += 1;
            self.offset()?;
            return Some(format!(
                "{}irtual thunk to {}",
                if v { "v" } else { "non-v" },
                self.deeper(Self::encoding)?
            ));
        }
        let (name, returns, after) = self.name()?;
        if matches!(self.peek(), 0 | b'E' | b'.') {
            return Some(name + &after);
        }
        let ret = if returns {
            Some(self.parse_type()?)
        } else {
            None
        };
        let params = self.params()?;
        Some(match ret {
            Some(part) => format!(
                "{}{}{name}{params}{after}{}",
                part.left,
                if part.left.ends_with(['*', '&']) && part.right.starts_with(')') {
                    ""
                } else {
                    " "
                },
                part.right
            ),
            None => format!("{name}{params}{after}"),
        })
    }

    fn offset(&mut self) -> Maybe<()> {
        let v = self.has("v");
        if !v && !self.has("h") {
            return None;
        }
        self.has("n");
        self.number()?;
        if v {
            self.has("_");
            self.has("n");
            self.number()?;
        }
        self.has("_").then_some(())
    }

    fn params(&mut self) -> Maybe<String> {
        let mut list = vec![];
        while !matches!(self.peek(), 0 | b'E' | b'.') {
            if matches!(self.peek(), b'R' | b'O') && self.text.get(self.place + 1) == Some(&b'E') {
                break;
            }
            self.list_type(&mut list)?;
        }
        if list.len() == 1 && list[0] == "void" {
            list.clear();
        }
        Some(format!("({})", list.join(", ")))
    }

    fn list_type(&mut self, list: &mut Vec<String>) -> Maybe<()> {
        for t in self.types()? {
            list.push(t.show());
        }
        Some(())
    }

    fn types(&mut self) -> Maybe<Vec<Part>> {
        if !self.has("Dp") {
            return Some(vec![self.parse_type()?]);
        }
        let (at, old, len) = (self.place, self.pack, self.pack_len.take());
        self.pack = Some(0);
        let first = self.parse_type()?;
        let n = self.pack_len.take();
        let (end, subs) = (self.place, self.subs.len());
        let mut parts = vec![];
        match n {
            None => parts.push(Part {
                left: first.left + "...",
                ..first
            }),
            Some(0) => {}
            Some(count) => {
                parts.push(first);
                for k in 1..count {
                    self.place = at;
                    self.pack = Some(k);
                    parts.push(self.parse_type()?);
                    self.subs.truncate(subs);
                }
                self.place = end;
            }
        }
        self.pack = old;
        self.pack_len = len;
        Some(parts)
    }

    fn name(&mut self) -> Maybe<(String, bool, String)> {
        self.deeper(|reader| match reader.peek() {
            b'N' => reader.nested(),
            b'Z' => reader.local(),
            _ => {
                let mut name = if reader.has("St") {
                    reader.has("L");
                    let word = reader.word(&"std".into())?;
                    let n = format!("std::{word}");
                    if reader.peek() == b'I' {
                        reader.subs.push((Part::new(n.clone()), None));
                    }
                    n
                } else if reader.peek() == b'S' {
                    reader.sub()?.show()
                } else {
                    reader.has("L");
                    let word = reader.word(&String::new())?;
                    if reader.peek() == b'I' {
                        reader.subs.push((Part::new(word.clone()), None));
                    }
                    word
                };
                let t = reader.peek() == b'I';
                let conv = name.contains("operator ") && !name.ends_with(']');
                if t {
                    name += &reader.targs()?;
                }
                Some((name, t && !conv, String::new()))
            }
        })
    }

    fn local(&mut self) -> Maybe<(String, bool, String)> {
        if !self.has("Z") {
            return None;
        }
        let (parts, k) = (std::mem::take(&mut self.args), self.no_args);
        let f = self.deeper(Self::encoding);
        self.no_args = k;
        let inner = std::mem::replace(&mut self.args, parts);
        if self.args.is_empty() {
            self.args = inner;
        }
        let f = f?;
        if !self.has("E") {
            return None;
        }
        if self.has("s") {
            self.skip_mark();
            return Some((format!("{f}::string literal"), false, String::new()));
        }
        if self.has("d") {
            let _ = self.number();
            self.has("_");
        }
        let n = self.name()?;
        self.skip_mark();
        Some((format!("{f}::{}", n.0), n.1, n.2))
    }

    fn skip_mark(&mut self) {
        if self.has("__") {
            let _ = self.number();
            self.has("_");
        } else if self.peek() == b'_'
            && self
                .text
                .get(self.place + 1)
                .is_some_and(|c| c.is_ascii_digit())
        {
            self.place += 2;
        }
    }

    fn nested(&mut self) -> Maybe<(String, bool, String)> {
        if !self.has("N") {
            return None;
        }
        let mut after = String::new();
        loop {
            if self.has("r") {
                after += " restrict";
            } else if self.has("V") {
                after += " volatile";
            } else if self.has("K") {
                after += " const";
            } else {
                break;
            }
        }
        if self.has("R") {
            after += " &";
        } else if self.has("O") {
            after += " &&";
        }
        let mut name = String::new();
        let mut last = String::new();
        let mut templ = false;
        let mut special = false;
        let mut pushed = false;
        loop {
            match self.peek() {
                b'E' => {
                    self.place += 1;
                    break;
                }
                b'S' if self.text.get(self.place + 1) != Some(&b't') => {
                    let whole = matches!(self.text.get(self.place + 2), Some(b'C' | b'D'));
                    let part = self.sub()?;
                    name = part.show();
                    if whole {
                        if let Some((_, w)) = LONG.iter().find(|x| x.0 == name) {
                            name = (*w).into();
                        }
                    }
                    last = base(&name);
                    templ = false;
                    pushed = false;
                    continue;
                }
                b'S' => {
                    self.place += 2;
                    name = "std".into();
                    last = name.clone();
                    continue;
                }
                b'T' => {
                    name = self.param()?.show();
                    last = base(&name);
                    templ = false;
                }
                b'D' if matches!(self.text.get(self.place + 1), Some(b't' | b'T')) => {
                    name = self.parse_type()?.show();
                    last = name.clone();
                    continue;
                }
                b'I' => {
                    if name.is_empty() {
                        return None;
                    }
                    name += &self.targs()?;
                    templ = true;
                }
                b'C' | b'D'
                    if matches!(self.text.get(self.place + 1), Some(b'0'..=b'5' | b'I')) =>
                {
                    let d = self.peek() == b'D';
                    self.place += 2;
                    if self.text[self.place - 1] == b'I' {
                        self.place += 1;
                        self.parse_type()?;
                    }
                    name = format!("{name}::{}{last}", if d { "~" } else { "" });
                    special = true;
                    templ = false;
                    while self.has("B") {
                        name += &self.tag()?;
                    }
                }
                b'L' => {
                    self.place += 1;
                    continue;
                }
                b'M' => {
                    self.place += 1;
                    continue;
                }
                _ => {
                    let word = self.word(&last)?;
                    special = word.starts_with("operator ")
                        && !word.starts_with("operator new")
                        && !word.starts_with("operator delete")
                        && !word.starts_with("operator co_await");
                    last = word.split("[abi:").next().unwrap().into();
                    if !name.is_empty() {
                        name += "::";
                    }
                    name += &word;
                    templ = false;
                }
            }
            self.subs.push((Part::new(name.clone()), None));
            pushed = true;
        }
        if pushed {
            self.subs.pop();
        }
        Some((name, templ && !special, after))
    }

    fn tag(&mut self) -> Maybe<String> {
        let n = self.number()?;
        let t = self.text.get(self.place..self.place + n)?;
        self.place += n;
        Some(format!("[abi:{}]", String::from_utf8_lossy(t)))
    }

    fn word(&mut self, _class: &String) -> Maybe<String> {
        let mut url = if self.peek().is_ascii_digit() {
            let n = self.number()?;
            let bytes = self.text.get(self.place..self.place.checked_add(n)?)?;
            self.place += n;
            if bytes.starts_with(b"_GLOBAL__N") {
                "(anonymous namespace)".into()
            } else {
                String::from_utf8_lossy(bytes).into_owned()
            }
        } else if self.has("Ut") {
            let key = if self.has("_") {
                String::new()
            } else {
                let n = self.number()?;
                self.has("_");
                n.to_string()
            };
            format!("'unnamed{key}'")
        } else if self.has("Ul") {
            let (parts, k) = (
                std::mem::take(&mut self.args),
                std::mem::replace(&mut self.no_args, true),
            );
            let params = self.params();
            (self.args, self.no_args) = (parts, k);
            let path = params?;
            if !self.has("E") {
                return None;
            }
            let key = if self.has("_") {
                String::new()
            } else {
                let n = self.number()?;
                self.has("_");
                n.to_string()
            };
            format!("'lambda{key}'{path}")
        } else if self.has("DC") {
            let mut list = vec![];
            while !self.has("E") {
                list.push(self.word(&String::new())?);
            }
            format!("[{}]", list.join(", "))
        } else if self.has("cv") {
            let k = std::mem::replace(&mut self.no_args, self.args.is_empty());
            let t = self.parse_type();
            self.no_args = k;
            format!("operator {}", t?.show())
        } else if self.has("li") {
            let n = self.number()?;
            let t = self.text.get(self.place..self.place + n)?;
            self.place += n;
            format!("operator\"\" {}", String::from_utf8_lossy(t))
        } else {
            let out = self.text.get(self.place..self.place + 2)?;
            let (_, t) = OPS.iter().find(|x| x.0.as_bytes() == out)?;
            self.place += 2;
            format!("operator{t}")
        };
        while self.has("B") {
            url += &self.tag()?;
        }
        Some(url)
    }

    fn sub(&mut self) -> Maybe<Part> {
        if !self.has("S") {
            return None;
        }
        for (c, name) in [
            ("t", "std"),
            ("a", "std::allocator"),
            ("b", "std::basic_string"),
            ("s", "std::string"),
            ("i", "std::istream"),
            ("o", "std::ostream"),
            ("d", "std::iostream"),
        ] {
            if self.has(c) {
                return Some(Part::new(name));
            }
        }
        let seq = self.seq()?;
        let (part, at) = self.subs.get(seq).cloned()?;
        let (Some(at), true) = (at, self.pack.is_some()) else {
            return Some(part);
        };
        let (i, n) = (std::mem::replace(&mut self.place, at), self.subs.len());
        let t = self.parse_type();
        self.place = i;
        self.subs.truncate(n);
        t
    }

    fn param(&mut self) -> Maybe<Part> {
        if !self.has("T") {
            return None;
        }
        let seq = self.seq()?;
        let Some(parts) = self.args.get(seq) else {
            return if self.no_args {
                Some(Part::new("auto"))
            } else {
                None
            };
        };
        if parts.len() == 1 && parts[0].right != "\0" {
            return Some(parts[0].clone());
        }
        let list: Vec<&Part> = parts.iter().filter(|t| t.right != "\0").collect();
        if let Some(p) = self.pack {
            self.packed = true;
            self.pack_len = Some(list.len());
            return Some(list.get(p).map(|t| (*t).clone()).unwrap_or_default());
        }
        Some(Part::new(
            list.iter().map(|t| t.show()).collect::<Vec<_>>().join(", "),
        ))
    }

    fn targs(&mut self) -> Maybe<String> {
        if !self.has("I") {
            return None;
        }
        let outer = std::mem::take(&mut self.args);
        self.args = outer.clone();
        let mut parts: Vec<Vec<Part>> = vec![];
        while !self.has("E") {
            if self.has("Tn") {
                let k = std::mem::replace(&mut self.args, parts.clone());
                let t = self.parse_type();
                self.args = k;
                t?;
            } else if self.has("Tk") {
                self.name()?;
            }
            parts.push(self.targ()?);
            if self.place >= self.text.len() {
                return None;
            }
        }
        let text = parts
            .iter()
            .flatten()
            .filter(|t| t.right != "\0")
            .map(|t| t.show())
            .collect::<Vec<_>>()
            .join(", ");
        self.args = parts;
        Some(format!("<{text}>"))
    }

    fn targ(&mut self) -> Maybe<Vec<Part>> {
        self.deeper(|reader| {
            Some(match reader.peek() {
                b'J' => {
                    reader.place += 1;
                    let mut parts = vec![Part {
                        right: "\0".into(),
                        ..Part::default()
                    }];
                    while !reader.has("E") {
                        parts.extend(reader.targ()?.into_iter().filter(|t| t.right != "\0"));
                        if reader.place >= reader.text.len() {
                            return None;
                        }
                    }
                    parts
                }
                b'L' => vec![Part::new(reader.literal()?)],
                b'X' => {
                    reader.place += 1;
                    let expression = reader.expression()?;
                    if !reader.has("E") {
                        return None;
                    }
                    vec![Part::new(expression)]
                }
                _ => reader.types()?,
            })
        })
    }

    fn literal(&mut self) -> Maybe<String> {
        if !self.has("L") {
            return None;
        }
        if self.has("_Z") || self.has("Z") {
            let e = self.deeper(Self::encoding)?;
            return self.has("E").then_some(e);
        }
        let k = self.peek();
        let text = self.parse_type()?.show();
        let place = self.place;
        while !matches!(self.peek(), b'E' | 0) {
            self.place += 1;
        }
        let value = String::from_utf8_lossy(&self.text[place..self.place]).into_owned();
        if !self.has("E") {
            return None;
        }
        let v = value
            .strip_prefix('n')
            .map(|v| format!("-{v}"))
            .unwrap_or(value);
        Some(match k {
            b'b' if v == "0" => "false".into(),
            b'b' if v == "1" => "true".into(),
            b'i' => v,
            b'j' => v + "u",
            b'l' => v + "l",
            b'm' => v + "ul",
            b'x' => v + "ll",
            b'y' => v + "ull",
            _ if v.is_empty() => {
                if text == "std::nullptr_t" {
                    "nullptr".into()
                } else {
                    text
                }
            }
            _ => format!("({text}){v}"),
        })
    }

    fn plain(&mut self) -> Maybe<String> {
        let word = self.word(&String::new())?;
        Some(if self.peek() == b'I' {
            word + &self.targs()?
        } else {
            word
        })
    }

    fn expression(&mut self) -> Maybe<String> {
        self.deeper(|reader| {
            match reader.peek() {
                b'T' => return reader.param().map(|t| t.show()),
                b'L' => return reader.literal(),
                _ => {}
            }
            if reader.has("sr") {
                let list = reader.has("N") || reader.peek().is_ascii_digit();
                let mut text = if reader.peek().is_ascii_digit() {
                    reader.plain()?
                } else {
                    reader.parse_type()?.show()
                };
                if list {
                    while !reader.has("E") {
                        text = format!("{text}::{}", reader.plain()?);
                    }
                }
                let word = reader.word(&String::new())?;
                let a = if reader.peek() == b'I' {
                    reader.targs()?
                } else {
                    String::new()
                };
                return Some(format!("{text}::{word}{a}"));
            }
            if reader.has("st") {
                return Some(format!("sizeof ({})", reader.parse_type()?.show()));
            }
            if reader.has("sz") {
                return Some(format!("sizeof ({})", reader.expression()?));
            }
            if reader.has("sZ") {
                return Some(format!("sizeof...({})", reader.param()?.show()));
            }
            let out = reader.text.get(reader.place..reader.place + 2)?;
            let (c, text) = OPS.iter().find(|x| x.0.as_bytes() == out)?;
            reader.place += 2;
            match *c {
                "ad" | "ng" | "nt" | "co" | "de" | "ps" => Some(format!("{text}{}", {
                    let expression = reader.expression();
                    if expression.is_none() && *c == "ad" {
                        None
                    } else {
                        expression
                    }
                }?)),
                "cl" | "ix" | "qu" | "nw" | "na" | "dl" | "da" | "aw" => None,
                _ => {
                    let a = reader.expression()?;
                    let b = reader.expression()?;
                    Some(format!("({a}) {text} ({b})"))
                }
            }
        })
    }

    fn parse_type(&mut self) -> Maybe<Part> {
        let old = std::mem::take(&mut self.packed);
        let t = self.whole_type();
        self.packed |= old;
        t
    }

    fn whole_type(&mut self) -> Maybe<Part> {
        self.deeper(|reader| {
            let from = reader.place;
            let letter = reader.peek();
            if let Some((_, n)) = BASIC.iter().find(|b| b.0 == letter) {
                reader.place += 1;
                return Some(Part::new(*n));
            }
            let part = match letter {
                b'r' | b'V' | b'K' => {
                    let mut q = String::new();
                    loop {
                        if reader.has("r") {
                            q = " restrict".to_string() + &q;
                        } else if reader.has("V") {
                            q = " volatile".to_string() + &q;
                        } else if reader.has("K") {
                            q = " const".to_string() + &q;
                        } else {
                            break;
                        }
                    }
                    let t = if reader.peek() == b'F' {
                        reader.function("")?
                    } else {
                        reader.parse_type()?
                    };
                    let q = if t.left.ends_with(" const") && t.kind == Kind::Plain {
                        q.replace(" const", "")
                    } else {
                        q
                    };
                    if t.kind == Kind::Function {
                        Part {
                            right: t.right + &q,
                            ..t
                        }
                    } else if t.kind == Kind::Plain && !t.right.is_empty() {
                        {
                            let q = if t.left.ends_with("::*") {
                                &q
                            } else {
                                q.trim_start()
                            };
                            Part {
                                left: t.left.clone() + q,
                                ..t
                            }
                        }
                    } else {
                        Part {
                            left: t.left + &q,
                            ..t
                        }
                    }
                }
                b'P' => {
                    reader.place += 1;
                    reader.parse_type()?.point("*")
                }
                b'R' => {
                    reader.place += 1;
                    let t = reader.parse_type()?;
                    let n = t.left.trim_end_matches('&').len();
                    Part {
                        left: t.left[..n].into(),
                        ..t
                    }
                    .point("&")
                }
                b'O' => {
                    reader.place += 1;
                    let t = reader.parse_type()?;
                    if t.left.ends_with('&') {
                        t
                    } else {
                        t.point("&&")
                    }
                }
                b'C' => {
                    reader.place += 1;
                    let t = reader.parse_type()?;
                    Part {
                        left: t.left + " _Complex",
                        ..t
                    }
                }
                b'G' => {
                    reader.place += 1;
                    let t = reader.parse_type()?;
                    Part {
                        left: t.left + " _Imaginary",
                        ..t
                    }
                }
                b'F' => reader.function("")?,
                b'A' => {
                    reader.place += 1;
                    let name = if reader.has("_") {
                        String::new()
                    } else if reader.peek().is_ascii_digit() {
                        let n = reader.number()?;
                        reader.has("_");
                        n.to_string()
                    } else {
                        let e = reader.expression()?;
                        reader.has("_");
                        e
                    };
                    let t = reader.parse_type()?;
                    let inner = t
                        .right
                        .strip_prefix(' ')
                        .filter(|_| t.kind == Kind::Array)
                        .unwrap_or(&t.right)
                        .to_string();
                    Part {
                        left: t.left,
                        right: format!(" [{name}]{inner}"),
                        kind: Kind::Array,
                    }
                }
                b'M' => {
                    reader.place += 1;
                    let c = reader.parse_type()?.show();
                    let t = reader.parse_type()?;
                    if t.kind == Kind::Plain {
                        Part {
                            left: format!("{} {c}::*", t.left),
                            ..t
                        }
                    } else {
                        t.point(&format!("{c}::*"))
                    }
                }
                b'U' => {
                    reader.place += 1;
                    let n = reader.number()?;
                    let q =
                        String::from_utf8_lossy(reader.text.get(reader.place..reader.place + n)?)
                            .into_owned();
                    reader.place += n;
                    let a = if reader.peek() == b'I' {
                        reader.targs()?
                    } else {
                        String::new()
                    };
                    let t = reader.parse_type()?;
                    if q == "block_pointer" && t.kind == Kind::Function {
                        Part {
                            left: format!("{} (^", t.left),
                            right: format!("){}", t.right),
                            kind: Kind::Plain,
                        }
                    } else {
                        Part::new(format!("{} {q}{a}", t.show()))
                    }
                }
                b'u' => {
                    reader.place += 1;
                    let n = reader.number()?;
                    let t =
                        String::from_utf8_lossy(reader.text.get(reader.place..reader.place + n)?)
                            .into_owned();
                    reader.place += n;
                    return Some(Part::new(t));
                }
                b'T' if !matches!(reader.text.get(reader.place + 1), Some(b's' | b'u' | b'e')) => {
                    let param = reader.param()?;
                    reader
                        .subs
                        .push((param.clone(), reader.packed.then_some(from)));
                    if reader.peek() == b'I' {
                        let parts = std::mem::take(&mut reader.args);
                        reader.args = parts.clone();
                        let a = reader.targs()?;
                        reader.args = parts;
                        Part::new(param.show() + &a)
                    } else {
                        return Some(param);
                    }
                }
                b'T' => {
                    reader.place += 2;
                    Part::new(reader.class()?)
                }
                b'S' if reader.text.get(reader.place + 1) != Some(&b't') => {
                    let t = reader.sub()?;
                    if reader.peek() == b'I' {
                        let parts = std::mem::take(&mut reader.args);
                        reader.args = parts.clone();
                        let a = reader.targs()?;
                        reader.args = parts;
                        Part::new(t.show() + &a)
                    } else {
                        return Some(t);
                    }
                }
                b'D' => match reader.text.get(reader.place + 1)? {
                    k @ (b'n' | b'i' | b's' | b'u' | b'a' | b'c' | b'h' | b'd' | b'e' | b'f') => {
                        reader.place += 2;
                        return Some(Part::new(match k {
                            b'n' => "std::nullptr_t",
                            b'i' => "char32_t",
                            b's' => "char16_t",
                            b'u' => "char8_t",
                            b'a' => "auto",
                            b'c' => "decltype(auto)",
                            b'h' => "half",
                            b'd' => "decimal64",
                            b'e' => "decimal128",
                            _ => "decimal32",
                        }));
                    }
                    b't' | b'T' => {
                        reader.place += 2;
                        let expression = reader.expression()?;
                        if !reader.has("E") {
                            return None;
                        }
                        Part::new(format!("decltype({expression})"))
                    }
                    b'o' => {
                        reader.place += 2;
                        reader.function(" noexcept")?
                    }
                    b'v' => {
                        reader.place += 2;
                        let n = reader.number()?;
                        reader.has("_");
                        let t = reader.parse_type()?;
                        Part::new(format!("{} vector[{n}]", t.show()))
                    }
                    b'p' => {
                        return reader.types().map(|v| {
                            Part::new(v.iter().map(|t| t.show()).collect::<Vec<_>>().join(", "))
                        });
                    }
                    _ => return None,
                },
                b'N' | b'Z' | b'S' | b'0'..=b'9' => Part::new(reader.class()?),
                _ => return None,
            };
            reader
                .subs
                .push((part.clone(), reader.packed.then_some(from)));
            Some(part)
        })
    }

    fn class(&mut self) -> Maybe<String> {
        let parts = self.args.clone();
        let n = self.name();
        self.args = parts;
        n.map(|n| n.0)
    }

    fn function(&mut self, end: &str) -> Maybe<Part> {
        if !self.has("F") {
            return None;
        }
        self.has("Y");
        let ret = self.parse_type()?;
        let params = self.params()?;
        let q = if self.has("R") {
            " &"
        } else if self.has("O") {
            " &&"
        } else {
            ""
        };
        if !self.has("E") {
            return None;
        }
        Some(Part {
            left: ret.left,
            right: format!("{params}{q}{end}{}", ret.right),
            kind: Kind::Function,
        })
    }
}

fn base(name: &str) -> String {
    let (mut d, mut end, mut start) = (0, name.len(), 0);
    let bytes = name.as_bytes();
    for i in (0..bytes.len()).rev() {
        match bytes[i] {
            b'>' if i == 0 || bytes[i - 1] != b'-' => d += 1,
            b'<' => {
                d -= 1;
                if d == 0 && end == name.len() {
                    end = i;
                }
            }
            b':' if d == 0 => {
                start = i + 1;
                break;
            }
            _ => {}
        }
    }
    name[start..end.max(start)].into()
}

pub fn demangle(text: &str) -> Option<String> {
    let full = ["__Z", "_Z", "___Z", "____Z"]
        .iter()
        .find_map(|p| text.strip_prefix(p));
    let mut reader = Reader {
        text: full.unwrap_or(text).as_bytes(),
        place: 0,
        subs: vec![],
        args: vec![],
        depth: 0,
        pack: None,
        pack_len: None,
        packed: false,
        no_args: false,
    };
    let block = text.starts_with("___Z") || text.starts_with("____Z");
    let t = if full.is_some() {
        reader.encoding()?
    } else {
        reader.parse_type()?.show()
    };
    if block {
        return Some(format!("invocation function for block in {t}"));
    }
    if reader.place == reader.text.len() {
        Some(t)
    } else if reader.text[reader.place] == b'.' {
        Some(format!(
            "{t} ({})",
            String::from_utf8_lossy(&reader.text[reader.place..])
        ))
    } else {
        None
    }
}

symbols! { list;
    "__cxa_demangle"
    fn cxa_demangle(name: *const u8, buf: usize, room: *mut usize, status: *mut i32) -> usize {
        let say = |s: i32| {
            if !status.is_null() {
                *status = s
            }
        };
        if name.is_null() || buf != 0 && room.is_null() {
            say(-3);
            return 0;
        }
        let Some(text) = demangle(&astr(name)) else {
            say(-2);
            return 0;
        };
        let n = text.len() + 1;
        let pointer = if buf != 0 && *room >= n {
            buf
        } else {
            let p = crate::mac::realloc(buf, n);
            if p == 0 {
                say(-1);
                return 0;
            }
            if !room.is_null() {
                *room = n;
            }
            p
        };
        std::ptr::copy_nonoverlapping(text.as_ptr(), pointer as *mut u8, n - 1);
        write_at(pointer + n - 1, 0u8);
        say(0);
        pointer
    }
}
