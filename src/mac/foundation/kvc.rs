use std::cell::RefCell;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;

use super::*;

pub fn types(e: &str) -> Vec<&str> {
    let bytes = e.as_bytes();
    let mut list = vec![];
    let mut i = 0;

    fn one(data: &[u8], mut i: usize) -> usize {
        while i < data.len() && b"rnNoORVA".contains(&data[i]) {
            i += 1;
        }
        if i >= data.len() {
            return i;
        }
        match data[i] {
            b'^' => one(data, i + 1),
            b'b' => {
                i += 1;
                while i < data.len() && data[i].is_ascii_digit() {
                    i += 1;
                }
                i
            }
            b'@' => {
                i += 1;
                if i < data.len() && data[i] == b'?' {
                    i += 1;
                } else if i < data.len() && data[i] == b'"' {
                    i += 1;
                    while i < data.len() && data[i] != b'"' {
                        i += 1;
                    }
                    i += 1;
                }
                i
            }
            b'{' | b'(' | b'[' => {
                let mut number = 0;
                while i < data.len() {
                    match data[i] {
                        b'{' | b'(' | b'[' => number += 1,
                        b'}' | b')' | b']' => {
                            number -= 1;
                            if number == 0 {
                                return i + 1;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
                i
            }
            _ => i + 1,
        }
    }
    while i < bytes.len() {
        let j = one(bytes, i).min(bytes.len());
        let start = i + bytes[i..j]
            .iter()
            .take_while(|c| b"rnNoORVA".contains(c))
            .count();
        list.push(&e[start..j]);
        i = j;
        while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'-' || bytes[i] == b'+')
        {
            i += 1;
        }
    }
    list
}

fn floats(text: &str) -> bool {
    let t = text.split_once('=').map_or(text, |x| x.1);
    let n = t.chars().filter(|c| !"{}()=".contains(*c)).count();
    n > 0
        && !t.contains([
            'q', 'Q', 'i', 'I', '@', '^', 'l', 'L', '*', 'c', 'C', 'B', 's', 'S', '#', ':',
        ])
}

unsafe fn call<R>(object: Id, selector: Sel) -> R {
    std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel) -> R>(objc_msgSend as *const ())(
        object, selector,
    )
}

pub unsafe fn get_boxed(object: Id, selector: Sel, text: &str) -> Id {
    macro_rules! get {
        ($t:ty) => {
            if selector == 0 {
                read_at::<$t>(object)
            } else {
                call::<$t>(object, selector)
            }
        };
    }
    let n = |v: i64, c: u8| make_num(Num::I(v), c);
    match text.as_bytes().first().copied().unwrap_or(b'v') {
        b'@' | b'#' => get!(Id),
        b'c' => n(get!(i8) as i64, b'c'),
        b'B' => boolean(get!(u8) != 0),
        b'C' => n(get!(u8) as i64, b's'),
        b's' => n(get!(i16) as i64, b's'),
        b'S' => n(get!(u16) as i64, b'i'),
        b'i' | b'l' => n(get!(i32) as i64, b'i'),
        b'I' | b'L' => n(get!(u32) as i64, b'q'),
        b'q' => integer(get!(i64)),
        b'Q' => unsigned(get!(u64)),
        b'f' => make_num(Num::D(get!(f32) as f64), b'f'),
        b'd' => number(get!(f64)),
        b'v' => {
            call::<()>(object, selector);
            0
        }
        b'{' | b'(' => {
            let count = type_size(text.as_bytes()).0;
            let bytes: Vec<u8> = if selector == 0 {
                std::slice::from_raw_parts(object as *const u8, count).to_vec()
            } else if count > 16 {
                let mut data = vec![0u8; count];
                std::mem::transmute::<*const (), unsafe extern "C" fn(*mut u8, Id, Sel)>(
                    objc_msgSend_stret as *const (),
                )(data.as_mut_ptr(), object, selector);
                data
            } else if floats(text) {
                let r: Pair = call(object, selector);
                [r.0.to_le_bytes(), r.1.to_le_bytes()].concat()[..count].to_vec()
            } else {
                let r: Range = call(object, selector);
                [r.at.to_le_bytes(), r.length.to_le_bytes()].concat()[..count].to_vec()
            };
            new_value(&bytes, text.as_bytes())
        }
        _ => {
            let v = get!(usize);
            new_value(&v.to_le_bytes(), b"^v")
        }
    }
}

unsafe fn set_boxed(object: Id, selector: Sel, text: &str, value: Id) -> bool {
    macro_rules! send {
        ($($t:ty: $v:expr),*) => {
            std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel, $($t),*)>(
                objc_msgSend as *const ()
            )(object, selector, $($v),*)
        };
    }
    let letter = text.as_bytes().first().copied().unwrap_or(b'@');
    let num = || match num(value) {
        Some(n) => n.0,
        None => {
            if is!(value, "NSString") {
                Num::D(msg!(value, "doubleValue", () -> f64))
            } else {
                Num::I(0)
            }
        }
    };
    match letter {
        b'@' | b'#' => send!(Id: value),
        b'f' => send!(f32: num().as_f64() as f32),
        b'd' => send!(f64: num().as_f64()),
        b'c' | b'C' | b'B' | b's' | b'S' | b'i' | b'I' | b'l' | b'L' | b'q' => {
            send!(i64: num().as_i64())
        }
        b'Q' => send!(u64: num().as_u64()),
        b'{' | b'(' => {
            let n = type_size(text.as_bytes()).0;
            let mut bytes = vec![0u8; n.max(32)];
            msg!(value, "getValue:", (*mut u8) -> (), bytes.as_mut_ptr());
            let p = bytes.as_ptr() as usize;
            if n > 32 {
                return false;
            } else if n > 16 {
                send!(Quad: read_at::<Quad>(p))
            } else if floats(text) {
                send!(Pair: read_at::<Pair>(p))
            } else {
                send!(Range: read_at::<Range>(p))
            }
        }
        b'^' | b'*' | b':' => send!(usize: msg!(value, "pointerValue", () -> usize)),
        _ => return false,
    }
    true
}

unsafe fn keep(p: usize, text: &str, weak: bool, value: Id) -> bool {
    let num = || match num(value) {
        Some(n) => n.0,
        None => {
            if is!(value, "NSString") {
                Num::D(msg!(value, "doubleValue", () -> f64))
            } else {
                Num::I(0)
            }
        }
    };
    match text.as_bytes().first().copied().unwrap_or(0) {
        b'@' if weak => {
            objc_storeWeak(p, value);
        }
        b'@' | b'#' => {
            objc_storeStrong(p, value);
        }
        b'f' => write_at(p, num().as_f64() as f32),
        b'd' => write_at(p, num().as_f64()),
        b'c' | b'C' | b'B' => write_at(p, num().as_i64() as u8),
        b's' | b'S' => write_at(p, num().as_i64() as u16),
        b'i' | b'I' | b'l' | b'L' => write_at(p, num().as_i64() as u32),
        b'q' => write_at(p, num().as_i64()),
        b'Q' => write_at(p, num().as_u64()),
        b'{' | b'(' => msg!(value, "getValue:", (usize) -> (), p),
        b'^' | b'*' | b':' => write_at(p, msg!(value, "pointerValue", () -> usize)),
        _ => return false,
    }
    true
}

unsafe fn field(object: Id, key: &str) -> Option<(usize, String, bool)> {
    if msg!(isa(object), "accessInstanceVariablesDirectly", () -> i8) == 0 {
        return None;
    }
    let b = big(key);
    [
        format!("_{key}"),
        format!("_is{b}"),
        key.into(),
        format!("is{b}"),
    ]
    .iter()
    .find_map(|n| variable(object, n))
}

fn big(key: &str) -> String {
    let mut chars = key.chars();
    chars.next().map_or(String::new(), |f| {
        f.to_ascii_uppercase().to_string() + chars.as_str()
    })
}

unsafe fn getter(object: Id, key: &str) -> Option<(Sel, String)> {
    let b = big(key);
    [
        format!("get{b}"),
        key.into(),
        format!("is{b}"),
        format!("_get{b}"),
        format!("_{key}"),
    ]
    .iter()
    .find_map(|name| {
        let selection = sel(name);
        encoding(isa(object), selection)
            .filter(|e| types(e).len() == 3 && !e.starts_with('v'))
            .map(|e| (selection, e))
    })
}

unsafe fn setter(object: Id, key: &str) -> Option<(Sel, String)> {
    let b = big(key);
    [format!("set{b}:"), format!("_set{b}:")]
        .iter()
        .find_map(|n| {
            let s = sel(n);
            encoding(isa(object), s).map(|e| (s, e))
        })
}

pub unsafe fn value(o: Id, k: &str) -> Id {
    msg!(o, "valueForKey:", (Id) -> Id, string(k))
}

fn undefined(object: Id, key: Id, what: &str) -> ! {
    unsafe {
        raise(
            "NSUnknownKeyException",
            &format!(
                "[<{} {object:#x}> {what}]: this class is not key value coding-compliant for the key \
                 {}.",
                runtime_of(isa(object)).name,
                text(key)
            ),
        )
    }
}

unsafe fn operator(object: Id, path: &str) -> Id {
    let (op, rest) = path.split_once('.').unwrap_or((path, ""));
    let list = items(object);
    if op == "@count" {
        return integer(list.len() as i64);
    }
    let vals: Vec<Id> = list
        .iter()
        .map(|x| {
            if rest.is_empty() || rest == "self" {
                *x
            } else {
                path_value(*x, rest)
            }
        })
        .collect();
    let nums = || vals.iter().filter_map(|v| num(*v)).map(|n| n.0.as_f64());
    match op {
        "@sum" => number(nums().sum()),
        "@avg" => number(if vals.is_empty() {
            0.0
        } else {
            nums().sum::<f64>() / vals.len() as f64
        }),
        "@max" | "@min" => {
            let want = if op == "@max" { 1 } else { -1 };
            vals.into_iter()
                .filter(|v| *v != 0 && *v != null())
                .fold(0, |a, b| {
                    if a == 0 || msg!(b, "compare:", (Id) -> isize, a).signum() == want {
                        b
                    } else {
                        a
                    }
                })
        }
        "@unionOfObjects" => array(&vals.into_iter().filter(|v| *v != 0).collect::<Vec<_>>()),
        "@distinctUnionOfObjects" => msg!(
            new_set(&vals.into_iter().filter(|v| *v != 0).collect::<Vec<_>>()),
            "allObjects",
            () -> Id
        ),
        "@unionOfArrays" | "@distinctUnionOfArrays" | "@distinctUnionOfSets" => {
            let all: Vec<Id> = vals.into_iter().flat_map(|v| items(v)).collect();
            if op == "@unionOfArrays" {
                array(&all)
            } else {
                msg!(new_set(&all), "allObjects", () -> Id)
            }
        }
        _ => undefined(object, string(path), "valueForKeyPath:"),
    }
}

pub unsafe fn path_value(object: Id, path: &str) -> Id {
    if object == 0 {
        return 0;
    }
    if path.starts_with('@')
        && (is!(object, "NSArray") || is!(object, "NSSet") || is!(object, "NSOrderedSet"))
    {
        return operator(object, path);
    }
    match path.split_once('.') {
        Some((key, rest)) => {
            let v = value(object, key);
            if v == 0 {
                0
            } else {
                msg!(v, "valueForKeyPath:", (Id) -> Id, string(rest))
            }
        }
        None => value(object, path),
    }
}

struct Watcher {
    id: u64,
    observer: Id,
    path: Id,
    key: String,
    rest: String,
    also: Vec<String>,
    options: usize,
    ctx: usize,
    depth: usize,
    old: Id,
    parent: Option<(Id, u64)>,
    child: Option<(Id, u64)>,
}

unsafe impl Send for Watcher {}

impl Drop for Watcher {
    fn drop(&mut self) {
        unsafe {
            objc_release(self.path);
            objc_release(self.old);
            if let Some((c, id)) = self.child.take() {
                stop(c, id);
                objc_release(c);
            }
        }
    }
}

#[derive(Default)]
pub struct Watchers(Mutex<Vec<Watcher>>);

static MARK: u8 = 0;
static NEXT: AtomicU64 = AtomicU64::new(1);
static ANY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn mark() -> usize {
    &MARK as *const u8 as usize
}

unsafe fn watchers(object: Id, make: bool) -> Option<&'static Watchers> {
    if !make && !ANY.load(Relaxed) {
        return None;
    }
    let l = objc_getAssociatedObject(object, mark());
    if l != 0 {
        return Some(ivars(l));
    }
    if !make {
        return None;
    }
    ANY.store(true, Relaxed);
    let l = create(cls!("__NSObservationInfo"));
    objc_setAssociatedObject(object, mark(), l, 1);
    objc_release(l);
    Some(ivars(l))
}

