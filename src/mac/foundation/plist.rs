use std::cell::Cell;

use super::*;

const DEEP: usize = 512;

#[derive(Default)]
pub struct Uid(pub Cell<u64>);

pub fn uid(count: u64) -> Id {
    unsafe {
        let o = create(cls!("__NSCFKeyedArchiverUID"));
        ivars::<Uid>(o).0.set(count);
        auto(o)
    }
}

#[derive(Clone, Copy)]
struct Make(usize);

impl Make {
    fn list(self, list: &[Id]) -> Id {
        if self.0 > 0 {
            mutable_array(list)
        } else {
            array(list)
        }
    }

    fn map(self, list: &[(Id, Id)]) -> Id {
        if self.0 > 0 {
            mutable_dict(list)
        } else {
            dict(list)
        }
    }

    unsafe fn text(self, text: &str) -> Id {
        let object = string(text);
        if self.0 > 1 {
            auto(msg!(object, "mutableCopy", () -> Id))
        } else {
            object
        }
    }

    unsafe fn data(self, bytes: &[u8]) -> Id {
        let object = data(bytes);
        if self.0 > 1 {
            auto(msg!(object, "mutableCopy", () -> Id))
        } else {
            object
        }
    }
}

pub unsafe fn plist_parse(bytes: &[u8], how: usize) -> Option<(Id, usize)> {
    let make = Make(how);
    if bytes.starts_with(b"bplist0") {
        return binary(bytes, make).map(|o| (o, 200));
    }
    let text = if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
        let big = bytes[0] == 0xfe;
        String::from_utf16(
            &bytes[2..]
                .chunks_exact(2)
                .map(|data| {
                    if big {
                        u16::from_be_bytes([data[0], data[1]])
                    } else {
                        u16::from_le_bytes([data[0], data[1]])
                    }
                })
                .collect::<Vec<_>>(),
        )
        .ok()?
    } else {
        String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).into_owned()
    };
    let t = text.trim_start();
    if t.starts_with("<?xml") || t.starts_with("<!") || t.starts_with("<plist") {
        let mut x = Xml {
            text: t,
            make: make,
        };
        return x.root().map(|o| (o, 100));
    }
    let mut old = Old {
        text: text.as_bytes(),
        place: 0,
        make: make,
    };
    old.root().map(|o| (o, 1))
}

pub unsafe fn plist_read(b: &[u8]) -> Option<Id> {
    plist_parse(b, 0).map(|p| p.0)
}

