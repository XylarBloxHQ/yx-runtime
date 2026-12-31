use std::cell::{Cell, RefCell};

use super::*;

const COCOA: &str = "NSCocoaErrorDomain";

#[derive(Default)]
struct Held(Cell<Id>);

impl Held {
    fn set(&self, object: Id) {
        unsafe {
            let old = self.0.replace(objc_retain(object));
            objc_release(old);
        }
    }

    fn get(&self) -> Id {
        self.0.get()
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        unsafe {
            objc_release(self.0.get());
        }
    }
}

unsafe fn key(key: Id) -> Id {
    let t = text(key);
    if t.starts_with('$') {
        string(&format!("${t}"))
    } else {
        key
    }
}

unsafe fn put(d: Id, k: Id, v: Id) {
    msg!(d, "setObject:forKey:", (Id, Id) -> (), v, k)
}

unsafe fn secure(class: Class) -> bool {
    msg!(
        class,
        "respondsToSelector:",
        (Sel) -> bool,
        sel("supportsSecureCoding")
    ) && msg!(class, "supportsSecureCoding", () -> bool)
}

#[derive(Default)]
struct Writer {
    out: Held,
    top: Held,
    to: Held,
    data: Held,
    stack: RefCell<Vec<Id>>,
    seen: RefCell<HashMap<Id, u64>>,
    texts: RefCell<HashMap<String, u64>>,
    classes: RefCell<HashMap<Class, u64>>,
    strict: Cell<bool>,
    done: Cell<bool>,
}

impl Drop for Writer {
    fn drop(&mut self) {
        for o in self.seen.get_mut().keys() {
            unsafe {
                objc_release(*o);
            }
        }
    }
}

unsafe fn writer(me: Id) -> &'static Writer {
    ivars(me)
}

unsafe fn begin(me: Id, strict: bool) -> Id {
    let w = writer(me);
    w.out.set(mutable_array(&[cfstr("$null")]));
    w.top.set(mutable_dict(&[]));
    w.strict.set(strict);
    me
}

unsafe fn add(w: &Writer, o: Id) -> u64 {
    msg!(w.out.get(), "addObject:", (Id) -> (), o);
    msg!(w.out.get(), "count", () -> u64) - 1
}

unsafe fn here(w: &Writer) -> Id {
    let d = w.stack.borrow().last().copied();
    d.unwrap_or(w.top.get())
}

unsafe fn class_number(w: &Writer, class: Class) -> u64 {
    if let Some(n) = w.classes.borrow().get(&class) {
        return *n;
    }
    let mut list = vec![];
    let mut k = class;
    while k != 0 {
        list.push(string(runtime_of(k).name));
        k = superclass(k);
    }
    let n = add(
        w,
        dict(&[
            (cfstr("$classname"), list[0]),
            (cfstr("$classes"), array(&list)),
        ]),
    );
    w.classes.borrow_mut().insert(class, n);
    n
}

