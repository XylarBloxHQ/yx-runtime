use std::cell::{Cell, UnsafeCell};

use super::*;

pub struct Table {
    pub entries: Vec<(usize, Id, Id)>,
    slots: Vec<u32>,
    pub keys: Keep,
    pub vals: Keep,
}

impl Default for Table {
    fn default() -> Self {
        Table {
            entries: vec![],
            slots: vec![],
            keys: Keep::Obj,
            vals: Keep::Obj,
        }
    }
}

impl Drop for Table {
    fn drop(&mut self) {
        unsafe {
            self.clear();
        }
    }
}

fn mix(h: usize) -> usize {
    let h = h.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    h ^ h >> 32
}

impl Table {
    pub unsafe fn find(&self, key: Id) -> Option<usize> {
        if self.entries.is_empty() {
            return None;
        }
        self.find_hash(key, mix(self.keys.hash(key)))
    }

    unsafe fn find_hash(&self, key: Id, h: usize) -> Option<usize> {
        if self.slots.is_empty() {
            return self
                .entries
                .iter()
                .position(|e| e.0 == h && self.keys.same(e.1, key));
        }
        let mask = self.slots.len() - 1;
        let mut i = h & mask;
        loop {
            let s = self.slots[i];
            if s == 0 {
                return None;
            }
            let entry = &self.entries[s as usize - 1];
            if entry.0 == h && self.keys.same(entry.1, key) {
                return Some(s as usize - 1);
            }
            i = (i + 1) & mask;
        }
    }

    fn index(&mut self, count: usize) {
        self.slots = vec![0; count];
        for i in 0..self.entries.len() {
            self.link(i);
        }
    }

    fn link(&mut self, at: usize) {
        let mask = self.slots.len() - 1;
        let mut i = self.entries[at].0 & mask;
        while self.slots[i] != 0 {
            i = (i + 1) & mask;
        }
        self.slots[i] = at as u32 + 1;
    }

    fn slot_of(&self, at: usize) -> usize {
        let mask = self.slots.len() - 1;
        let mut i = self.entries[at].0 & mask;
        while self.slots[i] != at as u32 + 1 {
            i = (i + 1) & mask;
        }
        i
    }

    pub fn reserve(&mut self, count: usize) {
        let n = count.min(1 << 22);
        self.entries.reserve(n);
        if n > 8 {
            let s = (n * 2).next_power_of_two();
            if s > self.slots.len() {
                self.index(s);
            }
        }
    }

    pub unsafe fn set(&mut self, key: Id, value: Id, copy_key: bool) {
        let h = mix(self.keys.hash(key));
        let at = self.find_hash(key, h);
        let v = if value != 0 { self.vals.take(value) } else { 0 };
        if let Some(i) = at {
            let old = std::mem::replace(&mut self.entries[i].2, v);
            if old != 0 {
                self.vals.drop(old);
            }
            return;
        }
        let k = if copy_key {
            copy(key)
        } else {
            self.keys.take(key)
        };
        self.entries.push((h, k, v));
        let n = self.entries.len();
        if n > 8 && n * 4 > self.slots.len() * 3 {
            self.index((n * 2).next_power_of_two());
        } else if !self.slots.is_empty() {
            self.link(n - 1);
        }
    }

    pub unsafe fn remove(&mut self, key: Id) -> bool {
        let Some(at) = self.find(key) else {
            return false;
        };
        let last = self.entries.len() - 1;
        if !self.slots.is_empty() {
            let (i, l) = (self.slot_of(at), self.slot_of(last));
            self.slots[l] = at as u32 + 1;
            self.slots[i] = 0;
            self.close(i, at, last);
        }
        let (_, k, v) = self.entries.swap_remove(at);
        if self.entries.is_empty() {
            self.slots = vec![];
        }
        self.keys.drop(k);
        if v != 0 {
            self.vals.drop(v);
        }
        true
    }

