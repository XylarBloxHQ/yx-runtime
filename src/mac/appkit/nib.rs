use std::collections::HashMap;

use super::base::*;

#[derive(Debug, Clone, PartialEq)]
enum Val {
    None,
    Bool(bool),
    Int(i64),
    Real(f64),
    Text(String),
    Data(Vec<u8>),
    Ref(usize),
    List(Vec<usize>),
    Dict(Vec<(usize, usize)>),
}

fn num(bytes: &[u8], at: usize, count: usize) -> Option<usize> {
    Some(
        bytes
            .get(at..at.checked_add(count)?)?
            .iter()
            .fold(0usize, |a, x| a << 8 | *x as usize),
    )
}

fn plist(bytes: &[u8]) -> Option<(Vec<Val>, usize)> {
    if !bytes.starts_with(b"bplist0") || bytes.len() < 40 {
        return None;
    }
    let e = bytes.len() - 32;
    let (os, rs) = (bytes[e + 6] as usize, bytes[e + 7] as usize);
    let (count, top, table) = (
        num(bytes, e + 8, 8)?,
        num(bytes, e + 16, 8)?,
        num(bytes, e + 24, 8)?,
    );
    if count > bytes.len() || !(1..=8).contains(&os) || !(1..=8).contains(&rs) {
        return None;
    }
    let mut values = Vec::with_capacity(count);
    for i in 0..count {
        let mut p = num(bytes, table.checked_add(i * os)?, os)?;
        let mask = *bytes.get(p)?;
        p += 1;
        let mut len = (mask & 15) as usize;
        if mask >> 4 >= 4 && mask >> 4 != 8 && len == 15 {
            let k = 1usize << (*bytes.get(p)? & 7);
            len = num(bytes, p + 1, k.min(8))?;
            p += 1 + k;
        }
        if len > bytes.len() {
            return None;
        }
        values.push(match mask >> 4 {
            0 => match mask {
                8 => Val::Bool(false),
                9 => Val::Bool(true),
                _ => Val::None,
            },
            1 => Val::Int(num(bytes, p, (1 << (mask & 15)).min(8))? as i64),
            2 => match mask & 15 {
                2 => Val::Real(f32::from_bits(num(bytes, p, 4)? as u32) as f64),
                _ => Val::Real(f64::from_bits(num(bytes, p, 8)? as u64)),
            },
            5 => Val::Text(String::from_utf8_lossy(bytes.get(p..p + len)?).into_owned()),
            6 => Val::Text(String::from_utf16_lossy(
                &(0..len)
                    .map(|i| num(bytes, p + 2 * i, 2).map(|x| x as u16))
                    .collect::<Option<Vec<_>>>()?,
            )),
            8 => Val::Ref(num(bytes, p, (mask as usize & 15) + 1)?),
            10 | 12 => Val::List(
                (0..len)
                    .map(|i| num(bytes, p + i * rs, rs))
                    .collect::<Option<_>>()?,
            ),
            4 => Val::Data(bytes.get(p..p + len)?.to_vec()),
            13 => Val::Dict(
                (0..len)
                    .map(|i| {
                        Some((
                            num(bytes, p + i * rs, rs)?,
                            num(bytes, p + (len + i) * rs, rs)?,
                        ))
                    })
                    .collect::<Option<_>>()?,
            ),
            _ => Val::None,
        });
    }
    Some((values, top))
}

struct Nib {
    values: Vec<Val>,
    objects: Vec<usize>,
    made: HashMap<usize, Id>,
    order: Vec<Id>,
    app: Id,
}

impl Nib {
    fn raw(&self, d: usize, key: &str) -> &Val {
        if let Some(Val::Dict(list)) = self.values.get(d) {
            for (a, b) in list {
                if matches!(self.values.get(*a), Some(Val::Text(t)) if t == key) {
                    return self.values.get(*b).unwrap_or(&Val::None);
                }
            }
        }
        &Val::None
    }