unsafe fn write(w: &Writer, object: Id) -> u64 {
    if object == 0 {
        return 0;
    }
    if let Some(n) = w.seen.borrow().get(&object) {
        return *n;
    }
    let o = if msg!(
        object,
        "respondsToSelector:",
        (Sel) -> bool,
        sel("replacementObjectForCoder:")
    ) {
        msg!(object, "replacementObjectForCoder:", (Id) -> Id, 0)
    } else {
        object
    };
    if o == 0 {
        return 0;
    }
    let c = if msg!(
        o,
        "respondsToSelector:",
        (Sel) -> bool,
        sel("classForCoder")
    ) {
        msg!(o, "classForCoder", () -> Class)
    } else {
        isa(o)
    };
    let plain = c == cls!("NSString");
    if plain {
        if let Some(n) = w.texts.borrow().get(&text(o)) {
            return *n;
        }
    }
    let number = if plain || is!(o, "NSNumber") || c == cls!("NSData") {
        let n = add(w, auto(copy(o)));
        if plain {
            w.texts.borrow_mut().insert(text(o), n);
        }
        n
    } else {
        if !msg!(
            o,
            "respondsToSelector:",
            (Sel) -> bool,
            sel("encodeWithCoder:")
        ) {
            raise(
                "NSInvalidArgumentException",
                &format!(
                    "-[{} encodeWithCoder:]: unrecognized selector sent to instance {o:#x}",
                    runtime_of(isa(o)).name
                ),
            );
        }
        if w.strict.get() && !secure(isa(o)) {
            raise(
                "NSInvalidArchiveOperationException",
                &format!(
                    "This decoder will only decode classes that adopt NSSecureCoding. Class '{}' \
                     does not adopt it.",
                    runtime_of(c).name
                ),
            );
        }
        let d = mutable_dict(&[]);
        let n = add(w, d);
        w.seen.borrow_mut().insert(objc_retain(o), n);
        w.stack.borrow_mut().push(d);
        msg!(o, "encodeWithCoder:", (Id) -> (), w.to.get());
        w.stack.borrow_mut().pop();
        put(d, cfstr("$class"), uid(class_number(w, c)));
        return n;
    };
    w.seen.borrow_mut().insert(objc_retain(o), number);
    number
}

unsafe fn write_from(me: Id, object: Id) -> Id {
    let w = writer(me);
    let first = w.to.get() == 0;
    if first {
        w.to.0.set(me);
    }
    let n = write(w, object);
    if first {
        w.to.0.set(0);
    }
    uid(n)
}

unsafe fn field(me: Id, k: Id, v: Id) {
    put(here(writer(me)), key(k), v)
}

unsafe fn finish(me: Id) -> Id {
    let w = writer(me);
    if !w.done.replace(true) {
        let d = dict(&[
            (cfstr("$version"), integer(100000)),
            (cfstr("$archiver"), cfstr("NSKeyedArchiver")),
            (cfstr("$top"), w.top.get()),
            (cfstr("$objects"), w.out.get()),
        ]);
        let bytes = plist_binary(d).unwrap_or_default();
        if w.data.get() != 0 {
            msg!(w.data.get(), "setData:", (Id) -> (), data(&bytes));
        } else {
            w.data.set(data(&bytes));
        }
    }
    w.data.get()
}

unsafe fn archive(object: Id, strict: bool) -> Id {
    let a = auto(begin(create(cls!("NSKeyedArchiver")), strict));
    msg!(a, "encodeObject:forKey:", (Id, Id) -> (), object, cfstr("root"));
    finish(a)
}

#[derive(Default)]
struct Reader {
    all: RefCell<Vec<Id>>,
    plist: Held,
    top: Held,
    stack: RefCell<Vec<Id>>,
    made: RefCell<HashMap<u64, Id>>,
    allow: RefCell<Vec<Vec<Class>>>,
    strict: Cell<bool>,
    wrong: RefCell<Option<String>>,
}

impl Drop for Reader {
    fn drop(&mut self) {
        for o in self.made.get_mut().values() {
            unsafe {
                objc_release(*o);
            }
        }
    }
}

unsafe fn reader(me: Id) -> &'static Reader {
    ivars(me)
}

unsafe fn open(me: Id, d: Id, strict: bool) -> bool {
    let r = reader(me);
    r.strict.set(strict);
    let p = if d == 0 { None } else { plist_read(bytes(d)) };
    let p = p.filter(|p| is!(*p, "NSDictionary")).unwrap_or(0);
    let (all, top) = if p == 0 {
        (0, 0)
    } else {
        (get(p, cfstr("$objects")), get(p, cfstr("$top")))
    };
    if !is!(all, "NSArray") || !is!(top, "NSDictionary") {
        *r.wrong.borrow_mut() = Some("The data is not in the correct format.".into());
        return false;
    }
    r.plist.set(p);
    r.top.set(top);
    *r.all.borrow_mut() = items(all);
    true
}

