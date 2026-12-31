use std::cell::{Cell, UnsafeCell};
use std::sync::RwLock;

use super::*;

#[derive(Clone, Copy)]
pub enum Keep {
    Obj,
    Raw {
        retain: usize,
        release: usize,
        equal: usize,
        hash: usize,
    },
}

impl Keep {
    pub unsafe fn read(p: usize, hash: bool) -> Keep {
        if p == 0 {
            return Keep::Raw {
                retain: 0,
                release: 0,
                equal: 0,
                hash: 0,
            };
        }
        let r: usize = read_at(p + 8);
        if r == cf_retain as *const () as usize {
            Keep::Obj
        } else {
            Keep::Raw {
                retain: r,
                release: read_at(p + 16),
                equal: read_at(p + 32),
                hash: if hash { read_at(p + 40) } else { 0 },
            }
        }
    }

    pub unsafe fn take(&self, object: usize) -> usize {
        match *self {
            Keep::Obj => objc_retain(object),
            Keep::Raw { retain: 0, .. } => object,
            Keep::Raw { retain, .. } => std::mem::transmute::<
                usize,
                extern "C" fn(usize, usize) -> usize,
            >(retain)(0, object),
        }
    }

    pub unsafe fn drop(&self, object: usize) {
        match *self {
            Keep::Obj => objc_release(object),
            Keep::Raw { release: 0, .. } => {}
            Keep::Raw { release, .. } => {
                std::mem::transmute::<usize, extern "C" fn(usize, usize)>(release)(0, object)
            }
        }
    }

    pub unsafe fn same(&self, a: usize, b: usize) -> bool {
        a == b
            || match *self {
                Keep::Obj => equal(a, b),
                Keep::Raw { equal: 0, .. } => false,
                Keep::Raw { equal, .. } => {
                    std::mem::transmute::<usize, extern "C" fn(usize, usize) -> i8>(equal)(a, b)
                        != 0
                }
            }
    }

    pub unsafe fn hash(&self, v: usize) -> usize {
        match *self {
            Keep::Obj => super::hash(v),
            Keep::Raw { hash: 0, .. } => v,
            Keep::Raw { hash, .. } => {
                std::mem::transmute::<usize, extern "C" fn(usize) -> usize>(hash)(v)
            }
        }
    }
}

pub unsafe extern "C" fn cf_retain(_a: Id, v: Id) -> Id {
    objc_retain(v)
}

pub unsafe extern "C" fn cf_release(_a: Id, v: Id) {
    objc_release(v)
}

unsafe extern "C" fn cf_copy(_a: Id, v: Id) -> Id {
    copy(v)
}

pub struct Arr {
    items: UnsafeCell<Vec<Id>>,
    changes: Cell<usize>,
    keep: Cell<Keep>,
}

impl Default for Arr {
    fn default() -> Self {
        Arr {
            items: Default::default(),
            changes: Cell::new(0),
            keep: Cell::new(Keep::Obj),
        }
    }
}

impl Drop for Arr {
    fn drop(&mut self) {
        let keep = self.keep.get();
        for o in std::mem::take(self.items.get_mut()) {
            unsafe {
                keep.drop(o);
            }
        }
    }
}

unsafe fn inside(a: Id) -> Option<&'static mut Vec<Id>> {
    match try_ivars::<Arr>(a) {
        Some(v) => Some(&mut *v.items.get()),
        None => laid_down(a)
            .and_then(|a| try_ivars::<Arr>(a))
            .map(|v| &mut *v.items.get()),
    }
}

pub(super) unsafe fn laid_down(object: Id) -> Option<Id> {
    static KNOWN: RwLock<Option<HashMap<Id, Id>>> = RwLock::new(None);
    let c = isa(object);
    let list = c == cls!("NSConstantArray");
    if object == 0 || !list && c != cls!("NSConstantDictionary") {
        return None;
    }
    if let Some(r) = KNOWN.read().unwrap().as_ref().and_then(|k| k.get(&object)) {
        return Some(*r);
    }
    let all = |p: usize, n: usize| -> Vec<Id> {
        let p: usize = read_at(p);
        (0..n).map(|i| read_at(p + i * 8)).collect()
    };
    let r = if list {
        array(&all(object + 16, read_at(object + 8)))
    } else {
        let n = read_at(object + 16);
        dict(
            &all(object + 24, n)
                .into_iter()
                .zip(all(object + 32, n))
                .collect::<Vec<_>>(),
        )
    };
    Some(
        *KNOWN
            .write()
            .unwrap()
            .get_or_insert_default()
            .entry(object)
            .or_insert(objc_retain(r)),
    )
}

pub unsafe fn items(object: Id) -> Vec<Id> {
    if object == 0 {
        return vec![];
    }
    if let Some(v) = inside(object) {
        return v.clone();
    }
    if let Some(v) = members(object) {
        return v;
    }
    if is!(object, "NSArray") {
        return (0..msg!(object, "count", () -> usize))
            .map(|i| msg!(object, "objectAtIndex:", (usize) -> Id, i))
            .collect();
    }
    let e = if responds(object, "objectEnumerator") {
        msg!(object, "objectEnumerator", () -> Id)
    } else {
        object
    };
    let mut list = vec![];
    loop {
        let o = msg!(e, "nextObject", () -> Id);
        if o == 0 {
            return list;
        }
        list.push(o);
    }
}

pub unsafe fn owned_array(list: Vec<Id>) -> Id {
    let o = create(cls!("__NSArrayI"));
    *ivars::<Arr>(o).items.get() = list;
    auto(o)
}

pub fn array(list: &[Id]) -> Id {
    unsafe {
        for o in list {
            objc_retain(*o);
        }
        owned_array(list.to_vec())
    }
}

