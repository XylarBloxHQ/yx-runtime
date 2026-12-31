use crate::mac::foundation::{
    array, body, boolean, bytes, chars, dict, error_with, integer, items, mutable_array,
    mutable_dict, null, num, number, own, pairs, put_error, raise, show, unsigned, Body, Num,
};
use crate::mac::objc::*;
use crate::{cls, is, msg};

const DEEP: usize = 512;

const MUTABLE: usize = 1;
const MUTABLE_TEXT: usize = 2;
const FRAGMENTS: usize = 4;

const PRETTY: usize = 1;
const SORTED: usize = 2;
const PLAIN_SLASH: usize = 8;

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    place: usize,
}

type Res<T> = Result<T, (String, usize)>;

impl Reader<'_> {
    fn bad<T>(&self, t: &str) -> Res<T> {
        Err((t.into(), self.at))
    }

    fn skip(&mut self) {
        while matches!(self.bytes.get(self.at), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.at += 1;
        }
    }

    fn next(&mut self) -> u8 {
        self.skip();
        self.bytes.get(self.at).copied().unwrap_or(0)
    }

    fn hex(&mut self) -> Res<u32> {
        let bytes = self
            .bytes
            .get(self.at..self.at + 4)
            .filter(|h| h.iter().all(u8::is_ascii_hexdigit))
            .and_then(|h| u32::from_str_radix(std::str::from_utf8(h).unwrap(), 16).ok());
        match bytes {
            Some(value) => {
                self.at += 4;
                Ok(value)
            }
            None => self.bad("Invalid hex digit in unicode escape sequence"),
        }
    }

    fn text(&mut self) -> Res<std::borrow::Cow<'_, str>> {
        let from = self.at;
        let bytes = self.bytes;
        let utf = |r: &[u8]| unsafe { std::str::from_utf8_unchecked(r) }.to_owned();
        loop {
            match bytes.get(self.at) {
                Some(b'"') => {
                    self.at += 1;
                    return Ok(
                        unsafe { std::str::from_utf8_unchecked(&bytes[from..self.at - 1]) }.into(),
                    );
                }
                Some(b'\\') => break,
                Some(c) if *c >= 32 => self.at += 1,
                Some(_) => return self.bad("Unescaped control character"),
                None => return self.bad("Unterminated string"),
            }
        }
        let mut text = utf(&bytes[from..self.at]);
        loop {
            let run = self.at;
            while matches!(bytes.get(self.at), Some(c) if *c >= 32 && *c != b'"' && *c != b'\\') {
                self.at += 1;
            }
            text.push_str(&utf(&bytes[run..self.at]));
            match bytes.get(self.at) {
                Some(b'"') => {
                    self.at += 1;
                    return Ok(text.into());
                }
                Some(b'\\') => {}
                Some(_) => return self.bad("Unescaped control character"),
                None => return self.bad("Unterminated string"),
            }
            let letter = bytes.get(self.at + 1).copied().unwrap_or(0);
            self.at += 2;
            text.push(match letter {
                b'"' | b'\\' | b'/' => letter as char,
                b'b' => '\x08',
                b'f' => '\x0c',
                b'n' => '\n',
                b'r' => '\r',
                b't' => '\t',
                b'u' => {
                    let mut hex = self.hex()?;
                    if hex & 0xfc00 == 0xd800 && bytes[self.at..].starts_with(b"\\u") {
                        let back = self.at;
                        self.at += 2;
                        let l = self.hex()?;
                        if l & 0xfc00 == 0xdc00 {
                            hex = 0x10000 + ((hex & 0x3ff) << 10) + (l & 0x3ff);
                        } else {
                            self.at = back;
                        }
                    }
                    match char::from_u32(hex) {
                        Some(c) => c,
                        None => return self.bad("Missing low code point in surrogate pair"),
                    }
                }
                _ => {
                    self.at -= 1;
                    return self.bad("Invalid escape sequence");
                }
            });
        }
    }

    unsafe fn string(&mut self) -> Res<Id> {
        let change = self.place & MUTABLE_TEXT != 0;
        let cow = self.text()?;
        Ok(if change {
            msg!(
                cls!("NSMutableString"),
                "stringWithString:",
                (Id) -> Id,
                string(&cow)
            )
        } else {
            body(Body::text(&cow))
        })
    }

    fn number(&mut self) -> Res<Id> {
        let from = self.at;
        let bytes = self.bytes;
        let digits = |at: &mut usize| {
            let s = *at;
            while matches!(bytes.get(*at), Some(b'0'..=b'9')) {
                *at += 1;
            }
            *at > s
        };
        if bytes[self.at] == b'-' {
            self.at += 1;
        }
        let zero = bytes.get(self.at) == Some(&b'0');
        let first = self.at;
        if !digits(&mut self.at) {
            return self.bad("Number with no digits");
        }
        if zero && self.at > first + 1 {
            self.at = first;
            return self.bad("Number with leading zero");
        }
        let mut whole = true;
        if bytes.get(self.at) == Some(&b'.') {
            self.at += 1;
            whole = false;
            if !digits(&mut self.at) {
                return self.bad("Number with no digits after the point");
            }
        }
        if let Some(b'e' | b'E') = bytes.get(self.at) {
            self.at += 1;
            whole = false;
            if let Some(b'+' | b'-') = bytes.get(self.at) {
                self.at += 1;
            }
            if !digits(&mut self.at) {
                return self.bad("Number with no digits in the exponent");
            }
        }
        let text = std::str::from_utf8(&bytes[from..self.at]).unwrap();
        if whole {
            if text == "-0" {
                return Ok(number(-0.0));
            }
            if let Ok(v) = text.parse::<i64>() {
                return Ok(integer(v));
            }
            if let Ok(v) = text.parse::<u64>() {
                return Ok(unsigned(v));
            }
        }
        match text.parse::<f64>() {
            Ok(v) if v.is_finite() => Ok(number(v)),
            _ => {
                self.at = from;
                self.bad("Number wound up as NaN")
            }
        }
    }

    unsafe fn value(&mut self, deep: usize) -> Res<Id> {
        if deep > DEEP {
            return self.bad("Too many nested arrays or dictionaries");
        }
        match self.next() {
            b'"' => {
                self.at += 1;
                self.string()
            }
            b'{' => {
                self.at += 1;
                let mut list = vec![];
                if self.next() == b'}' {
                    self.at += 1;
                } else {
                    loop {
                        if self.next() != b'"' {
                            return self.bad("No string key for value in object");
                        }
                        self.at += 1;
                        let k = body(Body::text(&self.text()?));
                        if self.next() != b':' {
                            return self.bad("No value for key in object");
                        }
                        self.at += 1;
                        list.push((k, self.value(deep + 1)?));
                        match self.next() {
                            b',' => self.at += 1,
                            b'}' => {
                                self.at += 1;
                                break;
                            }
                            _ => return self.bad("Badly formed object"),
                        }
                    }
                }
                Ok(if self.place & MUTABLE != 0 {
                    mutable_dict(&list)
                } else {
                    dict(&list)
                })
            }
            b'[' => {
                self.at += 1;
                let mut list = vec![];
                if self.next() == b']' {
                    self.at += 1;
                } else {
                    loop {
                        list.push(self.value(deep + 1)?);
                        match self.next() {
                            b',' => self.at += 1,
                            b']' => {
                                self.at += 1;
                                break;
                            }
                            _ => return self.bad("Badly formed array"),
                        }
                    }
                }
                Ok(if self.place & MUTABLE != 0 {
                    mutable_array(&list)
                } else {
                    array(&list)
                })
            }
            b'-' | b'0'..=b'9' => self.number(),
            _ => {
                for (w, v) in [
                    ("true", boolean(true)),
                    ("false", boolean(false)),
                    ("null", null()),
                ] {
                    if self.bytes[self.at..].starts_with(w.as_bytes()) {
                        self.at += w.len();
                        return Ok(v);
                    }
                }
                if self.at >= self.bytes.len() {
                    self.bad("Unexpected end of file")
                } else {
                    self.bad("Invalid value")
                }
            }
        }
    }
}