const NEW: usize = 1;
const OLD: usize = 2;
const INITIAL: usize = 4;
const PRIOR: usize = 8;

fn or_null(object: Id) -> Id {
    if object == 0 {
        null()
    } else {
        object
    }
}

unsafe fn tell(object: Id, id: u64, change: Id) {
    let Some(w) = watchers(object, false) else {
        return;
    };
    let Some((observer, path, ctx, parent)) =
        w.0.lock()
            .unwrap()
            .iter()
            .find(|w| w.id == id)
            .map(|w| (w.observer, objc_retain(w.path), w.ctx, w.parent))
    else {
        return;
    };
    if let Some((p, i)) = parent {
        tell(p, i, change);
    } else {
        msg!(
            observer,
            "observeValueForKeyPath:ofObject:change:context:",
            (Id, Id, Id, usize) -> (),
            path,
            object,
            change,
            ctx
        );
    }
    objc_release(path);
}

unsafe fn watch(
    object: Id,
    observer: Id,
    path: &str,
    options: usize,
    ctx: usize,
    parent: Option<(Id, u64)>,
) -> u64 {
    let (key, rest) = path.split_once('.').unwrap_or((path, ""));
    let id = NEXT.fetch_add(1, Relaxed);
    let mut also = vec![];
    let cl = msg!(object, "class", () -> Class);
    let set: Id = msg!(
        cl,
        "keyPathsForValuesAffectingValueForKey:",
        (Id) -> Id,
        string(key)
    );
    for p in items(set) {
        let p = text(p);
        also.push(p.split('.').next().unwrap().to_string());
    }
    for k in also.iter().map(|s| s.as_str()).chain([key]) {
        if msg!(
            cl,
            "automaticallyNotifiesObserversForKey:",
            (Id) -> i8,
            string(k)
        ) != 0
        {
            wrap(object, k);
        }
    }
    watchers(object, true)
        .unwrap()
        .0
        .lock()
        .unwrap()
        .push(Watcher {
            id,
            observer,
            path: objc_retain(string(path)),
            key: key.into(),
            rest: rest.into(),
            also,
            options,
            ctx,
            depth: 0,
            old: 0,
            parent,
            child: None,
        });
    follow(object, id);
    id
}

