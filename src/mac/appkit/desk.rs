use std::sync::OnceLock;

use super::base::*;
use super::{door, ui};
use crate::files::own_temporary;
use crate::mac::foundation;

#[derive(Default)]
pub struct Board {
    name: Own,
    items: RefCell<Vec<(String, Own)>>,
    count: Cell<isize>,
    seen: Cell<usize>,
}

const TEXT: [&str; 4] = [
    "public.utf8-plain-text",
    "NSStringPboardType",
    "public.plain-text",
    "public.text",
];

fn is_text(t: &str) -> bool {
    TEXT.contains(&t)
}

pub fn general() -> Id {
    static G: OnceLock<Id> = OnceLock::new();
    *G.get_or_init(|| unsafe { create(class("NSPasteboard")) })
}

fn shared(o: Id) -> bool {
    o == general()
}

pub fn copy(text: &str) {
    ui::set_clipboard(text.into());
    unsafe {
        let board = ivars::<Board>(general());
        board.items.borrow_mut().clear();
        board.count.set(board.count.get() + 1);
        board.seen.set(ui::clipboard_count());
    }
}

pub fn pasted() -> Option<String> {
    ui::clipboard().filter(|t| !t.is_empty())
}

unsafe fn refresh(object: Id) -> &'static Board {
    let board = ivars::<Board>(object);
    if shared(object) && ui::start() {
        let n = ui::clipboard_count();
        if board.seen.replace(n) != n {
            board.items.borrow_mut().clear();
            board.count.set(board.count.get() + 1);
        }
    }
    board
}

unsafe fn put(object: Id, t: &str, value: Id) {
    let board = refresh(object);
    if shared(object) && is_text(t) {
        let s = if is_kind(value, "NSData") {
            String::from_utf8_lossy(foundation::bytes(value)).into_owned()
        } else {
            text(value)
        };
        ui::set_clipboard(s);
        board.seen.set(ui::clipboard_count());
    }
    board.items.borrow_mut().retain(|x| x.0 != t);
    board.items.borrow_mut().push((t.into(), Own::new(value)));
}

unsafe fn find(object: Id, text: &str) -> Id {
    let board = refresh(object);
    let l = board.items.borrow();
    if let Some(x) = l
        .iter()
        .find(|x| x.0 == text || is_text(text) && is_text(&x.0))
    {
        return x.1.get();
    }
    drop(l);
    if shared(object) && is_text(text) {
        pasted().map_or(0, |s| string(&s))
    } else {
        0
    }
}

unsafe fn types(object: Id) -> Vec<String> {
    let board = refresh(object);
    let mut lines: Vec<String> = board.items.borrow().iter().map(|x| x.0.clone()).collect();
    if lines.is_empty() && shared(object) && ui::start() && ui::has_text() {
        lines.push(TEXT[0].into());
        lines.push(TEXT[1].into());
    }
    lines
}

pub fn open(what: &str) -> bool {
    if what.starts_with('-') || what.is_empty() {
        return false;
    }
    let mut command = std::process::Command::new("xdg-open");
    if std::env::var_os("TMPDIR").is_some_and(|folder| folder == own_temporary()) {
        command.env_remove("TMPDIR");
    }
    match command.arg(what).stdin(std::process::Stdio::null()).spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            true
        }
        Err(error) => {
            eprintln!("yx: xdg-open: {error}");
            false
        }
    }
}

unsafe fn open_url(object: Id) -> bool {
    if object == 0 {
        return false;
    }
    if msg!(object, "isFileURL", () -> i8) != 0 {
        open(&text(msg!(object, "path", () -> Id)))
    } else {
        open(&text(msg!(object, "absoluteString", () -> Id)))
    }
}

#[derive(Default)]
pub struct Program {
    pid: Cell<i32>,
    id: Own,
    url: Own,
}

fn mine() -> i32 {
    std::process::id() as i32
}

unsafe fn program(pid: i32, id: Id, url: Id) -> Id {
    let object = create(class("NSRunningApplication"));
    let program = ivars::<Program>(object);
    program.pid.set(pid);
    program.id.set(id);
    program.url.set(url);
    objc_autorelease(object)
}