fn as_utf8(bytes: &[u8]) -> Option<std::borrow::Cow<'_, [u8]>> {
    let (wide, big, skip) = match bytes {
        [0xef, 0xbb, 0xbf, ..] => (1, false, 3),
        [0xff, 0xfe, 0, 0, ..] => (4, false, 4),
        [0, 0, 0xfe, 0xff, ..] => (4, true, 4),
        [0xff, 0xfe, ..] => (2, false, 2),
        [0xfe, 0xff, ..] => (2, true, 2),
        [0, 0, 0, _, ..] => (4, true, 0),
        [0, _, ..] => (2, true, 0),
        [_, 0, 0, 0, ..] => (4, false, 0),
        [_, 0, ..] => (2, false, 0),
        _ => (1, false, 0),
    };
    let data = &bytes[skip..];
    if wide == 1 {
        return std::str::from_utf8(data).ok().map(|t| t.as_bytes().into());
    }
    let word = |c: &[u8]| {
        let f = |v: u32, x: &u8| v << 8 | *x as u32;
        if big {
            c.iter().fold(0, f)
        } else {
            c.iter().rev().fold(0, f)
        }
    };
    let text: Option<String> = if wide == 2 {
        String::from_utf16(
            &data
                .chunks_exact(2)
                .map(|c| word(c) as u16)
                .collect::<Vec<_>>(),
        )
        .ok()
    } else {
        data.chunks_exact(4)
            .map(|c| char::from_u32(word(c)))
            .collect()
    };
    text.map(|t| t.into_bytes().into())
}

