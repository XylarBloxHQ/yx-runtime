use std::cell::OnceCell;
use std::ffi::c_char;
use std::path::{Path, PathBuf};

use super::*;

#[derive(Default)]
pub struct Bundle {
    dir: OnceCell<PathBuf>,
    system: std::cell::Cell<bool>,
    info: OnceLock<Id>,
    local_info: OnceLock<Id>,
    langs: OnceLock<Vec<String>>,
    tables: Mutex<HashMap<String, Id>>,
}

static ALL: Mutex<Vec<Id>> = Mutex::new(Vec::new());

unsafe fn bundle_data(o: Id) -> &'static Bundle {
    ivars::<Bundle>(o)
}

pub fn program_path() -> PathBuf {
    unsafe {
        crate::mac::system::ARGS
            .get()
            .map_or_else(PathBuf::new, |a| PathBuf::from(astr(read_at(a[1]))))
    }
}

fn bundle_of(path: &Path) -> PathBuf {
    let parent = path.parent().unwrap_or(Path::new("/"));
    if parent.ends_with("Contents/MacOS") {
        return parent.parent().unwrap().parent().unwrap().into();
    }
    parent.into()
}

pub fn main_bundle() -> Id {
    static M: OnceLock<Id> = OnceLock::new();
    *M.get_or_init(|| unsafe { open(create(class("NSBundle")), bundle_of(&program_path()), true) })
}

unsafe fn open(object: Id, path: PathBuf, any: bool) -> Id {
    let p = std::fs::canonicalize(&path).unwrap_or(path);
    let mut l = ALL.lock().unwrap();
    if let Some(x) = l.iter().find(|x| bundle_data(**x).dir.get() == Some(&p)) {
        let x = objc_retain(*x);
        drop(l);
        objc_release(object);
        return x;
    }
    if !any && !p.is_dir() {
        drop(l);
        objc_release(object);
        return 0;
    }
    let _ = bundle_data(object).dir.set(p);
    l.push(objc_retain(object));
    object
}

impl Bundle {
    fn dir(&self) -> &Path {
        self.dir.get().map_or(Path::new("/"), |p| p)
    }

    fn base(&self) -> PathBuf {
        for text in ["Contents", "Versions/Current"] {
            let dir = self.dir().join(text);
            if dir.is_dir() {
                return dir;
            }
        }
        self.dir().into()
    }

    fn resources(&self) -> PathBuf {
        let base = self.base().join("Resources");
        if base.is_dir() {
            base
        } else {
            self.base()
        }
    }

    fn info(&self) -> Id {
        *self.info.get_or_init(|| unsafe {
            let paths = [
                self.base().join("Info.plist"),
                self.resources().join("Info.plist"),
            ];
            let o = paths
                .iter()
                .find_map(|p| std::fs::read(p).ok())
                .and_then(|b| plist_read(&b))
                .filter(|o| is!(*o, "NSDictionary"));
            let mut list = o.map_or(vec![], |o| pairs(o));
            if !self.system.get() && !list.is_empty() {
                list.push((
                    cfstr("NSBundleResolvedPath"),
                    string(&self.dir().to_string_lossy()),
                ));
            }
            objc_retain(dict(&list))
        })
    }

    fn text(&self, key: &str) -> Option<String> {
        unsafe {
            let v = get_str(self.info(), key);
            (v != 0).then(|| describe(v))
        }
    }

    fn program(&self) -> Option<PathBuf> {
        let name = self.text("CFBundleExecutable").or_else(|| {
            self.dir()
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
        })?;
        let main = program_path();
        if bundle_of(&main) == self.dir() && self.text("CFBundleExecutable").is_none() {
            return Some(main);
        }
        [
            self.base().join("MacOS").join(&name),
            self.base().join(&name),
        ]
        .into_iter()
        .find(|p| p.is_file())
    }