unsafe fn this() -> Id {
    static P: OnceLock<Id> = OnceLock::new();
    *P.get_or_init(|| {
        objc_retain(program(
            mine(),
            super::app::info("CFBundleIdentifier"),
            msg!(
                msg!(class("NSBundle"), "mainBundle", () -> Id),
                "bundleURL",
                () -> Id
            ),
        ))
    })
}

unsafe fn running(id: Id) -> Vec<Id> {
    let mut list = if same(id, super::app::info("CFBundleIdentifier")) {
        vec![this()]
    } else {
        vec![]
    };
    if let Some(p) = door::pid(&text(id)).filter(|p| *p != mine()) {
        list.push(program(p, id, 0));
    }
    list
}

fn alive(pid: i32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|text| {
        !matches!(
            text.rsplit(") ").next().and_then(|s| s.chars().next()),
            Some('Z' | 'X') | None
        )
    })
}

extern "C" {
    fn kill(pid: i32, s: i32) -> i32;
}

fn no_app(why: &str) -> Id {
    foundation::error("NSCocoaErrorDomain", 4, why)
}

unsafe fn launch(u: Id, args: Id, more: Id, new_one: bool) -> Result<Id, Id> {
    let object = if u == 0 {
        0
    } else {
        msg!(class("NSBundle"), "bundleWithURL:", (Id) -> Id, u)
    };
    let exe = msg!(object, "executablePath", () -> Id);
    let id = msg!(object, "bundleIdentifier", () -> Id);
    if exe == 0 {
        return Err(no_app("The application could not be found."));
    }
    if !new_one && id != 0 {
        if let Some(pid) = door::pid(&text(id)) {
            if pid != mine() {
                door::knock(&text(id), "");
            }
            return Ok(program(pid, id, u));
        }
    }
    let t = objc_autorelease(msg!(
        msg!(class("NSTask"), "alloc", () -> Id),
        "init",
        () -> Id
    ));
    msg!(t, "setLaunchPath:", (Id) -> (), exe);
    msg!(
        t,
        "setArguments:",
        (Id) -> (),
        if args == 0 { list_of(&[]) } else { args }
    );
    if more != 0 {
        let e = objc_autorelease(msg!(
            msg!(
                msg!(class("NSProcessInfo"), "processInfo", () -> Id),
                "environment",
                () -> Id
            ),
            "mutableCopy",
            () -> Id
        ));
        msg!(e, "addEntriesFromDictionary:", (Id) -> (), more);
        msg!(t, "setEnvironment:", (Id) -> (), e);
    }
    let mut e: Id = 0;
    if msg!(t, "launchAndReturnError:", (*mut Id) -> i8, &mut e) == 0 {
        return Err(e);
    }
    Ok(program(msg!(t, "processIdentifier", () -> i32), id, u))
}

pub struct Opening {
    args: Own,
    env: Own,
    front: Cell<bool>,
    new_one: Cell<bool>,
    hide: Cell<bool>,
    ask: Cell<bool>,
    recent: Cell<bool>,
}

impl Default for Opening {
    fn default() -> Opening {
        Opening {
            args: Own::default(),
            env: Own::default(),
            front: Cell::new(true),
            new_one: Cell::new(false),
            hide: Cell::new(false),
            ask: Cell::new(true),
            recent: Cell::new(true),
        }
    }
}

crate::props! { opening, NSWorkspaceOpenConfiguration, Opening {
    c "arguments" "setArguments:" args Id,
    c "environment" "setEnvironment:" env Id,
    b "activates" "setActivates:" front bool,
    b "createsNewApplicationInstance" "setCreatesNewApplicationInstance:" new_one bool,
    b "hides" "setHides:" hide bool,
    b "promptsUserIfNeeded" "setPromptsUserIfNeeded:" ask bool,
    b "addsToRecentItems" "setAddsToRecentItems:" recent bool
} }

