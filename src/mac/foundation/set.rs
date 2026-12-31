use std::cell::{Cell, UnsafeCell};

use super::dict::Table;
use super::*;

#[derive(Default)]
pub struct SetVars {
    table: UnsafeCell<Table>,
    changes: Cell<usize>,
}

unsafe fn table(o: Id) -> Option<&'static mut Table> {
    try_ivars::<SetVars>(o).map(|v| &mut *v.table.get())
}

unsafe fn change(object: Id) -> &'static mut Table {
    let v = ivars::<SetVars>(object);
    v.changes.set(v.changes.get() + 1);
    &mut *v.table.get()
}

pub unsafe fn members(o: Id) -> Option<Vec<Id>> {
    table(o).map(|t| t.entries.iter().map(|e| e.1).collect())
}

unsafe fn has(me: Id, object: Id) -> bool {
    if object == 0 {
        return false;
    }
    match table(me) {
        Some(t) => t.find(object).is_some(),
        None => msg!(me, "member:", (Id) -> Id, object) != 0,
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

unsafe fn fill(me: Id, list: &[Id]) -> Id {
    if let Some(t) = table(me) {
        t.reserve(list.len());
        for o in list {
            no_nil(*o, "-[NSSet initWithObjects:count:]");
        }
        for o in list {
            add(me, *o);
        }
    }
    me
}

unsafe fn add(me: Id, object: Id) {
    let table = change(me);
    if is!(me, "NSCountedSet") {
        match table.find(object) {
            Some(i) => table.entries[i].2 += 1,
            None => table.set(object, 1, false),
        }
    } else if table.find(object).is_none() {
        table.set(object, 0, false);
    }
}

unsafe fn take(me: Id, object: Id) {
    if object == 0 {
        return;
    }
    let table = change(me);
    if let Some(i) = table.find(object) {
        if is!(me, "NSCountedSet") && table.entries[i].2 > 1 {
            table.entries[i].2 -= 1;
        } else if is!(me, "NSOrderedSet") {
            table.cut(i);
        } else {
            table.remove(object);
        }
    }
}

unsafe fn fresh(c: Class, v: &[Id]) -> Id {
    auto(fill(msg!(c, "alloc", () -> Id), v))
}

pub unsafe fn new_set(v: &[Id]) -> Id {
    auto(fill(create(cls!("__NSSetI")), v))
}

unsafe fn copied(class: Class, me: Id) -> Id {
    if isa(me) == class && (class == cls!("__NSSetI") || class == cls!("__NSOrderedSetI")) {
        return objc_retain(me);
    }
    let o = create(class);
    if let (Some(a), Some(b)) = (table(o), table(me)) {
        a.keys = b.keys;
    }
    fill(o, &items(me))
}

unsafe fn count(object: Id) -> usize {
    match table(object) {
        Some(t) => t.entries.len(),
        None => msg!(object, "count", () -> usize),
    }
}

unsafe fn walk(me: Id, st: *mut usize, b: *mut Id, count: usize) -> usize {
    match try_ivars::<SetVars>(me) {
        Some(d) => (*d.table.get()).walk(d.changes.as_ptr(), st, b, count),
        None => {
            if *st == 0 {
                *st.add(3) = msg!(me, "objectEnumerator", () -> Id);
            }
            let object = *st.add(3);
            let k = msg!(
                object,
                "countByEnumeratingWithState:objects:count:",
                (*mut usize, *mut Id, usize) -> usize,
                st,
                b,
                count
            );
            *st.add(3) = object;
            *st.add(2) = st.add(4) as usize;
            k
        }
    }
}

unsafe fn run(me: Id, b: Id) {
    let mut stop = 0u8;
    for o in items(me) {
        crate::call_block!(b, (Id, *mut u8) -> (), o, &mut stop);
        if stop != 0 {
            break;
        }
    }
}

unsafe fn matching(me: Id, b: Id) -> Id {
    let mut stop = 0u8;
    let mut list = vec![];
    for o in items(me) {
        if crate::call_block!(b, (Id, *mut u8) -> i8, o, &mut stop) != 0 {
            list.push(o);
        }
        if stop != 0 {
            break;
        }
    }
    new_set(&list)
}

unsafe fn filtered(me: Id, object: Id) -> Vec<Id> {
    items(me)
        .into_iter()
        .filter(|o| msg!(object, "evaluateWithObject:", (Id) -> i8, *o) != 0)
        .collect()
}

unsafe fn same(a: Id, b: Id) -> bool {
    a == b || b != 0 && count(a) == count(b) && items(a).into_iter().all(|o| has(b, o))
}

unsafe fn show(me: Id) -> Id {
    let list: Vec<String> = items(me)
        .into_iter()
        .map(|x| format!("    {}", show_in(x, 1)))
        .collect();
    string(&format!("{{(\n{}\n)}}", list.join(",\n")))
}

unsafe fn member_at(me: Id, i: usize) -> Id {
    let t = table(me).unwrap();
    if i >= t.entries.len() {
        raise(
            "NSRangeException",
            &format!(
                "*** -[__NSOrderedSet objectAtIndex:]: index {i} beyond bounds [0 .. {}]",
                t.entries.len() as isize - 1
            ),
        );
    }
    t.entries[i].1
}

unsafe fn place(me: Id, object: Id) -> usize {
    if object == 0 {
        NOT_FOUND
    } else {
        table(me).and_then(|t| t.find(object)).unwrap_or(NOT_FOUND)
    }
}

#[derive(Default)]
pub struct IndexVars(UnsafeCell<Vec<(usize, usize)>>);

unsafe fn spans(object: Id) -> &'static mut Vec<(usize, usize)> {
    match try_ivars::<IndexVars>(object) {
        Some(v) => &mut *v.0.get(),
        None => Box::leak(Box::default()),
    }
}

fn join_in(list: &mut Vec<(usize, usize)>, a: usize, e: usize) {
    if e <= a {
        return;
    }
    let i = list.partition_point(|r| r.1 < a);
    let j = list.partition_point(|r| r.0 <= e);
    let (mut a, mut e) = (a, e);
    if i < j {
        a = a.min(list[i].0);
        e = e.max(list[j - 1].1);
    }
    list.splice(i..j, [(a, e)]);
}

fn cut_out(list: &mut Vec<(usize, usize)>, a: usize, e: usize) {
    *list = list
        .iter()
        .flat_map(|r| [(r.0, r.1.min(a)), (r.0.max(e), r.1)])
        .filter(|r| r.0 < r.1)
        .collect();
}

pub unsafe fn indexes(object: Id) -> Vec<usize> {
    if object == 0 {
        return vec![];
    }
    spans(object).iter().flat_map(|r| r.0..r.1).collect()
}

pub unsafe fn index_set(list: &[usize]) -> Id {
    let o = create(cls!("NSIndexSet"));
    for i in list {
        join_in(spans(o), *i, i + 1);
    }
    auto(o)
}

fn next(v: &[(usize, usize)], i: usize) -> usize {
    v.iter().find(|r| r.1 > i).map_or(NOT_FOUND, |r| r.0.max(i))
}

fn last(list: &[(usize, usize)], i: usize) -> usize {
    list.iter()
        .rev()
        .find(|r| r.0 <= i)
        .map_or(NOT_FOUND, |r| (r.1 - 1).min(i))
}

crate::classes! {
    class NSSet: NSObject [()] {
        + "allocWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            create(if me == cls!("NSSet") {
                cls!("__NSSetI")
            } else if me == cls!("NSMutableSet") {
                cls!("__NSSetM")
            } else {
                me
            })
        }

        + "set" "@@:"
        fn(me: Id, s: Sel) -> Id {
            fresh(me, &[])
        }

        + "setWithObject:" "@@:@"
        fn(me: Id, s: Sel, o: Id) -> Id {
            fresh(me, &[o])
        }

        + "setWithArray:" "@@:@"
        fn(me: Id, s: Sel, a: Id) -> Id {
            fresh(me, &items(a))
        }

        + "setWithSet:" "@@:@"
        fn(me: Id, s: Sel, a: Id) -> Id {
            fresh(me, &items(a))
        }

        + "setWithObjects:count:" "@@:r^@Q"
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

        - "initWithSet:" "@@:@"
        fn(me: Id, s: Sel, a: Id) -> Id {
            fill(me, &items(a))
        }

        - "initWithSet:copyItems:" "@@:@c"
        fn(me: Id, s: Sel, a: Id, c: i8) -> Id {
            if c == 0 {
                return fill(me, &items(a));
            }
            let v = Held(items(a).into_iter().map(|o| copy(o)).collect());
            fill(me, &v.0)
        }

        - "count" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            table(me).map_or(0, |t| t.entries.len())
        }

        - "member:" "@@:@"
        fn(me: Id, s: Sel, o: Id) -> Id {
            match table(me) {
                Some(t) if o != 0 => t.find(o).map_or(0, |i| t.entries[i].1),
                _ => 0,
            }
        }

        - "containsObject:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            has(me, o)
        }

        - "anyObject" "@@:"
        fn(me: Id, s: Sel) -> Id {
            items(me).first().copied().unwrap_or(0)
        }

        - "allObjects" "@@:"
        fn(me: Id, s: Sel) -> Id {
            array(&items(me))
        }

        - "objectEnumerator" "@@:"
        fn(me: Id, s: Sel) -> Id {
            enumerator(members(me).unwrap_or_default())
        }

        - "countByEnumeratingWithState:objects:count:" "Q@:^{?=Q^@^Q[5Q]}^@Q"
        fn(me: Id, s: Sel, st: *mut usize, b: *mut Id, n: usize) -> usize {
            walk(me, st, b, n)
        }

        - "enumerateObjectsUsingBlock:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            run(me, b)
        }

        - "enumerateObjectsWithOptions:usingBlock:" "v@:Q@?"
        fn(me: Id, s: Sel, o: usize, b: Id) {
            run(me, b)
        }

        - "objectsPassingTest:" "@@:@?"
        fn(me: Id, s: Sel, b: Id) -> Id {
            matching(me, b)
        }

        - "objectsWithOptions:passingTest:" "@@:Q@?"
        fn(me: Id, s: Sel, o: usize, b: Id) -> Id {
            matching(me, b)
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

        - "filteredSetUsingPredicate:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            new_set(&filtered(me, p))
        }

        - "sortedArrayUsingDescriptors:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            msg!(
                array(&items(me)),
                "sortedArrayUsingDescriptors:",
                (Id) -> Id,
                d
            )
        }

        - "setByAddingObject:" "@@:@"
        fn(me: Id, s: Sel, o: Id) -> Id {
            let mut v = items(me);
            v.push(o);
            new_set(&v)
        }

        - "setByAddingObjectsFromSet:" "@@:@"
        fn(me: Id, s: Sel, o: Id) -> Id {
            let mut v = items(me);
            v.extend(items(o));
            new_set(&v)
        }

        - "setByAddingObjectsFromArray:" "@@:@"
        fn(me: Id, s: Sel, o: Id) -> Id {
            let mut v = items(me);
            v.extend(items(o));
            new_set(&v)
        }

        - "intersectsSet:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            items(me).into_iter().any(|x| has(o, x))
        }

        - "isSubsetOfSet:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            items(me).into_iter().all(|x| has(o, x))
        }

        - "isEqualToSet:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            same(me, o)
        }

        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            me == o || is!(o, "NSSet") && same(me, o)
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            count(me)
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            if let Some(Keep::Raw { .. }) = table(me).map(|t| t.keys) {
                return string(&format!("<CFSet {me:#x}>{{count = {}}}", count(me)));
            }
            show(me)
        }

        - "descriptionWithLocale:" "@@:@"
        fn(me: Id, s: Sel, l: Id) -> Id {
            msg!(me, "description", () -> Id)
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            copied(cls!("__NSSetI"), me)
        }

        - "mutableCopyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            copied(cls!("__NSSetM"), me)
        }

        - "classForCoder" "#@:"
        fn(me: Id, s: Sel) -> Class {
            if is!(me, "NSMutableSet") {
                cls!("NSMutableSet")
            } else {
                cls!("NSSet")
            }
        }

        - "valueForKey:" "@@:@"
        fn(me: Id, s: Sel, key: Id) -> Id {
            if text(key) == "@count" {
                return integer(count(me) as i64);
            }
            new_set(
                &items(me)
                    .into_iter()
                    .map(|o| msg!(o, "valueForKey:", (Id) -> Id, key))
                    .filter(|v| *v != 0)
                    .collect::<Vec<_>>(),
            )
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

    class NSMutableSet: NSSet [()] {
        + "setWithCapacity:" "@@:Q"
        fn(me: Id, s: Sel, n: usize) -> Id {
            let o = fresh(me, &[]);
            if let Some(t) = table(o) {
                t.reserve(n);
            }
            o
        }

        - "initWithCapacity:" "@@:Q"
        fn(me: Id, s: Sel, n: usize) -> Id {
            if let Some(t) = table(me) {
                t.reserve(n);
            }
            me
        }

        - "addObject:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            no_nil(o, "-[__NSSetM addObject:]");
            add(me, o);
        }

        - "addObjectsFromArray:" "v@:@"
        fn(me: Id, s: Sel, a: Id) {
            for o in items(a) {
                msg!(me, "addObject:", (Id) -> (), o);
            }
        }

        - "removeObject:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            no_nil(o, "-[__NSSetM removeObject:]");
            take(me, o);
        }

        - "removeAllObjects" "v@:"
        fn(me: Id, s: Sel) {
            change(me).clear();
        }

        - "unionSet:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            for x in items(o) {
                msg!(me, "addObject:", (Id) -> (), x);
            }
        }

        - "minusSet:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            if o == me {
                change(me).clear();
                return;
            }
            for x in items(o) {
                take(me, x);
            }
        }

        - "intersectSet:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            for x in items(me) {
                if !has(o, x) {
                    change(me).remove(x);
                }
            }
        }

        - "setSet:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            if o != me {
                change(me).clear();
                for x in items(o) {
                    add(me, x);
                }
            }
        }

        - "filterUsingPredicate:" "v@:@"
        fn(me: Id, s: Sel, p: Id) {
            let keep = filtered(me, p);
            for x in items(me) {
                if !keep.contains(&x) {
                    change(me).remove(x);
                }
            }
        }
    }

    class __NSSetI: NSSet [SetVars] {}

    class __NSSetM: NSMutableSet [SetVars] {}

    class NSCountedSet: NSMutableSet [SetVars] {
        + "allocWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            let o = create(me);
            table(o).unwrap().vals = Keep::Raw {
                retain: 0,
                release: 0,
                equal: 0,
                hash: 0,
            };
            o
        }

        - "countForObject:" "Q@:@"
        fn(me: Id, s: Sel, o: Id) -> usize {
            if o == 0 {
                return 0;
            }
            let t = table(me).unwrap();
            t.find(o).map_or(0, |i| t.entries[i].2)
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            let o = msg!(cls!("NSCountedSet"), "new", () -> Id);
            for e in &table(me).unwrap().entries {
                table(o).unwrap().set(e.1, e.2, false);
            }
            o
        }

        - "mutableCopyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            copy(me)
        }
    }

    class NSOrderedSet: NSObject [()] {
        + "allocWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            create(if me == cls!("NSOrderedSet") {
                cls!("__NSOrderedSetI")
            } else if me == cls!("NSMutableOrderedSet") {
                cls!("__NSOrderedSetM")
            } else {
                me
            })
        }

        + "orderedSet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            fresh(me, &[])
        }

        + "orderedSetWithObject:" "@@:@"
        fn(me: Id, s: Sel, o: Id) -> Id {
            fresh(me, &[o])
        }

        + "orderedSetWithArray:" "@@:@"
        fn(me: Id, s: Sel, a: Id) -> Id {
            fresh(me, &items(a))
        }

        + "orderedSetWithSet:" "@@:@"
        fn(me: Id, s: Sel, a: Id) -> Id {
            fresh(me, &items(a))
        }

        + "orderedSetWithOrderedSet:" "@@:@"
        fn(me: Id, s: Sel, a: Id) -> Id {
            fresh(me, &items(a))
        }

        + "orderedSetWithObjects:count:" "@@:r^@Q"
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

        - "initWithSet:" "@@:@"
        fn(me: Id, s: Sel, a: Id) -> Id {
            fill(me, &items(a))
        }

        - "initWithOrderedSet:" "@@:@"
        fn(me: Id, s: Sel, a: Id) -> Id {
            fill(me, &items(a))
        }

        - "count" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            count(me)
        }

        - "objectAtIndex:" "@@:Q"
        fn(me: Id, s: Sel, i: usize) -> Id {
            member_at(me, i)
        }

        - "objectAtIndexedSubscript:" "@@:Q"
        fn(me: Id, s: Sel, i: usize) -> Id {
            member_at(me, i)
        }

        - "indexOfObject:" "Q@:@"
        fn(me: Id, s: Sel, o: Id) -> usize {
            place(me, o)
        }

        - "containsObject:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            place(me, o) != NOT_FOUND
        }

        - "firstObject" "@@:"
        fn(me: Id, s: Sel) -> Id {
            items(me).first().copied().unwrap_or(0)
        }

        - "lastObject" "@@:"
        fn(me: Id, s: Sel) -> Id {
            items(me).last().copied().unwrap_or(0)
        }

        - "array" "@@:"
        fn(me: Id, s: Sel) -> Id {
            array(&items(me))
        }

        - "set" "@@:"
        fn(me: Id, s: Sel) -> Id {
            new_set(&items(me))
        }

        - "allObjects" "@@:"
        fn(me: Id, s: Sel) -> Id {
            array(&items(me))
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
            walk(me, st, b, n)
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

        - "sortedArrayUsingComparator:" "@@:@?"
        fn(me: Id, s: Sel, b: Id) -> Id {
            msg!(
                array(&items(me)),
                "sortedArrayUsingComparator:",
                (Id) -> Id,
                b
            )
        }

        - "isEqualToOrderedSet:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            equal(array(&items(me)), array(&items(o)))
        }

        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            me == o || is!(o, "NSOrderedSet") && equal(array(&items(me)), array(&items(o)))
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            count(me)
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            show(me)
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            copied(cls!("__NSOrderedSetI"), me)
        }

        - "mutableCopyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            copied(cls!("__NSOrderedSetM"), me)
        }
    }

    class NSMutableOrderedSet: NSOrderedSet [()] {
        + "orderedSetWithCapacity:" "@@:Q"
        fn(me: Id, s: Sel, n: usize) -> Id {
            fresh(me, &[])
        }

        - "initWithCapacity:" "@@:Q"
        fn(me: Id, s: Sel, n: usize) -> Id {
            me
        }

        - "addObject:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            no_nil(o, "-[__NSOrderedSetM addObject:]");
            add(me, o);
        }

        - "addObjectsFromArray:" "v@:@"
        fn(me: Id, s: Sel, a: Id) {
            for o in items(a) {
                add(me, o);
            }
        }

        - "insertObject:atIndex:" "v@:@Q"
        fn(me: Id, s: Sel, o: Id, i: usize) {
            no_nil(o, "-[__NSOrderedSetM insertObject:atIndex:]");
            let table = change(me);
            if i > table.entries.len() {
                raise(
                    "NSRangeException",
                    "*** -[__NSOrderedSetM insertObject:atIndex:]: index beyond bounds",
                );
            }
            table.insert(i, o);
        }

        - "setObject:atIndex:" "v@:@Q"
        fn(me: Id, s: Sel, o: Id, i: usize) {
            if i < count(me) {
                let old = member_at(me, i);
                if equal(old, o) {
                    return;
                }
                change(me).cut(i);
            }
            msg!(me, "insertObject:atIndex:", (Id, usize) -> (), o, i);
        }

        - "replaceObjectAtIndex:withObject:" "v@:Q@"
        fn(me: Id, s: Sel, i: usize, o: Id) {
            member_at(me, i);
            msg!(me, "setObject:atIndex:", (Id, usize) -> (), o, i);
        }

        - "removeObject:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            take(me, o);
        }

        - "removeObjectAtIndex:" "v@:Q"
        fn(me: Id, s: Sel, i: usize) {
            member_at(me, i);
            change(me).cut(i);
        }

        - "removeObjectsInArray:" "v@:@"
        fn(me: Id, s: Sel, a: Id) {
            for o in items(a) {
                take(me, o);
            }
        }

        - "removeAllObjects" "v@:"
        fn(me: Id, s: Sel) {
            change(me).clear();
        }

        - "exchangeObjectAtIndex:withObjectAtIndex:" "v@:QQ"
        fn(me: Id, s: Sel, a: usize, b: usize) {
            member_at(me, a.max(b));
            change(me).order(|v| v.swap(a, b));
        }

        - "unionOrderedSet:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            for x in items(o) {
                add(me, x);
            }
        }

        - "unionSet:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            for x in items(o) {
                add(me, x);
            }
        }

        - "minusOrderedSet:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            for x in items(o) {
                take(me, x);
            }
        }

        - "minusSet:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            for x in items(o) {
                take(me, x);
            }
        }

        - "intersectSet:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            for x in items(me) {
                if !has(o, x) {
                    take(me, x);
                }
            }
        }

        - "intersectOrderedSet:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            for x in items(me) {
                if place(o, x) == NOT_FOUND {
                    take(me, x);
                }
            }
        }

        - "sortUsingComparator:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            let mut entries = table(me).unwrap().entries.clone();
            merge_sort(&mut entries, &mut |x: (usize, Id, Id), y: (usize, Id, Id)| {
                crate::call_block!(b, (Id, Id) -> isize, x.1, y.1)
            });
            change(me).order(|e| *e = entries);
        }
    }

    class __NSOrderedSetI: NSOrderedSet [SetVars] {}

    class __NSOrderedSetM: NSMutableOrderedSet [SetVars] {}

    class NSIndexSet: NSObject [IndexVars] {
        + "indexSet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            auto(msg!(me, "alloc", () -> Id))
        }

        + "indexSetWithIndex:" "@@:Q"
        fn(me: Id, s: Sel, i: usize) -> Id {
            let o = auto(msg!(me, "alloc", () -> Id));
            join_in(spans(o), i, i + 1);
            o
        }

        + "indexSetWithIndexesInRange:" "@@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) -> Id {
            let o = auto(msg!(me, "alloc", () -> Id));
            join_in(spans(o), r.at, r.at + r.length);
            o
        }

        - "initWithIndex:" "@@:Q"
        fn(me: Id, s: Sel, i: usize) -> Id {
            join_in(spans(me), i, i + 1);
            me
        }

        - "initWithIndexesInRange:" "@@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) -> Id {
            join_in(spans(me), r.at, r.at + r.length);
            me
        }

        - "initWithIndexSet:" "@@:@"
        fn(me: Id, s: Sel, o: Id) -> Id {
            *spans(me) = spans(o).clone();
            me
        }

        - "count" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            spans(me).iter().map(|r| r.1 - r.0).sum()
        }

        - "firstIndex" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            spans(me).first().map_or(NOT_FOUND, |r| r.0)
        }

        - "lastIndex" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            spans(me).last().map_or(NOT_FOUND, |r| r.1 - 1)
        }

        - "containsIndex:" "c@:Q"
        fn(me: Id, s: Sel, i: usize) -> bool {
            next(spans(me), i) == i
        }

        - "containsIndexesInRange:" "c@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) -> bool {
            spans(me).iter().any(|x| x.0 <= r.at && r.at + r.length <= x.1)
        }

        - "intersectsIndexesInRange:" "c@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) -> bool {
            spans(me).iter().any(|x| x.0 < r.at + r.length && r.at < x.1)
        }

        - "indexGreaterThanIndex:" "Q@:Q"
        fn(me: Id, s: Sel, i: usize) -> usize {
            next(spans(me), i + 1)
        }

        - "indexGreaterThanOrEqualToIndex:" "Q@:Q"
        fn(me: Id, s: Sel, i: usize) -> usize {
            next(spans(me), i)
        }

        - "indexLessThanIndex:" "Q@:Q"
        fn(me: Id, s: Sel, i: usize) -> usize {
            if i == 0 {
                NOT_FOUND
            } else {
                last(spans(me), i - 1)
            }
        }

        - "indexLessThanOrEqualToIndex:" "Q@:Q"
        fn(me: Id, s: Sel, i: usize) -> usize {
            last(spans(me), i)
        }

        - "getIndexes:maxCount:inIndexRange:" "Q@:^QQ^{_NSRange=QQ}"
        fn(me: Id, s: Sel, o: *mut usize, n: usize, r: *mut Range) -> usize {
            let (a, e) = if r.is_null() {
                (0, usize::MAX)
            } else {
                ((*r).at, (*r).at + (*r).length)
            };
            let mut k = 0;
            let mut i = next(spans(me), a);
            while k < n && i < e && i != NOT_FOUND {
                *o.add(k) = i;
                k += 1;
                i = next(spans(me), i + 1);
            }
            if !r.is_null() && k > 0 {
                let l = *o.add(k - 1) + 1;
                *r = Range { at: l, length: e - l };
            }
            k
        }

        - "enumerateIndexesUsingBlock:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            let mut stop = 0u8;
            for i in indexes(me) {
                crate::call_block!(b, (usize, *mut u8) -> (), i, &mut stop);
                if stop != 0 {
                    break;
                }
            }
        }

        - "enumerateRangesUsingBlock:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            let mut stop = 0u8;
            for span in spans(me).clone() {
                crate::call_block!(
                    b,
                    (Range, *mut u8) -> (),
                    Range {
                        at: span.0,
                        length: span.1 - span.0
                    },
                    &mut stop
                );
                if stop != 0 {
                    break;
                }
            }
        }

        - "isEqualToIndexSet:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            spans(me) == spans(o)
        }

        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            me == o || is!(o, "NSIndexSet") && spans(me) == spans(o)
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            spans(me)
                .iter()
                .fold(0, |h: usize, r| h.wrapping_mul(31) ^ r.0 ^ r.1 << 16)
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&format!(
                "<NSIndexSet: {me:#x}>[{}]",
                spans(me)
                    .iter()
                    .map(|r| if r.1 - r.0 == 1 {
                        r.0.to_string()
                    } else {
                        format!("{}-{}", r.0, r.1 - 1)
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            ))
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            if isa(me) == cls!("NSIndexSet") {
                return objc_retain(me);
            }
            let o = create(cls!("NSIndexSet"));
            *spans(o) = spans(me).clone();
            o
        }

        - "mutableCopyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            let o = create(cls!("NSMutableIndexSet"));
            *spans(o) = spans(me).clone();
            o
        }
    }

    class NSMutableIndexSet: NSIndexSet [()] {
        - "addIndex:" "v@:Q"
        fn(me: Id, s: Sel, i: usize) {
            join_in(spans(me), i, i + 1);
        }

        - "removeIndex:" "v@:Q"
        fn(me: Id, s: Sel, i: usize) {
            cut_out(spans(me), i, i + 1);
        }

        - "addIndexes:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            for r in spans(o).clone() {
                join_in(spans(me), r.0, r.1);
            }
        }

        - "removeIndexes:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            for r in spans(o).clone() {
                cut_out(spans(me), r.0, r.1);
            }
        }

        - "addIndexesInRange:" "v@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) {
            join_in(spans(me), r.at, r.at + r.length);
        }

        - "removeIndexesInRange:" "v@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) {
            cut_out(spans(me), r.at, r.at + r.length);
        }

        - "removeAllIndexes" "v@:"
        fn(me: Id, s: Sel) {
            spans(me).clear();
        }

        - "shiftIndexesStartingAtIndex:by:" "v@:Qq"
        fn(me: Id, s: Sel, i: usize, d: isize) {
            let list = indexes(me);
            let v = spans(me);
            if d < 0 {
                cut_out(v, i.saturating_sub(d.unsigned_abs()), i);
            }
            let old: Vec<usize> = list.into_iter().filter(|x| *x >= i).collect();
            cut_out(v, i, usize::MAX);
            for x in old {
                let x = x.wrapping_add_signed(d);
                join_in(v, x, x + 1);
            }
        }
    }
}

