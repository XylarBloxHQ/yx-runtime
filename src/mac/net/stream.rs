use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::sync::{Arc, Condvar, Mutex};

use crate::mac::foundation::{bytes, data, file_error, integer, perform_on};
use crate::mac::objc::*;
use crate::{is, msg};

pub const NOT_OPEN: usize = 0;
pub const OPEN: usize = 2;
pub const AT_END: usize = 5;
pub const CLOSED: usize = 6;
pub const FAILED: usize = 7;
const OPENED: i64 = 1;
const READABLE: i64 = 2;
const WRITABLE: i64 = 4;
const ERROR: i64 = 8;
const END: i64 = 16;

#[derive(Default)]
struct Pipe {
    state: Mutex<(std::collections::VecDeque<u8>, bool, bool)>,
    changed: Condvar,
    max: usize,
}

#[derive(Default)]
enum Ends {
    #[default]
    None,
    Data(Id, usize),
    Path(String, bool),
    File(File),
    Memory(Vec<u8>),
    Buffer(usize, usize, usize),
    Pipe(Arc<Pipe>),
}

#[derive(Default)]
struct State {
    ends: Ends,
    status: usize,
    error: Id,
    delegate: Id,
    runs: Vec<(Id, Id)>,
    told: bool,
    props: Vec<(String, Id)>,
}

#[derive(Default)]
pub struct Stream(Mutex<State>);

impl Drop for Stream {
    fn drop(&mut self) {
        let state = self.0.get_mut().unwrap();
        unsafe {
            finish(state);
            if let Ends::Data(d, _) = state.ends {
                objc_release(d);
            }
            objc_release(state.error);
            for (a, b) in &state.runs {
                objc_release(*a);
                objc_release(*b);
            }
            for p in &state.props {
                objc_release(p.1);
            }
        }
    }
}

unsafe fn finish(state: &mut State) {
    if let Ends::Pipe(pipe) = &state.ends {
        let mut g = pipe.state.lock().unwrap();
        g.1 = true;
        drop(g);
        pipe.changed.notify_all();
    }
}

unsafe fn state(o: Id) -> std::sync::MutexGuard<'static, State> {
    ivars::<Stream>(o).0.lock().unwrap()
}

unsafe fn with(o: Id, e: Ends) -> Id {
    state(o).ends = e;
    o
}

unsafe fn fail(object: Id, error: std::io::Error, path: &str, write: bool) {
    let x = objc_retain(file_error(&error, path, write));
    {
        let mut s = state(object);
        s.status = FAILED;
        objc_release(std::mem::replace(&mut s.error, x));
    }
    tell(object, ERROR);
}

unsafe fn tell(object: Id, event: i64) {
    let runs = {
        let s = state(object);
        if s.delegate == 0 {
            return;
        }
        s.runs
            .iter()
            .map(|r| (objc_retain(r.0), objc_retain(r.1)))
            .collect::<Vec<_>>()
    };
    for (l, m) in runs {
        perform_on(
            l,
            object,
            sel("_yxTell:"),
            integer(event),
            false,
            crate::mac::foundation::array(&[m]),
        );
        objc_release(l);
        objc_release(m);
    }
}

unsafe fn ready(object: Id) {
    let input = is!(object, "NSInputStream");
    {
        let mut s = state(object);
        if s.told || s.delegate == 0 || s.runs.is_empty() || s.status != OPEN && s.status != AT_END
        {
            return;
        }
        s.told = true;
    }
    tell(object, if input { READABLE } else { WRITABLE });
}

pub unsafe fn read_all(object: Id) -> Result<Vec<u8>, Id> {
    let own = msg!(object, "streamStatus", () -> usize) == NOT_OPEN;
    if own {
        msg!(object, "open", () -> ());
    }
    let mut bytes = vec![];
    let mut data = vec![0u8; 65536];
    let result = loop {
        let count = msg!(
            object,
            "read:maxLength:",
            (*mut u8, usize) -> isize,
            data.as_mut_ptr(),
            data.len()
        );
        if count > 0 {
            bytes.extend_from_slice(&data[..count as usize]);
        } else {
            break count;
        }
    };
    let e = if result < 0 {
        msg!(object, "streamError", () -> Id)
    } else {
        0
    };
    if own {
        msg!(object, "close", () -> ());
    }
    if result < 0 {
        Err(e)
    } else {
        Ok(bytes)
    }
}

unsafe fn path_of(u: Id) -> String {
    text(msg!(u, "path", () -> Id))
}