    fn field(&self, o: usize, key: &str) -> &Val {
        let Some(at) = self.objects.get(o) else {
            return &Val::None;
        };
        match self.raw(*at, key) {
            Val::Ref(n) => match self.objects.get(*n).and_then(|i| self.values.get(*i)) {
                Some(
                    v @ (Val::Text(_) | Val::Int(_) | Val::Real(_) | Val::Bool(_) | Val::Data(_)),
                ) => v,
                _ => self.raw(*at, key),
            },
            v => v,
        }
    }

    fn text(&self, o: usize, key: &str) -> String {
        match self.field(o, key) {
            Val::Text(t) if t != "$null" => t.clone(),
            _ => String::new(),
        }
    }

    fn int(&self, o: usize, key: &str) -> i64 {
        match self.field(o, key) {
            Val::Int(n) => *n,
            Val::Bool(b) => *b as i64,
            Val::Real(r) => *r as i64,
            _ => 0,
        }
    }

    fn object(&self, o: usize, key: &str) -> usize {
        match self.field(o, key) {
            Val::Ref(n) => *n,
            _ => 0,
        }
    }

    fn list(&self, o: usize, key: &str) -> Vec<usize> {
        let object = self.object(o, key);
        let Some(at) = self.objects.get(object) else {
            return vec![];
        };
        match self.raw(*at, "NS.objects") {
            Val::List(list) => list
                .iter()
                .filter_map(|i| {
                    if let Some(Val::Ref(n)) = self.values.get(*i) {
                        Some(*n)
                    } else {
                        None
                    }
                })
                .collect(),
            _ => vec![],
        }
    }

    fn kind(&self, o: usize) -> String {
        let object = self.object(o, "$class");
        let Some(at) = self.objects.get(object) else {
            return String::new();
        };
        match self.raw(*at, "$classname") {
            Val::Text(t) => t.clone(),
            Val::Ref(n) => match self.objects.get(*n).and_then(|i| self.values.get(*i)) {
                Some(Val::Text(t)) => t.clone(),
                _ => String::new(),
            },
            _ => String::new(),
        }
    }

    fn numbers(&self, o: usize, key: &str) -> Vec<f64> {
        self.text(o, key)
            .split(|c: char| "{}, ".contains(c))
            .filter_map(|x| x.parse().ok())
            .collect()
    }

    unsafe fn put(&mut self, o: usize, x: Id) -> Id {
        self.made.insert(o, x);
        self.order.push(x);
        x
    }