pub unsafe fn read(bytes: &[u8], o: usize) -> Result<Id, String> {
    let Some(utf8) = as_utf8(bytes) else {
        return Err("Unable to convert data to string.".into());
    };
    let mut reader = Reader {
        bytes: &utf8,
        at: 0,
        place: o,
    };
    let done = match reader.next() {
        0 if reader.at >= utf8.len() => Err(("Unexpected end of file".to_string(), usize::MAX)),
        b'{' | b'[' => reader.value(1),
        _ if o & FRAGMENTS != 0 => reader.value(1),
        _ => Err((
            "JSON text did not start with array or object and option to allow fragments not set."
                .into(),
            reader.at,
        )),
    };
    let done = done.and_then(|v| {
        reader.skip();
        if reader.at < utf8.len() {
            Err(("Garbage at end".into(), reader.at))
        } else {
            Ok(v)
        }
    });
    done.map_err(|(text, at)| {
        if at == usize::MAX {
            text
        } else {
            let (data, l) = (&utf8[..at.min(utf8.len())], 1);
            let line = data.iter().filter(|c| **c == b'\n').count() + l;
            let col = data.iter().rev().take_while(|c| **c != b'\n').count();
            format!(
                "{} around line {line}, column {col}.",
                text.trim_end_matches('.')
            )
        }
    })
}

fn quote(text: &str, o: usize, out: &mut Vec<u8>) {
    out.push(b'"');
    let bytes = text.as_bytes();
    let mut from = 0;
    for (i, letter) in bytes.iter().enumerate() {
        let data: &[u8] = match letter {
            b'"' => b"\\\"",
            b'\\' => b"\\\\",
            b'/' if o & PLAIN_SLASH == 0 => b"\\/",
            8 => b"\\b",
            12 => b"\\f",
            b'\n' => b"\\n",
            b'\r' => b"\\r",
            b'\t' => b"\\t",
            0..=31 => b"",
            _ => continue,
        };
        out.extend_from_slice(&bytes[from..i]);
        from = i + 1;
        if data.is_empty() {
            out.extend_from_slice(format!("\\u{letter:04x}").as_bytes());
        } else {
            out.extend_from_slice(data);
        }
    }
    out.extend_from_slice(&bytes[from..]);
    out.push(b'"');
}

unsafe fn write(value: Id, o: usize, deep: usize, out: &mut Vec<u8>) -> Result<(), String> {
    if deep > DEEP {
        return Err("Too many nested arrays or dictionaries in JSON write".into());
    }
    let pretty = o & PRETTY != 0;
    let line = |out: &mut Vec<u8>, n: usize| {
        if pretty {
            out.push(b'\n');
            out.resize(out.len() + n * 2, b' ');
        }
    };
    if is!(value, "NSString") {
        quote(&chars(value).str(), o, out);
    } else if value == boolean(true) || value == boolean(false) {
        out.extend_from_slice(if value == boolean(true) {
            b"true"
        } else {
            b"false"
        });
    } else if is!(value, "NSNumber") {
        let number =
            num(value).map_or_else(|| Num::D(msg!(value, "doubleValue", () -> f64)), |n| n.0);
        match number {
            Num::D(d) if !d.is_finite() => {
                return Err("Invalid number value (NaN or infinity) in JSON write".into())
            }
            Num::D(d) => {
                let single = num(value).is_some_and(|n| n.1 == b'f');
                out.extend_from_slice(show(d, single).as_bytes())
            }
            Num::I(i) => out.extend_from_slice(i.to_string().as_bytes()),
            Num::U(u) => out.extend_from_slice(u.to_string().as_bytes()),
        }
    } else if value == null() {
        out.extend_from_slice(b"null");
    } else if is!(value, "NSArray") {
        out.push(b'[');
        let list = items(value);
        for (i, x) in list.iter().enumerate() {
            if i > 0 {
                out.push(b',');
            }
            line(out, deep);
            write(*x, o, deep + 1, out)?;
        }
        if list.is_empty() && pretty {
            out.push(b'\n');
        }
        line(out, deep - 1);
        out.push(b']');
    } else if is!(value, "NSDictionary") {
        out.push(b'{');
        let mut list = vec![];
        for (k, x) in pairs(value) {
            if !is!(k, "NSString") {
                return Err("Invalid (non-string) key in JSON dictionary".into());
            }
            list.push((chars(k), x));
        }
        if o & SORTED != 0 {
            list.sort_by(|a, b| a.0.units().cmp(b.0.units()));
        }
        for (i, (chars, x)) in list.iter().enumerate() {
            if i > 0 {
                out.push(b',');
            }
            line(out, deep);
            quote(&chars.str(), o, out);
            out.extend_from_slice(if pretty { b" : " } else { b":" });
            write(*x, o, deep + 1, out)?;
        }
        if list.is_empty() && pretty {
            out.push(b'\n');
        }
        line(out, deep - 1);
        out.push(b'}');
    } else {
        return Err(format!(
            "Invalid type in JSON write ({})",
            runtime_of(isa(value)).name
        ));
    }
    Ok(())
}

