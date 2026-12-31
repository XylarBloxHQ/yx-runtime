use std::cell::UnsafeCell;

use super::*;

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Url {
    pub scheme: Option<String>,
    pub user: Option<String>,
    pub pass: Option<String>,
    pub host: Option<String>,
    pub port: Option<String>,
    pub path: String,
    pub query: Option<String>,
    pub fragment: Option<String>,
}

impl Url {
    pub fn parse(text: &str) -> Url {
        let mut url = Url::default();
        let mut s = text;
        if let Some((a, f)) = s.split_once('#') {
            url.fragment = Some(f.into());
            s = a;
        }
        if let Some((a, q)) = s.split_once('?') {
            url.query = Some(q.into());
            s = a;
        }
        if let Some(i) = s.find(':') {
            let a = &s[..i];
            if a.starts_with(|c: char| c.is_ascii_alphabetic())
                && a.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
            {
                url.scheme = Some(a.into());
                s = &s[i + 1..];
            }
        }
        if let Some(rest) = s.strip_prefix("//") {
            let i = rest.find('/').unwrap_or(rest.len());
            let (mut a, path) = rest.split_at(i);
            s = path;
            if let Some((w, h)) = a.rsplit_once('@') {
                let (name, p) = w
                    .split_once(':')
                    .map_or((w, None), |(n, p)| (n, Some(p.to_string())));
                url.user = Some(name.into());
                url.pass = p;
                a = h;
            }
            let close = a.rfind(']').unwrap_or(0);
            if let Some(i) = a.rfind(':').filter(|i| *i >= close) {
                url.port = Some(a[i + 1..].into());
                a = &a[..i];
            }
            url.host = Some(a.into());
        }
        url.path = s.into();
        url
    }

    pub fn text(&self) -> String {
        let mut out = String::new();
        if let Some(s) = &self.scheme {
            out += s;
            out.push(':');
        }
        if let Some(h) = &self.host {
            out += "//";
            if let Some(user) = &self.user {
                out += user;
                if let Some(p) = &self.pass {
                    out.push(':');
                    out += p;
                }
                out.push('@');
            }
            out += h;
            if let Some(p) = &self.port {
                out.push(':');
                out += p;
            }
        }
        out += &self.path;
        if let Some(q) = &self.query {
            out.push('?');
            out += q;
        }
        if let Some(f) = &self.fragment {
            out.push('#');
            out += f;
        }
        out
    }

    pub fn resolved(&self, base: &Url) -> Url {
        let mut url = self.clone();
        if url.scheme.is_some() {
            return url;
        }
        url.scheme = base.scheme.clone();
        if url.host.is_some() {
            return url;
        }
        (url.host, url.port, url.user, url.pass) = (
            base.host.clone(),
            base.port.clone(),
            base.user.clone(),
            base.pass.clone(),
        );
        if url.path.is_empty() {
            url.path = base.path.clone();
            if url.query.is_none() {
                url.query = base.query.clone();
            }
        } else {
            if !url.path.starts_with('/') {
                let dir = match base.path.rfind('/') {
                    Some(i) => &base.path[..=i],
                    None if base.host.is_some() => "/",
                    None => "",
                };
                url.path = format!("{dir}{}", url.path);
            }
            url.path = no_dots(&url.path);
        }
        url
    }
}

fn no_dots(path: &str) -> String {
    let mut list: Vec<&str> = vec![];
    let lines: Vec<&str> = path.split('/').collect();
    for (i, text) in lines.iter().enumerate() {
        let last = i + 1 == lines.len();
        match *text {
            "." => {
                if last {
                    list.push("");
                }
            }
            ".." => {
                if list.len() > 1 || list.len() == 1 && !list[0].is_empty() {
                    list.pop();
                }
                if last {
                    list.push("");
                }
            }
            s => list.push(s),
        }
    }
    list.join("/")
}

const PLAIN: &str = "-._~:/?#[]@!$&'()*+,;=%";
const PATH_OK: &str = "-._~:/@!$&'()*+,=";

fn clean(text: &str, strict: bool) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    let bytes = text.as_bytes();
    let hex = |i: usize| bytes.get(i).is_some_and(|c| c.is_ascii_hexdigit());
    let mut out = String::with_capacity(text.len());
    let mut hash = false;
    let start = text.find("://").map_or(0, |i| i + 3);
    let host = text[start..].find('/').map_or(text.len(), |i| start + i);
    for (i, letter) in text.char_indices() {
        let ok = letter.is_ascii_alphanumeric()
            || PLAIN.contains(letter)
                && match letter {
                    '%' => hex(i + 1) && hex(i + 2),
                    '#' => !std::mem::replace(&mut hash, true),
                    '[' | ']' => start > 0 && i < host,
                    _ => true,
                };
        if ok {
            out.push(letter);
        } else if strict {
            return None;
        } else {
            let mut b = [0; 4];
            for x in letter.encode_utf8(&mut b).bytes() {
                out += &format!("%{x:02X}");
            }
        }
    }

    if start > 0 {
        let url = Url::parse(&out);
        if url
            .port
            .as_ref()
            .is_some_and(|p| !p.bytes().all(|c| c.is_ascii_digit()))
            || url.scheme.is_none()
        {
            return None;
        }
    }
    Some(out)
}