    unsafe fn make(&mut self, o: usize) -> Id {
        if o == 0 {
            return 0;
        }
        if let Some(x) = self.made.get(&o) {
            return *x;
        }
        let kind = self.kind(o);
        match kind.as_str() {
            "NSCustomObject" => {
                let name = self.text(o, "NSClassName");
                if name == "NSApplication" {
                    self.made.insert(o, self.app);
                    return self.app;
                }
                let Some(object) = class_named(&name) else {
                    if name != "NSFontManager" {
                        eprintln!("yx: window file: no class {name}");
                    }
                    return 0;
                };
                let x = msg!(msg!(object, "alloc", () -> Id), "init", () -> Id);
                self.put(o, x)
            }
            "NSWindowTemplate" => {
                let name = self.text(o, "NSWindowClass");
                let object = class_named(&name).unwrap_or(class("NSWindow"));
                let numbers = self.numbers(o, "NSWindowRect");
                let rect = if numbers.len() == 4 {
                    Rect {
                        x: numbers[0],
                        y: numbers[1],
                        w: numbers[2],
                        h: numbers[3],
                    }
                } else {
                    Rect {
                        x: 0.0,
                        y: 0.0,
                        w: 800.0,
                        h: 600.0,
                    }
                };
                let x = msg!(
                    msg!(object, "alloc", () -> Id),
                    "initWithContentRect:styleMask:backing:defer:",
                    (Rect, usize, usize, i8) -> Id,
                    rect,
                    self.int(o, "NSWindowStyleMask") as usize,
                    2,
                    1
                );
                self.put(o, x);
                msg!(x, "setReleasedWhenClosed:", (i32) -> (), 0);
                msg!(
                    x,
                    "setTitle:",
                    (Id) -> (),
                    string(&self.text(o, "NSWindowTitle"))
                );
                if let [w, h] = self.numbers(o, "NSWindowContentMinSize")[..] {
                    msg!(x, "setContentMinSize:", (Size) -> (), Size { w, h });
                }
                if let [w, h] = self.numbers(o, "NSWindowContentMaxSize")[..] {
                    if w > 0.0 {
                        msg!(x, "setContentMaxSize:", (Size) -> (), Size { w, h });
                    }
                }
                if self.int(o, "NSTitlebarAppearsTransparent") != 0 {
                    msg!(x, "setTitlebarAppearsTransparent:", (i32) -> (), 1);
                }
                if self.int(o, "NSWindowTitleVisibility") != 0 {
                    msg!(x, "setTitleVisibility:", (i64) -> (), 1);
                }
                let v = self.object(o, "NSWindowView");
                let v = self.make(v);
                if v != 0 {
                    msg!(x, "setContentView:", (Id) -> (), v);
                }
                x
            }
            key if self.numbers(o, "NSFrame").len() == 4
                || self.numbers(o, "NSFrameSize").len() == 2 =>
            {
                self.view(o, key)
            }
            "NSMenu" => {
                let x = msg!(
                    msg!(class("NSMenu"), "alloc", () -> Id),
                    "initWithTitle:",
                    (Id) -> Id,
                    string(&self.text(o, "NSTitle"))
                );
                self.put(o, x);
                for i in self.list(o, "NSMenuItems") {
                    let i = self.make(i);
                    if i != 0 {
                        msg!(x, "addItem:", (Id) -> (), i);
                    }
                }
                x
            }
            "NSMenuItem" => {
                if self.int(o, "NSIsSeparator") != 0 {
                    let x = objc_retain(msg!(class("NSMenuItem"), "separatorItem", () -> Id));
                    return self.put(o, x);
                }
                let x = msg!(
                    msg!(class("NSMenuItem"), "alloc", () -> Id),
                    "initWithTitle:action:keyEquivalent:",
                    (Id, Sel, Id) -> Id,
                    string(&self.text(o, "NSTitle")),
                    0,
                    string(&self.text(o, "NSKeyEquiv"))
                );
                self.put(o, x);
                msg!(
                    x,
                    "setKeyEquivalentModifierMask:",
                    (usize) -> (),
                    self.int(o, "NSKeyEquivModMask") as usize
                );
                if self.int(o, "NSIsDisabled") != 0 {
                    msg!(x, "setEnabled:", (i32) -> (), 0);
                }
                let object = self.object(o, "NSSubmenu");
                let s = self.make(object);
                if s != 0 {
                    msg!(x, "setSubmenu:", (Id) -> (), s);
                }
                x
            }
            "" => 0,
            key => {
                eprintln!("yx: window file: {key} is not supported and left out");
                0
            }
        }
    }

    unsafe fn view(&mut self, o: usize, key: &str) -> Id {
        let (kind, name) = match key {
            "NSClassSwapper" => (
                self.text(o, "NSOriginalClassName"),
                self.text(o, "NSClassName"),
            ),
            "NSCustomView" => ("NSView".into(), self.text(o, "NSClassName")),
            k => (k.to_string(), k.to_string()),
        };
        let object = class_named(&name)
            .or_else(|| {
                eprintln!("yx: window file: no class {name}, a plain {kind} takes its place");
                class_named(&kind)
            })
            .unwrap_or(class("NSView"));
        let numbers = self.numbers(o, "NSFrame");
        let z = self.numbers(o, "NSFrameSize");
        let rect = if numbers.len() == 4 {
            Rect {
                x: numbers[0],
                y: numbers[1],
                w: numbers[2],
                h: numbers[3],
            }
        } else {
            Rect {
                x: 0.0,
                y: 0.0,
                w: z[0],
                h: z[1],
            }
        };
        let x = msg!(
            msg!(object, "alloc", () -> Id),
            "initWithFrame:",
            (Rect) -> Id,
            rect
        );
        if x == 0 {
            return 0;
        }
        self.put(o, x);
        let f = self.int(o, "NSvFlags");
        msg!(x, "setAutoresizingMask:", (usize) -> (), f as usize & 63);
        if f >> 31 & 1 != 0 {
            msg!(x, "setHidden:", (i32) -> (), 1);
        }
        self.dress(o, x, &kind);

        let inner = if kind == "NSBox" {
            self.object(o, "NSContentView")
        } else {
            0
        };
        if inner != 0 {
            let v = self.make(inner);
            if v != 0 {
                msg!(x, "setContentView:", (Id) -> (), v);
            }
        }
        for s in self.list(o, "NSSubviews") {
            if s == inner {
                continue;
            }
            let s = self.make(s);
            if s != 0 {
                msg!(x, "addSubview:", (Id) -> (), s);
            }
        }
        x
    }