const KINDS: [(&str, &str, &str, &str); 34] = [
    ("public.png", "png", "image/png", "public.image"),
    ("public.jpeg", "jpeg jpg jpe", "image/jpeg", "public.image"),
    ("org.webmproject.webp", "webp", "image/webp", "public.image"),
    ("com.compuserve.gif", "gif", "image/gif", "public.image"),
    ("public.tiff", "tiff tif", "image/tiff", "public.image"),
    ("com.microsoft.bmp", "bmp", "image/bmp", "public.image"),
    ("public.heic", "heic", "image/heic", "public.image"),
    ("public.svg-image", "svg", "image/svg+xml", "public.image"),
    ("public.mpeg-4", "mp4", "video/mp4", "public.movie"),
    (
        "com.apple.quicktime-movie",
        "mov qt",
        "video/quicktime",
        "public.movie",
    ),
    ("org.webmproject.webm", "webm", "video/webm", "public.movie"),
    ("public.avi", "avi", "video/avi", "public.movie"),
    ("public.mp3", "mp3", "audio/mpeg", "public.audio"),
    (
        "com.microsoft.waveform-audio",
        "wav",
        "audio/wav",
        "public.audio",
    ),
    ("org.xiph.ogg-audio", "ogg", "audio/ogg", "public.audio"),
    ("com.apple.m4a-audio", "m4a", "audio/mp4", "public.audio"),
    ("org.xiph.flac", "flac", "audio/flac", "public.audio"),
    ("public.plain-text", "txt text", "text/plain", "public.text"),
    ("public.utf8-plain-text", "", "", "public.plain-text"),
    ("public.html", "html htm", "text/html", "public.text"),
    ("public.json", "json", "application/json", "public.text"),
    ("public.xml", "xml", "application/xml", "public.text"),
    (
        "public.comma-separated-values-text",
        "csv",
        "text/csv",
        "public.text",
    ),
    ("public.source-code", "", "", "public.plain-text"),
    ("com.adobe.pdf", "pdf", "application/pdf", "public.data"),
    (
        "public.zip-archive",
        "zip",
        "application/zip",
        "public.data",
    ),
    ("public.image", "", "", "public.data public.content"),
    ("public.movie", "", "", "public.audiovisual-content"),
    ("public.audio", "", "", "public.audiovisual-content"),
    (
        "public.audiovisual-content",
        "",
        "",
        "public.data public.content",
    ),
    ("public.text", "", "", "public.data public.content"),
    ("public.data", "", "", "public.item"),
    ("public.content", "", "", ""),
    ("public.folder", "", "", "public.item"),
];

#[derive(Default)]
pub struct Kind(RefCell<String>, RefCell<String>);

fn general_types(name: &str) -> Vec<String> {
    let mut lines = vec![name.to_string()];
    let mut i = 0;
    while i < lines.len() {
        if let Some(kinds) = KINDS.iter().find(|k| k.0 == lines[i]) {
            for path in kinds.3.split_whitespace() {
                if !lines.iter().any(|x| x == path) {
                    lines.push(path.into());
                }
            }
        }
        i += 1;
    }
    lines
}

pub fn kind(name: &str, ending: &str) -> Id {
    static L: std::sync::Mutex<Vec<(String, Id)>> = std::sync::Mutex::new(Vec::new());
    let mut l = L.lock().unwrap();
    if let Some(x) = l.iter().find(|x| x.0 == name) {
        return x.1;
    }
    unsafe {
        let o = create(class("UTType"));
        *ivars::<Kind>(o).0.borrow_mut() = name.into();
        *ivars::<Kind>(o).1.borrow_mut() = ending.into();
        l.push((name.into(), o));
        o
    }
}

unsafe fn kind_name(o: Id) -> String {
    try_ivars::<Kind>(o).map_or(String::new(), |k| k.0.borrow().clone())
}

pub unsafe fn endings(object: Id) -> Vec<String> {
    let name = kind_name(object);
    let own = ivars::<Kind>(object).1.borrow().clone();
    let mut lines: Vec<String> = own.split_whitespace().map(|s| s.into()).collect();
    for kind in KINDS {
        if general_types(kind.0).contains(&name) {
            lines.extend(kind.1.split_whitespace().map(|s| s.to_string()));
        }
    }
    lines
}

fn for_ending(e: &str) -> Id {
    let e = e.to_lowercase();
    match KINDS
        .iter()
        .find(|k| k.1.split_whitespace().any(|x| x == e))
    {
        Some(k) => kind(k.0, ""),
        None => kind(&format!("dyn.{e}"), &e),
    }
}