#[derive(Default)]
pub struct UrlVars(UnsafeCell<(String, Id, Option<Box<Url>>)>);

impl Drop for UrlVars {
    fn drop(&mut self) {
        unsafe {
            objc_release(self.0.get_mut().1);
        }
    }
}

unsafe fn url_of(o: Id) -> &'static (String, Id, Option<Box<Url>>) {
    &*ivars::<UrlVars>(o).0.get()
}

unsafe fn set(object: Id, text: String, base: Id) -> Id {
    let url = Url::parse(&text);
    let (full, base) = if base != 0 && url.scheme.is_none() {
        (url.resolved(&full(base)), objc_retain(base))
    } else {
        (url, 0)
    };
    *ivars::<UrlVars>(object).0.get() = (text, base, Some(Box::new(full)));
    object
}

pub unsafe fn full(object: Id) -> Url {
    match try_ivars::<UrlVars>(object).map(|v| &(*v.0.get()).2) {
        Some(Some(u)) => (**u).clone(),
        _ => Url::default(),
    }
}

pub fn url(s: &str) -> Id {
    unsafe { clean(s, false).map_or(0, |t| auto(set(create(cls!("NSURL")), t, 0))) }
}

pub unsafe fn url_text(o: Id) -> String {
    full(o).text()
}

fn encode(path: &str, ok: &str) -> String {
    let mut out = String::new();
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || ok.as_bytes().contains(&byte) {
            out.push(byte as char);
        } else {
            out += &format!("%{byte:02X}");
        }
    }
    out
}

pub fn decode_url(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    if !bytes.contains(&b'%') {
        return Some(text.into());
    }
    let mut data = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let h = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            data.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            data.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(data).ok()
}

pub fn file_url(p: &str, dir: Option<bool>) -> Id {
    unsafe { auto(set_file(create(cls!("NSURL")), p, dir)) }
}

unsafe fn set_file(object: Id, path: &str, dir: Option<bool>) -> Id {
    let p = expand(path);
    let p = if p.starts_with('/') {
        p
    } else {
        let d = std::env::current_dir().unwrap_or_default();
        format!("{}/{}", d.display(), p.strip_prefix("./").unwrap_or(&p))
    };
    let dir =
        dir.unwrap_or_else(|| p.ends_with('/') || std::fs::metadata(&p).is_ok_and(|m| m.is_dir()));
    let p = p.trim_end_matches('/');
    set(
        object,
        format!(
            "file://{}{}",
            encode(p, PATH_OK),
            if dir || p.is_empty() { "/" } else { "" }
        ),
        0,
    )
}

pub unsafe fn path_of(object: Id) -> String {
    if object == 0 {
        return String::new();
    }
    if is!(object, "NSString") {
        return text(object);
    }
    path(&full(object)).unwrap_or_default()
}

fn path(url: &Url) -> Option<String> {
    if url.path.is_empty() {
        return if url.host.is_some() || url.scheme.is_none() {
            Some(String::new())
        } else {
            None
        };
    }
    if url.scheme.is_some() && url.host.is_none() && !url.path.starts_with('/') {
        return None;
    }
    let path = decode_url(&url.path)?;
    Some(if path.len() > 1 {
        path.trim_end_matches('/').to_string()
    } else {
        path
    })
    .map(|p| if p.is_empty() { "/".into() } else { p })
}

unsafe fn with(object: Id, f: impl FnOnce(&mut Url)) -> Id {
    let mut u = full(object);
    f(&mut u);
    auto(set(create(cls!("NSURL")), u.text(), 0))
}

fn opt(s: Option<String>) -> Id {
    s.map_or(0, |s| unsafe { string(&s) })
}

fn is_file(url: &Url) -> bool {
    url.scheme
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case("file"))
}

unsafe fn append(me: Id, name: &str, dir: Option<bool>) -> Id {
    let url = full(me);
    let slash = name.ends_with('/');
    let n = name.trim_matches('/');
    let path = format!("{}/{}", url.path.trim_end_matches('/'), encode(n, PATH_OK));
    let dir = dir.unwrap_or_else(|| {
        slash
            || is_file(&url)
                && decode_url(&path).is_some_and(|p| std::fs::metadata(p).is_ok_and(|m| m.is_dir()))
    });
    with(me, |u| u.path = if dir { format!("{path}/") } else { path })
}