unsafe fn binary(bytes: &[u8], make: Make) -> Option<Id> {
    if bytes.len() < 40 {
        return None;
    }
    let data = &bytes[bytes.len() - 32..];
    let n = |s: &[u8]| s.iter().fold(0u64, |a, c| a << 8 | *c as u64) as usize;
    let (os, rs, count, top, table) = (
        data[6] as usize,
        data[7] as usize,
        n(&data[8..16]),
        n(&data[16..24]),
        n(&data[24..32]),
    );
    if os == 0
        || os > 8
        || rs == 0
        || rs > 8
        || count > bytes.len()
        || top >= count
        || table.checked_add(count.checked_mul(os)?)? > bytes.len() - 32
    {
        return None;
    }

    struct File<'a> {
        bytes: &'a [u8],
        offset_size: usize,
        ref_size: usize,
        table: usize,
        done: Vec<Id>,
        make: Make,
    }

    unsafe fn object_at(file: &mut File, i: usize, deep: usize) -> Option<Id> {
        let n = |s: &[u8]| s.iter().fold(0u64, |a, c| a << 8 | *c as u64);
        if i >= file.done.len() || deep > DEEP {
            return None;
        }
        if file.done[i] != 0 {
            return Some(file.done[i]);
        }
        let b = file.bytes;
        let mut p =
            n(b.get(file.table + i * file.offset_size..file.table + (i + 1) * file.offset_size)?)
                as usize;
        let k = *b.get(p)?;
        p += 1;
        let (hi, lo) = (k >> 4, (k & 15) as usize);
        let get = |p: usize, l: usize| b.get(p..p.checked_add(l)?);
        let mut len = lo;
        if lo == 15 && matches!(hi, 4 | 5 | 6 | 7 | 10..=13) {
            let q = *b.get(p)?;
            if q >> 4 != 1 {
                return None;
            }
            let l = 1usize << (q & 15);
            len = n(get(p + 1, l)?) as usize;
            p += 1 + l;
        }
        let refs = |f: &File, p: usize, l: usize| -> Option<Vec<usize>> {
            Some(
                get(p, l.checked_mul(f.ref_size)?)?
                    .chunks(f.ref_size)
                    .map(|c| n(c) as usize)
                    .collect(),
            )
        };
        let o = match hi {
            0 => match lo {
                8 => boolean(false),
                9 => boolean(true),
                _ => null(),
            },
            1 => {
                let l = 1 << lo;
                let s = get(p, l)?;
                match l {
                    1 | 2 | 4 => integer(n(s) as i64),
                    8 => integer(n(s) as i64),
                    16 => {
                        let value = n(&s[8..]);
                        if n(&s[..8]) == 0 {
                            unsigned(value)
                        } else {
                            integer(value as i64)
                        }
                    }
                    _ => return None,
                }
            }
            2 => match lo {
                2 => number(f32::from_be_bytes(get(p, 4)?.try_into().unwrap()) as f64),
                3 => number(f64::from_be_bytes(get(p, 8)?.try_into().unwrap())),
                _ => return None,
            },
            3 => date(f64::from_be_bytes(get(p, 8)?.try_into().unwrap())),
            4 => file.make.data(get(p, len)?),
            5 | 7 => file.make.text(&String::from_utf8_lossy(get(p, len)?)),
            6 => {
                let w: Vec<u16> = get(p, len.checked_mul(2)?)?
                    .chunks(2)
                    .map(|c| u16::from_be_bytes([c[0], c[1]]))
                    .collect();
                let object = msg!(
                    cls!("NSString"),
                    "stringWithCharacters:length:",
                    (*const u16, usize) -> Id,
                    w.as_ptr(),
                    w.len()
                );
                if file.make.0 > 1 {
                    auto(msg!(object, "mutableCopy", () -> Id))
                } else {
                    object
                }
            }
            8 => uid(n(get(p, lo + 1)?)),
            10 | 11 | 12 => {
                let mut list = vec![];
                for r in refs(file, p, len)? {
                    list.push(object_at(file, r, deep + 1)?);
                }
                if hi == 12 {
                    new_set(&list)
                } else {
                    file.make.list(&list)
                }
            }
            13 => {
                let (k, list) = (
                    refs(file, p, len)?,
                    refs(file, p + len * file.ref_size, len)?,
                );
                let mut d = vec![];
                for (k, v) in k.into_iter().zip(list) {
                    d.push((object_at(file, k, deep + 1)?, object_at(file, v, deep + 1)?));
                }
                file.make.map(&d)
            }
            _ => return None,
        };
        file.done[i] = o;
        Some(o)
    }
    object_at(
        &mut File {
            bytes: &bytes[..bytes.len() - 32],
            offset_size: os,
            ref_size: rs,
            table,
            done: vec![0; count],
            make: make,
        },
        top,
        0,
    )
}

struct Xml<'a> {
    text: &'a str,
    make: Make,
}

