use std::io::{Read, Write};
#[cfg(target_os = "linux")]
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Byte(u8),
    Bool(bool),
    Int(i32),
    Uint(u32),
    Long(i64),
    Ulong(u64),
    Short(i16),
    Ushort(u16),
    Double(f64),
    Str(String),
    Path(String),
    Sig(String),
    Bytes(Vec<u8>),
    List(String, Vec<Val>),
    Struct(Vec<Val>),
    Pair(Box<(Val, Val)>),
    Var(Box<Val>),
}

use Val::*;

pub fn text_value(v: &str) -> Val {
    Str(v.into())
}

pub fn var(v: Val) -> Val {
    Var(Box::new(v))
}

pub fn pair(k: &str, v: Val) -> Val {
    Pair(Box::new((text_value(k), v)))
}

pub fn strings(l: &[&str]) -> Val {
    List("s".into(), l.iter().map(|x| text_value(x)).collect())
}

impl Val {
    fn sig(&self, out: &mut String) {
        match self {
            Byte(_) => out.push('y'),
            Bool(_) => out.push('b'),
            Int(_) => out.push('i'),
            Uint(_) => out.push('u'),
            Long(_) => out.push('x'),
            Ulong(_) => out.push('t'),
            Short(_) => out.push('n'),
            Ushort(_) => out.push('q'),
            Double(_) => out.push('d'),
            Str(_) => out.push('s'),
            Path(_) => out.push('o'),
            Sig(_) => out.push('g'),
            Bytes(_) => out.push_str("ay"),
            List(text, _) => {
                out.push('a');
                out.push_str(text);
            }
            Struct(values) => {
                out.push('(');
                for v in values {
                    v.sig(out);
                }
                out.push(')');
            }
            Pair(p) => {
                out.push('{');
                p.0.sig(out);
                p.1.sig(out);
                out.push('}');
            }
            Var(_) => out.push('v'),
        }
    }

    pub fn text(&self) -> &str {
        match self {
            Str(s) | Path(s) | Sig(s) => s,
            Var(v) => v.text(),
            _ => "",
        }
    }

    pub fn list(&self) -> &[Val] {
        match self {
            List(_, l) | Struct(l) => l,
            Var(v) => v.list(),
            _ => &[],
        }
    }

    pub fn flag(&self) -> bool {
        match self {
            Bool(b) => *b,
            Var(v) => v.flag(),
            _ => false,
        }
    }

    pub fn number(&self) -> u64 {
        match self {
            Uint(u) => *u as u64,
            Int(i) => *i as u64,
            Ulong(u) => *u,
            Byte(b) => *b as u64,
            Var(v) => v.number(),
            _ => 0,
        }
    }
}

fn pad(bytes: &mut Vec<u8>, count: usize) {
    while bytes.len() % count != 0 {
        bytes.push(0);
    }
}

fn align(t: u8) -> usize {
    match t {
        b'y' | b'g' | b'v' => 1,
        b'n' | b'q' => 2,
        b'x' | b't' | b'd' | b'(' | b'{' => 8,
        _ => 4,
    }
}

fn put(bytes: &mut Vec<u8>, value: &Val) {
    let mut text = String::new();
    value.sig(&mut text);
    pad(bytes, align(text.as_bytes()[0]));
    match value {
        Byte(x) => bytes.push(*x),
        Bool(x) => bytes.extend((*x as u32).to_le_bytes()),
        Int(x) => bytes.extend(x.to_le_bytes()),
        Uint(x) => bytes.extend(x.to_le_bytes()),
        Long(x) => bytes.extend(x.to_le_bytes()),
        Ulong(x) => bytes.extend(x.to_le_bytes()),
        Short(x) => bytes.extend(x.to_le_bytes()),
        Ushort(x) => bytes.extend(x.to_le_bytes()),
        Double(x) => bytes.extend(x.to_le_bytes()),
        Str(x) | Path(x) => {
            bytes.extend((x.len() as u32).to_le_bytes());
            bytes.extend(x.as_bytes());
            bytes.push(0);
        }
        Sig(x) => {
            bytes.push(x.len() as u8);
            bytes.extend(x.as_bytes());
            bytes.push(0);
        }
        Bytes(x) => {
            bytes.extend((x.len() as u32).to_le_bytes());
            bytes.extend(x);
        }
        List(t, values) => {
            let at = bytes.len();
            bytes.extend([0; 4]);
            pad(bytes, align(t.as_bytes()[0]));
            let from = bytes.len();
            for v in values {
                put(bytes, v);
            }
            let n = (bytes.len() - from) as u32;
            bytes[at..at + 4].copy_from_slice(&n.to_le_bytes());
        }
        Struct(list) => {
            for v in list {
                put(bytes, v);
            }
        }
        Pair(p) => {
            put(bytes, &p.0);
            put(bytes, &p.1);
        }
        Var(x) => {
            let mut t = String::new();
            x.sig(&mut t);
            put(bytes, &Sig(t));
            put(bytes, x);
        }
    }
}