    fn close(&mut self, mut hole: usize, at: usize, last: usize) {
        let mask = self.slots.len() - 1;
        let mut i = (hole + 1) & mask;
        while self.slots[i] != 0 {
            let n = self.slots[i] as usize - 1;
            let home = self.entries[if n == at { last } else { n }].0 & mask;
            if (i.wrapping_sub(home) & mask) >= (i.wrapping_sub(hole) & mask) {
                self.slots[hole] = self.slots[i];
                self.slots[i] = 0;
                hole = i;
            }
            i = (i + 1) & mask;
        }
    }

    pub unsafe fn cut(&mut self, at: usize) {
        let (_, k, _) = self.entries.remove(at);
        let n = self.slots.len();
        if n > 0 {
            self.index(n);
        }
        self.keys.drop(k);
    }

    pub unsafe fn insert(&mut self, at: usize, key: Id) {
        if self.find(key).is_some() {
            return;
        }
        self.set(key, 0, false);
        let x = self.entries.pop().unwrap();
        self.entries.insert(at, x);
        let n = self.slots.len();
        if n > 0 {
            self.index(n);
        }
    }

    pub fn order(&mut self, f: impl FnOnce(&mut Vec<(usize, Id, Id)>)) {
        f(&mut self.entries);
        let n = self.slots.len();
        if n > 0 {
            self.index(n);
        }
    }

    pub unsafe fn clear(&mut self) {
        let old = std::mem::take(&mut self.entries);
        self.slots = vec![];
        let (keep, b) = (self.keys, self.vals);
        for (_, k, v) in old {
            keep.drop(k);
            if v != 0 {
                b.drop(v);
            }
        }
    }

    pub unsafe fn walk(
        &self,
        changes: *mut usize,
        st: *mut usize,
        b: *mut Id,
        count: usize,
    ) -> usize {
        let at = *st;
        let k = count.min(self.entries.len() - at.min(self.entries.len()));
        for i in 0..k {
            *b.add(i) = self.entries[at + i].1;
        }
        *st = at + k;
        *st.add(1) = b as usize;
        *st.add(2) = changes as usize;
        k
    }
}

#[derive(Default)]
pub struct DictVars {
    table: UnsafeCell<Table>,
    changes: Cell<usize>,
}

unsafe fn table(d: Id) -> Option<&'static mut Table> {
    match try_ivars::<DictVars>(d) {
        Some(v) => Some(&mut *v.table.get()),
        None => super::array::laid_down(d)
            .and_then(|d| try_ivars::<DictVars>(d))
            .map(|v| &mut *v.table.get()),
    }
}

unsafe fn change(d: Id) -> &'static mut Table {
    let v = ivars::<DictVars>(d);
    v.changes.set(v.changes.get() + 1);
    &mut *v.table.get()
}

pub unsafe fn pairs(object: Id) -> Vec<(Id, Id)> {
    if object == 0 {
        return vec![];
    }
    if let Some(t) = table(object) {
        return t.entries.iter().map(|e| (e.1, e.2)).collect();
    }
    items(msg!(object, "keyEnumerator", () -> Id))
        .into_iter()
        .map(|k| (k, msg!(object, "objectForKey:", (Id) -> Id, k)))
        .collect()
}

pub unsafe fn get(object: Id, key: Id) -> Id {
    if object == 0 || key == 0 {
        return 0;
    }
    match table(object) {
        Some(t) => t.find(key).map_or(0, |i| t.entries[i].2),
        None => msg!(object, "objectForKey:", (Id) -> Id, key),
    }
}

pub unsafe fn get_str(d: Id, k: &str) -> Id {
    get(d, cfstr(k))
}

unsafe fn fill(me: Id, list: &[(Id, Id)]) -> Id {
    for (i, (k, o)) in list.iter().enumerate() {
        if *k == 0 || *o == 0 {
            raise(
                "NSInvalidArgumentException",
                &format!(
                    "*** -[__NSPlaceholderDictionary initWithObjects:forKeys:count:]: attempt to \
                     insert nil object from {}[{i}]",
                    if *k == 0 { "keys" } else { "objects" }
                ),
            );
        }
    }
    if let Some(t) = table(me) {
        t.reserve(list.len());
        for (k, o) in list {
            t.set(*k, *o, true);
        }
    }
    me
}