    unsafe fn dress(&mut self, o: usize, x: Id, kind: &str) {
        let set = |text: &str, value: Id| {
            if value != 0 && responds(x, text) {
                tell(x, sel(text), value);
            }
        };
        let num = |s: &str, v: i64| hand(x, s, v);
        let on = |s: &str, v: bool| hand(x, s, v as i8);
        let look = self.object(o, "NSAppearance");
        if look != 0 {
            let name = self.text(look, "NSAppearanceName");
            if !name.is_empty() {
                set(
                    "setAppearance:",
                    msg!(
                        class("NSAppearance"),
                        "appearanceNamed:",
                        (Id) -> Id,
                        string(&name)
                    ),
                );
            }
        }
        let object = self.object(o, "NSCell");
        if object != 0 {
            if *self.field(o, "NSEnabled") == Val::Bool(false) {
                on("setEnabled:", false);
            }
            let f = self.object(object, "NSSupport");
            set("setFont:", self.font(f));
            match kind {
                "NSButton" | "NSPopUpButton" => {
                    if let Val::Int(k) = *self.field(object, "NSAuxButtonType") {
                        num("setButtonType:", k);
                    }
                    set("setTitle:", string(&self.text(object, "NSContents")));
                    let key = self.text(object, "NSKeyEquivalent");
                    if !key.is_empty() {
                        set("setKeyEquivalent:", string(&key));
                    }
                    num("setBezelStyle:", self.int(object, "NSBezelStyle"));
                    on(
                        "setBordered:",
                        self.int(object, "NSButtonFlags") >> 23 & 1 != 0,
                    );
                    let i = self.object(object, "NSNormalImage");
                    set("setImage:", self.picture(i));
                    let i = self.object(object, "NSAlternateImage");
                    set("setAlternateImage:", self.picture(i));
                }
                "NSImageView" => {
                    num("setImageScaling:", self.int(object, "NSScale"));
                    let i = self.object(object, "NSContents");
                    set("setImage:", self.picture(i));
                    let t = self.object(object, "NSContentTintColor");
                    set("setContentTintColor:", self.color(t));
                }
                _ => {
                    let text = self.text(object, "NSContents");
                    if !text.is_empty() {
                        set("setStringValue:", string(&text));
                    }
                    let f = self.int(object, "NSCellFlags");
                    on("setEditable:", f >> 28 & 1 != 0);
                    on("setBordered:", f >> 23 & 1 != 0);
                    on(
                        "setDrawsBackground:",
                        self.int(object, "NSDrawsBackground") != 0,
                    );
                    let t = self.object(object, "NSTextColor");
                    set("setTextColor:", self.color(t));
                    let t = self.object(object, "NSBackgroundColor");
                    set("setBackgroundColor:", self.color(t));
                    num("setAlignment:", self.int(o, "NSControlTextAlignment"));
                }
            }
        }
        if kind == "NSBox" {
            num("setBoxType:", self.int(o, "NSBoxType"));
            num("setBorderType:", self.int(o, "NSBorderType"));
            num("setTitlePosition:", self.int(o, "NSTitlePosition"));
            on("setTransparent:", self.int(o, "NSTransparent") != 0);
            let t = self.object(o, "NSFillColor2");
            set("setFillColor:", self.color(t));
            let t = self.object(o, "NSBorderColor2");
            set("setBorderColor:", self.color(t));
            if let Val::Real(w) = *self.field(o, "NSBorderWidth2") {
                msg!(x, "setBorderWidth:", (f64) -> (), w);
            }
            if self.int(o, "NSBoxType") == 4 {
                msg!(
                    x,
                    "setContentViewMargins:",
                    (Size) -> (),
                    Size { w: 0.0, h: 0.0 }
                );
            }
        }
    }