crate::classes! {
    class NSURL: NSObject [UrlVars] {
        + "URLWithString:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            if t == 0 {
                return 0;
            }
            clean(&text(t), false).map_or(0, |t| auto(set(create(me), t, 0)))
        }

        + "URLWithString:encodingInvalidCharacters:" "@@:@c"
        fn(me: Id, s: Sel, t: Id, e: i8) -> Id {
            if t == 0 {
                return 0;
            }
            clean(&text(t), e == 0).map_or(0, |t| auto(set(create(me), t, 0)))
        }

        + "URLWithString:relativeToURL:" "@@:@@"
        fn(me: Id, s: Sel, t: Id, b: Id) -> Id {
            if t == 0 {
                return 0;
            }
            let t = text(t);
            if t.is_empty() && b != 0 {
                return auto(set(create(me), t, b));
            }
            clean(&t, false).map_or(0, |t| auto(set(create(me), t, b)))
        }

        + "fileURLWithPath:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            if p == 0 {
                raise(
                    "NSInvalidArgumentException",
                    "*** -[NSURL initFileURLWithPath:]: nil string parameter",
                );
            }
            file_url(&text(p), None)
        }

        + "fileURLWithPath:isDirectory:" "@@:@c"
        fn(me: Id, s: Sel, p: Id, d: i8) -> Id {
            file_url(&text(p), Some(d != 0))
        }

        + "fileURLWithPath:relativeToURL:" "@@:@@"
        fn(me: Id, s: Sel, p: Id, b: Id) -> Id {
            let path = text(p);
            if path.starts_with('/') || b == 0 {
                file_url(&path, None)
            } else {
                append(b, &path, None)
            }
        }

        + "fileURLWithPathComponents:" "@@:@"
        fn(me: Id, s: Sel, v: Id) -> Id {
            file_url(
                &items(v)
                    .into_iter()
                    .fold(String::new(), |a, c| join(&a, &text(c))),
                None,
            )
        }

        + "fileURLWithFileSystemRepresentation:isDirectory:relativeToURL:" "@@:r*c@"
        fn(me: Id, s: Sel, p: *const u8, d: i8, b: Id) -> Id {
            file_url(&astr(p), Some(d != 0))
        }

        - "initWithString:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            match (t != 0).then(|| clean(&text(t), false)).flatten() {
                Some(t) => set(me, t, 0),
                None => {
                    objc_release(me);
                    0
                }
            }
        }

        - "initWithString:relativeToURL:" "@@:@@"
        fn(me: Id, s: Sel, t: Id, b: Id) -> Id {
            match (t != 0).then(|| clean(&text(t), false)).flatten() {
                Some(t) => set(me, t, b),
                None => {
                    objc_release(me);
                    0
                }
            }
        }

        - "initFileURLWithPath:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            set_file(me, &text(p), None)
        }

        - "initFileURLWithPath:isDirectory:" "@@:@c"
        fn(me: Id, s: Sel, p: Id, d: i8) -> Id {
            set_file(me, &text(p), Some(d != 0))
        }

        - "absoluteString" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&url_text(me))
        }

        - "relativeString" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&url_of(me).0)
        }

        - "baseURL" "@@:"
        fn(me: Id, s: Sel) -> Id {
            url_of(me).1
        }

        - "absoluteURL" "@@:"
        fn(me: Id, s: Sel) -> Id {
            if url_of(me).1 == 0 {
                me
            } else {
                with(me, |_| {})
            }
        }

        - "scheme" "@@:"
        fn(me: Id, s: Sel) -> Id {
            opt(full(me).scheme)
        }

        - "host" "@@:"
        fn(me: Id, s: Sel) -> Id {
            opt(full(me)
                .host
                .filter(|h| !h.is_empty())
                .map(|h| decode_url(h.trim_matches(['[', ']'])).unwrap_or(h)))
        }

        - "port" "@@:"
        fn(me: Id, s: Sel) -> Id {
            full(me)
                .port
                .and_then(|p| p.parse().ok())
                .map_or(0, integer)
        }

        - "user" "@@:"
        fn(me: Id, s: Sel) -> Id {
            opt(full(me).user.and_then(|u| decode_url(&u)))
        }

        - "password" "@@:"
        fn(me: Id, s: Sel) -> Id {
            opt(full(me).pass)
        }

        - "path" "@@:"
        fn(me: Id, s: Sel) -> Id {
            opt(path(&full(me)))
        }

        - "relativePath" "@@:"
        fn(me: Id, s: Sel) -> Id {
            opt(path(&Url::parse(&url_of(me).0)))
        }

        - "query" "@@:"
        fn(me: Id, s: Sel) -> Id {
            opt(full(me).query)
        }

        - "fragment" "@@:"
        fn(me: Id, s: Sel) -> Id {
            opt(full(me).fragment)
        }

        - "parameterString" "@@:"
        fn(me: Id, s: Sel) -> Id {
            opt(full(me).path.split_once(';').map(|p| p.1.to_string()))
        }

        - "resourceSpecifier" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let url = full(me);
            string(&match &url.scheme {
                Some(s) => url.text()[s.len() + 1..].to_string(),
                None => url.text(),
            })
        }

        - "isFileURL" "c@:"
        fn(me: Id, s: Sel) -> bool {
            is_file(&full(me))
        }

        - "hasDirectoryPath" "c@:"
        fn(me: Id, s: Sel) -> bool {
            full(me).path.ends_with('/')
        }

        - "pathComponents" "@@:"
        fn(me: Id, s: Sel) -> Id {
            match path(&full(me)) {
                Some(p) => msg!(string(&p), "pathComponents", () -> Id),
                None => 0,
            }
        }

        - "lastPathComponent" "@@:"
        fn(me: Id, s: Sel) -> Id {
            path(&full(me)).map_or(0, |p| string(&last_part(&p)))
        }

        - "pathExtension" "@@:"
        fn(me: Id, s: Sel) -> Id {
            path(&full(me)).map_or(0, |p| string(&extension(&p)))
        }

        - "URLByAppendingPathComponent:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            append(me, &text(n), None)
        }

        - "URLByAppendingPathComponent:isDirectory:" "@@:@c"
        fn(me: Id, s: Sel, n: Id, d: i8) -> Id {
            append(me, &text(n), Some(d != 0))
        }

        - "URLByAppendingPathExtension:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            let name = text(n);
            with(me, |url| {
                let dir = url.path.ends_with('/');
                url.path = format!(
                    "{}.{}{}",
                    url.path.trim_end_matches('/'),
                    encode(&name, PATH_OK),
                    if dir { "/" } else { "" }
                )
            })
        }

        - "URLByDeletingLastPathComponent" "@@:"
        fn(me: Id, s: Sel) -> Id {
            with(me, |url| {
                let path = url.path.trim_end_matches('/');
                url.path = match path.rfind('/') {
                    Some(i) => path[..=i].into(),
                    None if path.is_empty() => "../".into(),
                    None => "./".into(),
                }
            })
        }

        - "URLByDeletingPathExtension" "@@:"
        fn(me: Id, s: Sel) -> Id {
            with(me, |url| {
                let dir = url.path.ends_with('/');
                url.path = format!(
                    "{}{}",
                    without_extension(url.path.trim_end_matches('/')),
                    if dir { "/" } else { "" }
                )
            })
        }

        - "URLByStandardizingPath" "@@:"
        fn(me: Id, s: Sel) -> Id {
            with(me, |u| u.path = no_dots(&u.path))
        }

        - "standardizedURL" "@@:"
        fn(me: Id, s: Sel) -> Id {
            with(me, |u| u.path = no_dots(&u.path))
        }

        - "URLByResolvingSymlinksInPath" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let url = full(me);
            match path(&url).and_then(|p| std::fs::canonicalize(p).ok()) {
                Some(p) if is_file(&url) => {
                    file_url(&p.to_string_lossy(), Some(url.path.ends_with('/')))
                }
                _ => me,
            }
        }

        - "filePathURL" "@@:"
        fn(me: Id, s: Sel) -> Id {
            if is_file(&full(me)) {
                me
            } else {
                0
            }
        }

        - "fileReferenceURL" "@@:"
        fn(me: Id, s: Sel) -> Id {
            if is_file(&full(me)) {
                me
            } else {
                0
            }
        }

        - "fileSystemRepresentation" "r*@:"
        fn(me: Id, s: Sel) -> Id {
            msg!(string(&path_of(me)), "UTF8String", () -> usize)
        }

        - "getFileSystemRepresentation:maxLength:" "c@:*Q"
        fn(me: Id, s: Sel, b: *mut u8, n: usize) -> bool {
            put_path(&path_of(me), b, n)
        }

        - "dataRepresentation" "@@:"
        fn(me: Id, s: Sel) -> Id {
            data(url_of(me).0.as_bytes())
        }

        - "startAccessingSecurityScopedResource" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        - "stopAccessingSecurityScopedResource" "v@:"
        fn(me: Id, s: Sel) {}

        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            me == o || is!(o, "NSURL") && url_text(me) == url_text(o)
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            hash(string(&url_text(me)))
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            objc_retain(me)
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let url = url_of(me);
            if url.1 != 0 {
                string(&format!("{} -- {}", url.0, url_text(url.1)))
            } else {
                string(&url.0)
            }
        }

        - "encodeWithCoder:" "v@:@"
        fn(me: Id, s: Sel, c: Id) {
            let url = url_of(me);
            msg!(
                c,
                "encodeObject:forKey:",
                (Id, Id) -> (),
                url.1,
                cfstr("NS.base")
            );
            msg!(
                c,
                "encodeObject:forKey:",
                (Id, Id) -> (),
                string(&url.0),
                cfstr("NS.relative")
            );
        }

        - "initWithCoder:" "@@:@"
        fn(me: Id, s: Sel, c: Id) -> Id {
            let b = msg!(c, "decodeObjectForKey:", (Id) -> Id, cfstr("NS.base"));
            set(
                me,
                text(msg!(
                    c,
                    "decodeObjectForKey:",
                    (Id) -> Id,
                    cfstr("NS.relative")
                )),
                b,
            )
        }

        + "supportsSecureCoding" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }
    }

    class NSURLQueryItem: NSObject [Item] {
        + "queryItemWithName:value:" "@@:@@"
        fn(me: Id, s: Sel, n: Id, v: Id) -> Id {
            auto(query_item(create(me), &text(n), (v != 0).then(|| text(v))))
        }

        - "initWithName:value:" "@@:@@"
        fn(me: Id, s: Sel, n: Id, v: Id) -> Id {
            query_item(me, &text(n), (v != 0).then(|| text(v)))
        }

        - "name" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&(*ivars::<Item>(me).0.get()).0)
        }

        - "value" "@@:"
        fn(me: Id, s: Sel) -> Id {
            opt((*ivars::<Item>(me).0.get()).1.clone())
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            objc_retain(me)
        }

        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            try_ivars::<Item>(o).is_some_and(|i| *i.0.get() == *ivars::<Item>(me).0.get())
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            hash(string(&(*ivars::<Item>(me).0.get()).0))
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let i = &*ivars::<Item>(me).0.get();
            string(&format!(
                "<NSURLQueryItem {me:#x}> {{name = {}, value = {}}}",
                i.0,
                i.1.as_deref().unwrap_or("(null)")
            ))
        }
    }

    class NSURLComponents: NSObject [PartsVars] {
        + "componentsWithString:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            if t == 0 {
                return 0;
            }
            let t = text(t);
            let text = if t.is_empty() {
                t
            } else {
                match clean(&t, false) {
                    Some(t) => t,
                    None => return 0,
                }
            };
            let o = create(me);
            *parts(o) = Url::parse(&text);
            auto(o)
        }

        + "componentsWithURL:resolvingAgainstBaseURL:" "@@:@c"
        fn(me: Id, s: Sel, u: Id, r: i8) -> Id {
            if u == 0 {
                return 0;
            }
            let o = create(me);
            *parts(o) = if r != 0 {
                full(u)
            } else {
                Url::parse(&url_of(u).0)
            };
            auto(o)
        }

        - "initWithString:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            match (t != 0).then(|| clean(&text(t), false)).flatten() {
                Some(text) => {
                    *parts(me) = Url::parse(&text);
                    me
                }
                None => {
                    objc_release(me);
                    0
                }
            }
        }

        - "initWithURL:resolvingAgainstBaseURL:" "@@:@c"
        fn(me: Id, s: Sel, u: Id, r: i8) -> Id {
            *parts(me) = if r != 0 {
                full(u)
            } else {
                Url::parse(&url_of(u).0)
            };
            me
        }

        - "URL" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let t = parts(me).text();
            auto(set(create(cls!("NSURL")), t, 0))
        }

        - "URLRelativeToURL:" "@@:@"
        fn(me: Id, s: Sel, b: Id) -> Id {
            let t = parts(me).text();
            auto(set(create(cls!("NSURL")), t, b))
        }

        - "string" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&parts(me).text())
        }

        - "scheme" "@@:"
        fn(me: Id, s: Sel) -> Id {
            opt(parts(me).scheme.clone())
        }

        - "setScheme:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            parts(me).scheme = some(t)
        }

        - "user" "@@:"
        fn(me: Id, s: Sel) -> Id {
            opt(parts(me).user.as_deref().and_then(decode_url))
        }

        - "setUser:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            parts(me).user = some(t).map(|t| encode(&t, "-._~!$&'()*+,;="));
            if parts(me).host.is_none() {
                parts(me).host = Some(String::new());
            }
        }

        - "password" "@@:"
        fn(me: Id, s: Sel) -> Id {
            opt(parts(me).pass.as_deref().and_then(decode_url))
        }

        - "setPassword:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            parts(me).pass = some(t).map(|t| encode(&t, "-._~!$&'()*+,;="))
        }

        - "host" "@@:"
        fn(me: Id, s: Sel) -> Id {
            opt(parts(me).host.as_deref().and_then(decode_url))
        }

        - "setHost:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            parts(me).host = some(t).map(|t| encode(&t, "-._~!$&'()*+,;=:[]"))
        }

        - "port" "@@:"
        fn(me: Id, s: Sel) -> Id {
            parts(me)
                .port
                .as_ref()
                .and_then(|p| p.parse().ok())
                .map_or(0, integer)
        }

        - "setPort:" "v@:@"
        fn(me: Id, s: Sel, n: Id) {
            parts(me).port = num(n).map(|n| n.0.as_i64().to_string())
        }

        - "path" "@@:"
        fn(me: Id, s: Sel) -> Id {
            opt(decode_url(&parts(me).path))
        }

        - "setPath:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            parts(me).path = encode(&text(t), PATH_OK)
        }

        - "percentEncodedPath" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&parts(me).path)
        }

        - "setPercentEncodedPath:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            parts(me).path = text(t)
        }

        - "query" "@@:"
        fn(me: Id, s: Sel) -> Id {
            opt(parts(me).query.as_deref().and_then(decode_url))
        }

        - "setQuery:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            parts(me).query = some(t).map(|t| encode(&t, "-._~!$&'()*+,;=:@/?"))
        }

        - "percentEncodedQuery" "@@:"
        fn(me: Id, s: Sel) -> Id {
            opt(parts(me).query.clone())
        }

        - "setPercentEncodedQuery:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            parts(me).query = some(t)
        }

        - "fragment" "@@:"
        fn(me: Id, s: Sel) -> Id {
            opt(parts(me).fragment.as_deref().and_then(decode_url))
        }

        - "setFragment:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            parts(me).fragment = some(t).map(|t| encode(&t, "-._~!$&'()*+,;=:@/?"))
        }

        - "queryItems" "@@:"
        fn(me: Id, s: Sel) -> Id {
            match &parts(me).query {
                None => 0,
                Some(q) if q.is_empty() => array(&[]),
                Some(query) => array(
                    &query.split('&')
                        .map(|path| {
                            let (n, v) = path.split_once('=').map_or((path, None), |(n, v)| (n, Some(v)));
                            let d = |t: &str| decode_url(t).unwrap_or(t.into());
                            auto(query_item(create(cls!("NSURLQueryItem")), &d(n), v.map(d)))
                        })
                        .collect::<Vec<_>>(),
                ),
            }
        }

        - "setQueryItems:" "v@:@"
        fn(me: Id, s: Sel, value: Id) {
            const OK: &str = "-._~!$'()*+,;:@/?";
            parts(me).query = (value != 0).then(|| {
                items(value)
                    .into_iter()
                    .map(|i| {
                        let i = &*ivars::<Item>(i).0.get();
                        match &i.1 {
                            Some(v) => {
                                format!("{}={}", encode(&i.0, OK), encode(v, &format!("{OK}=")))
                            }
                            None => encode(&i.0, OK),
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("&")
            })
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            let o = create(isa(me));
            *parts(o) = parts(me).clone();
            o
        }
    }

    class NSURLRequest: NSObject [ReqVars] {
        + "requestWithURL:" "@@:@"
        fn(me: Id, s: Sel, u: Id) -> Id {
            auto(request(create(me), u, 0, 60.0))
        }

        + "requestWithURL:cachePolicy:timeoutInterval:" "@@:@Qd"
        fn(me: Id, s: Sel, u: Id, p: usize, t: f64) -> Id {
            auto(request(create(me), u, p, t))
        }

        - "init" "@@:"
        fn(me: Id, s: Sel) -> Id {
            request(me, 0, 0, 60.0)
        }

        - "initWithURL:" "@@:@"
        fn(me: Id, s: Sel, u: Id) -> Id {
            request(me, u, 0, 60.0)
        }

        - "initWithURL:cachePolicy:timeoutInterval:" "@@:@Qd"
        fn(me: Id, s: Sel, u: Id, p: usize, t: f64) -> Id {
            request(me, u, p, t)
        }

        - "URL" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let o = objc_retain(req(me).url);
            auto(o)
        }

        - "mainDocumentURL" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let o = objc_retain(req(me).document);
            auto(o)
        }

        - "HTTPMethod" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let t = req(me).method.clone();
            string(&t)
        }

        - "allHTTPHeaderFields" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let headers = req(me).headers.clone();
            if headers.is_empty() {
                return 0;
            }
            dict(
                &headers.iter()
                    .map(|(k, v)| (string(k), string(v)))
                    .collect::<Vec<_>>(),
            )
        }

        - "valueForHTTPHeaderField:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            let name = text(n);
            let headers = req(me)
                .headers
                .iter()
                .find(|h| h.0.eq_ignore_ascii_case(&name))
                .map(|h| h.1.clone());
            opt(headers)
        }

        - "HTTPBody" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let o = objc_retain(req(me).body);
            auto(o)
        }

        - "HTTPBodyStream" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let o = objc_retain(req(me).stream);
            auto(o)
        }

        - "timeoutInterval" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            req(me).timeout
        }

        - "cachePolicy" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            req(me).policy
        }

        - "HTTPShouldHandleCookies" "c@:"
        fn(me: Id, s: Sel) -> bool {
            req(me).cookies
        }

        - "HTTPShouldUsePipelining" "c@:"
        fn(me: Id, s: Sel) -> bool {
            req(me).pipelining
        }

        - "networkServiceType" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            req(me).service
        }

        - "allowsCellularAccess" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            if is!(me, "NSMutableURLRequest") {
                same_request(cls!("NSURLRequest"), me)
            } else {
                objc_retain(me)
            }
        }

        - "mutableCopyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            same_request(cls!("NSMutableURLRequest"), me)
        }

        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            if me == o {
                return true;
            }
            if !is!(o, "NSURLRequest") {
                return false;
            }
            let (request, b) = (req(me).clone(), req(o).clone());
            (request.url == b.url || equal(request.url, b.url))
                && request.method == b.method
                && request.headers == b.headers
                && (request.body == b.body || equal(request.body, b.body))
                && request.stream == b.stream
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            let url = req(me).url;
            if url == 0 {
                0
            } else {
                hash(url)
            }
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let url = req(me).url;
            string(&format!(
                "<{} {me:#x}> {{ URL: {} }}",
                runtime_of(isa(me)).name,
                describe(url)
            ))
        }
    }

    class NSMutableURLRequest: NSURLRequest [()] {
        - "setURL:" "v@:@"
        fn(me: Id, s: Sel, u: Id) {
            let o = std::mem::replace(&mut req(me).url, objc_retain(u));
            objc_release(o);
        }

        - "setMainDocumentURL:" "v@:@"
        fn(me: Id, s: Sel, u: Id) {
            let o = std::mem::replace(&mut req(me).document, objc_retain(u));
            objc_release(o);
        }

        - "setHTTPMethod:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            let t = if t == 0 { "GET".into() } else { text(t) };
            req(me).method = t
        }

        - "setAllHTTPHeaderFields:" "v@:@"
        fn(me: Id, s: Sel, d: Id) {
            let list: Vec<(String, String)> = pairs(d)
                .into_iter()
                .map(|(k, v)| (text(k), text(v)))
                .collect();
            req(me).headers = list
        }

        - "setValue:forHTTPHeaderField:" "v@:@@"
        fn(me: Id, s: Sel, value: Id, n: Id) {
            let (name, v) = (text(n), (value != 0).then(|| text(value)));
            let mut request = req(me);
            let i = request.headers.iter().position(|h| h.0.eq_ignore_ascii_case(&name));
            match (i, v) {
                (Some(i), Some(v)) => request.headers[i] = (name, v),
                (Some(i), None) => {
                    request.headers.remove(i);
                }
                (None, Some(v)) => request.headers.push((name, v)),
                _ => {}
            }
        }

        - "addValue:forHTTPHeaderField:" "v@:@@"
        fn(me: Id, s: Sel, v: Id, n: Id) {
            let (name, value) = (text(n), text(v));
            let mut request = req(me);
            match request.headers.iter_mut().find(|h| h.0.eq_ignore_ascii_case(&name)) {
                Some(h) => {
                    h.1.push(',');
                    h.1 += &value;
                }
                None => request.headers.push((name, value)),
            }
        }

        - "setHTTPBody:" "v@:@"
        fn(me: Id, s: Sel, b: Id) {
            let b = if b == 0 { 0 } else { copy(b) };
            let o = {
                let mut request = req(me);
                let s = if b != 0 {
                    std::mem::take(&mut request.stream)
                } else {
                    0
                };
                (std::mem::replace(&mut request.body, b), s)
            };
            objc_release(o.0);
            objc_release(o.1);
        }

        - "setHTTPBodyStream:" "v@:@"
        fn(me: Id, s: Sel, b: Id) {
            let o = {
                let mut request = req(me);
                let s = if b != 0 {
                    std::mem::take(&mut request.body)
                } else {
                    0
                };
                (std::mem::replace(&mut request.stream, objc_retain(b)), s)
            };
            objc_release(o.0);
            objc_release(o.1);
        }

        - "setTimeoutInterval:" "v@:d"
        fn(me: Id, s: Sel, t: f64) {
            req(me).timeout = t
        }

        - "setCachePolicy:" "v@:Q"
        fn(me: Id, s: Sel, p: usize) {
            req(me).policy = p
        }

        - "setHTTPShouldHandleCookies:" "v@:c"
        fn(me: Id, s: Sel, v: i8) {
            req(me).cookies = v != 0
        }

        - "setHTTPShouldUsePipelining:" "v@:c"
        fn(me: Id, s: Sel, v: i8) {
            req(me).pipelining = v != 0
        }

        - "setNetworkServiceType:" "v@:Q"
        fn(me: Id, s: Sel, v: usize) {
            req(me).service = v
        }

        - "setAllowsCellularAccess:" "v@:c"
        fn(me: Id, s: Sel, v: i8) {}

        - "setAllowsExpensiveNetworkAccess:" "v@:c"
        fn(me: Id, s: Sel, v: i8) {}

        - "setAllowsConstrainedNetworkAccess:" "v@:c"
        fn(me: Id, s: Sel, v: i8) {}

        - "setAssumesHTTP3Capable:" "v@:c"
        fn(me: Id, s: Sel, v: i8) {}

        - "setAttribution:" "v@:Q"
        fn(me: Id, s: Sel, v: usize) {}
    }
}

