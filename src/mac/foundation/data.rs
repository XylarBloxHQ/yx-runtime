use std::cell::UnsafeCell;

use super::base::CFAllocatorDeallocate;
use super::*;

enum Store {
    Own(Vec<u8>),
    Raw(usize, usize, Done),
}

enum Done {
    Nothing,
    Free,
    Block(Id),
    Allocator(Id),
}

pub struct DataVars(UnsafeCell<Store>);

impl Default for DataVars {
    fn default() -> Self {
        DataVars(UnsafeCell::new(Store::Own(vec![])))
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        if let Store::Raw(p, n, done) = self {
            unsafe {
                match done {
                    Done::Nothing => {}
                    Done::Free => crate::mac::free(*p),
                    Done::Block(b) => {
                        crate::call_block!(*b, (usize, usize) -> (), *p, *n);
                        objc_release(*b);
                    }
                    Done::Allocator(a) => {
                        CFAllocatorDeallocate(*a, *p);
                        objc_release(*a);
                    }
                }
            }
        }
    }
}

unsafe fn put(object: Id, s: Store) -> Id {
    if let Some(d) = try_ivars::<DataVars>(object) {
        *d.0.get() = s;
    }
    object
}

pub fn own(v: Vec<u8>) -> Id {
    unsafe { auto(put(create(cls!("__NSDataI")), Store::Own(v))) }
}

pub fn data(b: &[u8]) -> Id {
    own(b.to_vec())
}

pub unsafe fn bytes(object: Id) -> &'static [u8] {
    if object == 0 {
        return &[];
    }
    match try_ivars::<DataVars>(object).map(|d| &*d.0.get()) {
        Some(Store::Own(v)) => &*(v.as_slice() as *const [u8]),
        Some(Store::Raw(p, n, _)) => raw(*p, *n),
        None => {
            let (p, n) = (
                msg!(object, "bytes", () -> usize),
                msg!(object, "length", () -> usize),
            );
            raw(p, n)
        }
    }
}

unsafe fn change(object: Id) -> &'static mut Vec<u8> {
    let d = &mut *ivars::<DataVars>(object).0.get();
    if let Store::Raw(p, n, _) = d {
        let v = raw(*p, *n).to_vec();
        *d = Store::Own(v);
    }
    match d {
        Store::Own(v) => v,
        _ => unreachable!(),
    }
}

unsafe fn fresh(c: Class, s: Store) -> Id {
    auto(put(msg!(c, "alloc", () -> Id), s))
}

unsafe fn span(range: Range, count: usize, what: &str) {
    if range.at > count || range.length > count - range.at {
        raise(
            "NSRangeException",
            &format!(
                "*** {what}: range {{{}, {}}} exceeds data length {count}",
                range.at, range.length
            ),
        );
    }
}

unsafe fn read(p: Id, err: usize) -> Option<Vec<u8>> {
    let path = text(p);
    match std::fs::read(&path) {
        Ok(v) => Some(v),
        Err(error) => {
            put_error(err, || file_error(&error, &path, false));
            None
        }
    }
}

unsafe fn opened(c: Class, p: Id, err: usize) -> Id {
    read(p, err).map_or(0, |v| fresh(c, Store::Own(v)))
}

unsafe fn init(me: Id, pointer: Id, err: usize) -> Id {
    match read(pointer, err) {
        Some(v) => put(me, Store::Own(v)),
        None => {
            objc_release(me);
            0
        }
    }
}

unsafe fn path(u: Id) -> Id {
    msg!(u, "path", () -> Id)
}