    fn has(&self) -> Vec<String> {
        let mut list: Vec<String> = std::fs::read_dir(self.resources())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .and_then(|n| n.strip_suffix(".lproj"))
                    .map(|n| n.to_string())
            })
            .collect();
        list.sort();
        list
    }

    fn langs(&self) -> &[String] {
        self.langs.get_or_init(|| {
            let main = unsafe { bundle_data(main_bundle()) };
            let main = !std::ptr::eq(main, self) && !main.has().is_empty();
            let want = if main {
                unsafe { bundle_data(main_bundle()).langs().to_vec() }
            } else {
                languages()
            };
            let mut list = choose(&self.has(), &want);
            if let Some(d) = self.text("CFBundleDevelopmentRegion") {
                for d in choose(&self.has(), &[d]) {
                    if !list.contains(&d) {
                        list.push(d);
                    }
                }
            }
            if self.has().iter().any(|l| l == "Base") {
                list.push("Base".into());
            }
            list
        })
    }

    fn find(&self, name: &str, ext: &str, sub: &str, lang: Option<&str>) -> Option<PathBuf> {
        let resources = self.resources();
        let f = if ext.is_empty() || name.ends_with(&format!(".{ext}")) && !name.is_empty() {
            name.to_string()
        } else {
            format!("{name}.{}", ext.trim_start_matches('.'))
        };
        if name.is_empty() {
            return self.list(ext, sub).into_iter().next();
        }
        let own;
        let langs = match lang {
            Some(line) => {
                own = vec![line.to_string()];
                &own[..]
            }
            None => self.langs(),
        };
        let first = lang.is_none().then(|| resources.join(sub).join(&f));
        first
            .into_iter()
            .chain(
                langs
                    .iter()
                    .map(|l| resources.join(format!("{l}.lproj")).join(sub).join(&f)),
            )
            .find(|p| p.exists())
    }

    fn list(&self, ext: &str, sub: &str) -> Vec<PathBuf> {
        let resources = self.resources();
        let ext = ext.trim_start_matches('.');
        let mut paths = vec![];
        for path in std::iter::once(resources.join(sub)).chain(
            self.langs()
                .iter()
                .map(|l| resources.join(format!("{l}.lproj")).join(sub)),
        ) {
            let mut list: Vec<PathBuf> = std::fs::read_dir(path)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| ext.is_empty() || p.extension().is_some_and(|e| e == ext))
                .collect();
            list.sort();
            paths.extend(list);
        }
        paths
    }

    unsafe fn table(&self, name: &str) -> Id {
        if let Some(t) = self.tables.lock().unwrap().get(name) {
            return *t;
        }
        let mut list = vec![];
        for lang in self.langs().iter().rev() {
            if let Ok(bytes) = std::fs::read(
                self.resources()
                    .join(format!("{lang}.lproj/{name}.strings")),
            ) {
                if let Some(d) = plist_read(&bytes).filter(|d| is!(*d, "NSDictionary")) {
                    list.extend(pairs(d));
                }
            }
        }
        if let Ok(bytes) = std::fs::read(self.resources().join(format!("{name}.strings"))) {
            if let Some(d) = plist_read(&bytes).filter(|d| is!(*d, "NSDictionary")) {
                list.extend(pairs(d));
            }
        }
        let d = objc_retain(dict(&list));
        self.tables.lock().unwrap().insert(name.into(), d);
        d
    }

    unsafe fn translate(&self, key: Id, value: Id, t: Id) -> Id {
        if key == 0 {
            return if value == 0 { cfstr("") } else { value };
        }
        let t = if t == 0 { String::new() } else { text(t) };
        let r = get(
            self.table(if t.is_empty() {
                "Localizable"
            } else {
                t.trim_end_matches(".strings")
            }),
            key,
        );
        if r != 0 {
            r
        } else if value == 0 || msg!(value, "length", () -> usize) == 0 {
            key
        } else {
            value
        }
    }

    unsafe fn info_text(&self, key: Id) -> Id {
        let local_info = *self.local_info.get_or_init(|| self.table("InfoPlist"));
        let v = get(local_info, key);
        if v != 0 {
            v
        } else {
            get(self.info(), key)
        }
    }
}