impl Xml<'_> {
    fn tag(&mut self) -> Option<(String, bool)> {
        loop {
            let i = self.text.find('<')?;
            self.text = &self.text[i + 1..];
            if let Some(r) = self.text.strip_prefix("!--") {
                self.text = &r[r.find("-->")? + 3..];
                continue;
            }
            if self.text.starts_with(['?', '!']) {
                self.text = &self.text[self.text.find('>')? + 1..];
                continue;
            }
            let end = self.text.find('>')?;
            let text = &self.text[..end];
            self.text = &self.text[end + 1..];
            let own = text.ends_with('/');
            return Some((
                text.trim_end_matches('/')
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_string(),
                own,
            ));
        }
    }

    fn inner(&mut self, name: &str) -> Option<String> {
        let mut out = String::new();
        loop {
            let i = self.text.find('<')?;
            let mut text = &self.text[..i];
            while let Some(a) = text.find('&') {
                out += &text[..a];
                let e = text[a..].find(';')?;
                let w = &text[a + 1..a + e];
                out.push(match w {
                    "lt" => '<',
                    "gt" => '>',
                    "amp" => '&',
                    "quot" => '"',
                    "apos" => '\'',
                    _ => {
                        let d = w.strip_prefix('#')?;
                        char::from_u32(match d.strip_prefix('x') {
                            Some(h) => u32::from_str_radix(h, 16).ok()?,
                            None => d.parse().ok()?,
                        })?
                    }
                });
                text = &text[a + e + 1..];
            }
            out += text;
            self.text = &self.text[i..];
            if let Some(rest) = self.text.strip_prefix("<![CDATA[") {
                let e = rest.find("]]>")?;
                out += &rest[..e];
                self.text = &rest[e + 3..];
            } else if let Some(r) = self.text.strip_prefix("<!--") {
                self.text = &r[r.find("-->")? + 3..];
            } else {
                let rest = self
                    .text
                    .strip_prefix("</")?
                    .strip_prefix(name)?
                    .trim_start()
                    .strip_prefix('>')?;
                self.text = rest;
                return Some(out);
            }
        }
    }

    unsafe fn root(&mut self) -> Option<Id> {
        let (mut name, mut own) = self.tag()?;
        if name == "plist" {
            if own {
                return None;
            }
            (name, own) = self.tag()?;
        }
        self.value(&name, own, 0)
    }

    unsafe fn value(&mut self, name: &str, own: bool, deep: usize) -> Option<Id> {
        if deep > DEEP {
            return None;
        }
        let inner = |me: &mut Self| {
            if own {
                Some(String::new())
            } else {
                me.inner(name)
            }
        };
        Some(match name {
            "dict" => {
                let mut list = vec![];
                if !own {
                    loop {
                        let (text, e) = self.tag()?;
                        if text == "/dict" {
                            break;
                        }
                        if text != "key" {
                            return None;
                        }
                        let key = if e { String::new() } else { self.inner("key")? };
                        let (t, e) = self.tag()?;
                        let x = self.value(&t, e, deep + 1)?;
                        list.push((string(&key), x));
                    }
                }
                if let [(k, x)] = list[..] {
                    if text(k) == "CF$UID" {
                        if let Some(n) = num(x) {
                            return Some(uid(n.0.as_u64()));
                        }
                    }
                }
                self.make.map(&list)
            }
            "array" => {
                let mut list = vec![];
                if !own {
                    loop {
                        let (text, e) = self.tag()?;
                        if text == "/array" {
                            break;
                        }
                        list.push(self.value(&text, e, deep + 1)?);
                    }
                }
                self.make.list(&list)
            }
            "string" => {
                let t = inner(self)?;
                self.make.text(&t)
            }
            "true" | "false" => {
                inner(self)?;
                boolean(name == "true")
            }
            "integer" => {
                let text = inner(self)?;
                let t = text.trim();
                let (neg, d) = match t.strip_prefix('-') {
                    Some(d) => (true, d),
                    None => (false, t.trim_start_matches('+')),
                };
                let value = match d.strip_prefix("0x").or(d.strip_prefix("0X")) {
                    Some(h) => u64::from_str_radix(h, 16).ok()?,
                    None => d.parse().ok()?,
                };
                if neg {
                    integer((value as i64).wrapping_neg())
                } else if value > i64::MAX as u64 {
                    unsigned(value)
                } else {
                    integer(value as i64)
                }
            }
            "real" => {
                let text = inner(self)?;
                number(match text.trim().to_ascii_lowercase().as_str() {
                    "nan" => f64::NAN,
                    "inf" | "+inf" | "infinity" | "+infinity" => f64::INFINITY,
                    "-inf" | "-infinity" => f64::NEG_INFINITY,
                    t => t.parse().ok()?,
                })
            }
            "date" => {
                let text = inner(self)?;
                date(
                    date::parse(
                        text.trim(),
                        "yyyy-MM-dd'T'HH:mm:ssX",
                        &date::Zone::fixed(0, "GMT"),
                        false,
                    )?
                    .0,
                )
            }
            "data" => {
                let t = inner(self)?;
                self.make.data(&from_base64(t.as_bytes(), true)?)
            }
            _ => return None,
        })
    }
}