fn fail(r: &Reader, t: String) -> Id {
    r.wrong.borrow_mut().get_or_insert(t);
    0
}

unsafe fn found(me: Id, k: Id) -> Id {
    let r = reader(me);
    let stack = r.stack.borrow().last().copied().unwrap_or(r.top.get());
    if stack == 0 || k == 0 {
        0
    } else {
        get(stack, key(k))
    }
}

unsafe fn allowed(reader: &Reader, class: Class) -> bool {
    if !reader.strict.get() {
        return true;
    }
    let allow = reader.allow.borrow();
    let Some(list) = allow.last() else {
        return false;
    };
    list.iter().any(|x| kind_of(class, *x))
        || !reader.stack.borrow().is_empty()
            && [
                cls!("NSString"),
                cls!("NSNumber"),
                cls!("NSData"),
                cls!("NSDate"),
                cls!("NSArray"),
                cls!("NSDictionary"),
            ]
            .iter()
            .any(|x| kind_of(class, *x))
}

unsafe fn make(me: Id, object: Id) -> Id {
    let r = reader(me);
    let Some(number) = try_ivars::<Uid>(object).map(|u| u.0.get()) else {
        return if object != 0 && !is!(object, "NSDictionary") && allowed(r, isa(object)) {
            object
        } else {
            0
        };
    };
    if number == 0 {
        return 0;
    }
    let old = r.made.borrow().get(&number).copied();
    if let Some(o) = old {
        return if allowed(r, isa(o)) {
            o
        } else {
            fail(r, refused(isa(o)))
        };
    }
    let Some(d) = r.all.borrow().get(number as usize).copied() else {
        return fail(
            r,
            "The archive points at an object that does not exist.".into(),
        );
    };
    if !is!(d, "NSDictionary") {
        return if allowed(r, isa(d)) {
            d
        } else {
            fail(r, refused(isa(d)))
        };
    }
    let k = try_ivars::<Uid>(get(d, cfstr("$class")))
        .and_then(|u| r.all.borrow().get(u.0.get() as usize).copied())
        .filter(|k| is!(*k, "NSDictionary"));
    let Some(k) = k else {
        return fail(r, "The archive has an object without a class.".into());
    };
    let (name, more) = (get(k, cfstr("$classname")), get(k, cfstr("$classes")));
    let mut names = vec![];
    if is!(name, "NSString") {
        names.push(text(name));
    }
    if is!(more, "NSArray") {
        names.extend(
            items(more)
                .into_iter()
                .filter(|o| is!(*o, "NSString"))
                .map(|o| text(o)),
        );
    }

    let Some(c) = names.first().and_then(|n| class_named(n)) else {
        return fail(
            r,
            format!(
                "cannot decode object of class ({}); the class may be defined in source code or a \
                 library that is not linked",
                names.first().map_or("?", |n| n)
            ),
        );
    };
    if !allowed(r, c) || r.strict.get() && !secure(c) {
        return fail(r, refused(c));
    }
    if method(c, sel("initWithCoder:")).is_none() {
        return fail(r, format!("{} has no initWithCoder:", runtime_of(c).name));
    }
    if r.stack.borrow().len() > 1000 {
        return fail(r, "The archive is nested too deeply.".into());
    }

    let o = msg!(c, "alloc", () -> Id);
    r.made.borrow_mut().insert(number, objc_retain(o));
    r.stack.borrow_mut().push(d);
    let mut o = msg!(o, "initWithCoder:", (Id) -> Id, me);
    r.stack.borrow_mut().pop();
    if o != 0
        && msg!(
            o,
            "respondsToSelector:",
            (Sel) -> bool,
            sel("awakeAfterUsingCoder:")
        )
    {
        o = msg!(o, "awakeAfterUsingCoder:", (Id) -> Id, me);
    }
    let old = if o != 0 {
        r.made.borrow_mut().insert(number, o)
    } else {
        r.made.borrow_mut().remove(&number)
    };
    objc_release(old.unwrap_or(0));
    o
}