fn names_from_exact_to_general(language: &str) -> Vec<String> {
    let parts: Vec<&str> = language.split('-').collect();
    let mut names = vec![language.to_string()];
    if let [language, script, country] = parts[..] {
        if script.len() == 4 {
            names.push(format!("{language}-{country}"));
        }
    }
    names.extend((1..parts.len()).rev().map(|count| parts[..count].join("-")));
    names
}

fn choose(have: &[String], want: &[String]) -> Vec<String> {
    let old = |line: &str| {
        match line {
            "English" => "en",
            "German" => "de",
            "French" => "fr",
            "Spanish" => "es",
            "Italian" => "it",
            "Japanese" => "ja",
            "Dutch" => "nl",
            l => l,
        }
        .replace('_', "-")
        .to_lowercase()
    };
    let mut list: Vec<String> = vec![];
    for w in want {
        let w = old(w);
        let short = w.split('-').next().unwrap().to_string();
        for path in names_from_exact_to_general(&w) {
            for h in have {
                if old(h) == path && !list.contains(h) {
                    list.push(h.clone());
                }
            }
        }
        if list.is_empty() {
            list.extend(
                have.iter()
                    .find(|h| old(h).starts_with(&format!("{short}-")))
                    .cloned(),
            );
        }
        if !list.is_empty() {
            break;
        }
    }
    list
}

fn path(p: Option<PathBuf>) -> Id {
    p.map_or(0, |p| unsafe { string(&p.to_string_lossy()) })
}

fn link(p: Option<PathBuf>, dir: Option<bool>) -> Id {
    p.map_or(0, |p| file_url(&p.to_string_lossy(), dir))
}

unsafe fn text_or_empty(object: Id) -> String {
    if object == 0 {
        String::new()
    } else {
        text(object)
    }
}

unsafe fn by_id(name: &str) -> Id {
    let all: Vec<Id> = ALL.lock().unwrap().clone();
    if let Some(x) = [main_bundle()]
        .into_iter()
        .chain(all)
        .find(|x| bundle_data(*x).text("CFBundleIdentifier").as_deref() == Some(name))
    {
        return x;
    }
    let Some(f) = name.strip_prefix("com.apple.") else {
        return 0;
    };
    let f = f.strip_prefix("framework.").unwrap_or(f);
    const KNOWN: &[&str] = &[
        "AppKit",
        "Foundation",
        "CoreFoundation",
        "OpenGL",
        "Metal",
        "QuartzCore",
        "IOKit",
        "CoreGraphics",
        "HIToolbox",
        "Carbon",
        "CoreAudio",
        "AudioToolbox",
        "CoreServices",
        "ApplicationServices",
        "Security",
        "CoreText",
        "CoreVideo",
        "ImageIO",
        "GameController",
        "CoreMedia",
        "AVFoundation",
    ];
    let Some(known) = KNOWN.iter().find(|k| k.eq_ignore_ascii_case(f)) else {
        return 0;
    };
    let o = create(cls!("NSBundle"));
    let _ = bundle_data(o)
        .dir
        .set(format!("/System/Library/Frameworks/{known}.framework").into());
    bundle_data(o).system.set(true);
    let _ = bundle_data(o).info.set(objc_retain(dict(&[
        (cfstr("CFBundleIdentifier"), string(name)),
        (cfstr("CFBundleName"), string(known)),
        (cfstr("CFBundleExecutable"), string(known)),
    ])));
    ALL.lock().unwrap().push(o);
    o
}

unsafe fn loaded(object: Id) -> bool {
    let Some(program) = bundle_data(object).program() else {
        return bundle_data(object).system.get();
    };
    let p = std::fs::canonicalize(&program).unwrap_or(program);
    crate::mac::images().iter().any(|i| i.path == p)
}