unsafe fn follow(object: Id, id: u64) {
    let w = watchers(object, false).unwrap();
    let Some((key, rest, options, old)) =
        w.0.lock()
            .unwrap()
            .iter_mut()
            .find(|w| w.id == id)
            .filter(|w| !w.rest.is_empty())
            .map(|w| (w.key.clone(), w.rest.clone(), w.options, w.child.take()))
    else {
        return;
    };
    if let Some((c, i)) = old {
        stop(c, i);
        objc_release(c);
    }
    let v = value(object, &key);
    if v == 0 || v == null() {
        return;
    }
    let v = objc_retain(v);
    let i = watch(v, 0, &rest, options & !INITIAL, 0, Some((object, id)));
    if let Some(w) = w.0.lock().unwrap().iter_mut().find(|w| w.id == id) {
        w.child = Some((v, i));
    }
}

unsafe fn stop(object: Id, id: u64) {
    if let Some(w) = watchers(object, false) {
        let watcher = {
            let mut l = w.0.lock().unwrap();
            l.iter().position(|w| w.id == id).map(|i| l.remove(i))
        };
        drop(watcher);
    }
}

unsafe fn concerned(
    object: Id,
    key: &str,
    f: impl Fn(&mut Watcher) -> bool,
) -> Vec<(u64, String, usize)> {
    let Some(w) = watchers(object, false) else {
        return vec![];
    };
    let mut l = w.0.lock().unwrap();
    l.iter_mut()
        .filter_map(|w| ((w.key == key || w.also.iter().any(|a| a == key)) && f(w)).then_some(w))
        .map(|w| {
            (
                w.id,
                if w.rest.is_empty() {
                    w.key.clone()
                } else {
                    format!("{}.{}", w.key, w.rest)
                },
                w.options,
            )
        })
        .collect()
}