unsafe fn refused(class: Class) -> String {
    format!(
        "value for key was of unexpected class '{}'",
        runtime_of(class).name
    )
}

unsafe fn make_as(me: Id, u: Id, classes: Vec<Class>) -> Id {
    let r = reader(me);
    r.allow.borrow_mut().push(classes);
    let o = make(me, u);
    r.allow.borrow_mut().pop();
    o
}

unsafe fn list(me: Id, key: &str) -> Vec<Id> {
    let l = found(me, cfstr_of(key));
    if !is!(l, "NSArray") {
        return vec![];
    }
    items(l).into_iter().map(|u| make(me, u)).collect()
}

unsafe fn cfstr_of(k: &str) -> Id {
    string(k)
}

unsafe fn unarchive(d: Id, classes: Option<Vec<Class>>, e: usize) -> Id {
    let a = auto(create(cls!("NSKeyedUnarchiver")));
    let r = reader(a);
    let mut object = 0;
    if open(a, d, classes.is_some()) {
        let u = get(r.top.get(), cfstr("root"));
        object = make_as(a, u, classes.unwrap_or_default());
    }
    let w = r.wrong.borrow().clone();
    if let Some(w) = w {
        if e != 0 {
            write_at(e, error(COCOA, 4864, &w));
        }
        return 0;
    }
    if object == 0 {
        0
    } else {
        auto(objc_retain(object))
    }
}

unsafe fn class_list(object: Id) -> Vec<Class> {
    if object == 0 {
        vec![]
    } else {
        items(msg!(object, "allObjects", () -> Id))
    }
}

unsafe fn num(me: Id, key: Id) -> Id {
    let o = found(me, key);
    if is!(o, "NSNumber") {
        o
    } else {
        0
    }
}

macro_rules! numbers {
    ($($w:literal $r:literal $we:literal $re:literal $t:ty, $make:expr, $get:literal;)*) => {
        crate::extend! {
            register_more,
            NSKeyedArchiver {
                $(
                    - $w $we
                    fn(me: Id, s: Sel, v: $t, k: Id) {
                        let f: fn($t) -> Id = $make;
                        field(me, k, f(v))
                    }
                )*
            }
            NSKeyedUnarchiver {
                $(
                    - $r $re
                    fn(me: Id, s: Sel, k: Id) -> $t {
                        msg!(num(me, k), $get, () -> $t)
                    }
                )*
            }
            NSObject {
                - "isEqualTo:" "c@:@"
                fn(me: Id, s: Sel, o: Id) -> bool {
                    equal(me, o)
                }

                - "zone" "^{_NSZone=}@:"
                fn(me: Id, s: Sel) -> usize {
                    0
                }
            }
            NSNull {
                + "supportsSecureCoding" "c@:"
                fn(me: Id, s: Sel) -> bool {
                    true
                }

                - "encodeWithCoder:" "v@:@"
                fn(me: Id, s: Sel, c: Id) {}

                - "initWithCoder:" "@@:@"
                fn(me: Id, s: Sel, c: Id) -> Id {
                    null()
                }
            }
        }
    };
}

numbers! {
    "encodeDouble:forKey:" "decodeDoubleForKey:" "v@:d@" "d@:@"
        f64, number, "doubleValue";
    "encodeFloat:forKey:" "decodeFloatForKey:" "v@:f@" "f@:@"
        f32, |v| number(v as f64), "floatValue";
    "encodeInteger:forKey:" "decodeIntegerForKey:" "v@:q@" "q@:@"
        i64, integer, "longLongValue";
    "encodeInt64:forKey:" "decodeInt64ForKey:" "v@:q@" "q@:@"
        i64, integer, "longLongValue";
    "encodeInt:forKey:" "decodeIntForKey:" "v@:i@" "i@:@"
        i32, |v| integer(v as i64), "intValue";
    "encodeInt32:forKey:" "decodeInt32ForKey:" "v@:i@" "i@:@"
        i32, |v| integer(v as i64), "intValue";
    "encodeBool:forKey:" "decodeBoolForKey:" "v@:c@" "c@:@"
        bool, boolean, "boolValue";
}