pub fn mutable_array(list: &[Id]) -> Id {
    unsafe {
        for o in list {
            objc_retain(*o);
        }
        let o = create(cls!("__NSArrayM"));
        *ivars::<Arr>(o).items.get() = list.to_vec();
        auto(o)
    }
}

unsafe fn count(object: Id) -> usize {
    match inside(object) {
        Some(v) => v.len(),
        None => msg!(object, "count", () -> usize),
    }
}

unsafe fn bounds(i: usize, count: usize, what: &str) {
    if i >= count {
        raise(
            "NSRangeException",
            &if count == 0 {
                format!("*** {what}: index {i} beyond bounds for empty array")
            } else {
                format!("*** {what}: index {i} beyond bounds [0 .. {}]", count - 1)
            },
        );
    }
}

unsafe fn span(range: Range, count: usize, what: &str) {
    if range.at > count || range.length > count - range.at {
        raise(
            "NSRangeException",
            &format!(
                "*** {what}: range {{{}, {}}} extends beyond bounds [0 .. {}]",
                range.at,
                range.length,
                count as isize - 1
            ),
        );
    }
}

unsafe fn no_nil(object: Id, what: &str) {
    if object == 0 {
        raise(
            "NSInvalidArgumentException",
            &format!("*** {what}: object cannot be nil"),
        );
    }
}

unsafe fn change(me: Id) -> (&'static mut Vec<Id>, Keep) {
    let a = ivars::<Arr>(me);
    a.changes.set(a.changes.get() + 1);
    (&mut *a.items.get(), a.keep.get())
}

unsafe fn position(me: Id, object: Id) -> usize {
    if object == 0 {
        return NOT_FOUND;
    }
    items(me)
        .into_iter()
        .position(|x| equal(object, x))
        .unwrap_or(NOT_FOUND)
}

unsafe fn fill(me: Id, list: &[Id]) -> Id {
    for (i, o) in list.iter().enumerate() {
        if *o == 0 {
            raise(
                "NSInvalidArgumentException",
                &format!(
                    "*** -[__NSPlaceholderArray initWithObjects:count:]: attempt to insert nil \
                     object from objects[{i}]"
                ),
            );
        }
        objc_retain(*o);
    }
    if let Some(a) = inside(me) {
        *a = list.to_vec();
    }
    me
}

unsafe fn fresh(c: Class, v: &[Id]) -> Id {
    auto(fill(msg!(c, "alloc", () -> Id), v))
}

pub fn merge_sort<T: Copy>(list: &mut [T], f: &mut dyn FnMut(T, T) -> isize) {
    let count = list.len();
    for s in (0..count).step_by(8) {
        for i in s + 1..(s + 8).min(count) {
            let x = list[i];
            let mut j = i;
            while j > s && f(list[j - 1], x) > 0 {
                list[j] = list[j - 1];
                j -= 1;
            }
            list[j] = x;
        }
    }
    let mut w = 8;
    let mut t = list.to_vec();
    while w < count {
        for start in (0..count).step_by(w * 2) {
            let (m, end) = ((start + w).min(count), (start + w * 2).min(count));
            let (mut a, mut b) = (start, m);
            for x in &mut t[start..end] {
                *x = if a < m && (b >= end || f(list[a], list[b]) <= 0) {
                    a += 1;
                    list[a - 1]
                } else {
                    b += 1;
                    list[b - 1]
                };
            }
        }
        list.copy_from_slice(&t);
        w *= 2;
    }
}

unsafe fn by_selector(selector: Sel) -> impl FnMut(Id, Id) -> isize {
    move |a, b| {
        std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel, Id) -> isize>(
            objc_msgSend as *const (),
        )(a, selector, b)
    }
}

unsafe fn by_block(b: Id) -> impl FnMut(Id, Id) -> isize {
    move |x, y| crate::call_block!(b, (Id, Id) -> isize, x, y)
}

unsafe fn by_function(f: usize, c: usize) -> impl FnMut(Id, Id) -> isize {
    move |x, y| {
        std::mem::transmute::<usize, unsafe extern "C" fn(Id, Id, usize) -> isize>(f)(x, y, c)
    }
}

unsafe fn by_descriptors(d: Id) -> impl FnMut(Id, Id) -> isize {
    let d = items(d);
    move |x, y| {
        d.iter()
            .map(|d| msg!(*d, "compareObject:toObject:", (Id, Id) -> isize, x, y))
            .find(|r| *r != 0)
            .unwrap_or(0)
    }
}

unsafe fn sorted(me: Id, mut f: impl FnMut(Id, Id) -> isize) -> Id {
    let mut v = items(me);
    merge_sort(&mut v, &mut f);
    array(&v)
}

unsafe fn sort_in(me: Id, mut f: impl FnMut(Id, Id) -> isize) {
    let mut v = items(me);
    merge_sort(&mut v, &mut f);
    *change(me).0 = v;
}

pub unsafe fn each(
    list: &[Id],
    o: usize,
    mut f: impl FnMut(Id, usize, *mut u8) -> bool,
) -> Vec<usize> {
    let mut hits = vec![];
    let mut stop = 0u8;
    let count = list.len();
    for k in 0..count {
        let i = if o & 2 != 0 { count - 1 - k } else { k };
        if f(list[i], i, &mut stop) {
            hits.push(i);
        }
        if stop != 0 {
            break;
        }
    }
    hits.sort();
    hits
}

pub unsafe fn passing(list: &[Id], o: usize, b: Id, first: bool) -> Vec<usize> {
    each(list, o, |x, i, s| {
        let r = crate::call_block!(b, (Id, usize, *mut u8) -> i8, x, i, s) != 0;
        if r && first {
            *s = 1;
        }
        r
    })
}