pub fn base64(bytes: &[u8], o: usize) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let line = if o & 1 != 0 {
        64
    } else if o & 2 != 0 {
        76
    } else {
        usize::MAX
    };
    let end = match o & 48 {
        16 => "\r",
        32 => "\n",
        _ => "\r\n",
    };
    let mut text = String::with_capacity(bytes.len() * 4 / 3 + 4);
    let mut n = 0;
    for data in bytes.chunks(3) {
        if n == line {
            text.push_str(end);
            n = 0;
        }
        let value = (data[0] as u32) << 16
            | (*data.get(1).unwrap_or(&0) as u32) << 8
            | *data.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            text.push(if i <= data.len() {
                T[(value >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
        n += 4;
    }
    text
}

pub fn from_base64(bytes: &[u8], skip: bool) -> Option<Vec<u8>> {
    let (mut out, mut value, mut number, mut pad) =
        (Vec::with_capacity(bytes.len() * 3 / 4), 0u32, 0, 0);
    for letter in bytes {
        let x = match letter {
            b'A'..=b'Z' => letter - 65,
            b'a'..=b'z' => letter - 71,
            b'0'..=b'9' => letter + 4,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                pad += 1;
                continue;
            }
            _ if skip => continue,
            _ => return None,
        };
        if pad > 0 {
            return None;
        }
        value = value << 6 | x as u32;
        number += 1;
        if number == 4 {
            out.extend([(value >> 16) as u8, (value >> 8) as u8, value as u8]);
            value = 0;
            number = 0;
        }
    }
    match (number, pad) {
        (0, 0) => {}
        (2, 2) => out.push((value >> 4) as u8),
        (3, 1) => out.extend([(value >> 10) as u8, (value >> 2) as u8]),
        _ => return None,
    }
    Some(out)
}

crate::classes! {
    class NSData: NSObject [()] {
        + "allocWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            create(if me == cls!("NSData") {
                cls!("__NSDataI")
            } else if me == cls!("NSMutableData") {
                cls!("__NSDataM")
            } else {
                me
            })
        }

        + "data" "@@:"
        fn(me: Id, s: Sel) -> Id {
            fresh(me, Store::Own(vec![]))
        }

        + "dataWithBytes:length:" "@@:r^vQ"
        fn(me: Id, s: Sel, p: usize, n: usize) -> Id {
            fresh(me, Store::Own(raw(p, n).to_vec()))
        }

        + "dataWithBytesNoCopy:length:" "@@:^vQ"
        fn(me: Id, s: Sel, p: usize, n: usize) -> Id {
            fresh(me, Store::Raw(p, n, Done::Free))
        }

        + "dataWithBytesNoCopy:length:freeWhenDone:" "@@:^vQc"
        fn(me: Id, s: Sel, p: usize, n: usize, f: i8) -> Id {
            fresh(
                me,
                Store::Raw(p, n, if f != 0 { Done::Free } else { Done::Nothing }),
            )
        }

        + "dataWithData:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            fresh(me, Store::Own(bytes(d).to_vec()))
        }

        + "dataWithContentsOfFile:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            opened(me, p, 0)
        }

        + "dataWithContentsOfFile:options:error:" "@@:@Q^@"
        fn(me: Id, s: Sel, p: Id, o: usize, e: usize) -> Id {
            opened(me, p, e)
        }

        + "dataWithContentsOfURL:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            opened(me, path(p), 0)
        }

        + "dataWithContentsOfURL:options:error:" "@@:@Q^@"
        fn(me: Id, s: Sel, p: Id, o: usize, e: usize) -> Id {
            opened(me, path(p), e)
        }

        + "dataWithContentsOfMappedFile:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            opened(me, p, 0)
        }

        + "supportsSecureCoding" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        - "initWithBytes:length:" "@@:r^vQ"
        fn(me: Id, s: Sel, p: usize, n: usize) -> Id {
            put(me, Store::Own(raw(p, n).to_vec()))
        }

        - "initWithBytesNoCopy:length:" "@@:^vQ"
        fn(me: Id, s: Sel, p: usize, n: usize) -> Id {
            put(me, Store::Raw(p, n, Done::Free))
        }

        - "initWithBytesNoCopy:length:freeWhenDone:" "@@:^vQc"
        fn(me: Id, s: Sel, p: usize, n: usize, f: i8) -> Id {
            put(
                me,
                Store::Raw(p, n, if f != 0 { Done::Free } else { Done::Nothing }),
            )
        }

        - "initWithBytesNoCopy:length:deallocator:" "@@:^vQ@?"
        fn(me: Id, s: Sel, p: usize, n: usize, b: Id) -> Id {
            put(
                me,
                Store::Raw(
                    p,
                    n,
                    if b != 0 {
                        Done::Block(_Block_copy(b))
                    } else {
                        Done::Nothing
                    },
                ),
            )
        }

        - "initWithData:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            put(me, Store::Own(bytes(d).to_vec()))
        }

        - "initWithContentsOfFile:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            init(me, p, 0)
        }

        - "initWithContentsOfFile:options:error:" "@@:@Q^@"
        fn(me: Id, s: Sel, p: Id, o: usize, e: usize) -> Id {
            init(me, p, e)
        }

        - "initWithContentsOfURL:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            init(me, path(p), 0)
        }

        - "initWithContentsOfURL:options:error:" "@@:@Q^@"
        fn(me: Id, s: Sel, p: Id, o: usize, e: usize) -> Id {
            init(me, path(p), e)
        }

        - "initWithBase64EncodedString:options:" "@@:@Q"
        fn(me: Id, s: Sel, t: Id, o: usize) -> Id {
            match from_base64(chars(t).str().as_bytes(), o & 1 != 0) {
                Some(v) => put(me, Store::Own(v)),
                None => {
                    objc_release(me);
                    0
                }
            }
        }

        - "initWithBase64EncodedData:options:" "@@:@Q"
        fn(me: Id, s: Sel, d: Id, o: usize) -> Id {
            match from_base64(bytes(d), o & 1 != 0) {
                Some(v) => put(me, Store::Own(v)),
                None => {
                    objc_release(me);
                    0
                }
            }
        }

        - "length" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            if try_ivars::<DataVars>(me).is_none() {
                return 0;
            }
            bytes(me).len()
        }

        - "bytes" "r^v@:"
        fn(me: Id, s: Sel) -> usize {
            if try_ivars::<DataVars>(me).is_none() {
                return 0;
            }
            let data = bytes(me);
            if data.is_empty() {
                c"".as_ptr() as usize
            } else {
                data.as_ptr() as usize
            }
        }

        - "getBytes:" "v@:^v"
        fn(me: Id, s: Sel, p: *mut u8) {
            let b = bytes(me);
            std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
        }

        - "getBytes:length:" "v@:^vQ"
        fn(me: Id, s: Sel, p: *mut u8, n: usize) {
            let b = bytes(me);
            std::ptr::copy_nonoverlapping(b.as_ptr(), p, n.min(b.len()));
        }

        - "getBytes:range:" "v@:^v{_NSRange=QQ}"
        fn(me: Id, s: Sel, p: *mut u8, r: Range) {
            let b = bytes(me);
            span(r, b.len(), "-[NSData getBytes:range:]");
            std::ptr::copy_nonoverlapping(b[r.at..].as_ptr(), p, r.length);
        }

        - "subdataWithRange:" "@@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) -> Id {
            let b = bytes(me);
            span(r, b.len(), "-[NSData subdataWithRange:]");
            data(&b[r.at..r.at + r.length])
        }

        - "rangeOfData:options:range:" "{_NSRange=QQ}@:@Q{_NSRange=QQ}"
        fn(me: Id, s: Sel, d: Id, o: usize, r: Range) -> Range {
            let (data, n) = (bytes(me), bytes(d));
            span(r, data.len(), "-[NSData rangeOfData:options:range:]");
            if n.is_empty() || n.len() > r.length {
                return NONE;
            }
            let hay = &data[r.at..r.at + r.length];
            let hit = if o & 2 != 0 {
                let at = if o & 1 != 0 { hay.len() - n.len() } else { 0 };
                Some(at).filter(|a| hay[*a..].starts_with(n))
            } else if o & 1 != 0 {
                hay.windows(n.len()).rposition(|w| w == n)
            } else {
                hay.windows(n.len()).position(|w| w == n)
            };
            hit.map_or(NONE, |i| Range {
                at: r.at + i,
                length: n.len(),
            })
        }

        - "enumerateByteRangesUsingBlock:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            let data = bytes(me);
            let mut stop = 0u8;
            crate::call_block!(
                b,
                (*const u8, Range, *mut u8) -> (),
                data.as_ptr(),
                Range { at: 0, length: data.len() },
                &mut stop
            );
        }

        - "isEqualToData:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            o != 0 && bytes(me) == bytes(o)
        }

        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            me == o || is!(o, "NSData") && bytes(me) == bytes(o)
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            let data = bytes(me);
            data.iter()
                .take(80)
                .fold(data.len(), |h: usize, c| h.wrapping_mul(31) ^ *c as usize)
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let data = bytes(me);
            let hex = |b: &[u8]| {
                b.chunks(4)
                    .map(|c| c.iter().map(|x| format!("{x:02x}")).collect::<String>())
                    .collect::<Vec<_>>()
                    .join(if bytes(me).len() > 24 { " " } else { "" })
            };
            string(&if data.len() > 24 {
                format!(
                    "{{length = {}, bytes = 0x{} ... {} }}",
                    data.len(),
                    hex(&data[..16]),
                    hex(&data[data.len() - 8..])
                )
            } else {
                format!("{{length = {}, bytes = 0x{}}}", data.len(), hex(data))
            })
        }

        - "base64EncodedStringWithOptions:" "@@:Q"
        fn(me: Id, s: Sel, o: usize) -> Id {
            string(&base64(bytes(me), o))
        }

        - "base64EncodedDataWithOptions:" "@@:Q"
        fn(me: Id, s: Sel, o: usize) -> Id {
            own(base64(bytes(me), o).into_bytes())
        }

        - "writeToFile:atomically:" "c@:@c"
        fn(me: Id, s: Sel, p: Id, a: i8) -> bool {
            write_file(&text(p), bytes(me), a != 0, 0)
        }

        - "writeToFile:options:error:" "c@:@Q^@"
        fn(me: Id, s: Sel, p: Id, o: usize, e: usize) -> bool {
            save(me, &text(p), o, e)
        }

        - "writeToURL:atomically:" "c@:@c"
        fn(me: Id, s: Sel, p: Id, a: i8) -> bool {
            write_file(&text(path(p)), bytes(me), a != 0, 0)
        }

        - "writeToURL:options:error:" "c@:@Q^@"
        fn(me: Id, s: Sel, p: Id, o: usize, e: usize) -> bool {
            save(me, &text(path(p)), o, e)
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            if isa(me) == cls!("__NSDataI") {
                objc_retain(me)
            } else {
                objc_retain(data(bytes(me)))
            }
        }

        - "mutableCopyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            put(create(cls!("__NSDataM")), Store::Own(bytes(me).to_vec()))
        }

        - "classForCoder" "#@:"
        fn(me: Id, s: Sel) -> Class {
            if is!(me, "NSMutableData") {
                cls!("NSMutableData")
            } else {
                cls!("NSData")
            }
        }

        - "encodeWithCoder:" "v@:@"
        fn(me: Id, s: Sel, c: Id) {
            msg!(
                c,
                "encodeObject:forKey:",
                (Id, Id) -> (),
                me,
                cfstr("NS.data")
            );
        }

        - "initWithCoder:" "@@:@"
        fn(me: Id, s: Sel, c: Id) -> Id {
            put(
                me,
                Store::Own(
                    bytes(msg!(c, "decodeObjectForKey:", (Id) -> Id, cfstr("NS.data"))).to_vec(),
                ),
            )
        }
    }

    class NSMutableData: NSData [()] {
        + "dataWithCapacity:" "@@:Q"
        fn(me: Id, s: Sel, n: usize) -> Id {
            fresh(me, Store::Own(Vec::with_capacity(n.min(1 << 28))))
        }

        + "dataWithLength:" "@@:Q"
        fn(me: Id, s: Sel, n: usize) -> Id {
            fresh(me, Store::Own(vec![0; n]))
        }

        - "initWithCapacity:" "@@:Q"
        fn(me: Id, s: Sel, n: usize) -> Id {
            put(me, Store::Own(Vec::with_capacity(n.min(1 << 28))))
        }

        - "initWithLength:" "@@:Q"
        fn(me: Id, s: Sel, n: usize) -> Id {
            put(me, Store::Own(vec![0; n]))
        }

        - "mutableBytes" "^v@:"
        fn(me: Id, s: Sel) -> usize {
            let bytes = change(me);
            if bytes.is_empty() {
                bytes.reserve(1);
            }
            bytes.as_mut_ptr() as usize
        }

        - "setLength:" "v@:Q"
        fn(me: Id, s: Sel, n: usize) {
            change(me).resize(n, 0);
        }

        - "increaseLengthBy:" "v@:Q"
        fn(me: Id, s: Sel, n: usize) {
            let v = change(me);
            v.resize(v.len() + n, 0);
        }

        - "appendBytes:length:" "v@:r^vQ"
        fn(me: Id, s: Sel, p: usize, n: usize) {
            let bytes = change(me);
            let data = raw(p, n);
            if bytes.as_ptr_range().contains(&data.as_ptr()) {
                let b = data.to_vec();
                bytes.extend(b);
            } else {
                bytes.extend_from_slice(data);
            }
        }

        - "appendData:" "v@:@"
        fn(me: Id, s: Sel, d: Id) {
            if d == me {
                let b = bytes(d).to_vec();
                change(me).extend(b);
            } else {
                change(me).extend_from_slice(bytes(d));
            }
        }

        - "setData:" "v@:@"
        fn(me: Id, s: Sel, d: Id) {
            let b = bytes(d).to_vec();
            *change(me) = b;
        }

        - "resetBytesInRange:" "v@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) {
            let bytes = change(me);
            if r.at > bytes.len() {
                span(r, bytes.len(), "-[NSMutableData resetBytesInRange:]");
            }
            if r.at + r.length > bytes.len() {
                bytes.resize(r.at + r.length, 0);
            }
            bytes[r.at..r.at + r.length].fill(0);
        }

        - "replaceBytesInRange:withBytes:" "v@:{_NSRange=QQ}r^v"
        fn(me: Id, s: Sel, r: Range, p: usize) {
            let bytes = raw(p, r.length).to_vec();
            let data = change(me);
            if r.at > data.len() {
                span(
                    r,
                    data.len(),
                    "-[NSMutableData replaceBytesInRange:withBytes:]",
                );
            }
            let e = (r.at + r.length).min(data.len());
            data.splice(r.at..e, bytes);
        }

        - "replaceBytesInRange:withBytes:length:" "v@:{_NSRange=QQ}r^vQ"
        fn(me: Id, s: Sel, r: Range, p: usize, n: usize) {
            let bytes = if p == 0 {
                vec![0; n]
            } else {
                raw(p, n).to_vec()
            };
            let data = change(me);
            span(
                r,
                data.len(),
                "-[NSMutableData replaceBytesInRange:withBytes:length:]",
            );
            data.splice(r.at..r.at + r.length, bytes);
        }
    }

    class __NSDataI: NSData [DataVars] {}

    class __NSDataM: NSMutableData [DataVars] {}
}