pub unsafe fn will_change(o: Id, key: &str) {
    will(o, key, 1, 0)
}

pub unsafe fn did_change(o: Id, key: &str) {
    did(o, key, 1, 0)
}

unsafe fn will(object: Id, key: &str, kind: i64, at: Id) {
    if !ANY.load(Relaxed) {
        return;
    }
    for (id, path, options) in concerned(object, key, |w| {
        w.depth += 1;
        w.depth == 1
    }) {
        let old = if options & OLD != 0 {
            let v = path_value(object, &path);
            if at != 0 && v != 0 {
                msg!(v, "objectsAtIndexes:", (Id) -> Id, at)
            } else {
                v
            }
        } else {
            0
        };
        if let Some(w) = watchers(object, false)
            .unwrap()
            .0
            .lock()
            .unwrap()
            .iter_mut()
            .find(|w| w.id == id)
        {
            w.old = objc_retain(old);
        }
        if options & PRIOR != 0 {
            let mut e = vec![
                (cfstr("kind"), integer(kind)),
                (cfstr("notificationIsPrior"), boolean(true)),
            ];
            if options & OLD != 0 && kind != 2 {
                e.push((cfstr("old"), or_null(old)));
            }
            if at != 0 {
                e.push((cfstr("indexes"), at));
            }
            tell(object, id, dict(&e));
        }
    }
}