pub unsafe fn quoted(chars: &Chars) -> String {
    let plain = !chars.is_empty()
        && chars
            .units()
            .all(|c| c < 128 && (c as u8).is_ascii_alphanumeric());
    if plain {
        return chars.str().into();
    }
    let mut out = String::from("\"");
    for unit in chars.units() {
        match unit {
            34 => out.push_str("\\\""),
            92 => out.push_str("\\\\"),
            10 => out.push_str("\\n"),
            9 => out.push_str("\\t"),
            13 => out.push_str("\\r"),
            32..=126 => out.push(unit as u8 as char),
            c if c < 128 => out.push_str(&format!("\\{c:03o}")),
            c => out.push_str(&format!("\\U{c:04x}")),
        }
    }
    out.push('"');
    out
}

pub unsafe fn show_in(object: Id, level: usize) -> String {
    let i = "    ".repeat(level);
    if is!(object, "NSArray") {
        let list: Vec<String> = items(object)
            .into_iter()
            .map(|x| format!("{i}    {}", show_in(x, level + 1)))
            .collect();
        return if list.is_empty() {
            format!("{i}(\n{i})")
        } else {
            format!("{i}(\n{}\n{i})", list.join(",\n"))
        };
    }
    if is!(object, "NSDictionary") {
        let mut list: Vec<(String, String)> = pairs(object)
            .into_iter()
            .map(|(k, x)| (show_in(k, 0), show_in(x, level + 1)))
            .collect();
        list.sort();
        return format!(
            "{i}{{\n{}{i}}}",
            list.into_iter()
                .map(|(k, x)| format!("{i}    {k} = {x};\n"))
                .collect::<String>()
        );
    }
    quoted(&chars(if is!(object, "NSString") {
        object
    } else {
        msg!(object, "description", () -> Id)
    }))
}