unsafe fn load(object: Id) -> bool {
    if loaded(object) {
        return true;
    }
    let Some(program) = bundle_data(object).program() else {
        return false;
    };
    let path = std::ffi::CString::new(program.to_string_lossy().as_bytes()).unwrap();
    crate::mac::api("_dlopen").is_some_and(|f| {
        std::mem::transmute::<usize, extern "C" fn(*const c_char, i32) -> usize>(f)(
            path.as_ptr(),
            2,
        ) != 0
    })
}

fn version(text: &str) -> u32 {
    let mut parts = text.trim().split('.');
    let n = |t: Option<&str>| {
        t.map_or(Some(0), |t| {
            let d: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
            d.parse::<u32>().ok()
        })
    };
    let (Some(a), Some(b), Some(c)) = (n(parts.next()), n(parts.next()), n(parts.next())) else {
        return 0;
    };
    if a > 9999 || b > 99 || c > 99 {
        return 0;
    }
    if b < 10 && c < 10 && a < 100 {
        (a / 10) << 28 | (a % 10) << 24 | b << 20 | c << 16 | 0x8000
    } else {
        a.min(0xffff) << 16 | (b / 10) << 12 | (b % 10) << 8 | (c / 10) << 4 | c % 10
    }
}

crate::classes! {
    class NSBundle: NSObject [Bundle] {
        + "mainBundle" "@@:"
        fn(me: Id, s: Sel) -> Id {
            main_bundle()
        }

        + "bundleWithPath:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            if p == 0 {
                return 0;
            }
            auto(open(create(me), expand(&text(p)).into(), false))
        }

        + "bundleWithURL:" "@@:@"
        fn(me: Id, s: Sel, u: Id) -> Id {
            if u == 0 {
                return 0;
            }
            auto(open(create(me), path_of(u).into(), false))
        }

        + "bundleWithIdentifier:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            if n == 0 {
                0
            } else {
                by_id(&text(n))
            }
        }

        + "bundleForClass:" "@@:#"
        fn(me: Id, s: Sel, c: Class) -> Id {
            let own = crate::mac::image_at(c).map(|(_, i)| bundle_of(&i.path));
            match own {
                Some(p) if p != bundle_of(&program_path()) => auto(open(create(me), p, true)),
                _ => main_bundle(),
            }
        }

        + "allBundles" "@@:"
        fn(me: Id, s: Sel) -> Id {
            main_bundle();
            let list: Vec<Id> = ALL
                .lock()
                .unwrap()
                .iter()
                .copied()
                .filter(|x| !bundle_data(*x).system.get())
                .collect();
            array(&list)
        }

        + "allFrameworks" "@@:"
        fn(me: Id, s: Sel) -> Id {
            array(&[])
        }

        + "preferredLocalizationsFromArray:" "@@:@"
        fn(me: Id, s: Sel, a: Id) -> Id {
            let lines = items(a).into_iter().map(|l| text(l)).collect::<Vec<_>>();
            let list = choose(&lines, &languages());
            let v = if list.is_empty() {
                lines.into_iter().take(1).collect()
            } else {
                list
            };
            array(&v.iter().map(|l| string(l)).collect::<Vec<_>>())
        }

        + "preferredLocalizationsFromArray:forPreferences:" "@@:@@"
        fn(me: Id, s: Sel, a: Id, p: Id) -> Id {
            let lines = items(a).into_iter().map(|l| text(l)).collect::<Vec<_>>();
            let w = if p == 0 {
                languages()
            } else {
                items(p).into_iter().map(|l| text(l)).collect()
            };
            let list = choose(&lines, &w);
            let v = if list.is_empty() {
                lines.into_iter().take(1).collect()
            } else {
                list
            };
            array(&v.iter().map(|l| string(l)).collect::<Vec<_>>())
        }

        + "pathForResource:ofType:inDirectory:" "@@:@@@"
        fn(me: Id, s: Sel, n: Id, e: Id, d: Id) -> Id {
            let f = if e == 0 || text_or_empty(e).is_empty() {
                text_or_empty(n)
            } else {
                format!("{}.{}", text_or_empty(n), text_or_empty(e))
            };
            path(Some(Path::new(&text_or_empty(d)).join(f)).filter(|p| p.exists()))
        }

        - "initWithPath:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            if p == 0 {
                objc_release(me);
                return 0;
            }
            open(me, expand(&text(p)).into(), false)
        }

        - "initWithURL:" "@@:@"
        fn(me: Id, s: Sel, u: Id) -> Id {
            open(me, path_of(u).into(), false)
        }

        - "bundlePath" "@@:"
        fn(me: Id, s: Sel) -> Id {
            path(Some(bundle_data(me).dir().into()))
        }

        - "bundleURL" "@@:"
        fn(me: Id, s: Sel) -> Id {
            link(Some(bundle_data(me).dir().into()), Some(true))
        }

        - "resourcePath" "@@:"
        fn(me: Id, s: Sel) -> Id {
            path(Some(bundle_data(me).resources()))
        }

        - "resourceURL" "@@:"
        fn(me: Id, s: Sel) -> Id {
            link(Some(bundle_data(me).resources()), Some(true))
        }

        - "executablePath" "@@:"
        fn(me: Id, s: Sel) -> Id {
            path(bundle_data(me).program())
        }

        - "executableURL" "@@:"
        fn(me: Id, s: Sel) -> Id {
            link(bundle_data(me).program(), Some(false))
        }

        - "privateFrameworksPath" "@@:"
        fn(me: Id, s: Sel) -> Id {
            path(Some(bundle_data(me).base().join("Frameworks")))
        }

        - "privateFrameworksURL" "@@:"
        fn(me: Id, s: Sel) -> Id {
            link(Some(bundle_data(me).base().join("Frameworks")), Some(true))
        }

        - "sharedFrameworksPath" "@@:"
        fn(me: Id, s: Sel) -> Id {
            path(Some(bundle_data(me).base().join("SharedFrameworks")))
        }

        - "sharedSupportPath" "@@:"
        fn(me: Id, s: Sel) -> Id {
            path(Some(bundle_data(me).base().join("SharedSupport")))
        }

        - "builtInPlugInsPath" "@@:"
        fn(me: Id, s: Sel) -> Id {
            path(Some(bundle_data(me).base().join("PlugIns")))
        }

        - "builtInPlugInsURL" "@@:"
        fn(me: Id, s: Sel) -> Id {
            link(Some(bundle_data(me).base().join("PlugIns")), Some(true))
        }

        - "appStoreReceiptURL" "@@:"
        fn(me: Id, s: Sel) -> Id {
            link(Some(bundle_data(me).base().join("_MASReceipt/receipt")), Some(false))
        }

        - "pathForAuxiliaryExecutable:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            path(Some(bundle_data(me).base().join("MacOS").join(text_or_empty(n))).filter(|p| p.exists()))
        }

        - "URLForAuxiliaryExecutable:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            link(
                Some(bundle_data(me).base().join("MacOS").join(text_or_empty(n))).filter(|p| p.exists()),
                None,
            )
        }

        - "bundleIdentifier" "@@:"
        fn(me: Id, s: Sel) -> Id {
            get_str(bundle_data(me).info(), "CFBundleIdentifier")
        }

        - "infoDictionary" "@@:"
        fn(me: Id, s: Sel) -> Id {
            bundle_data(me).info()
        }

        - "localizedInfoDictionary" "@@:"
        fn(me: Id, s: Sel) -> Id {
            bundle_data(me).table("InfoPlist")
        }

        - "objectForInfoDictionaryKey:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            bundle_data(me).info_text(k)
        }

        - "pathForResource:ofType:" "@@:@@"
        fn(me: Id, s: Sel, n: Id, e: Id) -> Id {
            path(bundle_data(me).find(&text_or_empty(n), &text_or_empty(e), "", None))
        }

        - "pathForResource:ofType:inDirectory:" "@@:@@@"
        fn(me: Id, s: Sel, n: Id, e: Id, d: Id) -> Id {
            path(bundle_data(me).find(&text_or_empty(n), &text_or_empty(e), &text_or_empty(d), None))
        }

        - "pathForResource:ofType:inDirectory:forLocalization:" "@@:@@@@"
        fn(me: Id, s: Sel, n: Id, e: Id, d: Id, l: Id) -> Id {
            path(bundle_data(me).find(&text_or_empty(n), &text_or_empty(e), &text_or_empty(d), Some(&text_or_empty(l))))
        }

        - "URLForResource:withExtension:" "@@:@@"
        fn(me: Id, s: Sel, n: Id, e: Id) -> Id {
            link(bundle_data(me).find(&text_or_empty(n), &text_or_empty(e), "", None), None)
        }

        - "URLForResource:withExtension:subdirectory:" "@@:@@@"
        fn(me: Id, s: Sel, n: Id, e: Id, d: Id) -> Id {
            link(bundle_data(me).find(&text_or_empty(n), &text_or_empty(e), &text_or_empty(d), None), None)
        }

        - "pathsForResourcesOfType:inDirectory:" "@@:@@"
        fn(me: Id, s: Sel, e: Id, d: Id) -> Id {
            array(
                &bundle_data(me)
                    .list(&text_or_empty(e), &text_or_empty(d))
                    .into_iter()
                    .map(|p| path(Some(p)))
                    .collect::<Vec<_>>(),
            )
        }

        - "URLsForResourcesWithExtension:subdirectory:" "@@:@@"
        fn(me: Id, s: Sel, e: Id, d: Id) -> Id {
            array(
                &bundle_data(me)
                    .list(&text_or_empty(e), &text_or_empty(d))
                    .into_iter()
                    .map(|p| link(Some(p), None))
                    .collect::<Vec<_>>(),
            )
        }

        - "localizedStringForKey:value:table:" "@@:@@@"
        fn(me: Id, s: Sel, k: Id, v: Id, n: Id) -> Id {
            bundle_data(me).translate(k, v, n)
        }

        - "localizations" "@@:"
        fn(me: Id, s: Sel) -> Id {
            array(&bundle_data(me).has().iter().map(|l| string(l)).collect::<Vec<_>>())
        }

        - "preferredLocalizations" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let langs = bundle_data(me).langs();
            if langs.is_empty() {
                return array(&[string(
                    &bundle_data(me)
                        .text("CFBundleDevelopmentRegion")
                        .unwrap_or("en".into()),
                )]);
            }
            array(
                &langs.iter()
                    .filter(|l| *l != "Base")
                    .map(|l| string(l))
                    .collect::<Vec<_>>(),
            )
        }

        - "developmentLocalization" "@@:"
        fn(me: Id, s: Sel) -> Id {
            get_str(bundle_data(me).info(), "CFBundleDevelopmentRegion")
        }

        - "isLoaded" "c@:"
        fn(me: Id, s: Sel) -> bool {
            loaded(me)
        }

        - "load" "c@:"
        fn(me: Id, s: Sel) -> bool {
            load(me)
        }

        - "loadAndReturnError:" "c@:^@"
        fn(me: Id, s: Sel, e: usize) -> bool {
            let r = load(me);
            if !r {
                put_error(e, || {
                    error("NSCocoaErrorDomain", 4, "The bundle could not be loaded.")
                });
            }
            r
        }

        - "preflightAndReturnError:" "c@:^@"
        fn(me: Id, s: Sel, e: usize) -> bool {
            bundle_data(me).program().is_some()
        }

        - "unload" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "principalClass" "#@:"
        fn(me: Id, s: Sel) -> Class {
            load(me);
            bundle_data(me)
                .text("NSPrincipalClass")
                .and_then(|n| class_named(&n))
                .unwrap_or(0)
        }

        - "classNamed:" "#@:@"
        fn(me: Id, s: Sel, n: Id) -> Class {
            load(me);
            class_named(&text_or_empty(n)).unwrap_or(0)
        }

        - "executableArchitectures" "@@:"
        fn(me: Id, s: Sel) -> Id {
            array(&[integer(0x0100_0007)])
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&format!(
                "NSBundle <{}> ({})",
                bundle_data(me).dir().display(),
                if loaded(me) {
                    "loaded"
                } else {
                    "not yet loaded"
                }
            ))
        }
    }
}