unsafe fn fresh(c: Class, v: &[(Id, Id)]) -> Id {
    auto(fill(msg!(c, "alloc", () -> Id), v))
}

pub fn dict(v: &[(Id, Id)]) -> Id {
    unsafe { auto(fill(create(cls!("__NSDictionaryI")), v)) }
}

pub fn mutable_dict(v: &[(Id, Id)]) -> Id {
    unsafe { auto(fill(create(cls!("__NSDictionaryM")), v)) }
}

pub unsafe fn plist_file(p: Id) -> Id {
    let Ok(bytes) = std::fs::read(text(p)) else {
        return 0;
    };
    plist_read(&bytes).unwrap_or(0)
}

pub unsafe fn plist_write(object: Id, p: Id, atomic: bool) -> bool {
    match plist_xml(object) {
        Some(t) => write_file(&text(p), t.as_bytes(), atomic, 0),
        None => false,
    }
}

unsafe fn zip(key: Id, object: Id) -> Vec<(Id, Id)> {
    let (k, o) = (items(key), items(object));
    if k.len() != o.len() {
        raise(
            "NSInvalidArgumentException",
            &format!(
                "*** -[NSDictionary initWithObjects:forKeys:]: count of objects ({}) differs from \
                 count of keys ({})",
                o.len(),
                k.len()
            ),
        );
    }
    k.into_iter().zip(o).collect()
}

unsafe fn raw_pairs(k: *const Id, o: *const Id, n: usize) -> Vec<(Id, Id)> {
    (0..n).map(|i| (*k.add(i), *o.add(i))).collect()
}

unsafe fn varied(first: Id, var_args: VarArgs) -> Vec<(Id, Id)> {
    let mut list = vec![];
    let mut o = first;
    while o != 0 {
        let k = var_args.int();
        list.push((k, o));
        if k == 0 {
            break;
        }
        o = var_args.int();
    }
    list
}

unsafe fn matching(me: Id, b: Id) -> Id {
    let mut hits = vec![];
    let mut stop = 0u8;
    for (k, v) in pairs(me) {
        if crate::call_block!(b, (Id, Id, *mut u8) -> i8, k, v, &mut stop) != 0 {
            hits.push(k);
        }
        if stop != 0 {
            break;
        }
    }
    new_set(&hits)
}

unsafe fn run(me: Id, b: Id) {
    let mut stop = 0u8;
    for (k, v) in pairs(me) {
        crate::call_block!(b, (Id, Id, *mut u8) -> (), k, v, &mut stop);
        if stop != 0 {
            break;
        }
    }
}

unsafe fn keys_by_value(me: Id, f: &mut dyn FnMut(Id, Id) -> isize) -> Id {
    let mut v = pairs(me);
    merge_sort(&mut v, &mut |a: (Id, Id), b: (Id, Id)| f(a.1, b.1));
    array(&v.into_iter().map(|x| x.0).collect::<Vec<_>>())
}