crate::classes! {
    class NSArray: NSObject [()] {
        + "allocWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            create(if me == cls!("NSArray") {
                cls!("__NSArrayI")
            } else if me == cls!("NSMutableArray") {
                cls!("__NSArrayM")
            } else {
                me
            })
        }

        + "array" "@@:"
        fn(me: Id, s: Sel) -> Id {
            if me == cls!("NSArray") {
                empty()
            } else {
                fresh(me, &[])
            }
        }

        + "arrayWithObject:" "@@:@"
        fn(me: Id, s: Sel, o: Id) -> Id {
            fresh(me, &[o])
        }

        + "arrayWithObjects:count:" "@@:r^@Q"
        fn(me: Id, s: Sel, p: *const Id, n: usize) -> Id {
            fresh(
                me,
                if n == 0 {
                    &[]
                } else {
                    std::slice::from_raw_parts(p, n)
                },
            )
        }

        + "arrayWithArray:" "@@:@"
        fn(me: Id, s: Sel, a: Id) -> Id {
            fresh(me, &items(a))
        }

        + "arrayWithContentsOfFile:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            auto(msg!(
                msg!(me, "alloc", () -> Id),
                "initWithContentsOfFile:",
                (Id) -> Id,
                p
            ))
        }

        + "arrayWithContentsOfURL:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            auto(msg!(
                msg!(me, "alloc", () -> Id),
                "initWithContentsOfFile:",
                (Id) -> Id,
                msg!(p, "path", () -> Id)
            ))
        }

        + "supportsSecureCoding" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        - "initWithObjects:count:" "@@:r^@Q"
        fn(me: Id, s: Sel, p: *const Id, n: usize) -> Id {
            fill(
                me,
                if n == 0 {
                    &[]
                } else {
                    std::slice::from_raw_parts(p, n)
                },
            )
        }

        - "initWithArray:" "@@:@"
        fn(me: Id, s: Sel, a: Id) -> Id {
            fill(me, &items(a))
        }

        - "initWithArray:copyItems:" "@@:@c"
        fn(me: Id, s: Sel, a: Id, c: i8) -> Id {
            if c == 0 {
                return fill(me, &items(a));
            }
            let v = Held(items(a).into_iter().map(|o| copy(o)).collect());
            fill(me, &v.0)
        }

        - "initWithContentsOfFile:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            let o = plist_file(p);
            if !is!(o, "NSArray") {
                objc_release(me);
                return 0;
            }
            fill(me, &items(o))
        }

        - "count" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            inside(me).map_or(0, |v| v.len())
        }

        - "objectAtIndex:" "@@:Q"
        fn(me: Id, s: Sel, i: usize) -> Id {
            let Some(v) = inside(me) else { return 0 };
            bounds(i, v.len(), "-[__NSArray objectAtIndex:]");
            v[i]
        }

        - "objectAtIndexedSubscript:" "@@:Q"
        fn(me: Id, s: Sel, i: usize) -> Id {
            match inside(me) {
                Some(list) => {
                    bounds(i, list.len(), "-[__NSArray objectAtIndexedSubscript:]");
                    list[i]
                }
                None => msg!(me, "objectAtIndex:", (usize) -> Id, i),
            }
        }

        - "firstObject" "@@:"
        fn(me: Id, s: Sel) -> Id {
            match inside(me) {
                Some(v) => v.first().copied().unwrap_or(0),
                None => {
                    if count(me) > 0 {
                        msg!(me, "objectAtIndex:", (usize) -> Id, 0)
                    } else {
                        0
                    }
                }
            }
        }

        - "lastObject" "@@:"
        fn(me: Id, s: Sel) -> Id {
            match inside(me) {
                Some(v) => v.last().copied().unwrap_or(0),
                None => {
                    let n = count(me);
                    if n > 0 {
                        msg!(me, "objectAtIndex:", (usize) -> Id, n - 1)
                    } else {
                        0
                    }
                }
            }
        }

        - "containsObject:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            position(me, o) != NOT_FOUND
        }

        - "indexOfObject:" "Q@:@"
        fn(me: Id, s: Sel, o: Id) -> usize {
            position(me, o)
        }

        - "indexOfObject:inRange:" "Q@:@{_NSRange=QQ}"
        fn(me: Id, s: Sel, object: Id, r: Range) -> usize {
            let list = items(me);
            span(r, list.len(), "-[NSArray indexOfObject:inRange:]");
            (r.at..r.at + r.length)
                .find(|i| equal(object, list[*i]))
                .unwrap_or(NOT_FOUND)
        }

        - "indexOfObjectIdenticalTo:" "Q@:@"
        fn(me: Id, s: Sel, o: Id) -> usize {
            items(me).iter().position(|x| *x == o).unwrap_or(NOT_FOUND)
        }

        - "indexOfObjectPassingTest:" "Q@:@?"
        fn(me: Id, s: Sel, b: Id) -> usize {
            passing(&items(me), 0, b, true)
                .first()
                .copied()
                .unwrap_or(NOT_FOUND)
        }

        - "indexOfObjectWithOptions:passingTest:" "Q@:Q@?"
        fn(me: Id, s: Sel, o: usize, b: Id) -> usize {
            passing(&items(me), o, b, true)
                .first()
                .copied()
                .unwrap_or(NOT_FOUND)
        }

        - "indexesOfObjectsPassingTest:" "@@:@?"
        fn(me: Id, s: Sel, b: Id) -> Id {
            index_set(&passing(&items(me), 0, b, false))
        }

        - "indexesOfObjectsWithOptions:passingTest:" "@@:Q@?"
        fn(me: Id, s: Sel, o: usize, b: Id) -> Id {
            index_set(&passing(&items(me), o, b, false))
        }

        - "indexOfObject:inSortedRange:options:usingComparator:" "Q@:@{_NSRange=QQ}Q@?"
        fn(me: Id, s: Sel, object: Id, r: Range, k: usize, b: Id) -> usize {
            let list = items(me);
            span(
                r,
                list.len(),
                "-[NSArray indexOfObject:inSortedRange:options:usingComparator:]",
            );
            let v = &list[r.at..r.at + r.length];
            let mut f = by_block(b);
            let a = v.partition_point(|x| f(*x, object) < 0);
            let e = v.partition_point(|x| f(*x, object) <= 0);
            r.at + if k & 1024 != 0 {
                if k & 512 != 0 {
                    e
                } else {
                    a
                }
            } else if a == e {
                return NOT_FOUND;
            } else if k & 512 != 0 {
                e - 1
            } else {
                a
            }
        }

        - "arrayByAddingObject:" "@@:@"
        fn(me: Id, s: Sel, o: Id) -> Id {
            no_nil(o, "-[NSArray arrayByAddingObject:]");
            let mut v = items(me);
            v.push(o);
            array(&v)
        }

        - "arrayByAddingObjectsFromArray:" "@@:@"
        fn(me: Id, s: Sel, a: Id) -> Id {
            let mut v = items(me);
            v.extend(items(a));
            array(&v)
        }

        - "componentsJoinedByString:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            let mut b = Body::default();
            let by = chars(t);
            for (i, o) in items(me).into_iter().enumerate() {
                if i > 0 {
                    b.push(&by);
                }
                b.push(&chars(o));
            }
            body(b)
        }

        - "subarrayWithRange:" "@@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) -> Id {
            let v = items(me);
            span(r, v.len(), "-[NSArray subarrayWithRange:]");
            array(&v[r.at..r.at + r.length])
        }

        - "objectsAtIndexes:" "@@:@"
        fn(me: Id, s: Sel, x: Id) -> Id {
            let list = items(me);
            array(
                &indexes(x)
                    .into_iter()
                    .map(|i| {
                        bounds(i, list.len(), "-[NSArray objectsAtIndexes:]");
                        list[i]
                    })
                    .collect::<Vec<_>>(),
            )
        }

        - "getObjects:" "v@:^@"
        fn(me: Id, s: Sel, p: *mut Id) {
            for (i, o) in items(me).into_iter().enumerate() {
                *p.add(i) = o;
            }
        }

        - "getObjects:range:" "v@:^@{_NSRange=QQ}"
        fn(me: Id, s: Sel, p: *mut Id, r: Range) {
            let list = items(me);
            span(r, list.len(), "-[NSArray getObjects:range:]");
            for i in 0..r.length {
                *p.add(i) = list[r.at + i];
            }
        }

        - "objectEnumerator" "@@:"
        fn(me: Id, s: Sel) -> Id {
            enumerator(items(me))
        }

        - "reverseObjectEnumerator" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let mut v = items(me);
            v.reverse();
            enumerator(v)
        }

        - "countByEnumeratingWithState:objects:count:" "Q@:^{?=Q^@^Q[5Q]}^@Q"
        fn(me: Id, s: Sel, st: *mut usize, b: *mut Id, n: usize) -> usize {
            let Some(array) = try_ivars::<Arr>(me) else {
                let at = *st;
                let c = count(me);
                *st.add(2) = st.add(3) as usize;
                let k = n.min(c - at.min(c));
                for i in 0..k {
                    *b.add(i) = msg!(me, "objectAtIndex:", (usize) -> Id, at + i);
                }
                *st = at + k;
                *st.add(1) = b as usize;
                return k;
            };
            if *st != 0 {
                return 0;
            }
            let list = &*array.items.get();
            *st = 1;
            *st.add(1) = list.as_ptr() as usize;
            *st.add(2) = array.changes.as_ptr() as usize;
            list.len()
        }

        - "sortedArrayUsingSelector:" "@@::"
        fn(me: Id, s: Sel, q: Sel) -> Id {
            sorted(me, by_selector(q))
        }

        - "sortedArrayUsingComparator:" "@@:@?"
        fn(me: Id, s: Sel, b: Id) -> Id {
            sorted(me, by_block(b))
        }

        - "sortedArrayWithOptions:usingComparator:" "@@:Q@?"
        fn(me: Id, s: Sel, o: usize, b: Id) -> Id {
            sorted(me, by_block(b))
        }

        - "sortedArrayUsingFunction:context:" "@@:^?^v"
        fn(me: Id, s: Sel, f: usize, c: usize) -> Id {
            sorted(me, by_function(f, c))
        }

        - "sortedArrayUsingDescriptors:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            sorted(me, by_descriptors(d))
        }

        - "enumerateObjectsUsingBlock:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            each(&items(me), 0, |x, i, s| {
                crate::call_block!(b, (Id, usize, *mut u8) -> (), x, i, s);
                false
            });
        }

        - "enumerateObjectsWithOptions:usingBlock:" "v@:Q@?"
        fn(me: Id, s: Sel, o: usize, b: Id) {
            each(&items(me), o, |x, i, s| {
                crate::call_block!(b, (Id, usize, *mut u8) -> (), x, i, s);
                false
            });
        }

        - "enumerateObjectsAtIndexes:options:usingBlock:" "v@:@Q@?"
        fn(me: Id, s: Sel, x: Id, o: usize, b: Id) {
            let list = items(me);
            let l = indexes(x);
            each(&l, o, |i, _, s| {
                bounds(
                    i,
                    list.len(),
                    "-[NSArray enumerateObjectsAtIndexes:options:usingBlock:]",
                );
                crate::call_block!(b, (Id, usize, *mut u8) -> (), list[i], i, s);
                false
            });
        }

        - "makeObjectsPerformSelector:" "v@::"
        fn(me: Id, s: Sel, q: Sel) {
            for o in items(me) {
                msg!(o, "performSelector:", (Sel) -> Id, q);
            }
        }

        - "makeObjectsPerformSelector:withObject:" "v@::@"
        fn(me: Id, s: Sel, q: Sel, a: Id) {
            for o in items(me) {
                msg!(o, "performSelector:withObject:", (Sel, Id) -> Id, q, a);
            }
        }

        - "filteredArrayUsingPredicate:" "@@:@"
        fn(me: Id, s: Sel, object: Id) -> Id {
            array(
                &items(me)
                    .into_iter()
                    .filter(|o| msg!(object, "evaluateWithObject:", (Id) -> i8, *o) != 0)
                    .collect::<Vec<_>>(),
            )
        }

        - "firstObjectCommonWithArray:" "@@:@"
        fn(me: Id, s: Sel, a: Id) -> Id {
            items(me)
                .into_iter()
                .find(|o| position(a, *o) != NOT_FOUND)
                .unwrap_or(0)
        }

        - "isEqualToArray:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            same_array(me, o)
        }

        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            me == o || is!(o, "NSArray") && same_array(me, o)
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            count(me)
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            if let Some(array) = try_ivars::<Arr>(me) {
                if let Keep::Raw { .. } = array.keep.get() {
                    return string(&format!(
                        "<CFArray {me:#x}>{{count = {}}}",
                        (*array.items.get()).len()
                    ));
                }
            }
            string(&show_in(me, 0))
        }

        - "descriptionWithLocale:" "@@:@"
        fn(me: Id, s: Sel, l: Id) -> Id {
            msg!(me, "description", () -> Id)
        }

        - "descriptionWithLocale:indent:" "@@:@Q"
        fn(me: Id, s: Sel, l: Id, n: usize) -> Id {
            string(&show_in(me, n))
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            if isa(me) == cls!("__NSArrayI") {
                objc_retain(me)
            } else {
                objc_retain(array(&items(me)))
            }
        }

        - "mutableCopyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            objc_retain(mutable_array(&items(me)))
        }

        - "classForCoder" "#@:"
        fn(me: Id, s: Sel) -> Class {
            if is!(me, "NSMutableArray") {
                cls!("NSMutableArray")
            } else {
                cls!("NSArray")
            }
        }

        - "writeToFile:atomically:" "c@:@c"
        fn(me: Id, s: Sel, p: Id, a: i8) -> bool {
            plist_write(me, p, a != 0)
        }

        - "writeToURL:atomically:" "c@:@c"
        fn(me: Id, s: Sel, p: Id, a: i8) -> bool {
            plist_write(me, msg!(p, "path", () -> Id), a != 0)
        }

        - "valueForKey:" "@@:@"
        fn(me: Id, s: Sel, key: Id) -> Id {
            if text(key) == "@count" {
                return integer(count(me) as i64);
            }
            array(
                &items(me)
                    .into_iter()
                    .map(|object| {
                        let v = msg!(object, "valueForKey:", (Id) -> Id, key);
                        if v == 0 {
                            null()
                        } else {
                            v
                        }
                    })
                    .collect::<Vec<_>>(),
            )
        }

        - "setValue:forKey:" "v@:@@"
        fn(me: Id, s: Sel, v: Id, k: Id) {
            for o in items(me) {
                msg!(o, "setValue:forKey:", (Id, Id) -> (), v, k);
            }
        }

        - "encodeWithCoder:" "v@:@"
        fn(me: Id, s: Sel, c: Id) {
            msg!(c, "encodeArray:", (Id) -> (), me);
        }

        - "initWithCoder:" "@@:@"
        fn(me: Id, s: Sel, c: Id) -> Id {
            fill(me, &items(msg!(c, "decodeArray", () -> Id)))
        }
    }

    class NSConstantArray: NSArray [()] {
        - "retain" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        - "release" "v@:"
        fn(me: Id, s: Sel) {}

        - "autorelease" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            me
        }
    }

    class NSMutableArray: NSArray [()] {
        + "arrayWithCapacity:" "@@:Q"
        fn(me: Id, s: Sel, n: usize) -> Id {
            let o = fresh(me, &[]);
            if let Some(v) = inside(o) {
                v.reserve(n.min(1 << 20));
            }
            o
        }

        - "initWithCapacity:" "@@:Q"
        fn(me: Id, s: Sel, n: usize) -> Id {
            if let Some(v) = inside(me) {
                v.reserve(n.min(1 << 20));
            }
            me
        }

        - "addObject:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            no_nil(o, "-[__NSArrayM addObject:]");
            let (v, k) = change(me);
            v.push(k.take(o));
        }

        - "insertObject:atIndex:" "v@:@Q"
        fn(me: Id, s: Sel, o: Id, i: usize) {
            no_nil(o, "-[__NSArrayM insertObject:atIndex:]");
            let (list, keep) = change(me);
            if i > list.len() {
                raise(
                    "NSRangeException",
                    &format!(
                        "*** -[__NSArrayM insertObject:atIndex:]: index {i} beyond bounds [0 .. \
                         {}]",
                        list.len() as isize - 1
                    ),
                );
            }
            list.insert(i, keep.take(o));
        }

        - "removeLastObject" "v@:"
        fn(me: Id, s: Sel) {
            let (list, keep) = change(me);
            if let Some(o) = list.pop() {
                keep.drop(o);
            }
        }

        - "removeObjectAtIndex:" "v@:Q"
        fn(me: Id, s: Sel, i: usize) {
            let (list, keep) = change(me);
            bounds(i, list.len(), "-[__NSArrayM removeObjectAtIndex:]");
            let o = list.remove(i);
            keep.drop(o);
        }

        - "replaceObjectAtIndex:withObject:" "v@:Q@"
        fn(me: Id, s: Sel, i: usize, o: Id) {
            no_nil(o, "-[__NSArrayM replaceObjectAtIndex:withObject:]");
            let (list, keep) = change(me);
            bounds(i, list.len(), "-[__NSArrayM replaceObjectAtIndex:withObject:]");
            let old = std::mem::replace(&mut list[i], keep.take(o));
            keep.drop(old);
        }

        - "setObject:atIndexedSubscript:" "v@:@Q"
        fn(me: Id, s: Sel, o: Id, i: usize) {
            no_nil(o, "-[__NSArrayM setObject:atIndexedSubscript:]");
            if i == count(me) {
                msg!(me, "addObject:", (Id) -> (), o);
            } else {
                msg!(
                    me,
                    "replaceObjectAtIndex:withObject:",
                    (usize, Id) -> (),
                    i,
                    o
                );
            }
        }

        - "addObjectsFromArray:" "v@:@"
        fn(me: Id, s: Sel, a: Id) {
            let n = items(a);
            let (v, k) = change(me);
            v.extend(n.into_iter().map(|o| k.take(o)));
        }

        - "addObjects:count:" "v@:r^@Q"
        fn(me: Id, s: Sel, p: *const Id, n: usize) {
            for i in 0..n {
                msg!(me, "addObject:", (Id) -> (), *p.add(i));
            }
        }

        - "removeAllObjects" "v@:"
        fn(me: Id, s: Sel) {
            let (list, keep) = change(me);
            for o in std::mem::take(list) {
                keep.drop(o);
            }
        }

        - "removeObject:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            let hit = items(me).into_iter().map(|x| equal(o, x)).collect();
            drop_marked(me, hit);
        }

        - "removeObject:inRange:" "v@:@{_NSRange=QQ}"
        fn(me: Id, s: Sel, object: Id, r: Range) {
            let list = items(me);
            span(r, list.len(), "-[NSMutableArray removeObject:inRange:]");
            let hit = list
                .into_iter()
                .enumerate()
                .map(|(i, x)| i >= r.at && i < r.at + r.length && equal(object, x))
                .collect();
            drop_marked(me, hit);
        }

        - "removeObjectIdenticalTo:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            let hit = items(me).into_iter().map(|x| x == o).collect();
            drop_marked(me, hit);
        }

        - "removeObjectsInArray:" "v@:@"
        fn(me: Id, s: Sel, a: Id) {
            let object = msg!(cls!("NSSet"), "setWithArray:", (Id) -> Id, a);
            let hit = items(me)
                .into_iter()
                .map(|x| msg!(object, "containsObject:", (Id) -> bool, x))
                .collect();
            drop_marked(me, hit);
        }

        - "removeObjectsInRange:" "v@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) {
            let (list, keep) = change(me);
            span(r, list.len(), "-[NSMutableArray removeObjectsInRange:]");
            let old: Vec<Id> = list.drain(r.at..r.at + r.length).collect();
            for o in old {
                keep.drop(o);
            }
        }

        - "removeObjectsAtIndexes:" "v@:@"
        fn(me: Id, s: Sel, x: Id) {
            let n = count(me);
            let mut hit = vec![false; n];
            for i in indexes(x) {
                bounds(i, n, "-[NSMutableArray removeObjectsAtIndexes:]");
                hit[i] = true;
            }
            drop_marked(me, hit);
        }

        - "insertObjects:atIndexes:" "v@:@@"
        fn(me: Id, s: Sel, a: Id, x: Id) {
            for (o, i) in items(a).into_iter().zip(indexes(x)) {
                msg!(me, "insertObject:atIndex:", (Id, usize) -> (), o, i);
            }
        }

        - "replaceObjectsAtIndexes:withObjects:" "v@:@@"
        fn(me: Id, s: Sel, x: Id, a: Id) {
            for (o, i) in items(a).into_iter().zip(indexes(x)) {
                msg!(
                    me,
                    "replaceObjectAtIndex:withObject:",
                    (usize, Id) -> (),
                    i,
                    o
                );
            }
        }

        - "replaceObjectsInRange:withObjectsFromArray:" "v@:{_NSRange=QQ}@"
        fn(me: Id, s: Sel, r: Range, a: Id) {
            let (list, keep) = change(me);
            span(
                r,
                list.len(),
                "-[NSMutableArray replaceObjectsInRange:withObjectsFromArray:]",
            );
            let n: Vec<Id> = items(a).into_iter().map(|o| keep.take(o)).collect();
            let old: Vec<Id> = list.splice(r.at..r.at + r.length, n).collect();
            for o in old {
                keep.drop(o);
            }
        }

        - "exchangeObjectAtIndex:withObjectAtIndex:" "v@:QQ"
        fn(me: Id, s: Sel, a: usize, b: usize) {
            let (list, _) = change(me);
            bounds(
                a.max(b),
                list.len(),
                "-[__NSArrayM exchangeObjectAtIndex:withObjectAtIndex:]",
            );
            list.swap(a, b);
        }

        - "setArray:" "v@:@"
        fn(me: Id, s: Sel, a: Id) {
            let (list, keep) = change(me);
            let n = items(a).into_iter().map(|o| keep.take(o)).collect();
            for o in std::mem::replace(list, n) {
                keep.drop(o);
            }
        }

        - "sortUsingSelector:" "v@::"
        fn(me: Id, s: Sel, q: Sel) {
            sort_in(me, by_selector(q));
        }

        - "sortUsingComparator:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            sort_in(me, by_block(b));
        }

        - "sortWithOptions:usingComparator:" "v@:Q@?"
        fn(me: Id, s: Sel, o: usize, b: Id) {
            sort_in(me, by_block(b));
        }

        - "sortUsingFunction:context:" "v@:^?^v"
        fn(me: Id, s: Sel, f: usize, c: usize) {
            sort_in(me, by_function(f, c));
        }

        - "sortUsingDescriptors:" "v@:@"
        fn(me: Id, s: Sel, d: Id) {
            sort_in(me, by_descriptors(d));
        }

        - "filterUsingPredicate:" "v@:@"
        fn(me: Id, s: Sel, object: Id) {
            let hit = items(me)
                .into_iter()
                .map(|o| msg!(object, "evaluateWithObject:", (Id) -> i8, o) == 0)
                .collect();
            drop_marked(me, hit);
        }
    }

    class __NSArrayI: NSArray [Arr] {}

    class __NSArrayM: NSMutableArray [Arr] {}

    class NSEnumerator: NSObject [()] {
        - "allObjects" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let mut list = vec![];
            loop {
                let o = msg!(me, "nextObject", () -> Id);
                if o == 0 {
                    break;
                }
                list.push(o);
            }
            array(&list)
        }

        - "countByEnumeratingWithState:objects:count:" "Q@:^{?=Q^@^Q[5Q]}^@Q"
        fn(me: Id, s: Sel, st: *mut usize, b: *mut Id, n: usize) -> usize {
            *st = 1;
            *st.add(2) = st.add(3) as usize;
            let mut k = 0;
            while k < n {
                let o = msg!(me, "nextObject", () -> Id);
                if o == 0 {
                    break;
                }
                *b.add(k) = o;
                k += 1;
            }
            *st.add(1) = b as usize;
            k
        }
    }

    class __NSListEnumerator: NSEnumerator [ListVars] {
        - "nextObject" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let vars = ivars::<ListVars>(me);
            let i = vars.at.get();
            let list = &(*vars.list.get()).0;
            if i >= list.len() {
                return 0;
            }
            vars.at.set(i + 1);
            list[i]
        }
    }
}