crate::classes! {
    class NSStream: NSObject [Stream] {
        + "getBoundStreamsWithBufferSize:inputStream:outputStream:" "v@:Q^@^@"
        fn(me: Id, s: Sel, n: usize, i: *mut Id, o: *mut Id) {
            let pipe = Arc::new(Pipe {
                max: n.max(1),
                ..Default::default()
            });
            if !i.is_null() {
                *i = objc_autorelease(with(create(class("NSInputStream")), Ends::Pipe(pipe.clone())));
            }
            if !o.is_null() {
                *o = objc_autorelease(with(create(class("NSOutputStream")), Ends::Pipe(pipe)));
            }
        }

        - "open" "v@:"
        fn(me: Id, s: Sel) {
            let path = {
                let mut s = state(me);
                if s.status != NOT_OPEN {
                    return;
                }
                s.status = OPEN;
                if let Ends::Path(p, add) = &s.ends {
                    Some((p.clone(), *add))
                } else {
                    None
                }
            };
            if let Some((p, add)) = path {
                let f = if is!(me, "NSInputStream") {
                    File::open(&p)
                } else {
                    File::options()
                        .create(true)
                        .write(true)
                        .append(add)
                        .truncate(!add)
                        .open(&p)
                };
                match f {
                    Ok(f) => state(me).ends = Ends::File(f),
                    Err(e) => return fail(me, e, &p, !is!(me, "NSInputStream")),
                }
            }
            tell(me, OPENED);
            ready(me);
        }

        - "close" "v@:"
        fn(me: Id, s: Sel) {
            let mut s = state(me);
            s.status = CLOSED;
            finish(&mut s);
            if let Ends::File(_) = s.ends {
                s.ends = Ends::None;
            }
        }

        - "delegate" "@@:"
        fn(me: Id, s: Sel) -> Id {
            state(me).delegate
        }

        - "setDelegate:" "v@:@"
        fn(me: Id, s: Sel, d: Id) {
            state(me).delegate = d;
            ready(me);
        }

        - "scheduleInRunLoop:forMode:" "v@:@@"
        fn(me: Id, s: Sel, l: Id, m: Id) {
            {
                let mut s = state(me);
                s.runs.push((objc_retain(l), objc_retain(m)));
            }
            ready(me);
        }

        - "removeFromRunLoop:forMode:" "v@:@@"
        fn(me: Id, s: Sel, l: Id, m: Id) {
            let old = {
                let mut s = state(me);
                let i = s
                    .runs
                    .iter()
                    .position(|r| r.0 == l && msg!(r.1, "isEqual:", (Id) -> i8, m) != 0);
                i.map(|i| s.runs.remove(i))
            };
            if let Some((a, b)) = old {
                objc_release(a);
                objc_release(b);
            }
        }

        - "propertyForKey:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            let key = text(k);
            let mut s = state(me);
            if let Some(p) = s.props.iter().find(|p| p.0 == key) {
                return p.1;
            }
            match (&key[..], &mut s.ends) {
                ("NSStreamDataWrittenToMemoryStreamKey", Ends::Memory(v)) => data(v),
                ("NSStreamFileCurrentOffsetKey", Ends::File(f)) => {
                    f.stream_position().map_or(0, |p| integer(p as i64))
                }
                _ => 0,
            }
        }

        - "setProperty:forKey:" "c@:@@"
        fn(me: Id, s: Sel, v: Id, k: Id) -> i32 {
            let key = text(k);
            let mut s = state(me);
            if key == "NSStreamFileCurrentOffsetKey" {
                return if let Ends::File(f) = &mut s.ends {
                    f.seek(SeekFrom::Start(msg!(v, "longLongValue", () -> i64) as u64))
                        .is_ok() as i32
                } else {
                    0
                };
            }
            let old = s
                .props
                .iter()
                .position(|p| p.0 == key)
                .map(|i| s.props.remove(i));
            if v != 0 {
                s.props.push((key, objc_retain(v)));
            }
            drop(s);
            if let Some(o) = old {
                objc_release(o.1);
            }
            1
        }

        - "streamStatus" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            state(me).status
        }

        - "streamError" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let e = state(me).error;
            objc_autorelease(objc_retain(e))
        }

        - "_yxTell:" "v@:@"
        fn(me: Id, s: Sel, e: Id) {
            let e = msg!(e, "longLongValue", () -> i64);
            let object = {
                let mut s = state(me);
                if e == READABLE || e == WRITABLE {
                    s.told = false;
                }
                if s.status == CLOSED {
                    return;
                }
                s.delegate
            };
            if object == 0 {
                return;
            }

            let e = if e == READABLE && msg!(me, "hasBytesAvailable", () -> i8) == 0 {
                if state(me).status == AT_END {
                    END
                } else {
                    return;
                }
            } else {
                e
            };
            if responds(object, "stream:handleEvent:") {
                msg!(object, "stream:handleEvent:", (Id, usize) -> (), me, e as usize);
            }
        }
    }

    class NSInputStream: NSStream [()] {
        + "inputStreamWithData:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            objc_autorelease(msg!(
                msg!(me, "alloc", () -> Id),
                "initWithData:",
                (Id) -> Id,
                d
            ))
        }

        + "inputStreamWithFileAtPath:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            objc_autorelease(msg!(
                msg!(me, "alloc", () -> Id),
                "initWithFileAtPath:",
                (Id) -> Id,
                p
            ))
        }

        + "inputStreamWithURL:" "@@:@"
        fn(me: Id, s: Sel, u: Id) -> Id {
            objc_autorelease(msg!(
                msg!(me, "alloc", () -> Id),
                "initWithURL:",
                (Id) -> Id,
                u
            ))
        }

        - "initWithData:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            let c = msg!(d, "copy", () -> Id);
            with(me, Ends::Data(c, 0))
        }

        - "initWithFileAtPath:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            if p == 0 {
                objc_release(me);
                return 0;
            }
            with(me, Ends::Path(text(p), false))
        }

        - "initWithURL:" "@@:@"
        fn(me: Id, s: Sel, u: Id) -> Id {
            if u == 0 || msg!(u, "isFileURL", () -> i8) == 0 {
                objc_release(me);
                return 0;
            }
            with(me, Ends::Path(path_of(u), false))
        }

        - "read:maxLength:" "q@:*Q"
        fn(me: Id, s: Sel, to: *mut u8, n: usize) -> isize {
            let mut s = state(me);
            match s.status {
                OPEN => {}
                AT_END => return 0,
                _ => return -1,
            }
            if n == 0 {
                return 0;
            }
            let to = std::slice::from_raw_parts_mut(to, n);
            let r = match &mut s.ends {
                Ends::Data(d, at) => {
                    let byte = &bytes(*d)[*at..];
                    let n = byte.len().min(n);
                    to[..n].copy_from_slice(&byte[..n]);
                    *at += n;
                    Ok(n)
                }
                Ends::File(file) => loop {
                    match file.read(to) {
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                        r => break r,
                    }
                },
                Ends::Pipe(pipe) => {
                    let p = pipe.clone();
                    drop(s);
                    let mut g = p.state.lock().unwrap();
                    while g.0.is_empty() && !g.1 {
                        g = p.changed.wait(g).unwrap();
                    }
                    let n = g.0.len().min(n);
                    for (t, b) in to.iter_mut().zip(g.0.drain(..n)) {
                        *t = b;
                    }
                    drop(g);
                    p.changed.notify_all();
                    s = state(me);
                    Ok(n)
                }
                _ => Ok(0),
            };
            match r {
                Ok(0) => {
                    s.status = AT_END;
                    drop(s);
                    tell(me, END);
                    0
                }
                Ok(n) => {
                    drop(s);
                    ready(me);
                    n as isize
                }
                Err(error) => {
                    drop(s);
                    fail(me, error, "", false);
                    -1
                }
            }
        }

        - "getBuffer:length:" "c@:^*^Q"
        fn(me: Id, s: Sel, b: *mut usize, n: *mut usize) -> i32 {
            let s = state(me);
            if let (OPEN, Ends::Data(d, at)) = (s.status, &s.ends) {
                let byte = &bytes(*d)[*at..];
                *b = byte.as_ptr() as usize;
                *n = byte.len();
                1
            } else {
                0
            }
        }

        - "hasBytesAvailable" "c@:"
        fn(me: Id, s: Sel) -> i32 {
            let mut s = state(me);
            if s.status != OPEN {
                return 0;
            }
            let more = match &mut s.ends {
                Ends::Data(d, at) => *at < bytes(*d).len(),
                Ends::File(f) => match (f.stream_position(), f.metadata()) {
                    (Ok(p), Ok(m)) if m.is_file() => p < m.len(),
                    _ => true,
                },
                Ends::Pipe(pipe) => {
                    let state = pipe.state.lock().unwrap();
                    if state.0.is_empty() && !state.1 {
                        return 0;
                    }
                    !state.0.is_empty()
                }
                _ => false,
            };
            if !more {
                s.status = AT_END;
            }
            more as i32
        }
    }

    class NSOutputStream: NSStream [()] {
        + "outputStreamToMemory" "@@:"
        fn(me: Id, s: Sel) -> Id {
            objc_autorelease(msg!(msg!(me, "alloc", () -> Id), "initToMemory", () -> Id))
        }

        + "outputStreamToBuffer:capacity:" "@@:*Q"
        fn(me: Id, s: Sel, b: usize, n: usize) -> Id {
            objc_autorelease(msg!(
                msg!(me, "alloc", () -> Id),
                "initToBuffer:capacity:",
                (usize, usize) -> Id,
                b,
                n
            ))
        }

        + "outputStreamToFileAtPath:append:" "@@:@c"
        fn(me: Id, s: Sel, p: Id, a: i8) -> Id {
            objc_autorelease(msg!(
                msg!(me, "alloc", () -> Id),
                "initToFileAtPath:append:",
                (Id, i8) -> Id,
                p,
                a
            ))
        }

        + "outputStreamWithURL:append:" "@@:@c"
        fn(me: Id, s: Sel, u: Id, a: i8) -> Id {
            objc_autorelease(msg!(
                msg!(me, "alloc", () -> Id),
                "initWithURL:append:",
                (Id, i8) -> Id,
                u,
                a
            ))
        }

        - "initToMemory" "@@:"
        fn(me: Id, s: Sel) -> Id {
            with(me, Ends::Memory(vec![]))
        }

        - "initToBuffer:capacity:" "@@:*Q"
        fn(me: Id, s: Sel, b: usize, n: usize) -> Id {
            with(me, Ends::Buffer(b, n, 0))
        }

        - "initToFileAtPath:append:" "@@:@c"
        fn(me: Id, s: Sel, p: Id, a: i8) -> Id {
            if p == 0 {
                objc_release(me);
                return 0;
            }
            with(me, Ends::Path(text(p), a != 0))
        }

        - "initWithURL:append:" "@@:@c"
        fn(me: Id, s: Sel, u: Id, a: i8) -> Id {
            if u == 0 || msg!(u, "isFileURL", () -> i8) == 0 {
                objc_release(me);
                return 0;
            }
            with(me, Ends::Path(path_of(u), a != 0))
        }

        - "write:maxLength:" "q@:*Q"
        fn(me: Id, s: Sel, from: *const u8, count: usize) -> isize {
            let mut s = state(me);
            if s.status != OPEN {
                return -1;
            }
            let from = if count == 0 {
                &[][..]
            } else {
                std::slice::from_raw_parts(from, count)
            };
            let r = match &mut s.ends {
                Ends::Memory(bytes) => {
                    bytes.extend_from_slice(from);
                    Ok(count)
                }
                Ends::Buffer(b, max, at) => {
                    let k = count.min(*max - *at);
                    std::ptr::copy_nonoverlapping(from.as_ptr(), (*b + *at) as *mut u8, k);
                    *at += k;
                    Ok(k)
                }
                Ends::File(f) => f.write_all(from).map(|_| count),
                Ends::Pipe(pipe) => {
                    let p = pipe.clone();
                    drop(s);
                    let mut g = p.state.lock().unwrap();
                    while g.0.len() >= p.max && !g.1 {
                        g = p.changed.wait(g).unwrap();
                    }
                    let k = if g.1 { 0 } else { count.min(p.max - g.0.len()) };
                    g.0.extend(&from[..k]);
                    drop(g);
                    p.changed.notify_all();
                    s = state(me);
                    Ok(k)
                }
                _ => Ok(0),
            };
            match r {
                Ok(k) => {
                    if k == 0 && count > 0 {
                        s.status = AT_END;
                    }
                    drop(s);
                    ready(me);
                    k as isize
                }
                Err(error) => {
                    drop(s);
                    fail(me, error, "", true);
                    -1
                }
            }
        }

        - "hasSpaceAvailable" "c@:"
        fn(me: Id, s: Sel) -> i32 {
            let s = state(me);
            (s.status == OPEN
                && match &s.ends {
                    Ends::Buffer(_, n, at) => at < n,
                    Ends::Pipe(pipe) => {
                        let g = pipe.state.lock().unwrap();
                        g.0.len() < pipe.max && !g.1
                    }
                    Ends::None => false,
                    _ => true,
                }) as i32
        }
    }
}

pub fn constants(map: &mut std::collections::HashMap<&'static str, usize>) {
    string_constants(
        map,
        "NSStreamDataWrittenToMemoryStreamKey NSStreamFileCurrentOffsetKey \
         NSStreamSocketSecurityLevelKey NSStreamNetworkServiceType \
         NSStreamSOCKSProxyConfigurationKey",
    );
}