crate::classes! {
    class NSDictionary: NSObject [()] {
        + "allocWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            create(if me == cls!("NSDictionary") {
                cls!("__NSDictionaryI")
            } else if me == cls!("NSMutableDictionary") {
                cls!("__NSDictionaryM")
            } else {
                me
            })
        }

        + "dictionary" "@@:"
        fn(me: Id, s: Sel) -> Id {
            if me == cls!("NSDictionary") {
                empty_dict()
            } else {
                fresh(me, &[])
            }
        }

        + "dictionaryWithObject:forKey:" "@@:@@"
        fn(me: Id, s: Sel, o: Id, k: Id) -> Id {
            fresh(me, &[(k, o)])
        }

        + "dictionaryWithObjects:forKeys:count:" "@@:r^@r^@Q"
        fn(me: Id, s: Sel, o: *const Id, k: *const Id, n: usize) -> Id {
            fresh(me, &raw_pairs(k, o, n))
        }

        + "dictionaryWithObjects:forKeys:" "@@:@@"
        fn(me: Id, s: Sel, o: Id, k: Id) -> Id {
            fresh(me, &zip(k, o))
        }

        + "dictionaryWithDictionary:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            fresh(me, &pairs(d))
        }

        + "dictionaryWithContentsOfFile:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            auto(msg!(
                msg!(me, "alloc", () -> Id),
                "initWithContentsOfFile:",
                (Id) -> Id,
                p
            ))
        }

        + "dictionaryWithContentsOfURL:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            auto(msg!(
                msg!(me, "alloc", () -> Id),
                "initWithContentsOfFile:",
                (Id) -> Id,
                msg!(p, "path", () -> Id)
            ))
        }

        + "dictionaryWithContentsOfURL:error:" "@@:@^@"
        fn(me: Id, s: Sel, p: Id, e: usize) -> Id {
            let o = auto(msg!(
                msg!(me, "alloc", () -> Id),
                "initWithContentsOfFile:",
                (Id) -> Id,
                msg!(p, "path", () -> Id)
            ));
            if o == 0 {
                put_error(e, || {
                    error(
                        "NSCocoaErrorDomain",
                        256,
                        "The property list couldn’t be opened.",
                    )
                });
            }
            o
        }

        + "sharedKeySetForKeys:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            k
        }

        + "supportsSecureCoding" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        - "initWithObjects:forKeys:count:" "@@:r^@r^@Q"
        fn(me: Id, s: Sel, o: *const Id, k: *const Id, n: usize) -> Id {
            fill(me, &raw_pairs(k, o, n))
        }

        - "initWithObjects:forKeys:" "@@:@@"
        fn(me: Id, s: Sel, o: Id, k: Id) -> Id {
            fill(me, &zip(k, o))
        }

        - "initWithDictionary:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            fill(me, &pairs(d))
        }

        - "initWithDictionary:copyItems:" "@@:@c"
        fn(me: Id, s: Sel, d: Id, c: i8) -> Id {
            let list: Vec<(Id, Id)> = pairs(d)
                .into_iter()
                .map(|(k, o)| (k, if c != 0 { auto(copy(o)) } else { o }))
                .collect();
            fill(me, &list)
        }

        - "initWithContentsOfFile:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            let o = plist_file(p);
            if !is!(o, "NSDictionary") {
                objc_release(me);
                return 0;
            }
            fill(me, &pairs(o))
        }

        - "initWithContentsOfURL:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            msg!(
                me,
                "initWithContentsOfFile:",
                (Id) -> Id,
                msg!(p, "path", () -> Id)
            )
        }

        - "count" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            table(me).map_or(0, |t| t.entries.len())
        }

        - "objectForKey:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            match table(me) {
                Some(t) if k != 0 => t.find(k).map_or(0, |i| t.entries[i].2),
                _ => 0,
            }
        }

        - "objectForKeyedSubscript:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            get(me, k)
        }

        - "valueForKey:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            if let Some(t) = text(k).strip_prefix('@') {
                return match t {
                    "count" => integer(msg!(me, "count", () -> usize) as i64),
                    "allKeys" => msg!(me, "allKeys", () -> Id),
                    "allValues" => msg!(me, "allValues", () -> Id),
                    _ => get(me, string(t)),
                };
            }
            get(me, k)
        }

        - "objectsForKeys:notFoundMarker:" "@@:@@"
        fn(me: Id, s: Sel, k: Id, m: Id) -> Id {
            array(
                &items(k)
                    .into_iter()
                    .map(|k| {
                        let v = get(me, k);
                        if v == 0 {
                            m
                        } else {
                            v
                        }
                    })
                    .collect::<Vec<_>>(),
            )
        }

        - "allKeys" "@@:"
        fn(me: Id, s: Sel) -> Id {
            array(&pairs(me).into_iter().map(|x| x.0).collect::<Vec<_>>())
        }

        - "allValues" "@@:"
        fn(me: Id, s: Sel) -> Id {
            array(&pairs(me).into_iter().map(|x| x.1).collect::<Vec<_>>())
        }

        - "allKeysForObject:" "@@:@"
        fn(me: Id, s: Sel, object: Id) -> Id {
            array(
                &pairs(me)
                    .into_iter()
                    .filter(|x| equal(x.1, object))
                    .map(|x| x.0)
                    .collect::<Vec<_>>(),
            )
        }

        - "getObjects:andKeys:" "v@:^@^@"
        fn(me: Id, s: Sel, o: *mut Id, k: *mut Id) {
            for (i, x) in pairs(me).into_iter().enumerate() {
                if !o.is_null() {
                    *o.add(i) = x.1;
                }
                if !k.is_null() {
                    *k.add(i) = x.0;
                }
            }
        }

        - "getObjects:andKeys:count:" "v@:^@^@Q"
        fn(me: Id, s: Sel, o: *mut Id, k: *mut Id, n: usize) {
            for (i, x) in pairs(me).into_iter().take(n).enumerate() {
                if !o.is_null() {
                    *o.add(i) = x.1;
                }
                if !k.is_null() {
                    *k.add(i) = x.0;
                }
            }
        }

        - "keyEnumerator" "@@:"
        fn(me: Id, s: Sel) -> Id {
            enumerator(table(me).map_or(vec![], |t| t.entries.iter().map(|x| x.1).collect()))
        }

        - "objectEnumerator" "@@:"
        fn(me: Id, s: Sel) -> Id {
            enumerator(pairs(me).into_iter().map(|x| x.1).collect())
        }

        - "countByEnumeratingWithState:objects:count:" "Q@:^{?=Q^@^Q[5Q]}^@Q"
        fn(me: Id, s: Sel, st: *mut usize, b: *mut Id, n: usize) -> usize {
            match try_ivars::<DictVars>(me) {
                Some(d) => (*d.table.get()).walk(d.changes.as_ptr(), st, b, n),
                None => {
                    if *st == 0 {
                        *st.add(3) = msg!(me, "keyEnumerator", () -> Id);
                    }
                    let object = *st.add(3);
                    let k = msg!(
                        object,
                        "countByEnumeratingWithState:objects:count:",
                        (*mut usize, *mut Id, usize) -> usize,
                        st,
                        b,
                        n
                    );
                    *st.add(3) = object;
                    *st.add(2) = st.add(4) as usize;
                    k
                }
            }
        }

        - "enumerateKeysAndObjectsUsingBlock:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            run(me, b)
        }

        - "enumerateKeysAndObjectsWithOptions:usingBlock:" "v@:Q@?"
        fn(me: Id, s: Sel, o: usize, b: Id) {
            run(me, b)
        }

        - "keysOfEntriesPassingTest:" "@@:@?"
        fn(me: Id, s: Sel, b: Id) -> Id {
            matching(me, b)
        }

        - "keysOfEntriesWithOptions:passingTest:" "@@:Q@?"
        fn(me: Id, s: Sel, o: usize, b: Id) -> Id {
            matching(me, b)
        }

        - "keysSortedByValueUsingSelector:" "@@::"
        fn(me: Id, s: Sel, selector: Sel) -> Id {
            keys_by_value(me, &mut |a, b| {
                std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel, Id) -> isize>(
                    objc_msgSend as *const (),
                )(a, selector, b)
            })
        }

        - "keysSortedByValueUsingComparator:" "@@:@?"
        fn(me: Id, s: Sel, b: Id) -> Id {
            keys_by_value(me, &mut |x, y| {
                crate::call_block!(b, (Id, Id) -> isize, x, y)
            })
        }

        - "isEqualToDictionary:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            same_dict(me, o)
        }

        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            me == o || is!(o, "NSDictionary") && same_dict(me, o)
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            msg!(me, "count", () -> usize)
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            if let Some(t) = table(me) {
                if !matches!((t.keys, t.vals), (Keep::Obj, Keep::Obj)) {
                    return string(&format!("<CFDictionary {me:#x}>{{count = {}}}", t.entries.len()));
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
            copy_cf(cls!("__NSDictionaryI"), me)
        }

        - "mutableCopyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            copy_cf(cls!("__NSDictionaryM"), me)
        }

        - "classForCoder" "#@:"
        fn(me: Id, s: Sel) -> Class {
            if is!(me, "NSMutableDictionary") {
                cls!("NSMutableDictionary")
            } else {
                cls!("NSDictionary")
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

        - "writeToURL:error:" "c@:@^@"
        fn(me: Id, s: Sel, p: Id, e: usize) -> bool {
            let ok = plist_write(me, msg!(p, "path", () -> Id), true);
            if !ok {
                put_error(e, || {
                    error(
                        "NSCocoaErrorDomain",
                        512,
                        "The property list couldn’t be saved.",
                    )
                });
            }
            ok
        }

        - "fileSize" "Q@:"
        fn(me: Id, s: Sel) -> u64 {
            msg!(
                get_str(me, "NSFileSize"),
                "unsignedLongLongValue",
                () -> u64
            )
        }

        - "fileType" "@@:"
        fn(me: Id, s: Sel) -> Id {
            get_str(me, "NSFileType")
        }

        - "fileModificationDate" "@@:"
        fn(me: Id, s: Sel) -> Id {
            get_str(me, "NSFileModificationDate")
        }

        - "fileCreationDate" "@@:"
        fn(me: Id, s: Sel) -> Id {
            get_str(me, "NSFileCreationDate")
        }

        - "filePosixPermissions" "Q@:"
        fn(me: Id, s: Sel) -> u64 {
            msg!(
                get_str(me, "NSFilePosixPermissions"),
                "unsignedLongLongValue",
                () -> u64
            )
        }

        - "encodeWithCoder:" "v@:@"
        fn(me: Id, s: Sel, c: Id) {
            msg!(c, "encodeDictionary:", (Id) -> (), me);
        }

        - "initWithCoder:" "@@:@"
        fn(me: Id, s: Sel, c: Id) -> Id {
            fill(me, &pairs(msg!(c, "decodeDictionary", () -> Id)))
        }
    }

    class NSConstantDictionary: NSDictionary [()] {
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

    class NSMutableDictionary: NSDictionary [()] {
        + "dictionaryWithCapacity:" "@@:Q"
        fn(me: Id, s: Sel, n: usize) -> Id {
            let o = fresh(me, &[]);
            if let Some(t) = table(o) {
                t.reserve(n);
            }
            o
        }

        + "dictionaryWithSharedKeySet:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            fresh(me, &[])
        }

        - "initWithCapacity:" "@@:Q"
        fn(me: Id, s: Sel, n: usize) -> Id {
            if let Some(t) = table(me) {
                t.reserve(n);
            }
            me
        }

        - "setObject:forKey:" "v@:@@"
        fn(me: Id, s: Sel, o: Id, k: Id) {
            if o == 0 {
                raise(
                    "NSInvalidArgumentException",
                    &format!(
                        "*** -[__NSDictionaryM setObject:forKey:]: object cannot be nil (key: {})",
                        describe(k)
                    ),
                );
            }
            if k == 0 {
                raise(
                    "NSInvalidArgumentException",
                    "*** -[__NSDictionaryM setObject:forKey:]: key cannot be nil",
                );
            }
            change(me).set(k, o, true);
        }

        - "setObject:forKeyedSubscript:" "v@:@@"
        fn(me: Id, s: Sel, o: Id, k: Id) {
            if o == 0 {
                msg!(me, "removeObjectForKey:", (Id) -> (), k);
            } else {
                msg!(me, "setObject:forKey:", (Id, Id) -> (), o, k);
            }
        }

        - "setValue:forKey:" "v@:@@"
        fn(me: Id, s: Sel, o: Id, k: Id) {
            if o == 0 {
                msg!(me, "removeObjectForKey:", (Id) -> (), k);
            } else {
                msg!(me, "setObject:forKey:", (Id, Id) -> (), o, k);
            }
        }

        - "removeObjectForKey:" "v@:@"
        fn(me: Id, s: Sel, k: Id) {
            if k == 0 {
                raise(
                    "NSInvalidArgumentException",
                    "*** -[__NSDictionaryM removeObjectForKey:]: key cannot be nil",
                );
            }
            change(me).remove(k);
        }

        - "removeAllObjects" "v@:"
        fn(me: Id, s: Sel) {
            change(me).clear();
        }

        - "removeObjectsForKeys:" "v@:@"
        fn(me: Id, s: Sel, a: Id) {
            for k in items(a) {
                msg!(me, "removeObjectForKey:", (Id) -> (), k);
            }
        }

        - "addEntriesFromDictionary:" "v@:@"
        fn(me: Id, s: Sel, d: Id) {
            for (k, v) in pairs(d) {
                msg!(me, "setObject:forKey:", (Id, Id) -> (), v, k);
            }
        }

        - "setDictionary:" "v@:@"
        fn(me: Id, s: Sel, d: Id) {
            let list = pairs(auto(copy(d)));
            change(me).clear();
            for (k, o) in list {
                change(me).set(k, o, true);
            }
        }
    }

    class __NSDictionaryI: NSDictionary [DictVars] {}

    class __NSDictionaryM: NSMutableDictionary [DictVars] {}
}