unsafe fn did(object: Id, key: &str, kind: i64, at: Id) {
    if !ANY.load(Relaxed) {
        return;
    }
    for (id, path, options) in concerned(object, key, |w| {
        w.depth = w.depth.saturating_sub(1);
        w.depth == 0
    }) {
        follow(object, id);
        let mut e = vec![(cfstr("kind"), integer(kind))];
        let old = watchers(object, false)
            .unwrap()
            .0
            .lock()
            .unwrap()
            .iter_mut()
            .find(|w| w.id == id)
            .map_or(0, |w| std::mem::take(&mut w.old));
        if options & NEW != 0 && kind != 3 {
            let v = path_value(object, &path);
            e.push((
                cfstr("new"),
                or_null(if at != 0 && v != 0 {
                    msg!(v, "objectsAtIndexes:", (Id) -> Id, at)
                } else {
                    v
                }),
            ));
        }
        if options & OLD != 0 && kind != 2 {
            e.push((cfstr("old"), or_null(auto(old))));
        }
        if at != 0 {
            e.push((cfstr("indexes"), at));
        }
        tell(object, id, dict(&e));
    }
}

static WRAPPED: Mutex<Option<HashMap<(Class, Sel), (Imp, Arc<str>)>>> = Mutex::new(None);

thread_local! {
    static INSIDE: RefCell<Vec<(Id, Sel, Class)>> = const { RefCell::new(vec![]) };
}

unsafe fn behind(object: Id, selector: Sel) -> (Class, Imp, Arc<str>, bool) {
    let last = INSIDE.with(|list| {
        list.borrow()
            .iter()
            .rev()
            .find(|x| x.0 == object && x.1 == selector)
            .map(|x| x.2)
    });
    let wrapped = WRAPPED.lock().unwrap();
    let map = wrapped.as_ref().unwrap();
    for mut c in [last.map_or(0, |c| superclass(c)), isa(object)] {
        while c != 0 {
            if let Some((f, k)) = map.get(&(c, selector)) {
                return (c, *f, k.clone(), last.is_some());
            }
            c = superclass(c);
        }
    }
    panic!("no setter behind {}", sel_name(selector))
}

unsafe fn around(object: Id, selector: Sel, f: impl FnOnce(Imp)) {
    let (c, imp, key, inner) = behind(object, selector);
    INSIDE.with(|v| v.borrow_mut().push((object, selector, c)));
    let tell = !inner && watchers(object, false).is_some();
    if tell {
        will_change(object, &key);
    }
    f(imp);
    if tell {
        did_change(object, &key);
    }
    INSIDE.with(|list| {
        let mut v = list.borrow_mut();
        if let Some(i) = v.iter().rposition(|x| *x == (object, selector, c)) {
            v.truncate(i);
        }
    });
}

macro_rules! wrappers {
    ($($n:ident $t:ty;)*) => {
        $(
            unsafe extern "C" fn $n(o: Id, s: Sel, v: $t) {
                around(
                    o,
                    s,
                    |f| std::mem::transmute::<usize, unsafe extern "C" fn(Id, Sel, $t)>(f)(o, s, v)
                )
            }
        )*
    };
}
wrappers! {
    set_word usize;
    set_f32 f32;
    set_f64 f64;
    set_pair Pair;
    set_range Range;
    set_quad Quad;
}