fn one(bytes: &[u8]) -> Option<usize> {
    match bytes.first()? {
        b'a' => Some(1 + one(&bytes[1..])?),
        b'(' | b'{' => {
            let mut d = 0;
            bytes
                .iter()
                .position(|letter| {
                    match letter {
                        b'(' | b'{' => d += 1,
                        b')' | b'}' => d -= 1,
                        _ => {}
                    }
                    d == 0
                })
                .map(|i| i + 1)
        }
        _ => Some(1),
    }
}

struct Get<'a> {
    bytes: &'a [u8],
    at: usize,
    deep: u32,
}

impl Get<'_> {
    fn take(&mut self, count: usize) -> Option<&[u8]> {
        let r = self.bytes.get(self.at..self.at.checked_add(count)?)?;
        self.at += count;
        Some(r)
    }

    fn pad(&mut self, n: usize) {
        self.at = self.at.div_ceil(n) * n;
    }

    fn long(&mut self) -> Option<usize> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?) as usize)
    }

    fn string(&mut self, count: usize) -> Option<String> {
        let r = String::from_utf8_lossy(self.take(count)?).into_owned();
        self.take(1)?;
        Some(r)
    }

    fn all(&mut self, mut bytes: &[u8]) -> Option<Vec<Val>> {
        let mut values = vec![];
        while !bytes.is_empty() {
            let n = one(bytes)?;
            values.push(self.get(&bytes[..n])?);
            bytes = &bytes[n..];
        }
        Some(values)
    }

    fn get(&mut self, bytes: &[u8]) -> Option<Val> {
        self.pad(align(bytes[0]));

        macro_rules! n {
            ($t:ty) => {
                <$t>::from_le_bytes(self.take(std::mem::size_of::<$t>())?.try_into().ok()?)
            };
        }
        Some(match bytes[0] {
            b'y' => Byte(n!(u8)),
            b'b' => Bool(n!(u32) != 0),
            b'i' => Int(n!(i32)),
            b'u' | b'h' => Uint(n!(u32)),
            b'x' => Long(n!(i64)),
            b't' => Ulong(n!(u64)),
            b'n' => Short(n!(i16)),
            b'q' => Ushort(n!(u16)),
            b'd' => Double(n!(f64)),
            b's' => {
                let n = self.long()?;
                Str(self.string(n)?)
            }
            b'o' => {
                let n = self.long()?;
                Path(self.string(n)?)
            }
            b'g' => {
                let n = n!(u8) as usize;
                Sig(self.string(n)?)
            }
            b'v' => {
                self.deep += 1;
                if self.deep > 32 {
                    return None;
                }
                let n = n!(u8) as usize;
                let text = self.string(n)?;
                if one(text.as_bytes())? != text.len() {
                    return None;
                }
                let v = self.get(text.as_bytes())?;
                self.deep -= 1;
                var(v)
            }
            b'a' => {
                let long = self.long()?;
                if bytes.get(1) == Some(&b'y') {
                    return Some(Bytes(self.take(long)?.to_vec()));
                }
                self.pad(align(*bytes.get(1)?));
                let end = self.at.checked_add(long)?;
                if end > self.bytes.len() {
                    return None;
                }
                let mut values = vec![];
                while self.at < end {
                    let from = self.at;
                    values.push(self.get(&bytes[1..])?);
                    if self.at == from {
                        return None;
                    }
                }
                List(String::from_utf8_lossy(&bytes[1..]).into(), values)
            }
            b'(' => Struct(self.all(&bytes[1..bytes.len() - 1])?),
            b'{' => {
                let mut l = self.all(&bytes[1..bytes.len() - 1])?.into_iter();
                Pair(Box::new((l.next()?, l.next()?)))
            }
            _ => return None,
        })
    }
}