unsafe fn same_dict(object: Id, b: Id) -> bool {
    if object == b {
        return true;
    }
    if b == 0 || msg!(object, "count", () -> usize) != msg!(b, "count", () -> usize) {
        return false;
    }
    let keep = table(object).map_or(Keep::Obj, |t| t.vals);
    pairs(object).into_iter().all(|(x, v)| {
        let w = get(b, x);
        (w != 0 || v == 0) && keep.same(v, w)
    })
}

pub fn empty_dict() -> Id {
    static E: OnceLock<Id> = OnceLock::new();
    *E.get_or_init(|| unsafe { create(class("__NSDictionaryI")) })
}

crate::variadic! { register_more,
    NSDictionary {
        + "dictionaryWithObjectsAndKeys:" "@@:@"
        fn(me: Id, s: Sel, o: Id; va) -> Id {
            fresh(me, &varied(o, va))
        }

        - "initWithObjectsAndKeys:" "@@:@"
        fn(me: Id, s: Sel, o: Id; va) -> Id {
            fill(me, &varied(o, va))
        }
    }
}

unsafe fn copy_cf(class: Class, object: Id) -> Id {
    if isa(object) == class && class == cls!("__NSDictionaryI") {
        return objc_retain(object);
    }
    let o = create(class);
    let t = table(o).unwrap();
    if let Some(f) = table(object) {
        t.keys = f.keys;
        t.vals = f.vals;
    }
    let list = pairs(object);
    t.reserve(list.len());
    for (k, v) in list {
        t.set(k, v, false);
    }
    o
}