fn some(t: Id) -> Option<String> {
    (t != 0).then(|| unsafe { text(t) })
}

unsafe fn put_path(path: &str, byte: *mut u8, count: usize) -> bool {
    if path.len() >= count {
        return false;
    }
    std::ptr::copy_nonoverlapping(path.as_ptr(), byte, path.len());
    *byte.add(path.len()) = 0;
    true
}

#[derive(Default)]
pub struct Item(UnsafeCell<(String, Option<String>)>);

unsafe fn query_item(o: Id, n: &str, v: Option<String>) -> Id {
    *ivars::<Item>(o).0.get() = (n.into(), v);
    o
}

#[derive(Default)]
pub struct PartsVars(UnsafeCell<Url>);

unsafe fn parts(o: Id) -> &'static mut Url {
    &mut *ivars::<PartsVars>(o).0.get()
}

#[derive(Clone, Default)]
pub struct Req {
    url: Id,
    document: Id,
    method: String,
    headers: Vec<(String, String)>,
    body: Id,
    stream: Id,
    timeout: f64,
    policy: usize,
    cookies: bool,
    pipelining: bool,
    service: usize,
}

#[derive(Default)]
pub struct ReqVars(Mutex<Req>);

impl Drop for ReqVars {
    fn drop(&mut self) {
        let request = self.0.get_mut().unwrap();
        unsafe {
            for o in [request.url, request.document, request.body, request.stream] {
                objc_release(o);
            }
        }
    }
}