    unsafe fn font(&self, o: usize) -> Id {
        if o == 0 {
            return 0;
        }
        let z = match self.field(o, "NSSize") {
            Val::Real(z) => *z,
            Val::Int(z) => *z as f64,
            _ => 13.0,
        };
        let name = self.text(o, "NSName");
        if name.is_empty() || name.starts_with('.') {
            super::look::font("sans-serif", z, name.to_lowercase().contains("bold"))
        } else {
            msg!(
                class("NSFont"),
                "fontWithName:size:",
                (Id, f64) -> Id,
                string(&name),
                z
            )
        }
    }

    unsafe fn color(&self, o: usize) -> Id {
        if o == 0 {
            return 0;
        }
        let read = |key: &str| match self.field(o, key) {
            Val::Data(bytes) => String::from_utf8_lossy(bytes)
                .trim_matches(char::from(0))
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect::<Vec<f64>>(),
            _ => vec![],
        };
        let make = |r, g, b, a| {
            msg!(
                class("NSColor"),
                "colorWithRed:green:blue:alpha:",
                (f64, f64, f64, f64) -> Id,
                r,
                g,
                b,
                a
            )
        };
        let name = self.text(o, "NSColorName");
        if !name.is_empty() && responds(class("NSColor"), &name) {
            return tell(class("NSColor"), sel(&name), 0);
        }
        let list = read("NSRGB");
        if list.len() >= 3 {
            return make(
                list[0],
                list[1],
                list[2],
                list.get(3).copied().unwrap_or(1.0),
            );
        }
        let v = read("NSWhite");
        if let Some(w) = v.first() {
            return make(*w, *w, *w, v.get(1).copied().unwrap_or(1.0));
        }
        self.color(self.object(o, "NSColor"))
    }

    unsafe fn picture(&self, o: usize) -> Id {
        let name = self.text(o, "NSResourceName");
        if name.is_empty() {
            0
        } else {
            msg!(class("NSImage"), "imageNamed:", (Id) -> Id, string(&name))
        }
    }

    unsafe fn connect(&mut self, c: usize) {
        let kind = self.kind(c);
        let (s, d) = (self.object(c, "NSSource"), self.object(c, "NSDestination"));
        let name = self.text(c, "NSLabel");
        let (object, d) = (self.make(s), self.make(d));
        if object == 0 || name.is_empty() {
            return;
        }
        match kind.as_str() {
            "NSNibOutletConnector" => {
                let mut chars = name.chars();
                let set = format!(
                    "set{}{}:",
                    chars.next().unwrap().to_uppercase(),
                    chars.as_str()
                );
                if responds(object, &set) {
                    tell(object, sel(&set), d);
                } else {
                    msg!(object, "setValue:forKey:", (Id, Id) -> (), d, string(&name));
                }
            }
            "NSNibControlConnector" => {
                msg!(object, "setTarget:", (Id) -> (), d);
                msg!(object, "setAction:", (Sel) -> (), sel(&name));
            }
            _ => eprintln!("yx: window file: {kind} is not supported and left out"),
        }
    }
}