#[derive(Default)]
pub struct Held(pub Vec<Id>);

impl Drop for Held {
    fn drop(&mut self) {
        for o in &self.0 {
            unsafe {
                objc_release(*o);
            }
        }
    }
}

#[derive(Default)]
struct ListVars {
    list: UnsafeCell<Held>,
    at: Cell<usize>,
}

pub unsafe fn enumerator(list: Vec<Id>) -> Id {
    for o in &list {
        objc_retain(*o);
    }
    let e = create(cls!("__NSListEnumerator"));
    (*ivars::<ListVars>(e).list.get()).0 = list;
    auto(e)
}

unsafe fn same_array(a: Id, b: Id) -> bool {
    if a == b {
        return true;
    }
    if b == 0 || count(a) != count(b) {
        return false;
    }
    let keep = try_ivars::<Arr>(a).map_or(Keep::Obj, |a| a.keep.get());
    items(a)
        .into_iter()
        .zip(items(b))
        .all(|(x, y)| keep.same(x, y))
}

unsafe fn drop_marked(me: Id, hit: Vec<bool>) {
    if !hit.contains(&true) {
        return;
    }
    let (list, keep) = change(me);
    let mut out = vec![];
    let mut i = 0;
    list.retain(|o| {
        let h = hit.get(i).copied().unwrap_or(false);
        i += 1;
        if h {
            out.push(*o);
        }
        !h
    });
    for o in out {
        keep.drop(o);
    }
}