unsafe fn give(o: Id) -> Id {
    objc_retain(o)
}

crate::apis_c! {
    fn CFBundleGetMainBundle() -> Id {
        main_bundle()
    }

    fn CFBundleCreate(a: Id, u: Id) -> Id {
        if u == 0 {
            0
        } else {
            open(create(cls!("NSBundle")), path_of(u).into(), false)
        }
    }

    fn CFBundleGetBundleWithIdentifier(n: Id) -> Id {
        if n == 0 {
            0
        } else {
            by_id(&text(n))
        }
    }

    fn CFBundleGetAllBundles() -> Id {
        msg!(cls!("NSBundle"), "allBundles", () -> Id)
    }

    fn CFBundleGetIdentifier(o: Id) -> Id {
        if o == 0 {
            0
        } else {
            get_str(bundle_data(o).info(), "CFBundleIdentifier")
        }
    }

    fn CFBundleGetInfoDictionary(o: Id) -> Id {
        if o == 0 {
            0
        } else {
            bundle_data(o).info()
        }
    }

    fn CFBundleGetLocalInfoDictionary(o: Id) -> Id {
        bundle_data(o).table("InfoPlist")
    }

    fn CFBundleGetValueForInfoDictionaryKey(o: Id, k: Id) -> Id {
        if o == 0 {
            0
        } else {
            bundle_data(o).info_text(k)
        }
    }

    fn CFBundleGetVersionNumber(o: Id) -> u32 {
        if o == 0 {
            0
        } else {
            bundle_data(o).text("CFBundleVersion").map_or(0, |v| version(&v))
        }
    }

    fn CFBundleGetPackageInfo(object: Id, t: *mut u32, c: *mut u32) {
        let f = |key: &str| {
            bundle_data(object).text(key)
                .filter(|v| v.len() == 4)
                .map_or(0x3f3f_3f3f, |v| {
                    u32::from_be_bytes(v.as_bytes().try_into().unwrap())
                })
        };
        if !t.is_null() {
            *t = f("CFBundlePackageType");
        }
        if !c.is_null() {
            *c = f("CFBundleSignature");
        }
    }

    fn CFBundleGetDevelopmentRegion(o: Id) -> Id {
        get_str(bundle_data(o).info(), "CFBundleDevelopmentRegion")
    }

    fn CFBundleCopyBundleURL(o: Id) -> Id {
        if o == 0 {
            0
        } else {
            give(link(Some(bundle_data(o).dir().into()), Some(true)))
        }
    }

    fn CFBundleCopyExecutableURL(o: Id) -> Id {
        if o == 0 {
            0
        } else {
            give(link(bundle_data(o).program(), Some(false)))
        }
    }

    fn CFBundleCopyResourcesDirectoryURL(o: Id) -> Id {
        if o == 0 {
            0
        } else {
            give(link(Some(bundle_data(o).resources()), Some(true)))
        }
    }

    fn CFBundleCopyPrivateFrameworksURL(o: Id) -> Id {
        if o == 0 {
            0
        } else {
            give(link(Some(bundle_data(o).base().join("Frameworks")), Some(true)))
        }
    }

    fn CFBundleCopySharedFrameworksURL(o: Id) -> Id {
        give(link(Some(bundle_data(o).base().join("SharedFrameworks")), Some(true)))
    }

    fn CFBundleCopySharedSupportURL(o: Id) -> Id {
        give(link(Some(bundle_data(o).base().join("SharedSupport")), Some(true)))
    }

    fn CFBundleCopySupportFilesDirectoryURL(o: Id) -> Id {
        give(link(Some(bundle_data(o).base()), Some(true)))
    }

    fn CFBundleCopyBuiltInPlugInsURL(o: Id) -> Id {
        give(link(Some(bundle_data(o).base().join("PlugIns")), Some(true)))
    }

    fn CFBundleCopyAuxiliaryExecutableURL(o: Id, n: Id) -> Id {
        give(link(
            Some(bundle_data(o).base().join("MacOS").join(text_or_empty(n))).filter(|p| p.exists()),
            Some(false),
        ))
    }

    fn CFBundleCopyResourceURL(o: Id, n: Id, e: Id, d: Id) -> Id {
        if o == 0 {
            0
        } else {
            give(link(bundle_data(o).find(&text_or_empty(n), &text_or_empty(e), &text_or_empty(d), None), None))
        }
    }

    fn CFBundleCopyResourceURLsOfType(o: Id, e: Id, d: Id) -> Id {
        give(array(
            &bundle_data(o)
                .list(&text_or_empty(e), &text_or_empty(d))
                .into_iter()
                .map(|p| link(Some(p), None))
                .collect::<Vec<_>>(),
        ))
    }

    fn CFBundleCopyLocalizedString(o: Id, k: Id, v: Id, n: Id) -> Id {
        give(bundle_data(o).translate(k, v, n))
    }

    fn CFBundleCopyBundleLocalizations(o: Id) -> Id {
        give(msg!(o, "localizations", () -> Id))
    }

    fn CFBundleCopyPreferredLocalizationsFromArray(a: Id) -> Id {
        give(msg!(
            cls!("NSBundle"),
            "preferredLocalizationsFromArray:",
            (Id) -> Id,
            a
        ))
    }

    fn CFBundleCopyInfoDictionaryInDirectory(u: Id) -> Id {
        let path = PathBuf::from(path_of(u));
        give(
            [
                path.join("Contents/Info.plist"),
                path.join("Resources/Info.plist"),
                path.join("Info.plist"),
            ]
            .iter()
            .find_map(|p| std::fs::read(p).ok())
            .and_then(|b| plist_read(&b))
            .unwrap_or(0),
        )
    }

    fn CFBundleIsExecutableLoaded(o: Id) -> bool {
        loaded(o)
    }

    fn CFBundleLoadExecutable(o: Id) -> bool {
        load(o)
    }

    fn CFBundleLoadExecutableAndReturnError(o: Id, e: usize) -> bool {
        load(o)
    }

    fn CFBundlePreflightExecutable(o: Id, e: usize) -> bool {
        bundle_data(o).program().is_some()
    }

    fn CFBundleUnloadExecutable(o: Id) {}

    fn CFBundleGetFunctionPointerForName(o: Id, n: Id) -> usize {
        let name = format!("_{}", text(n));
        if o != 0 && bundle_data(o).system.get() {
            crate::mac::api(&name)
        } else {
            crate::mac::find(&name)
        }
        .map_or(0, crate::mac::swapped)
    }

    fn CFBundleGetDataPointerForName(o: Id, n: Id) -> usize {
        crate::mac::find(&format!("_{}", text(n))).unwrap_or(0)
    }
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    string_constants(
        map,
        "kCFBundleNameKey=CFBundleName kCFBundleVersionKey=CFBundleVersion \
         kCFBundleIdentifierKey=CFBundleIdentifier kCFBundleExecutableKey=CFBundleExecutable \
         kCFBundleDevelopmentRegionKey=CFBundleDevelopmentRegion \
         kCFBundleInfoDictionaryVersionKey=CFBundleInfoDictionaryVersion \
         kCFBundleLocalizationsKey=CFBundleLocalizations NSBundleDidLoadNotification \
         NSLoadedClasses",
    );
}