struct Old<'a> {
    text: &'a [u8],
    place: usize,
    make: Make,
}

impl Old<'_> {
    fn skip(&mut self) {
        while let Some(letter) = self.text.get(self.place) {
            if letter.is_ascii_whitespace() {
                self.place += 1;
            } else if self.text[self.place..].starts_with(b"//") {
                while self.text.get(self.place).is_some_and(|c| *c != b'\n') {
                    self.place += 1;
                }
            } else if self.text[self.place..].starts_with(b"/*") {
                self.place += 2;
                while self.place < self.text.len() && !self.text[self.place..].starts_with(b"*/") {
                    self.place += 1;
                }
                self.place += 2;
            } else {
                break;
            }
        }
    }

    fn eat(&mut self, letter: u8) -> bool {
        self.skip();
        let r = self.text.get(self.place) == Some(&letter);
        self.place += r as usize;
        r
    }

    fn word(&mut self) -> Option<String> {
        self.skip();
        let q = *self.text.get(self.place)?;
        let mut bytes = vec![];
        if q != b'"' && q != b'\'' {
            while let Some(letter) = self.text.get(self.place) {
                if letter.is_ascii_alphanumeric() || b"_$/:.-".contains(letter) || *letter >= 128 {
                    bytes.push(*letter);
                    self.place += 1;
                } else {
                    break;
                }
            }
            return (!bytes.is_empty()).then(|| String::from_utf8_lossy(&bytes).into_owned());
        }
        self.place += 1;
        let put = |c: char, v: &mut Vec<u8>| {
            let mut b = [0; 4];
            v.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
        };
        let mut high = 0u32;
        loop {
            let letter = *self.text.get(self.place)?;
            self.place += 1;
            if letter == q {
                return Some(String::from_utf8_lossy(&bytes).into_owned());
            }
            if letter != b'\\' {
                bytes.push(letter);
                continue;
            }
            let e = *self.text.get(self.place)?;
            self.place += 1;
            match e {
                b'n' => bytes.push(b'\n'),
                b't' => bytes.push(b'\t'),
                b'r' => bytes.push(b'\r'),
                b'a' => bytes.push(7),
                b'b' => bytes.push(8),
                b'f' => bytes.push(12),
                b'v' => bytes.push(11),
                b'\n' => bytes.push(b'\n'),
                b'U' | b'u' => {
                    let mut number = 0;
                    for _ in 0..4 {
                        match self
                            .text
                            .get(self.place)
                            .and_then(|c| (*c as char).to_digit(16))
                        {
                            Some(d) => {
                                number = number * 16 + d;
                                self.place += 1;
                            }
                            None => break,
                        }
                    }
                    if number & 0xfc00 == 0xd800 {
                        high = number;
                    } else if number & 0xfc00 == 0xdc00 && high != 0 {
                        put(
                            char::from_u32(0x10000 + ((high & 0x3ff) << 10) + (number & 0x3ff))?,
                            &mut bytes,
                        );
                        high = 0;
                    } else {
                        put(char::from_u32(number).unwrap_or('\u{fffd}'), &mut bytes);
                    }
                }
                b'0'..=b'7' => {
                    let mut number = (e - b'0') as u32;
                    for _ in 0..2 {
                        match self.text.get(self.place) {
                            Some(d @ b'0'..=b'7') => {
                                number = number * 8 + (d - b'0') as u32;
                                self.place += 1;
                            }
                            _ => break,
                        }
                    }
                    put(char::from_u32(number)?, &mut bytes);
                }
                c => bytes.push(c),
            }
        }
    }

    unsafe fn pairs(&mut self, end: Option<u8>, deep: usize) -> Option<Id> {
        let mut list = vec![];
        loop {
            self.skip();
            match end {
                Some(letter) => {
                    if self.eat(letter) {
                        break;
                    }
                }
                None => {
                    if self.place >= self.text.len() {
                        break;
                    }
                }
            }
            let word = self.word()?;
            let x = if self.eat(b'=') {
                self.value(deep + 1)?
            } else {
                self.make.text(&word)
            };
            list.push((string(&word), x));
            if !self.eat(b';') {
                self.skip();
                if self.place < self.text.len() && self.text.get(self.place).copied() != end {
                    return None;
                }
            }
        }
        Some(self.make.map(&list))
    }

    unsafe fn value(&mut self, deep: usize) -> Option<Id> {
        if deep > DEEP {
            return None;
        }
        if self.eat(b'{') {
            return self.pairs(Some(b'}'), deep);
        }
        if self.eat(b'(') {
            let mut list = vec![];
            while !self.eat(b')') {
                list.push(self.value(deep + 1)?);
                if !self.eat(b',') {
                    if self.eat(b')') {
                        break;
                    }
                    return None;
                }
            }
            return Some(self.make.list(&list));
        }
        if self.eat(b'<') {
            let e = self.text[self.place..].iter().position(|c| *c == b'>')?;
            let h: Vec<u8> = self.text[self.place..self.place + e]
                .iter()
                .copied()
                .filter(|c| !c.is_ascii_whitespace())
                .collect();
            self.place += e + 1;
            let list: Option<Vec<u8>> = h
                .chunks(2)
                .map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok())
                .collect();
            return Some(self.make.data(&list?));
        }
        let w = self.word()?;
        Some(self.make.text(&w))
    }

    unsafe fn root(&mut self) -> Option<Id> {
        self.skip();
        if self.place >= self.text.len() {
            return Some(self.make.map(&[]));
        }
        if matches!(self.text[self.place], b'{' | b'(' | b'<') {
            let v = self.value(0)?;
            self.skip();
            return (self.place >= self.text.len()).then_some(v);
        }
        let at = self.place;
        self.word()?;
        self.skip();
        if self.place >= self.text.len() {
            self.place = at;
            return self.value(0);
        }
        self.place = at;
        self.pairs(None, 0)
    }
}