pub fn setup() {
    register();
    opening();
}

classes! {
    class NSPasteboard: NSObject [Board] {
        + "generalPasteboard" "@@:"
        fn(me: Id, s: Sel) -> Id {
            general()
        }

        + "pasteboardWithName:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            static L: std::sync::Mutex<Vec<(String, Id)>> = std::sync::Mutex::new(Vec::new());
            let t = text(n);
            let mut l = L.lock().unwrap();
            if let Some(x) = l.iter().find(|x| x.0 == t) {
                return x.1;
            }
            let o = create(class("NSPasteboard"));
            ivars::<Board>(o).name.set(n);
            l.push((t, o));
            o
        }

        - "name" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let n = ivars::<Board>(me).name.get();
            if n == 0 {
                cfstr("Apple CFPasteboard general")
            } else {
                n
            }
        }

        - "changeCount" "q@:"
        fn(me: Id, s: Sel) -> isize {
            refresh(me).count.get()
        }

        - "clearContents" "q@:"
        fn(me: Id, s: Sel) -> isize {
            let board = refresh(me);
            if shared(me) {
                ui::clear_local_clipboard();
                board.seen.set(ui::clipboard_count());
            }
            board.items.borrow_mut().clear();
            board.count.set(board.count.get() + 1);
            board.count.get()
        }

        - "declareTypes:owner:" "q@:@@"
        fn(me: Id, s: Sel, l: Id, o: Id) -> isize {
            msg!(me, "clearContents", () -> isize)
        }

        - "addTypes:owner:" "q@:@@"
        fn(me: Id, s: Sel, l: Id, o: Id) -> isize {
            ivars::<Board>(me).count.get()
        }

        - "setString:forType:" "c@:@@"
        fn(me: Id, s: Sel, v: Id, t: Id) -> bool {
            if v == 0 {
                return false;
            }
            put(me, &text(t), objc_autorelease(msg!(v, "copy", () -> Id)));
            true
        }

        - "setData:forType:" "c@:@@"
        fn(me: Id, s: Sel, v: Id, t: Id) -> bool {
            if v == 0 {
                return false;
            }
            put(me, &text(t), v);
            true
        }

        - "setPropertyList:forType:" "c@:@@"
        fn(me: Id, s: Sel, v: Id, t: Id) -> bool {
            if v == 0 {
                return false;
            }
            put(me, &text(t), v);
            true
        }

        - "stringForType:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            let object = find(me, &text(t));
            if is_kind(object, "NSData") {
                string(&String::from_utf8_lossy(foundation::bytes(object)))
            } else {
                object
            }
        }

        - "dataForType:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            let object = find(me, &text(t));
            if is_kind(object, "NSString") {
                foundation::data(text(object).as_bytes())
            } else {
                object
            }
        }

        - "propertyListForType:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            find(me, &text(t))
        }

        - "types" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let l: Vec<Id> = types(me).iter().map(|t| cfstr(t)).collect();
            list_of(&l)
        }

        - "availableTypeFromArray:" "@@:@"
        fn(me: Id, s: Sel, l: Id) -> Id {
            let have = types(me);
            each(l)
                .into_iter()
                .find(|t| {
                    let t = text(*t);
                    have.iter().any(|h| *h == t || is_text(h) && is_text(&t))
                })
                .unwrap_or(0)
        }

        - "writeObjects:" "c@:@"
        fn(me: Id, s: Sel, l: Id) -> bool {
            let mut ok = false;
            for object in each(l) {
                if is_kind(object, "NSString") {
                    put(me, TEXT[0], objc_autorelease(msg!(object, "copy", () -> Id)));
                    ok = true;
                } else if is_kind(object, "NSURL") {
                    put(me, TEXT[0], msg!(object, "absoluteString", () -> Id));
                    put(me, "public.url", msg!(object, "absoluteString", () -> Id));
                    ok = true;
                }
            }
            ok
        }

        - "canReadObjectForClasses:options:" "c@:@@"
        fn(me: Id, s: Sel, l: Id, o: Id) -> bool {
            each(l).contains(&class("NSString")) && types(me).iter().any(|t| is_text(t))
        }

        - "readObjectsForClasses:options:" "@@:@@"
        fn(me: Id, s: Sel, l: Id, o: Id) -> Id {
            let v = if each(l).contains(&class("NSString")) {
                find(me, TEXT[0])
            } else {
                0
            };
            if v == 0 {
                list_of(&[])
            } else {
                list_of(&[v])
            }
        }

        - "pasteboardItems" "@@:"
        fn(me: Id, s: Sel) -> Id {
            crate::partly!(
                "NSPasteboard: single items are not supported, only the whole clipboard"
            );
            list_of(&[])
        }

        - "releaseGlobally" "v@:"
        fn(me: Id, s: Sel) {}
    }

    class NSRunningApplication: NSObject [Program] {
        + "currentApplication" "@@:"
        fn(me: Id, s: Sel) -> Id {
            this()
        }

        + "runningApplicationsWithBundleIdentifier:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            list_of(&running(n))
        }

        + "runningApplicationWithProcessIdentifier:" "@@:i"
        fn(me: Id, s: Sel, p: i32) -> Id {
            if p == mine() {
                this()
            } else {
                0
            }
        }

        - "processIdentifier" "i@:"
        fn(me: Id, s: Sel) -> i32 {
            ivars::<Program>(me).pid.get()
        }

        - "bundleIdentifier" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Program>(me).id.get()
        }

        - "bundleURL" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Program>(me).url.get()
        }

        - "executableURL" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let url = ivars::<Program>(me).url.get();
            if url == 0 {
                0
            } else {
                msg!(
                    msg!(class("NSBundle"), "bundleWithURL:", (Id) -> Id, url),
                    "executableURL",
                    () -> Id
                )
            }
        }

        - "localizedName" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let program = ivars::<Program>(me);
            if program.pid.get() == mine() {
                return string(&super::app::name());
            }
            let t = text(program.id.get());
            string(t.rsplit('.').next().unwrap_or(&t))
        }

        - "isActive" "c@:"
        fn(me: Id, s: Sel) -> bool {
            ivars::<Program>(me).pid.get() == mine() && super::app::active()
        }

        - "isHidden" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "isTerminated" "c@:"
        fn(me: Id, s: Sel) -> bool {
            !alive(ivars::<Program>(me).pid.get())
        }

        - "isFinishedLaunching" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        - "activationPolicy" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            if ivars::<Program>(me).pid.get() == mine() {
                msg!(super::app::shared(), "activationPolicy", () -> i64)
            } else {
                0
            }
        }

        - "activateWithOptions:" "c@:Q"
        fn(me: Id, s: Sel, o: usize) -> bool {
            let program = ivars::<Program>(me);
            if program.pid.get() == mine() {
                super::app::active()
            } else {
                door::knock(&text(program.id.get()), "").answers()
            }
        }

        - "terminate" "c@:"
        fn(me: Id, s: Sel) -> bool {
            let program = ivars::<Program>(me);
            if program.pid.get() == mine() {
                msg!(super::app::shared(), "terminate:", (Id) -> (), 0);
                true
            } else {
                door::dismiss(&text(program.id.get()))
            }
        }

        - "forceTerminate" "c@:"
        fn(me: Id, s: Sel) -> bool {
            let program = ivars::<Program>(me);
            if program.pid.get() == mine() {
                super::app::quit(0)
            }
            door::pid(&text(program.id.get())) == Some(program.pid.get()) && kill(program.pid.get(), 9) == 0
        }

        - "launchDate" "@@:"
        fn(me: Id, s: Sel) -> Id {
            0
        }

        - "executableArchitecture" "q@:"
        fn(me: Id, s: Sel) -> isize {
            0x0100_0007
        }
    }

    class NSWorkspace: NSObject [()] {
        + "sharedWorkspace" "@@:"
        fn(me: Id, s: Sel) -> Id {
            static W: OnceLock<Id> = OnceLock::new();
            *W.get_or_init(|| create(class("NSWorkspace")))
        }

        - "openURL:" "c@:@"
        fn(me: Id, s: Sel, u: Id) -> bool {
            open_url(u)
        }

        - "openURL:configuration:completionHandler:" "v@:@@@?"
        fn(me: Id, s: Sel, u: Id, c: Id, b: Id) {
            let ok = open_url(u);
            if b != 0 {
                let e = if ok {
                    0
                } else {
                    foundation::error("NSCocoaErrorDomain", 256, "The link could not be opened.")
                };
                crate::call_block!(b, (Id, Id) -> (), 0, e);
            }
        }

        - "launchApplicationAtURL:options:configuration:error:" "@@:@Q@^@"
        fn(me: Id, s: Sel, u: Id, o: usize, c: Id, e: usize) -> Id {
            launch(
                u,
                get(c, "NSWorkspaceLaunchConfigurationArguments"),
                get(c, "NSWorkspaceLaunchConfigurationEnvironment"),
                o & 0x80000 != 0,
            )
            .unwrap_or_else(|x| {
                if e != 0 {
                    crate::util::write_at(e, x);
                }
                0
            })
        }

        - "launchApplication:" "c@:@"
        fn(me: Id, s: Sel, p: Id) -> bool {
            let path = text(p);
            path.starts_with('/')
                && launch(
                    msg!(class("NSURL"), "fileURLWithPath:", (Id) -> Id, string(&path)),
                    0,
                    0,
                    false,
                )
                .is_ok()
        }

        - "openApplicationAtURL:configuration:completionHandler:" "v@:@@@?"
        fn(me: Id, s: Sel, u: Id, c: Id, b: Id) {
            let opening = try_ivars::<Opening>(c);
            let (a, e, n) = opening.map_or((0, 0, false), |o| {
                (o.args.get(), o.env.get(), o.new_one.get())
            });
            let (r, e) = match launch(u, a, e, n) {
                Ok(p) => (p, 0),
                Err(e) => (0, e),
            };
            if b != 0 {
                crate::call_block!(b, (Id, Id) -> (), r, e);
            }
        }

        - "openFile:" "c@:@"
        fn(me: Id, s: Sel, p: Id) -> bool {
            open(&text(p))
        }

        - "openFile:withApplication:" "c@:@@"
        fn(me: Id, s: Sel, p: Id, a: Id) -> bool {
            open(&text(p))
        }

        - "selectFile:inFileViewerRootedAtPath:" "c@:@@"
        fn(me: Id, s: Sel, p: Id, root: Id) -> bool {
            let path = if p != 0 { text(p) } else { text(root) };
            let d = std::path::Path::new(&path);
            let d = if d.is_dir() {
                d
            } else {
                d.parent().unwrap_or(d)
            };
            open(&d.to_string_lossy())
        }

        - "activateFileViewerSelectingURLs:" "v@:@"
        fn(me: Id, s: Sel, l: Id) {
            if let Some(u) = each(l).first() {
                msg!(
                    me,
                    "selectFile:inFileViewerRootedAtPath:",
                    (Id, Id) -> i8,
                    msg!(*u, "path", () -> Id),
                    0
                );
            }
        }

        - "URLForApplicationToOpenURL:" "@@:@"
        fn(me: Id, s: Sel, u: Id) -> Id {
            0
        }

        - "URLForApplicationWithBundleIdentifier:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            if same(n, super::app::info("CFBundleIdentifier")) {
                msg!(this(), "bundleURL", () -> Id)
            } else {
                0
            }
        }

        - "absolutePathForAppBundleWithIdentifier:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            msg!(
                msg!(me, "URLForApplicationWithBundleIdentifier:", (Id) -> Id, n),
                "path",
                () -> Id
            )
        }

        - "notificationCenter" "@@:"
        fn(me: Id, s: Sel) -> Id {
            static C: OnceLock<Id> = OnceLock::new();
            *C.get_or_init(|| {
                msg!(
                    msg!(class("NSNotificationCenter"), "alloc", () -> Id),
                    "init",
                    () -> Id
                )
            })
        }

        - "runningApplications" "@@:"
        fn(me: Id, s: Sel) -> Id {
            list_of(&[this()])
        }

        - "frontmostApplication" "@@:"
        fn(me: Id, s: Sel) -> Id {
            if super::app::active() {
                this()
            } else {
                0
            }
        }

        - "menuBarOwningApplication" "@@:"
        fn(me: Id, s: Sel) -> Id {
            msg!(me, "frontmostApplication", () -> Id)
        }

        - "iconForFile:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            new("NSImage")
        }

        - "accessibilityDisplayShouldReduceMotion" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "accessibilityDisplayShouldReduceTransparency" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "accessibilityDisplayShouldIncreaseContrast" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "accessibilityDisplayShouldDifferentiateWithoutColor" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "isVoiceOverEnabled" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }
    }

    class NSWorkspaceOpenConfiguration: NSObject [Opening] {
        + "configuration" "@@:"
        fn(me: Id, s: Sel) -> Id {
            objc_autorelease(msg!(msg!(me, "alloc", () -> Id), "init", () -> Id))
        }
    }

    class UTType: NSObject [Kind] {
        + "typeWithIdentifier:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            let name = text(n);
            if KINDS.iter().any(|k| k.0 == name) {
                kind(&name, "")
            } else {
                0
            }
        }

        + "typeWithFilenameExtension:" "@@:@"
        fn(me: Id, s: Sel, e: Id) -> Id {
            for_ending(&text(e))
        }

        + "typeWithFilenameExtension:conformingToType:" "@@:@@"
        fn(me: Id, s: Sel, e: Id, t: Id) -> Id {
            for_ending(&text(e))
        }

        + "typeWithMIMEType:" "@@:@"
        fn(me: Id, s: Sel, m: Id) -> Id {
            let message = text(m);
            KINDS
                .iter()
                .find(|k| k.2 == message && !message.is_empty())
                .map_or(0, |k| kind(k.0, ""))
        }

        - "identifier" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&kind_name(me))
        }

        - "preferredFilenameExtension" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let name = kind_name(me);
            let own = ivars::<Kind>(me).1.borrow().clone();
            KINDS
                .iter()
                .find(|k| k.0 == name)
                .and_then(|k| k.1.split_whitespace().next())
                .or(own.split_whitespace().next())
                .map_or(0, |e| string(e))
        }

        - "preferredMIMEType" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let name = kind_name(me);
            KINDS
                .iter()
                .find(|k| k.0 == name && !k.2.is_empty())
                .map_or(0, |k| string(k.2))
        }

        - "localizedDescription" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&kind_name(me))
        }

        - "conformsToType:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            general_types(&kind_name(me)).contains(&kind_name(o))
        }

        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            me == o || is_kind(o, "UTType") && kind_name(me) == kind_name(o)
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            kind_name(me)
                .bytes()
                .fold(7, |a, b| a.wrapping_mul(31).wrapping_add(b as usize))
        }

        - "isDynamic" "c@:"
        fn(me: Id, s: Sel) -> bool {
            kind_name(me).starts_with("dyn.")
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            objc_retain(me)
        }
    }
}