unsafe fn wrap(object: Id, key: &str) {
    let Some((s, e)) = setter(object, key) else {
        return;
    };
    let mut c = isa(object);
    let imp = method(c, s).unwrap();
    while superclass(c) != 0 && method(superclass(c), s) == Some(imp) {
        c = superclass(c);
    }
    let all: [usize; 6] = [
        set_word as *const () as usize,
        set_f32 as *const () as usize,
        set_f64 as *const () as usize,
        set_pair as *const () as usize,
        set_range as *const () as usize,
        set_quad as *const () as usize,
    ];
    let list = types(&e);
    let Some(text) = list.get(3) else { return };
    let f = match text.as_bytes()[0] {
        b'f' => all[1],
        b'd' => all[2],
        b'{' => match type_size(text.as_bytes()).0 {
            17..=32 => all[5],
            33.. => return,
            _ if floats(text) => all[3],
            _ => all[4],
        },
        _ => all[0],
    };
    if all.contains(&imp) {
        return;
    }
    let enc = Box::leak(
        std::ffi::CString::new(e.clone())
            .unwrap()
            .into_boxed_c_str(),
    )
    .as_ptr() as usize;
    WRAPPED
        .lock()
        .unwrap()
        .get_or_insert_default()
        .insert((c, s), (imp, key.into()));
    set_method(c, s, f, enc);
}

mod info {
    use super::*;

    crate::classes! {
        class __NSObservationInfo: NSObject [Watchers] {}
    }
}

crate::extend! { register_more,
    NSObject {
        + "accessInstanceVariablesDirectly" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        + "automaticallyNotifiesObserversForKey:" "c@:@"
        fn(me: Id, s: Sel, k: Id) -> bool {
            let selection = sel(&format!(
                "automaticallyNotifiesObserversOf{}",
                big(&text(k))
            ));
            if method(isa(me), selection).is_some() {
                call::<i8>(me, selection) != 0
            } else {
                true
            }
        }

        + "keyPathsForValuesAffectingValueForKey:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            let selection = sel(&format!("keyPathsForValuesAffecting{}", big(&text(k))));
            if method(isa(me), selection).is_some() {
                call(me, selection)
            } else {
                new_set(&[])
            }
        }

        - "valueForKey:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            let name = text(k);
            match getter(me, &name) {
                Some((q, e)) => get_boxed(me, q, types(&e)[0]),
                None => match field(me, &name) {
                    Some((p, _, true)) => objc_autorelease(objc_loadWeakRetained(p)),
                    Some((p, text, _)) => {
                        let v = get_boxed(p, 0, &text);
                        objc_autorelease(objc_retain(v))
                    }
                    None => msg!(me, "valueForUndefinedKey:", (Id) -> Id, k),
                },
            }
        }

        - "valueForKeyPath:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            path_value(me, &text(k))
        }

        - "valueForUndefinedKey:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            undefined(me, k, "valueForUndefinedKey:")
        }

        - "setValue:forKey:" "v@:@@"
        fn(me: Id, s: Sel, v: Id, k: Id) {
            let name = text(k);
            let Some((q, e)) = setter(me, &name) else {
                let Some((p, text, weak)) = field(me, &name) else {
                    return msg!(me, "setValue:forUndefinedKey:", (Id, Id) -> (), v, k);
                };
                if v == 0 && !text.starts_with(['@', '#']) {
                    return msg!(me, "setNilValueForKey:", (Id) -> (), k);
                }
                will_change(me, &name);
                if !keep(p, &text, weak, v) {
                    partly!("setValue:forKey: cannot set a variable of type {text}");
                }
                return did_change(me, &name);
            };
            let list = types(&e);
            let text = list.get(3).copied().unwrap_or("@");
            if v == 0 && !text.starts_with(['@', '#']) {
                return msg!(me, "setNilValueForKey:", (Id) -> (), k);
            }
            if !set_boxed(me, q, text, v) {
                partly!("setValue:forKey: cannot set a property of type {text}");
            }
        }

        - "setValue:forKeyPath:" "v@:@@"
        fn(me: Id, s: Sel, v: Id, k: Id) {
            let path = text(k);
            match path.rsplit_once('.') {
                Some((a, b)) => msg!(
                    path_value(me, a),
                    "setValue:forKey:",
                    (Id, Id) -> (),
                    v,
                    string(b)
                ),
                None => msg!(me, "setValue:forKey:", (Id, Id) -> (), v, k),
            }
        }

        - "setValue:forUndefinedKey:" "v@:@@"
        fn(me: Id, s: Sel, v: Id, k: Id) {
            undefined(me, k, "setValue:forUndefinedKey:")
        }

        - "setNilValueForKey:" "v@:@"
        fn(me: Id, s: Sel, k: Id) {
            raise(
                "NSInvalidArgumentException",
                &format!(
                    "[<{} {me:#x}> setNilValueForKey]: could not set nil as the value for the key \
                     {}.",
                    runtime_of(isa(me)).name,
                    text(k)
                ),
            )
        }

        - "validateValue:forKey:error:" "c@:^@@^@"
        fn(me: Id, s: Sel, v: usize, k: Id, e: usize) -> bool {
            let selection = sel(&format!("validate{}:error:", big(&text(k))));
            if method(isa(me), selection).is_none() {
                return true;
            }
            std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel, usize, usize) -> i8>(
                objc_msgSend as *const (),
            )(me, selection, v, e)
                != 0
        }

        - "dictionaryWithValuesForKeys:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            dict(
                &items(k)
                    .into_iter()
                    .map(|k| (k, or_null(msg!(me, "valueForKey:", (Id) -> Id, k))))
                    .collect::<Vec<_>>(),
            )
        }

        - "setValuesForKeysWithDictionary:" "v@:@"
        fn(me: Id, s: Sel, d: Id) {
            for (k, v) in pairs(d) {
                msg!(
                    me,
                    "setValue:forKey:",
                    (Id, Id) -> (),
                    if v == null() { 0 } else { v },
                    k
                )
            }
        }

        - "addObserver:forKeyPath:options:context:" "v@:@@Q^v"
        fn(me: Id, s: Sel, o: Id, p: Id, options: usize, ctx: usize) {
            let id = watch(me, o, &text(p), options, ctx, None);
            if options & INITIAL != 0 {
                let mut e = vec![(cfstr("kind"), integer(1))];
                if options & NEW != 0 {
                    e.push((cfstr("new"), or_null(path_value(me, &text(p)))));
                }
                tell(me, id, dict(&e));
            }
        }

        - "removeObserver:forKeyPath:" "v@:@@"
        fn(me: Id, s: Sel, o: Id, p: Id) {
            remove(me, o, p, None)
        }

        - "removeObserver:forKeyPath:context:" "v@:@@^v"
        fn(me: Id, s: Sel, o: Id, p: Id, ctx: usize) {
            remove(me, o, p, Some(ctx))
        }

        - "observeValueForKeyPath:ofObject:change:context:" "v@:@@@^v"
        fn(me: Id, s: Sel, p: Id, o: Id, c: Id, ctx: usize) {
            raise(
                "NSInternalInconsistencyException",
                &format!(
                    "<{} {me:#x}>: An -observeValueForKeyPath:ofObject:change:context: message \
                     was received but not handled.\nKey path: {}",
                    runtime_of(isa(me)).name,
                    text(p)
                ),
            )
        }

        - "willChangeValueForKey:" "v@:@"
        fn(me: Id, s: Sel, k: Id) {
            will_change(me, &text(k))
        }

        - "didChangeValueForKey:" "v@:@"
        fn(me: Id, s: Sel, k: Id) {
            did_change(me, &text(k))
        }

        - "willChange:valuesAtIndexes:forKey:" "v@:Q@@"
        fn(me: Id, s: Sel, kind: usize, at: Id, k: Id) {
            will(me, &text(k), kind as i64, at)
        }

        - "didChange:valuesAtIndexes:forKey:" "v@:Q@@"
        fn(me: Id, s: Sel, kind: usize, at: Id, k: Id) {
            did(me, &text(k), kind as i64, at)
        }

        - "observationInfo" "^v@:"
        fn(me: Id, s: Sel) -> Id {
            objc_getAssociatedObject(me, mark())
        }
    }
}