unsafe fn save(me: Id, path: &str, o: usize, e: usize) -> bool {
    if o & 2 != 0 && std::path::Path::new(path).exists() {
        put_error(e, || {
            file_error(&std::io::Error::from_raw_os_error(17), path, true)
        });
        return false;
    }
    write_file(path, bytes(me), o & 1 != 0, e)
}

crate::apis_c! {
    fn CFDataCreate(a: Id, p: usize, n: isize) -> Id {
        put(
            create(cls!("__NSDataI")),
            Store::Own(raw(p, n.max(0) as usize).to_vec()),
        )
    }

    fn CFDataCreateWithBytesNoCopy(a: Id, p: usize, n: isize, d: Id) -> Id {
        put(
            create(cls!("__NSDataI")),
            Store::Raw(p, n.max(0) as usize, Done::Allocator(objc_retain(d))),
        )
    }

    fn CFDataCreateCopy(a: Id, d: Id) -> Id {
        copy(d)
    }

    fn CFDataCreateMutable(a: Id, max: isize) -> Id {
        create(cls!("__NSDataM"))
    }

    fn CFDataCreateMutableCopy(a: Id, max: isize, d: Id) -> Id {
        msg!(d, "mutableCopyWithZone:", (usize) -> Id, 0)
    }

    fn CFDataGetLength(d: Id) -> isize {
        bytes(d).len() as isize
    }

    fn CFDataGetBytePtr(d: Id) -> usize {
        msg!(d, "bytes", () -> usize)
    }

    fn CFDataGetMutableBytePtr(d: Id) -> usize {
        msg!(d, "mutableBytes", () -> usize)
    }

    fn CFDataGetBytes(d: Id, r: Range, p: *mut u8) {
        msg!(d, "getBytes:range:", (*mut u8, Range) -> (), p, r)
    }

    fn CFDataSetLength(d: Id, n: isize) {
        msg!(d, "setLength:", (usize) -> (), n.max(0) as usize)
    }

    fn CFDataIncreaseLength(d: Id, n: isize) {
        msg!(d, "increaseLengthBy:", (usize) -> (), n.max(0) as usize)
    }

    fn CFDataAppendBytes(d: Id, p: usize, n: isize) {
        msg!(
            d,
            "appendBytes:length:",
            (usize, usize) -> (),
            p,
            n.max(0) as usize
        )
    }

    fn CFDataReplaceBytes(d: Id, r: Range, p: usize, n: isize) {
        msg!(
            d,
            "replaceBytesInRange:withBytes:length:",
            (Range, usize, usize) -> (),
            r,
            p,
            n.max(0) as usize
        )
    }

    fn CFDataDeleteBytes(d: Id, r: Range) {
        msg!(
            d,
            "replaceBytesInRange:withBytes:length:",
            (Range, usize, usize) -> (),
            r,
            0,
            0
        )
    }

    fn CFDataFind(d: Id, w: Id, r: Range, o: usize) -> Range {
        let x = msg!(
            d,
            "rangeOfData:options:range:",
            (Id, usize, Range) -> Range,
            w,
            o,
            r
        );
        if x.at == NOT_FOUND {
            Range {
                at: usize::MAX,
                length: 0,
            }
        } else {
            x
        }
    }
}