#[derive(Debug)]
pub struct Message {
    pub kind: u8,
    pub path: String,
    pub member: String,
    pub error: String,
    pub reply: u64,
    pub body: Vec<Val>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Error {
    pub name: String,
    pub text: String,
}

type Fallible<T> = Result<T, Error>;

fn lost(display: impl std::fmt::Display) -> Error {
    Error {
        name: String::new(),
        text: display.to_string(),
    }
}

pub struct Bus {
    sock: UnixStream,
    serial: u32,
    waiting: std::collections::VecDeque<Message>,
}

fn unescape(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if let Some(value) = text
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
            {
                out.push(value);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

impl Bus {
    pub fn session() -> Fallible<Bus> {
        let folder = std::env::var("XDG_RUNTIME_DIR").ok();
        Bus::open(
            "DBUS_SESSION_BUS_ADDRESS",
            folder.map(|folder| format!("unix:path={folder}/bus")),
        )
    }

    pub fn system() -> Fallible<Bus> {
        let usual = "unix:path=/run/dbus/system_bus_socket";
        Bus::open("DBUS_SYSTEM_BUS_ADDRESS", Some(usual.into()))
    }

    fn open(variable: &str, usual: Option<String>) -> Fallible<Bus> {
        let a = std::env::var(variable)
            .ok()
            .filter(|a| !a.is_empty())
            .or(usual)
            .ok_or_else(|| lost("no message bus"))?;
        let mut err = lost("no usable message bus");
        for a in a.split(';').filter_map(|a| a.strip_prefix("unix:")) {
            for kv in a.split(',') {
                let at = match kv.split_once('=') {
                    Some(("path", p)) => SocketAddr::from_pathname(std::ffi::OsStr::new(
                        &*String::from_utf8_lossy(&unescape(p)),
                    )),
                    #[cfg(target_os = "linux")]
                    Some(("abstract", p)) => SocketAddr::from_abstract_name(unescape(p)),
                    _ => continue,
                };
                match at.and_then(|a| UnixStream::connect_addr(&a)) {
                    Ok(k) => return Bus::greet(k),
                    Err(e) => err = lost(e),
                }
            }
        }
        Err(err)
    }

    fn greet(mut stream: UnixStream) -> Fallible<Bus> {
        extern "C" {
            fn getuid() -> u32;
        }
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
        let id: String = unsafe { getuid() }
            .to_string()
            .bytes()
            .map(|b| format!("{b:02x}"))
            .collect();
        stream
            .write_all(format!("\0AUTH EXTERNAL {id}\r\n").as_bytes())
            .map_err(lost)?;
        let mut bytes = vec![];
        let mut b = [0];
        while !bytes.ends_with(b"\r\n") {
            if stream.read(&mut b).map_err(lost)? == 0 || bytes.len() > 512 {
                return Err(lost("the bus closed the connection"));
            }
            bytes.push(b[0]);
        }
        if !bytes.starts_with(b"OK ") {
            return Err(lost("the bus refused this user"));
        }
        stream.write_all(b"BEGIN\r\n").map_err(lost)?;
        let mut bus = Bus {
            sock: stream,
            serial: 0,
            waiting: Default::default(),
        };
        bus.call(BUS, "Hello", &[])?;
        Ok(bus)
    }

    fn send(
        &mut self,
        (to, path, face): (&str, &str, &str),
        member: &str,
        args: &[Val],
    ) -> Fallible<u32> {
        self.serial += 1;
        let mut body = vec![];
        let mut sig = String::new();
        for v in args {
            v.sig(&mut sig);
            put(&mut body, v);
        }
        let f = |k: u8, v: Val| Struct(vec![Byte(k), var(v)]);
        let mut fields = vec![
            f(1, Path(path.into())),
            f(2, text_value(face)),
            f(3, text_value(member)),
            f(6, text_value(to)),
        ];
        if !sig.is_empty() {
            fields.push(f(8, Sig(sig)));
        }
        let mut bytes = vec![b'l', 1, 0, 1];
        bytes.extend((body.len() as u32).to_le_bytes());
        bytes.extend(self.serial.to_le_bytes());
        put(&mut bytes, &List("(yv)".into(), fields));
        pad(&mut bytes, 8);
        bytes.extend(body);
        self.sock.write_all(&bytes).map_err(lost)?;
        Ok(self.serial)
    }

    fn receive(&mut self) -> Fallible<Message> {
        let mut h = [0u8; 16];
        self.sock.read_exact(&mut h).map_err(lost)?;
        let n = |i: usize| u32::from_le_bytes(h[i..i + 4].try_into().unwrap()) as usize;
        let (body, fields) = (n(4), n(12));
        if h[0] != b'l' || body > 1 << 27 || fields > 1 << 26 {
            return Err(lost("a message this client cannot read"));
        }
        let start = (16 + fields).div_ceil(8) * 8;
        let mut bytes = h.to_vec();
        bytes.resize(start + body, 0);
        self.sock.read_exact(&mut bytes[16..]).map_err(lost)?;
        let mut message = Message {
            kind: h[1],
            path: String::new(),
            member: String::new(),
            error: String::new(),
            reply: 0,
            body: vec![],
        };
        let mut sig = String::new();
        let value = Get {
            bytes: &bytes[..start],
            at: 12,
            deep: 0,
        }
        .get(b"a(yv)")
        .ok_or_else(|| lost("a damaged message"))?;
        for x in value.list() {
            let v = &x.list()[1];
            match x.list()[0].number() {
                1 => message.path = v.text().into(),
                3 => message.member = v.text().into(),
                4 => message.error = v.text().into(),
                5 => message.reply = v.number(),
                8 => sig = v.text().into(),
                _ => {}
            }
        }
        message.body = Get {
            bytes: &bytes[start..],
            at: 0,
            deep: 0,
        }
        .all(sig.as_bytes())
        .ok_or_else(|| lost("a damaged message"))?;
        Ok(message)
    }

    pub fn call(
        &mut self,
        at: (&str, &str, &str),
        member: &str,
        args: &[Val],
    ) -> Fallible<Vec<Val>> {
        let number = self.send(at, member, args)? as u64;
        loop {
            let message = self.receive()?;
            if message.reply == number && message.kind == 2 {
                return Ok(message.body);
            }
            if message.reply == number && message.kind == 3 {
                return Err(Error {
                    text: message.body.first().map_or("", |v| v.text()).into(),
                    name: message.error,
                });
            }
            if message.kind == 4 {
                self.waiting.push_back(message);
                if self.waiting.len() > 256 {
                    self.waiting.pop_front();
                }
            }
        }
    }

    pub fn listen(&mut self, rule: &str) -> Fallible<()> {
        self.call(BUS, "AddMatch", &[text_value(rule)]).map(|_| ())
    }

    pub fn signal(&mut self, limit: Option<Duration>) -> Fallible<Message> {
        loop {
            if let Some(m) = self.waiting.pop_front() {
                return Ok(m);
            }
            self.sock.set_read_timeout(limit).ok();
            let message = self.receive();
            self.sock
                .set_read_timeout(Some(Duration::from_secs(5)))
                .ok();
            let m = message?;
            if m.kind == 4 {
                self.waiting.push_back(m);
            }
        }
    }

    pub fn running(&mut self, name: &str) -> bool {
        self.call(BUS, "NameHasOwner", &[text_value(name)])
            .is_ok_and(|r| r.first().is_some_and(Val::flag))
    }

    pub fn offers(&mut self, name: &str) -> bool {
        self.running(name)
            || self
                .call(BUS, "ListActivatableNames", &[])
                .is_ok_and(|answer| {
                    let names = answer.first().map_or(&[][..], Val::list);
                    names.iter().any(|other| other.text() == name)
                })
    }

    pub fn dark() -> Option<bool> {
        let mut session = Bus::session().ok()?;
        session
            .sock
            .set_read_timeout(Some(Duration::from_millis(300)))
            .ok();

        const P: &str = "org.freedesktop.portal.Desktop";
        if !session.running(P) {
            return None;
        }
        let at = (
            P,
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
        );
        let what = [
            text_value("org.freedesktop.appearance"),
            text_value("color-scheme"),
        ];
        let values = session
            .call(at, "ReadOne", &what)
            .or_else(|_| session.call(at, "Read", &what))
            .ok()?;
        match values.first()?.number() {
            1 => Some(true),
            2 => Some(false),
            _ => None,
        }
    }
}

const BUS: (&str, &str, &str) = (
    "org.freedesktop.DBus",
    "/org/freedesktop/DBus",
    "org.freedesktop.DBus",
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "asks the real desktop"]
    fn desktop_is_dark() {
        let t = std::time::Instant::now();
        println!("dark: {:?} after {:?}", Bus::dark(), t.elapsed());
    }

    #[test]
    fn there_and_back() {
        let v = vec![
            Byte(7),
            text_value("hé"),
            Bytes(vec![1, 2, 3]),
            List(
                "{sv}".into(),
                vec![
                    pair("a", var(Uint(5))),
                    pair("bc", var(strings(&["x", "yz"]))),
                ],
            ),
            Struct(vec![
                Path("/a".into()),
                Bytes(vec![]),
                Bool(true),
                Double(1.5),
            ]),
            List("(oay)".into(), vec![]),
            Long(-3),
            var(Int(-1)),
        ];
        let mut b = vec![];
        let mut t = String::new();
        for x in &v {
            x.sig(&mut t);
            put(&mut b, x);
        }
        assert_eq!(t, "ysaya{sv}(oaybd)a(oay)xv");
        assert_eq!(
            Get {
                bytes: &b,
                at: 0,
                deep: 0
            }
            .all(t.as_bytes())
            .unwrap(),
            v
        );
        for n in 0..b.len() {
            Get {
                bytes: &b[..n],
                at: 0,
                deep: 0,
            }
            .all(t.as_bytes());
        }
        assert_eq!(unescape("/tmp/a%2cb"), b"/tmp/a,b");
    }
}