pub unsafe fn plist_xml(object: Id) -> Option<String> {
    let mut text = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST \
         1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n",
    );
    write_xml(object, 0, &mut text)?;
    text += "</plist>\n";
    Some(text)
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

unsafe fn sorted(d: Id) -> Option<Vec<(String, Id, Id)>> {
    let mut list = vec![];
    for (k, x) in pairs(d) {
        if !is!(k, "NSString") {
            return None;
        }
        list.push((text(k), k, x));
    }
    list.sort();
    Some(list)
}

unsafe fn write_xml(object: Id, deep: usize, s: &mut String) -> Option<()> {
    if deep > DEEP {
        return None;
    }
    let t = "\t".repeat(deep);
    s.push_str(&t);
    if is!(object, "NSString") {
        *s += &format!("<string>{}</string>\n", escape(&text(object)));
    } else if is!(object, "__NSCFBoolean") {
        *s += if num(object)?.0.as_i64() != 0 {
            "<true/>\n"
        } else {
            "<false/>\n"
        };
    } else if let Some((number, _)) = num(object) {
        *s += &match number {
            Num::I(v) => format!("<integer>{v}</integer>\n"),
            Num::U(v) => format!("<integer>{v}</integer>\n"),
            Num::D(v) => format!("<real>{}</real>\n", number::show(v, false)),
        };
    } else if is!(object, "NSDictionary") {
        let list = sorted(object)?;
        if list.is_empty() {
            *s += "<dict/>\n";
            return Some(());
        }
        *s += "<dict>\n";
        for (k, _, x) in list {
            *s += &format!("{t}\t<key>{}</key>\n", escape(&k));
            write_xml(x, deep + 1, s)?;
        }
        *s += &format!("{t}</dict>\n");
    } else if is!(object, "NSArray") {
        let list = items(object);
        if list.is_empty() {
            *s += "<array/>\n";
            return Some(());
        }
        *s += "<array>\n";
        for x in list {
            write_xml(x, deep + 1, s)?;
        }
        *s += &format!("{t}</array>\n");
    } else if is!(object, "NSData") {
        *s += "<data>\n";
        for l in base64(bytes(object), 0).as_bytes().chunks(76) {
            *s += &format!("{t}{}\n", std::str::from_utf8(l).unwrap());
        }
        *s += &format!("{t}</data>\n");
    } else if is!(object, "NSDate") {
        *s += &format!(
            "<date>{}</date>\n",
            date::show(
                time_of(object),
                "yyyy-MM-dd'T'HH:mm:ss'Z'",
                &date::Zone::fixed(0, "GMT")
            )
        );
    } else if let Some(uid) = try_ivars::<Uid>(object) {
        *s += &format!(
            "<dict>\n{t}\t<key>CF$UID</key>\n{t}\t<integer>{}</integer>\n{t}</dict>\n",
            uid.0.get()
        );
    } else {
        return None;
    }
    Some(())
}