unsafe fn remove(me: Id, object: Id, p: Id, ctx: Option<usize>) {
    let path = text(p);
    let watcher = watchers(me, false).and_then(|w| {
        let mut l = w.0.lock().unwrap();
        l.iter()
            .rposition(|w| {
                w.observer == object
                    && w.parent.is_none()
                    && ctx.is_none_or(|c| c == w.ctx)
                    && text(w.path) == path
            })
            .map(|i| l.remove(i))
    });
    if watcher.is_none() {
        raise(
            "NSRangeException",
            &format!(
                "Cannot remove an observer <{} {object:#x}> for the key path \"{path}\" from <{} {me:#x}> \
                 because it is not registered as an observer.",
                runtime_of(isa(object)).name,
                runtime_of(isa(me)).name
            ),
        );
    }
}

#[derive(Default)]
pub struct Order(std::cell::UnsafeCell<(String, bool, Sel, Id)>);

impl Drop for Order {
    fn drop(&mut self) {
        unsafe {
            objc_release(self.0.get_mut().3);
        }
    }
}

pub unsafe fn sorted_by(list: &mut Vec<Id>, by: Id) {
    let by = items(by);
    merge_sort(list, &mut |a, b| {
        for d in &by {
            let result = msg!(*d, "compareObject:toObject:", (Id, Id) -> isize, a, b);
            if result != 0 {
                return result;
            }
        }
        0
    });
}