crate::variadic! { register_more,
    NSSet {
        + "setWithObjects:" "@@:@"
        fn(me: Id, s: Sel, o: Id; va) -> Id {
            fresh(me, &va.objects(o))
        }

        - "initWithObjects:" "@@:@"
        fn(me: Id, s: Sel, o: Id; va) -> Id {
            fill(me, &va.objects(o))
        }
    }
    NSOrderedSet {
        + "orderedSetWithObjects:" "@@:@"
        fn(me: Id, s: Sel, o: Id; va) -> Id {
            fresh(me, &va.objects(o))
        }

        - "initWithObjects:" "@@:@"
        fn(me: Id, s: Sel, o: Id; va) -> Id {
            fill(me, &va.objects(o))
        }
    }
}

unsafe fn make_cf(class: Class, cb: usize) -> Id {
    let o = create(class);
    table(o).unwrap().keys = Keep::read(cb, true);
    o
}

crate::apis_c! {
    fn CFSetCreate(a: Id, p: *const usize, n: isize, cb: usize) -> Id {
        let o = make_cf(cls!("__NSSetI"), cb);
        for i in 0..n.max(0) as usize {
            add(o, *p.add(i));
        }
        o
    }

    fn CFSetCreateMutable(a: Id, max: isize, cb: usize) -> Id {
        make_cf(cls!("__NSSetM"), cb)
    }

    fn CFSetCreateCopy(a: Id, o: Id) -> Id {
        copied(cls!("__NSSetI"), o)
    }

    fn CFSetCreateMutableCopy(a: Id, max: isize, o: Id) -> Id {
        copied(cls!("__NSSetM"), o)
    }

    fn CFSetGetCount(o: Id) -> isize {
        if o == 0 {
            0
        } else {
            count(o) as isize
        }
    }

    fn CFSetGetValues(o: Id, p: *mut usize) {
        for (i, x) in items(o).into_iter().enumerate() {
            *p.add(i) = x;
        }
    }

    fn CFSetGetValue(o: Id, x: usize) -> usize {
        msg!(o, "member:", (Id) -> Id, x)
    }

    fn CFSetContainsValue(o: Id, x: usize) -> bool {
        match table(o) {
            Some(t) => t.find(x).is_some(),
            None => has(o, x),
        }
    }

    fn CFSetApplyFunction(o: Id, f: extern "C" fn(usize, usize), c: usize) {
        for x in items(o) {
            f(x, c);
        }
    }

    fn CFSetAddValue(o: Id, x: usize) {
        add(o, x)
    }

    fn CFSetSetValue(o: Id, x: usize) {
        let t = change(o);
        t.remove(x);
        t.set(x, 0, false);
    }

    fn CFSetRemoveValue(o: Id, x: usize) {
        change(o).remove(x);
    }

    fn CFSetRemoveAllValues(o: Id) {
        change(o).clear()
    }
}