pub unsafe fn plist_binary(object: Id) -> Option<Vec<u8>> {
    #[derive(PartialEq, Eq, Hash)]
    enum Key {
        Text(Vec<u16>),
        Int(u8, u64),
        Obj(Id),
    }

    enum Node {
        Raw(Vec<u8>),
        List(u8, Vec<usize>),
        Map(Vec<usize>, Vec<usize>),
    }

    struct Out {
        seen: HashMap<Key, usize>,
        nodes: Vec<Node>,
    }

    fn head(k: u8, count: usize) -> Vec<u8> {
        if count < 15 {
            vec![k << 4 | count as u8]
        } else {
            let mut v = vec![k << 4 | 15];
            v.extend(int(count as u64));
            v
        }
    }

    fn int(count: u64) -> Vec<u8> {
        if count < 256 {
            vec![0x10, count as u8]
        } else if count < 65536 {
            let mut v = vec![0x11];
            v.extend((count as u16).to_be_bytes());
            v
        } else if count < 1 << 32 {
            let mut v = vec![0x12];
            v.extend((count as u32).to_be_bytes());
            v
        } else {
            let mut v = vec![0x13];
            v.extend(count.to_be_bytes());
            v
        }
    }

    unsafe fn add(o: Id, out: &mut Out, deep: usize) -> Option<usize> {
        if deep > DEEP {
            return None;
        }
        let mut chars_ = vec![];
        let key = if is!(o, "NSString") {
            chars_ = chars(o).units().collect();
            Key::Text(chars_.clone())
        } else if is!(o, "__NSCFBoolean") {
            Key::Int(0, num(o)?.0.as_u64())
        } else if let Some((number, _)) = num(o) {
            match number {
                Num::I(v) => Key::Int(1, v as u64),
                Num::U(v) => Key::Int(if v > i64::MAX as u64 { 4 } else { 1 }, v),
                Num::D(v) => Key::Int(2, v.to_bits()),
            }
        } else {
            Key::Obj(o)
        };
        if let Some(i) = out.seen.get(&key) {
            return Some(*i);
        }
        let at = out.nodes.len();
        out.nodes.push(Node::Raw(vec![]));
        let node = match &key {
            Key::Text(_) => {
                let mut bytes;
                if chars_.iter().all(|c| *c < 128) {
                    bytes = head(5, chars_.len());
                    bytes.extend(chars_.iter().map(|c| *c as u8));
                } else {
                    bytes = head(6, chars_.len());
                    bytes.extend(chars_.iter().flat_map(|c| c.to_be_bytes()));
                }
                Node::Raw(bytes)
            }
            Key::Int(0, v) => Node::Raw(vec![8 + (*v != 0) as u8]),
            Key::Int(1, v) => Node::Raw(int(*v)),
            Key::Int(4, value) => {
                let mut b = vec![0x14];
                b.extend((*value as u128).to_be_bytes());
                Node::Raw(b)
            }
            Key::Int(_, v) => {
                let mut b = vec![0x23];
                b.extend(v.to_be_bytes());
                Node::Raw(b)
            }
            Key::Obj(_) => {
                if is!(o, "NSDictionary") {
                    let p = sorted(o)?;
                    let mut k = vec![];
                    for (_, x, _) in &p {
                        k.push(add(*x, out, deep + 1)?);
                    }
                    let mut list = vec![];
                    for (_, _, x) in &p {
                        list.push(add(*x, out, deep + 1)?);
                    }
                    Node::Map(k, list)
                } else if is!(o, "NSArray") {
                    let mut list = vec![];
                    for x in items(o) {
                        list.push(add(x, out, deep + 1)?);
                    }
                    Node::List(10, list)
                } else if is!(o, "NSData") {
                    let data = bytes(o);
                    let mut v = head(4, data.len());
                    v.extend(data);
                    Node::Raw(v)
                } else if is!(o, "NSDate") {
                    let mut v = vec![0x33];
                    v.extend(time_of(o).to_be_bytes());
                    Node::Raw(v)
                } else if let Some(uid) = try_ivars::<Uid>(o) {
                    let n = uid.0.get().to_be_bytes();
                    let z = n.iter().position(|b| *b != 0).unwrap_or(7);
                    let mut v = vec![0x80 | (7 - z) as u8];
                    v.extend(&n[z..]);
                    Node::Raw(v)
                } else {
                    return None;
                }
            }
        };
        out.nodes[at] = node;
        out.seen.insert(key, at);
        Some(at)
    }
    let mut out = Out {
        seen: HashMap::new(),
        nodes: vec![],
    };
    let top = add(object, &mut out, 0)?;
    let nodes = out.nodes.len();
    let width = |n: usize| {
        if n < 256 {
            1
        } else if n < 65536 {
            2
        } else if n < 1 << 32 {
            4
        } else {
            8
        }
    };
    let rs = width(nodes);
    let put = |b: &mut Vec<u8>, v: usize, w: usize| b.extend(&(v as u64).to_be_bytes()[8 - w..]);
    let mut bytes = b"bplist00".to_vec();
    let mut at = vec![];
    for x in out.nodes {
        at.push(bytes.len());
        match x {
            Node::Raw(r) => bytes.extend(r),
            Node::List(k, list) => {
                bytes.extend(head(k, list.len()));
                for i in list {
                    put(&mut bytes, i, rs);
                }
            }
            Node::Map(k, v) => {
                bytes.extend(head(13, k.len()));
                for i in k.into_iter().chain(v) {
                    put(&mut bytes, i, rs);
                }
            }
        }
    }
    let table = bytes.len();
    let os = width(table);
    for a in at {
        put(&mut bytes, a, os);
    }
    bytes.extend([0; 6]);
    bytes.push(os as u8);
    bytes.push(rs as u8);
    for v in [nodes, top, table] {
        put(&mut bytes, v, 8);
    }
    Some(bytes)
}