mod sort {
    use super::*;

    unsafe fn new(me: Id, key: Id, up: i8, selector: Sel, b: Id) -> Id {
        *ivars::<Order>(me).0.get() = (
            text(key),
            up != 0,
            selector,
            if b == 0 { 0 } else { _Block_copy(b) },
        );
        me
    }

    unsafe fn order_of(o: Id) -> &'static (String, bool, Sel, Id) {
        &*ivars::<Order>(o).0.get()
    }

    crate::classes! {
        class NSSortDescriptor: NSObject [Order] {
            + "sortDescriptorWithKey:ascending:" "@@:@c"
            fn(me: Id, s: Sel, k: Id, up: i8) -> Id {
                auto(new(create(me), k, up, sel("compare:"), 0))
            }

            + "sortDescriptorWithKey:ascending:selector:" "@@:@c:"
            fn(me: Id, s: Sel, k: Id, up: i8, q: Sel) -> Id {
                auto(new(create(me), k, up, q, 0))
            }

            + "sortDescriptorWithKey:ascending:comparator:" "@@:@c@?"
            fn(me: Id, s: Sel, k: Id, up: i8, b: Id) -> Id {
                auto(new(create(me), k, up, 0, b))
            }

            - "initWithKey:ascending:" "@@:@c"
            fn(me: Id, s: Sel, k: Id, up: i8) -> Id {
                new(me, k, up, sel("compare:"), 0)
            }

            - "initWithKey:ascending:selector:" "@@:@c:"
            fn(me: Id, s: Sel, k: Id, up: i8, q: Sel) -> Id {
                new(me, k, up, q, 0)
            }

            - "initWithKey:ascending:comparator:" "@@:@c@?"
            fn(me: Id, s: Sel, k: Id, up: i8, b: Id) -> Id {
                new(me, k, up, 0, b)
            }

            - "key" "@@:"
            fn(me: Id, s: Sel) -> Id {
                string(&order_of(me).0)
            }

            - "ascending" "c@:"
            fn(me: Id, s: Sel) -> bool {
                order_of(me).1
            }

            - "selector" ":@:"
            fn(me: Id, s: Sel) -> Sel {
                order_of(me).2
            }

            - "reversedSortDescriptor" "@@:"
            fn(me: Id, s: Sel) -> Id {
                let (k, up, q, b) = order_of(me);
                auto(new(create(isa(me)), string(k), !*up as i8, *q, *b))
            }

            - "copyWithZone:" "@@:^v"
            fn(me: Id, s: Sel, z: usize) -> Id {
                objc_retain(me)
            }

            - "compareObject:toObject:" "q@:@@"
            fn(me: Id, s: Sel, a: Id, b: Id) -> isize {
                let (key, up, q, f) = order_of(me);
                let get = |o| {
                    if key.is_empty() || key == "self" {
                        o
                    } else {
                        path_value(o, key)
                    }
                };
                let (a, b) = (get(a), get(b));
                let result = if a == 0 || b == 0 {
                    (a != 0) as isize - (b != 0) as isize
                } else if *f != 0 {
                    crate::call_block!(*f, (Id, Id) -> isize, a, b)
                } else {
                    std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel, Id) -> isize>(
                        objc_msgSend as *const (),
                    )(a, *q, b)
                };
                if *up {
                    result
                } else {
                    -result
                }
            }
        }
    }
}

crate::extend! { sort_arrays,
    NSArray {
        - "sortedArrayUsingDescriptors:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            let mut v = items(me);
            sorted_by(&mut v, d);
            array(&v)
        }
    }
    NSMutableArray {
        - "sortUsingDescriptors:" "v@:@"
        fn(me: Id, s: Sel, d: Id) {
            let mut v = items(me);
            sorted_by(&mut v, d);
            msg!(me, "setArray:", (Id) -> (), array(&v))
        }
    }
}

pub fn register() {
    info::register();
    sort::register();
    sort_arrays();
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    string_constants(
        map,
        "NSKeyValueChangeKindKey=kind NSKeyValueChangeNewKey=new NSKeyValueChangeOldKey=old \
         NSKeyValueChangeIndexesKey=indexes \
         NSKeyValueChangeNotificationIsPriorKey=notificationIsPrior \
         NSUndefinedKeyException=NSUnknownKeyException",
    );
}