pub fn empty() -> Id {
    static E: OnceLock<Id> = OnceLock::new();
    *E.get_or_init(|| unsafe { create(class("__NSArrayI")) })
}

crate::variadic! { register_more,
    NSArray {
        + "arrayWithObjects:" "@@:@"
        fn(me: Id, s: Sel, o: Id; va) -> Id {
            fresh(me, &va.objects(o))
        }

        - "initWithObjects:" "@@:@"
        fn(me: Id, s: Sel, o: Id; va) -> Id {
            fill(me, &va.objects(o))
        }
    }
}

unsafe fn make_cf(class: Class, list: &[usize], keep: Keep) -> Id {
    let o = create(class);
    let array = ivars::<Arr>(o);
    array.keep.set(keep);
    *array.items.get() = list.iter().map(|x| keep.take(*x)).collect();
    o
}

crate::apis_c! {
    fn CFArrayCreate(a: Id, p: *const usize, n: isize, cb: usize) -> Id {
        make_cf(
            cls!("__NSArrayI"),
            if n <= 0 {
                &[]
            } else {
                std::slice::from_raw_parts(p, n as usize)
            },
            Keep::read(cb, false),
        )
    }

    fn CFArrayCreateMutable(a: Id, max: isize, cb: usize) -> Id {
        make_cf(cls!("__NSArrayM"), &[], Keep::read(cb, false))
    }

    fn CFArrayCreateCopy(a: Id, o: Id) -> Id {
        if isa(o) == cls!("__NSArrayI") {
            return objc_retain(o);
        }
        make_cf(
            cls!("__NSArrayI"),
            &items(o),
            try_ivars::<Arr>(o).map_or(Keep::Obj, |a| a.keep.get()),
        )
    }

    fn CFArrayCreateMutableCopy(a: Id, max: isize, o: Id) -> Id {
        make_cf(
            cls!("__NSArrayM"),
            &items(o),
            try_ivars::<Arr>(o).map_or(Keep::Obj, |a| a.keep.get()),
        )
    }

    fn CFArrayGetCount(o: Id) -> isize {
        if o == 0 {
            0
        } else {
            count(o) as isize
        }
    }

    fn CFArrayGetValueAtIndex(o: Id, i: isize) -> usize {
        msg!(o, "objectAtIndex:", (usize) -> Id, i as usize)
    }

    fn CFArrayGetValues(o: Id, r: Range, p: *mut usize) {
        msg!(o, "getObjects:range:", (*mut usize, Range) -> (), p, r)
    }

    fn CFArrayApplyFunction(o: Id, r: Range, f: extern "C" fn(usize, usize), c: usize) {
        let list = items(o);
        span(r, list.len(), "CFArrayApplyFunction");
        for x in &list[r.at..r.at + r.length] {
            f(*x, c);
        }
    }

    fn CFArrayContainsValue(o: Id, r: Range, x: usize) -> bool {
        CFArrayGetFirstIndexOfValue(o, r, x) >= 0
    }

    fn CFArrayGetFirstIndexOfValue(o: Id, r: Range, x: usize) -> isize {
        let list = items(o);
        span(r, list.len(), "CFArrayGetFirstIndexOfValue");
        let keep = try_ivars::<Arr>(o).map_or(Keep::Obj, |a| a.keep.get());
        (r.at..r.at + r.length)
            .find(|i| keep.same(list[*i], x))
            .map_or(-1, |i| i as isize)
    }

    fn CFArrayAppendValue(o: Id, x: usize) {
        let (v, k) = change(o);
        v.push(k.take(x));
    }

    fn CFArrayAppendArray(o: Id, from: Id, r: Range) {
        let n = items(from);
        span(r, n.len(), "CFArrayAppendArray");
        let (list, keep) = change(o);
        for x in &n[r.at..r.at + r.length] {
            list.push(keep.take(*x));
        }
    }

    fn CFArrayInsertValueAtIndex(o: Id, i: isize, x: usize) {
        let (list, keep) = change(o);
        span(
            Range {
                at: i as usize,
                length: 0,
            },
            list.len(),
            "CFArrayInsertValueAtIndex",
        );
        list.insert(i as usize, keep.take(x));
    }

    fn CFArraySetValueAtIndex(o: Id, i: isize, x: usize) {
        let (list, keep) = change(o);
        let i = i as usize;
        if i == list.len() {
            list.push(keep.take(x));
        } else {
            bounds(i, list.len(), "CFArraySetValueAtIndex");
            let old = std::mem::replace(&mut list[i], keep.take(x));
            keep.drop(old);
        }
    }

    fn CFArrayRemoveValueAtIndex(o: Id, i: isize) {
        msg!(o, "removeObjectAtIndex:", (usize) -> (), i as usize)
    }

    fn CFArrayRemoveAllValues(o: Id) {
        msg!(o, "removeAllObjects", () -> ())
    }

    fn CFArrayExchangeValuesAtIndices(o: Id, a: isize, b: isize) {
        msg!(
            o,
            "exchangeObjectAtIndex:withObjectAtIndex:",
            (usize, usize) -> (),
            a as usize,
            b as usize
        )
    }

    fn CFArraySortValues(o: Id, r: Range, f: usize, c: usize) {
        let mut list = items(o);
        span(r, list.len(), "CFArraySortValues");
        merge_sort(&mut list[r.at..r.at + r.length], &mut by_function(f, c));
        *change(o).0 = list;
    }
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    let cb = |copy: bool| {
        Box::leak(Box::new([
            0,
            if copy {
                cf_copy as *const () as usize
            } else {
                cf_retain as *const () as usize
            },
            cf_release as *const () as usize,
            super::base::CFCopyDescription as *const () as usize,
            super::base::CFEqual as *const () as usize,
            super::base::CFHash as *const () as usize,
        ]))
        .as_ptr() as usize
    };
    let k = cb(false);
    for name in [
        "kCFTypeArrayCallBacks",
        "kCFTypeSetCallBacks",
        "kCFTypeBagCallBacks",
        "kCFTypeDictionaryKeyCallBacks",
        "kCFTypeDictionaryValueCallBacks",
    ] {
        map.insert(name, k);
    }
    let c = cb(true);
    for name in [
        "kCFCopyStringDictionaryKeyCallBacks",
        "kCFCopyStringSetCallBacks",
        "kCFCopyStringBagCallBacks",
    ] {
        map.insert(name, c);
    }
    map.insert("__NSArray0__", cell(empty()));
}