crate::classes! {
    class NSCoder: NSObject [()] {
        - "allowsKeyedCoding" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "requiresSecureCoding" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }
    }

    class NSKeyedArchiver: NSCoder [Writer] {
        + "archivedDataWithRootObject:requiringSecureCoding:error:" "@@:@c^@"
        fn(me: Id, s: Sel, object: Id, strict: bool, e: usize) -> Id {
            if let Some(c) = strict.then(|| isa(object)).filter(|c| object != 0 && !secure(*c)) {
                if e != 0 {
                    write_at(
                        e,
                        error(
                            COCOA,
                            4866,
                            &format!("Class '{}' does not adopt NSSecureCoding.", runtime_of(c).name),
                        ),
                    );
                }
                return 0;
            }
            archive(object, strict)
        }

        + "archivedDataWithRootObject:" "@@:@"
        fn(me: Id, s: Sel, o: Id) -> Id {
            archive(o, false)
        }

        + "archiveRootObject:toFile:" "c@:@@"
        fn(me: Id, s: Sel, o: Id, p: Id) -> bool {
            msg!(
                archive(o, false),
                "writeToFile:atomically:",
                (Id, bool) -> bool,
                p,
                true
            )
        }

        - "init" "@@:"
        fn(me: Id, s: Sel) -> Id {
            begin(me, false)
        }

        - "initRequiringSecureCoding:" "@@:c"
        fn(me: Id, s: Sel, b: bool) -> Id {
            begin(me, b)
        }

        - "initForWritingWithMutableData:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            begin(me, false);
            writer(me).data.set(d);
            me
        }

        - "allowsKeyedCoding" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        - "requiresSecureCoding" "c@:"
        fn(me: Id, s: Sel) -> bool {
            writer(me).strict.get()
        }

        - "setRequiresSecureCoding:" "v@:c"
        fn(me: Id, s: Sel, b: bool) {
            writer(me).strict.set(b)
        }

        - "encodeObject:forKey:" "v@:@@"
        fn(me: Id, s: Sel, o: Id, k: Id) {
            let u = write_from(me, o);
            field(me, k, u)
        }

        - "encodeConditionalObject:forKey:" "v@:@@"
        fn(me: Id, s: Sel, o: Id, k: Id) {
            let n = writer(me).seen.borrow().get(&o).copied();
            if let Some(n) = n {
                field(me, k, uid(n))
            }
        }

        - "encodeBytes:length:forKey:" "v@:*Q@"
        fn(me: Id, s: Sel, p: *const u8, n: usize, k: Id) {
            field(
                me,
                k,
                data(if n == 0 {
                    &[]
                } else {
                    std::slice::from_raw_parts(p, n)
                }),
            )
        }

        - "encodeArray:" "v@:@"
        fn(me: Id, s: Sel, a: Id) {
            let list = if is!(a, "NSArray") {
                items(a)
            } else {
                class_list(a)
            };
            let v: Vec<Id> = list.into_iter().map(|o| write_from(me, o)).collect();
            field(me, cfstr("NS.objects"), array(&v))
        }

        - "encodeDictionary:" "v@:@"
        fn(me: Id, s: Sel, d: Id) {
            let (mut k, mut list) = (vec![], vec![]);
            for p in pairs(d) {
                k.push(write_from(me, p.0));
                list.push(write_from(me, p.1));
            }
            field(me, cfstr("NS.keys"), array(&k));
            field(me, cfstr("NS.objects"), array(&list))
        }

        - "finishEncoding" "v@:"
        fn(me: Id, s: Sel) {
            finish(me);
        }

        - "encodedData" "@@:"
        fn(me: Id, s: Sel) -> Id {
            finish(me)
        }
    }

    class NSKeyedUnarchiver: NSCoder [Reader] {
        + "unarchivedObjectOfClass:fromData:error:" "@@:#@^@"
        fn(me: Id, s: Sel, c: Class, d: Id, e: usize) -> Id {
            unarchive(d, Some(vec![c]), e)
        }

        + "unarchivedObjectOfClasses:fromData:error:" "@@:@@^@"
        fn(me: Id, s: Sel, c: Id, d: Id, e: usize) -> Id {
            unarchive(d, Some(class_list(c)), e)
        }

        + "unarchiveTopLevelObjectWithData:error:" "@@:@^@"
        fn(me: Id, s: Sel, d: Id, e: usize) -> Id {
            unarchive(d, None, e)
        }

        + "unarchiveObjectWithData:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            unarchive(d, None, 0)
        }

        + "unarchiveObjectWithFile:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            std::fs::read(text(p)).map_or(0, |b| unarchive(data(&b), None, 0))
        }

        - "initForReadingFromData:error:" "@@:@^@"
        fn(me: Id, s: Sel, d: Id, e: usize) -> Id {
            if open(me, d, true) {
                return me;
            }
            if e != 0 {
                write_at(
                    e,
                    error(COCOA, 4864, "The data is not in the correct format."),
                );
            }
            objc_release(me);
            0
        }

        - "initForReadingWithData:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            if !open(me, d, false) {
                raise(
                    "NSInvalidArgumentException",
                    "-[NSKeyedUnarchiver initForReadingWithData:]: incomprehensible archive",
                );
            }
            me
        }

        - "allowsKeyedCoding" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        - "requiresSecureCoding" "c@:"
        fn(me: Id, s: Sel) -> bool {
            reader(me).strict.get()
        }

        - "setRequiresSecureCoding:" "v@:c"
        fn(me: Id, s: Sel, b: bool) {
            reader(me).strict.set(b)
        }

        - "containsValueForKey:" "c@:@"
        fn(me: Id, s: Sel, k: Id) -> bool {
            found(me, k) != 0
        }

        - "decodeObjectForKey:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            make(me, found(me, k))
        }

        - "decodeObjectOfClass:forKey:" "@@:#@"
        fn(me: Id, s: Sel, c: Class, k: Id) -> Id {
            make_as(me, found(me, k), vec![c])
        }

        - "decodeObjectOfClasses:forKey:" "@@:@@"
        fn(me: Id, s: Sel, c: Id, k: Id) -> Id {
            make_as(me, found(me, k), class_list(c))
        }

        - "decodeBytesForKey:returnedLength:" "*@:@^Q"
        fn(me: Id, s: Sel, k: Id, n: *mut usize) -> usize {
            let d = found(me, k);
            let data: &[u8] = if is!(d, "NSData") { bytes(d) } else { &[] };
            if !n.is_null() {
                *n = data.len();
            }
            if data.is_empty() {
                0
            } else {
                data.as_ptr() as usize
            }
        }

        - "decodeArray" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let v: Vec<Id> = list(me, "NS.objects")
                .into_iter()
                .filter(|o| *o != 0)
                .collect();
            array(&v)
        }

        - "decodeDictionary" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let v: Vec<(Id, Id)> = list(me, "NS.keys")
                .into_iter()
                .zip(list(me, "NS.objects"))
                .filter(|p| p.0 != 0 && p.1 != 0)
                .collect();
            dict(&v)
        }

        - "finishDecoding" "v@:"
        fn(me: Id, s: Sel) {}

        - "error" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let w = reader(me).wrong.borrow().clone();
            w.map_or(0, |w| error(COCOA, 4864, &w))
        }
    }
}