pub unsafe fn load(bytes: &[u8], owner: Id) -> Option<Vec<Id>> {
    let (values, top) = plist(bytes)?;
    let mut nib = Nib {
        values: values,
        objects: vec![],
        made: HashMap::new(),
        order: vec![],
        app: super::app::shared(),
    };
    nib.objects = match nib.raw(top, "$objects") {
        Val::List(l) => l.clone(),
        _ => return None,
    };
    let Val::Dict(t) = nib.values.get(top)? else {
        return None;
    };
    let tops = t
        .iter()
        .find(|x| nib.values[x.0] == Val::Text("$top".into()))
        .map(|x| x.1)?;
    let Val::Ref(data) = *nib.raw(tops, "IB.objectdata") else {
        return None;
    };
    let root = nib.object(data, "NSRoot");
    nib.made.insert(root, owner);
    let list = nib.list(data, "NSObjectsKeys");
    for o in list
        .iter()
        .filter(|o| !nib.kind(**o).ends_with("Cell"))
        .copied()
        .collect::<Vec<_>>()
    {
        nib.make(o);
    }
    let menu = nib
        .made
        .iter()
        .filter(|(o, _)| {
            nib.kind(**o) == "NSMenu"
                && matches!(nib.field(**o, "NSName"), Val::Text(t) if t == "_NSMainMenu")
        })
        .map(|x| *x.1)
        .next();
    if let Some(m) = menu {
        if responds(nib.app, "setMainMenu:") {
            msg!(nib.app, "setMainMenu:", (Id) -> (), m);
        }
    }
    for c in nib.list(data, "NSConnections") {
        nib.connect(c);
    }
    let mut woken = nib.order.clone();
    if owner != nib.app && owner != 0 {
        woken.push(owner);
    }
    for object in woken {
        if responds(object, "awakeFromNib") {
            msg!(object, "awakeFromNib", () -> ());
        }
    }
    for w in nib.list(data, "NSVisibleWindows") {
        let w = nib.make(w);
        if w != 0 {
            msg!(w, "makeKeyAndOrderFront:", (Id) -> (), 0);
        }
    }
    let up = nib.list(data, "NSObjectsValues");
    Some(
        list.iter()
            .zip(up)
            .filter(|(_, u)| *u == root)
            .filter_map(|(o, _)| nib.made.get(o).copied())
            .collect(),
    )
}

pub unsafe fn load_main(name: &str, app: Id) -> bool {
    find(&format!("{}/Resources", super::app::contents()), name)
        .is_some_and(|b| load(&b, app).is_some())
}

fn find(rest: &str, name: &str) -> Option<Vec<u8>> {
    let n = name.trim_end_matches(".nib");
    ["", "/Base.lproj", "/en.lproj", "/English.lproj"]
        .iter()
        .flat_map(|d| ["/keyedobjects.nib", ""].map(|f| format!("{rest}{d}/{n}.nib{f}")))
        .find_map(|p| std::fs::read(p).ok())
}

crate::extend! { register,
    NSBundle {
        - "loadNibNamed:owner:topLevelObjects:" "c@:@@^@"
        fn(me: Id, s: Sel, n: Id, owner: Id, out: usize) -> bool {
            let name = text(n);
            let Some(bytes) = find(&text(msg!(me, "resourcePath", () -> Id)), &name) else {
                eprintln!("yx: there is no window file {name}");
                return false;
            };
            let Some(list) = load(&bytes, owner) else {
                eprintln!("yx: the window file {name} could not be read");
                return false;
            };
            if out != 0 {
                crate::util::write_at(out, list_of(&list));
            }
            true
        }

        + "loadNibNamed:owner:" "c@:@@"
        fn(me: Id, s: Sel, n: Id, owner: Id) -> bool {
            msg!(
                msg!(me, "mainBundle", () -> Id),
                "loadNibNamed:owner:topLevelObjects:",
                (Id, Id, usize) -> i8,
                n,
                owner,
                0
            ) != 0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_files() {
        let mut b = b"bplist00\xd1\x01\x02\x51a\x10\x07\x08\x0b\x0d".to_vec();
        let t = b.len() - 3;
        b.extend([0; 6]);
        b.extend([1, 1]);
        b.extend([0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0]);
        b.extend((t as u64).to_be_bytes());
        assert_eq!(
            plist(&b),
            Some((
                vec![Val::Dict(vec![(1, 2)]), Val::Text("a".into()), Val::Int(7)],
                0
            ))
        );
        for i in 0..b.len() {
            for x in [0, 0x5f, 0xdf, 255] {
                let mut c = b.clone();
                c[i] = x;
                plist(&c);
                plist(&c[..i]);
            }
        }
    }
}