unsafe fn make_cf(class: Class, k: usize, pointer: usize) -> Id {
    let o = create(class);
    let t = table(o).unwrap();
    t.keys = Keep::read(k, true);
    t.vals = Keep::read(pointer, false);
    o
}

unsafe fn cf_set(object: Id, k: usize, v: usize) {
    if table(object).is_none() {
        return msg!(object, "setObject:forKey:", (Id, Id) -> (), v, k);
    }
    change(object).set(k, v, false);
}

crate::apis_c! {
    fn CFDictionaryCreate(
        a: Id,
        k: *const usize,
        v: *const usize,
        n: isize,
        kc: usize,
        vc: usize,
    ) -> Id {
        let o = make_cf(cls!("__NSDictionaryI"), kc, vc);
        let t = table(o).unwrap();
        let n = n.max(0) as usize;
        t.reserve(n);
        for i in 0..n {
            t.set(*k.add(i), *v.add(i), false);
        }
        o
    }

    fn CFDictionaryCreateMutable(a: Id, max: isize, kc: usize, vc: usize) -> Id {
        make_cf(cls!("__NSDictionaryM"), kc, vc)
    }

    fn CFDictionaryCreateCopy(a: Id, d: Id) -> Id {
        copy_cf(cls!("__NSDictionaryI"), d)
    }

    fn CFDictionaryCreateMutableCopy(a: Id, max: isize, d: Id) -> Id {
        copy_cf(cls!("__NSDictionaryM"), d)
    }

    fn CFDictionaryGetCount(d: Id) -> isize {
        msg!(d, "count", () -> usize) as isize
    }

    fn CFDictionaryGetValue(d: Id, k: usize) -> usize {
        if d == 0 {
            return 0;
        }
        match table(d) {
            Some(t) => t.find(k).map_or(0, |i| t.entries[i].2),
            None => get(d, k),
        }
    }

    fn CFDictionaryContainsKey(d: Id, k: usize) -> bool {
        if d == 0 {
            return false;
        }
        match table(d) {
            Some(t) => t.find(k).is_some(),
            None => get(d, k) != 0,
        }
    }

    fn CFDictionaryGetCountOfKey(d: Id, k: usize) -> isize {
        CFDictionaryContainsKey(d, k) as isize
    }

    fn CFDictionaryContainsValue(d: Id, v: usize) -> bool {
        let k = table(d).map_or(Keep::Obj, |t| t.vals);
        pairs(d).into_iter().any(|x| k.same(x.1, v))
    }

    fn CFDictionaryGetValueIfPresent(d: Id, k: usize, o: *mut usize) -> bool {
        if d == 0 {
            return false;
        }
        let v = match table(d) {
            Some(t) => t.find(k).map(|i| t.entries[i].2),
            None => Some(get(d, k)).filter(|v| *v != 0),
        };
        if let (Some(v), false) = (v, o.is_null()) {
            *o = v;
        }
        v.is_some()
    }

    fn CFDictionaryGetKeysAndValues(d: Id, k: *mut usize, v: *mut usize) {
        for (i, x) in pairs(d).into_iter().enumerate() {
            if !k.is_null() {
                *k.add(i) = x.0;
            }
            if !v.is_null() {
                *v.add(i) = x.1;
            }
        }
    }

    fn CFDictionaryApplyFunction(d: Id, f: extern "C" fn(usize, usize, usize), c: usize) {
        for (k, v) in pairs(d) {
            f(k, v, c);
        }
    }

    fn CFDictionaryAddValue(d: Id, k: usize, v: usize) {
        if !CFDictionaryContainsKey(d, k) {
            cf_set(d, k, v);
        }
    }

    fn CFDictionarySetValue(d: Id, k: usize, v: usize) {
        cf_set(d, k, v)
    }

    fn CFDictionaryReplaceValue(d: Id, k: usize, v: usize) {
        if CFDictionaryContainsKey(d, k) {
            cf_set(d, k, v);
        }
    }

    fn CFDictionaryRemoveValue(d: Id, k: usize) {
        if table(d).is_none() {
            return msg!(d, "removeObjectForKey:", (Id) -> (), k);
        }
        change(d).remove(k);
    }

    fn CFDictionaryRemoveAllValues(d: Id) {
        msg!(d, "removeAllObjects", () -> ())
    }
}

pub fn constants(v: &mut HashMap<&'static str, usize>) {
    v.insert("__NSDictionary0__", cell(empty_dict()));
}