unsafe fn req(o: Id) -> std::sync::MutexGuard<'static, Req> {
    ivars::<ReqVars>(o).0.lock().unwrap()
}

unsafe fn request(object: Id, url: Id, policy: usize, timeout: f64) -> Id {
    *req(object) = Req {
        url: objc_retain(url),
        method: "GET".into(),
        timeout,
        policy,
        cookies: true,
        ..Default::default()
    };
    object
}

unsafe fn same_request(class: Class, object: Id) -> Id {
    let request = req(object).clone();
    for x in [request.url, request.document, request.body, request.stream] {
        objc_retain(x);
    }
    let n = create(class);
    *req(n) = request;
    n
}

crate::apis_c! {
    fn CFURLCreateWithString(a: Id, t: Id, b: Id) -> Id {
        objc_retain(msg!(
            cls!("NSURL"),
            "URLWithString:relativeToURL:",
            (Id, Id) -> Id,
            t,
            b
        ))
    }

    fn CFURLCreateWithBytes(a: Id, p: *const u8, n: isize, e: u32, b: Id) -> Id {
        objc_retain(msg!(
            cls!("NSURL"),
            "URLWithString:relativeToURL:",
            (Id, Id) -> Id,
            string(&String::from_utf8_lossy(std::slice::from_raw_parts(
                p,
                n.max(0) as usize
            ))),
            b
        ))
    }

    fn CFURLCreateWithFileSystemPath(a: Id, p: Id, style: isize, dir: u8) -> Id {
        if p == 0 {
            return 0;
        }
        objc_retain(file_url(&text(p), Some(dir != 0)))
    }

    fn CFURLCreateWithFileSystemPathRelativeToBase(
        a: Id,
        p: Id,
        style: isize,
        dir: u8,
        b: Id,
    ) -> Id {
        let t = text(p);
        objc_retain(if t.starts_with('/') || b == 0 {
            file_url(&t, Some(dir != 0))
        } else {
            append(b, &t, Some(dir != 0))
        })
    }

    fn CFURLCreateFromFileSystemRepresentation(a: Id, p: *const u8, n: isize, dir: u8) -> Id {
        objc_retain(file_url(
            &String::from_utf8_lossy(std::slice::from_raw_parts(p, n.max(0) as usize)),
            Some(dir != 0),
        ))
    }

    fn CFURLGetFileSystemRepresentation(u: Id, resolve: u8, b: *mut u8, n: isize) -> bool {
        put_path(&path_of(u), b, n.max(0) as usize)
    }

    fn CFURLCopyFileSystemPath(u: Id, style: isize) -> Id {
        objc_retain(string(&path_of(u)))
    }

    fn CFURLGetString(u: Id) -> Id {
        string(&url_of(u).0)
    }

    fn CFURLGetBaseURL(u: Id) -> Id {
        url_of(u).1
    }

    fn CFURLCopyAbsoluteURL(u: Id) -> Id {
        objc_retain(msg!(u, "absoluteURL", () -> Id))
    }

    fn CFURLCopyScheme(u: Id) -> Id {
        objc_retain(msg!(u, "scheme", () -> Id))
    }

    fn CFURLCopyHostName(u: Id) -> Id {
        objc_retain(msg!(u, "host", () -> Id))
    }

    fn CFURLGetPortNumber(u: Id) -> i32 {
        full(u).port.and_then(|p| p.parse().ok()).unwrap_or(-1)
    }

    fn CFURLCopyPath(u: Id) -> Id {
        objc_retain(string(&full(u).path))
    }

    fn CFURLCopyQueryString(u: Id, e: Id) -> Id {
        objc_retain(opt(full(u).query))
    }

    fn CFURLCopyFragment(u: Id, e: Id) -> Id {
        objc_retain(opt(full(u).fragment))
    }

    fn CFURLCopyLastPathComponent(u: Id) -> Id {
        objc_retain(msg!(u, "lastPathComponent", () -> Id))
    }

    fn CFURLCopyPathExtension(u: Id) -> Id {
        objc_retain(msg!(u, "pathExtension", () -> Id))
    }

    fn CFURLHasDirectoryPath(u: Id) -> bool {
        full(u).path.ends_with('/')
    }

    fn CFURLCreateCopyAppendingPathComponent(a: Id, u: Id, n: Id, dir: u8) -> Id {
        objc_retain(append(u, &text(n), Some(dir != 0)))
    }

    fn CFURLCreateCopyDeletingLastPathComponent(a: Id, u: Id) -> Id {
        objc_retain(msg!(u, "URLByDeletingLastPathComponent", () -> Id))
    }

    fn CFURLCreateStringByAddingPercentEscapes(a: Id, t: Id, keep: Id, also: Id, e: u32) -> Id {
        let (key, line) = (text(keep), text(also));
        let mut out = String::new();
        for letter in text(t).chars() {
            if key.contains(letter)
                || (letter.is_ascii_alphanumeric() || "-._~:/?#[]@!$&'()*+,;=".contains(letter))
                    && !line.contains(letter)
            {
                out.push(letter);
            } else {
                let mut b = [0; 4];
                for x in letter.encode_utf8(&mut b).bytes() {
                    out += &format!("%{x:02X}");
                }
            }
        }
        objc_retain(string(&out))
    }

    fn CFURLCreateStringByReplacingPercentEscapes(a: Id, t: Id, keep: Id) -> Id {
        objc_retain(opt(decode_url(&text(t))))
    }

    fn CFURLResourceIsReachable(u: Id, e: *mut Id) -> bool {
        if !e.is_null() {
            *e = 0;
        }
        std::path::Path::new(&path_of(u)).exists()
    }

    fn CFURLCopyResourcePropertyForKey(u: Id, k: Id, o: *mut Id, e: *mut Id) -> bool {
        let r = msg!(
            u,
            "getResourceValue:forKey:error:",
            (*mut Id, Id, *mut Id) -> i8,
            o,
            k,
            e
        ) != 0;
        if r && !o.is_null() {
            objc_retain(*o);
        }
        r
    }
}