unsafe fn top(v: Id) -> bool {
    is!(v, "NSArray") || is!(v, "NSDictionary")
}

unsafe fn made(value: Id, o: usize, what: &str) -> Vec<u8> {
    let mut out = vec![];
    let r = if value == 0 {
        Err("value parameter is nil".into())
    } else if !top(value) && o & FRAGMENTS == 0 {
        Err("Invalid top-level type in JSON write".into())
    } else {
        write(value, o, 1, &mut out)
    };
    if let Err(text) = r {
        drop(out);
        raise(
            "NSInvalidArgumentException",
            &format!("*** +[NSJSONSerialization {what}]: {text}"),
        );
    }
    out
}

unsafe fn parsed(bytes: &[u8], o: usize, e: usize) -> Id {
    match read(bytes, o) {
        Ok(v) => {
            put_error(e, || 0);
            v
        }
        Err(text) => {
            put_error(e, || {
                error_with(
                    "NSCocoaErrorDomain",
                    3840,
                    "The data couldn’t be read because it isn’t in the correct format.",
                    &[("NSDebugDescription", string(&text))],
                )
            });
            0
        }
    }
}

crate::classes! {
    class NSJSONSerialization: NSObject [()] {
        + "isValidJSONObject:" "c@:@"
        fn(me: Id, s: Sel, v: Id) -> i32 {
            (v != 0 && top(v) && write(v, 0, 1, &mut vec![]).is_ok()) as i32
        }

        + "dataWithJSONObject:options:error:" "@@:@Q^@"
        fn(me: Id, s: Sel, v: Id, o: usize, e: usize) -> Id {
            put_error(e, || 0);
            own(made(v, o, "dataWithJSONObject:options:error:"))
        }

        + "JSONObjectWithData:options:error:" "@@:@Q^@"
        fn(me: Id, s: Sel, d: Id, o: usize, e: usize) -> Id {
            if d == 0 {
                raise("NSInvalidArgumentException", "data parameter is nil");
            }
            parsed(bytes(d), o, e)
        }

        + "writeJSONObject:toStream:options:error:" "q@:@@Q^@"
        fn(me: Id, s: Sel, v: Id, t: Id, o: usize, e: usize) -> isize {
            let bytes = made(v, o, "writeJSONObject:toStream:options:error:");
            let mut at = 0;
            while at < bytes.len() {
                let n = msg!(
                    t,
                    "write:maxLength:",
                    (*const u8, usize) -> isize,
                    bytes[at..].as_ptr(),
                    bytes.len() - at
                );
                if n <= 0 {
                    let x = msg!(t, "streamError", () -> Id);
                    put_error(e, || x);
                    return 0;
                }
                at += n as usize;
            }
            at as isize
        }

        + "JSONObjectWithStream:options:error:" "@@:@Q^@"
        fn(me: Id, s: Sel, t: Id, o: usize, e: usize) -> Id {
            match super::stream::read_all(t) {
                Ok(b) => parsed(&b, o, e),
                Err(x) => {
                    put_error(e, || x);
                    0
                }
            }
        }
    }
}