unsafe fn write(object: Id, form: usize, e: usize) -> Id {
    let r = if form == 200 {
        plist_binary(object)
    } else {
        if form == 1 {
            raise(
                "NSInvalidArgumentException",
                "writing of old-style property lists is not supported",
            );
        }
        plist_xml(object).map(|s| s.into_bytes())
    };
    match r {
        Some(b) => own(b),
        None => {
            put_error(e, || {
                error(
                    "NSCocoaErrorDomain",
                    3851,
                    "Property list invalid for format",
                )
            });
            0
        }
    }
}

unsafe fn read(bytes: &[u8], how: usize, form: *mut usize, e: usize) -> Id {
    match plist_parse(bytes, how) {
        Some((o, f)) => {
            if !form.is_null() {
                *form = f;
            }
            o
        }
        None => {
            put_error(e, || {
                error(
                    "NSCocoaErrorDomain",
                    3840,
                    "The data couldn’t be read because it isn’t in the correct format.",
                )
            });
            0
        }
    }
}

crate::classes! {
    class __NSCFKeyedArchiverUID: NSObject [Uid] {
        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            objc_retain(me)
        }

        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            try_ivars::<Uid>(o).is_some_and(|u| u.0.get() == ivars::<Uid>(me).0.get())
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> u64 {
            ivars::<Uid>(me).0.get()
        }
    }

    class NSPropertyListSerialization: NSObject [()] {
        + "dataWithPropertyList:format:options:error:" "@@:@QQ^@"
        fn(me: Id, s: Sel, o: Id, f: usize, opt: usize, e: usize) -> Id {
            write(o, f, e)
        }

        + "propertyListWithData:options:format:error:" "@@:@Q^Q^@"
        fn(me: Id, s: Sel, d: Id, how: usize, f: *mut usize, e: usize) -> Id {
            if d == 0 {
                0
            } else {
                read(bytes(d), how, f, e)
            }
        }

        + "dataFromPropertyList:format:errorDescription:" "@@:@Q^@"
        fn(me: Id, s: Sel, o: Id, f: usize, e: usize) -> Id {
            let mut x = 0usize;
            let r = write(o, f, &mut x as *mut usize as usize);
            if r == 0 {
                put_error(e, || cfstr("Property list invalid for format"));
            }
            r
        }

        + "propertyListFromData:mutabilityOption:format:errorDescription:" "@@:@Q^Q^@"
        fn(me: Id, s: Sel, d: Id, how: usize, f: *mut usize, e: usize) -> Id {
            if d == 0 {
                return 0;
            }
            let mut x = 0usize;
            let r = read(bytes(d), how, f, &mut x as *mut usize as usize);
            if r == 0 {
                put_error(e, || cfstr("Property list could not be read"));
            }
            r
        }

        + "propertyList:isValidForFormat:" "c@:@Q"
        fn(me: Id, s: Sel, o: Id, f: usize) -> bool {
            plist_xml(o).is_some()
        }
    }
}