mod c {
    use super::*;

    const NOT_THERE: i32 = -10810;

    crate::apis_c! {
        fn LSRegisterURL(place: Id, again: u8) -> i32 {
            NOT_THERE
        }

        fn LSCopyDefaultHandlerForURLScheme(kind: Id) -> Id {
            0
        }

        fn LSSetDefaultHandlerForURLScheme(kind: Id, program: Id) -> i32 {
            NOT_THERE
        }
    }
}

pub fn list(map: &mut std::collections::HashMap<&'static str, usize>) {
    c::list(map);
    for (name, text) in [
        ("UTTypeAudio", "public.audio"),
        ("UTTypeImage", "public.image"),
        ("UTTypeJPEG", "public.jpeg"),
        ("UTTypeMovie", "public.movie"),
        ("UTTypePNG", "public.png"),
        ("UTTypeText", "public.text"),
        ("UTTypeWebP", "org.webmproject.webp"),
        ("UTTypePlainText", "public.plain-text"),
        ("UTTypeJSON", "public.json"),
        ("UTTypeGIF", "com.compuserve.gif"),
        ("UTTypeData", "public.data"),
        ("UTTypeFolder", "public.folder"),
        ("UTTypeItem", "public.item"),
        ("UTTypeContent", "public.content"),
        ("UTTypeMPEG4Movie", "public.mpeg-4"),
        ("UTTypeQuickTimeMovie", "com.apple.quicktime-movie"),
        ("UTTypeMP3", "public.mp3"),
    ] {
        map.insert(name, cell(kind(text, "")));
    }
}