crate::apis_c! {
    fn CFPropertyListCreateWithData(a: Id, d: Id, how: usize, f: *mut usize, e: usize) -> Id {
        let object = read(bytes(d), how, f, e);
        if e != 0 && object == 0 {
            objc_retain(read_at(e));
        }
        objc_retain(object)
    }

    fn CFPropertyListCreateData(a: Id, o: Id, f: usize, opt: usize, e: usize) -> Id {
        let object = write(o, f, e);
        if e != 0 && object == 0 {
            objc_retain(read_at(e));
        }
        objc_retain(object)
    }

    fn CFPropertyListCreateFromXMLData(a: Id, d: Id, how: usize, e: usize) -> Id {
        objc_retain(read(bytes(d), how, std::ptr::null_mut(), 0))
    }

    fn CFPropertyListCreateXMLData(a: Id, o: Id) -> Id {
        objc_retain(write(o, 100, 0))
    }

    fn CFPropertyListIsValid(o: Id, f: usize) -> bool {
        plist_xml(o).is_some()
    }

    fn CFPropertyListCreateDeepCopy(a: Id, o: Id, how: usize) -> Id {
        plist_binary(o)
            .and_then(|b| plist_parse(&b, how))
            .map_or(0, |o| objc_retain(o.0))
    }
}
