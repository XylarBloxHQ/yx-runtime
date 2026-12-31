use std::collections::HashSet;
use std::ffi::CString;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::*;
use crate::library::c;
use crate::mac::api;

extern "C" {
    fn inotify_init1(f: i32) -> i32;
    fn inotify_add_watch(f: i32, p: *const std::ffi::c_char, m: u32) -> i32;
    fn inotify_rm_watch(f: i32, w: i32) -> i32;

    #[link_name = "read"]
    fn libc_read(f: i32, b: *mut u8, n: usize) -> isize;
}

const MODIFY: u32 = 2;
const ATTRIB: u32 = 4;
const FROM: u32 = 0x40;
const TO: u32 = 0x80;
const CREATE: u32 = 0x100;
const DELETE: u32 = 0x200;
const SELF: u32 = 0xc00;
const OVERFLOW: u32 = 0x4000;
const IGNORED: u32 = 0x8000;
const DIR: u32 = 0x4000_0000;
const SCAN: u32 = 1;
const LOST: u32 = 4;
const HISTORY_DONE: u32 = 0x10;
const ROOT: u32 = 0x20;
const CREATED: u32 = 0x100;
const REMOVED: u32 = 0x200;
const META: u32 = 0x400;
const RENAMED: u32 = 0x800;
const MODIFIED: u32 = 0x1000;
const IS_FILE: u32 = 0x10000;
const IS_DIR: u32 = 0x20000;
const IS_LINK: u32 = 0x40000;
const AS_CF: u32 = 1;
const WATCH_ROOT: u32 = 4;
const FILES: u32 = 0x10;

#[derive(Default)]
struct Watch {
    fd: Option<Arc<OwnedFd>>,
    dirs: HashMap<i32, PathBuf>,
    wait: HashSet<i32>,
    missing: Vec<PathBuf>,
    found: Vec<(PathBuf, u32)>,
    late: bool,
    run: u64,
    queue: Id,
    runloop: Id,
    source: Id,
    token: u64,
    back: [usize; 3],
    roots: Vec<PathBuf>,
    flags: u32,
    latency: f64,
    since: u64,
    last: u64,
}

#[derive(Default)]
pub struct Stream(Mutex<Watch>);

impl Drop for Stream {
    fn drop(&mut self) {
        unsafe {
            let w = self.0.get_mut().unwrap();
            objc_release(w.queue);
            objc_release(w.runloop);
            if w.back[2] != 0 {
                std::mem::transmute::<usize, extern "C" fn(usize)>(w.back[2])(w.back[1]);
            }
        }
    }
}

crate::classes! {
    class __NSCFEventStream: NSObject [Stream] {}
}

fn state(s: Id) -> std::sync::MutexGuard<'static, Watch> {
    unsafe { ivars::<Stream>(s).0.lock().unwrap() }
}

fn number_after(count: u64) -> u64 {
    static L: Mutex<u64> = Mutex::new(0);
    let mut l = L.lock().unwrap();
    if *l == 0 {
        *l = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_micros() as u64);
    }
    *l += count;
    *l
}

fn kind(path: &Path) -> u32 {
    std::fs::symlink_metadata(path).map_or(0, |info| {
        if info.is_dir() {
            IS_DIR
        } else if info.is_symlink() {
            IS_LINK
        } else {
            IS_FILE
        }
    })
}

impl Watch {
    fn add(&mut self, path: &Path) -> Option<i32> {
        let raw_fd = self.fd.as_ref()?.as_raw_fd();
        let name = CString::new(path.as_os_str().as_bytes()).ok()?;
        let w = unsafe {
            inotify_add_watch(
                raw_fd,
                name.as_ptr(),
                MODIFY | ATTRIB | FROM | TO | CREATE | DELETE | SELF | 0x0200_0000,
            )
        };
        if w < 0 {
            if std::io::Error::last_os_error().raw_os_error() == Some(28) {
                crate::partly!(
                    "Linux allows no more watched folders (fs.inotify.max_user_watches), so some \
                     changes of files go unnoticed"
                );
            }
            return None;
        }
        self.dirs.insert(w, path.into());
        Some(w)
    }

    fn tree(&mut self, path: &Path, new: bool) {
        let mut paths = vec![path.to_path_buf()];
        while let Some(p) = paths.pop() {
            if self.add(&p).is_none() {
                continue;
            }
            for entry in std::fs::read_dir(&p).into_iter().flatten().flatten() {
                let dir = entry.file_type().is_ok_and(|t| t.is_dir());
                if new {
                    self.note(entry.path(), CREATED);
                }
                if dir {
                    paths.push(entry.path());
                }
            }
        }
    }

    fn root(&mut self, path: PathBuf) {
        if path.symlink_metadata().is_ok() {
            return self.tree(&path, false);
        }
        let mut up = path.as_path();
        while let Some(parent) = up.parent() {
            up = parent;
            if parent.is_dir() {
                let known = self.dirs.values().any(|d| d == parent);
                if let Some(w) = self.add(parent) {
                    if !known {
                        self.wait.insert(w);
                    }
                }
                break;
            }
        }
        self.missing.push(path);
    }

    fn note(&mut self, path: PathBuf, flags: u32) {
        let f = if flags & 0xffff & !(SCAN | LOST | HISTORY_DONE | ROOT) != 0 {
            flags | kind(&path)
        } else {
            flags
        };
        match self.found.iter_mut().find(|x| x.0 == path) {
            Some(x) => x.1 |= f,
            None => self.found.push((path, f)),
        }
    }

    fn take(&mut self) {
        let Some(fd) = self.fd.clone() else { return };
        let mut b = [0u64; 2048];
        loop {
            let n = unsafe { libc_read(fd.as_raw_fd(), b.as_mut_ptr() as *mut u8, 16384) };
            if n <= 0 {
                break;
            }
            let bytes = unsafe { std::slice::from_raw_parts(b.as_ptr() as *const u8, n as usize) };
            let mut i = 0;
            while i + 16 <= bytes.len() {
                let q = |k: usize| u32::from_ne_bytes(bytes[i + k..i + k + 4].try_into().unwrap());
                let (w, mask, l) = (q(0) as i32, q(4), q(12) as usize);
                let name = bytes[i + 16..i + 16 + l].split(|c| *c == 0).next().unwrap();
                i += 16 + l;
                if mask & OVERFLOW != 0 {
                    for r in self.roots.clone() {
                        self.note(r, SCAN | LOST);
                    }
                    continue;
                }
                if mask & IGNORED != 0 {
                    self.dirs.remove(&w);
                    self.wait.remove(&w);
                    continue;
                }
                let Some(dirs) = self.dirs.get(&w).cloned() else {
                    continue;
                };
                if self.wait.contains(&w) {
                    if mask & (CREATE | TO) != 0 {
                        for path in std::mem::take(&mut self.missing) {
                            let there = path.symlink_metadata().is_ok();
                            self.root(path.clone());
                            if there {
                                self.note(path.clone(), CREATED);
                                self.tree(&path, true);
                            }
                        }
                    }
                    continue;
                }
                if name.is_empty() {
                    if self.roots.contains(&dirs) {
                        if mask & MODIFY != 0 {
                            self.note(dirs.clone(), MODIFIED);
                        }
                        if mask & ATTRIB != 0 {
                            self.note(dirs.clone(), META);
                        }
                        if mask & SELF != 0 {
                            self.note(
                                dirs.clone(),
                                if mask & 0x400 != 0 { REMOVED } else { RENAMED },
                            );
                            if self.flags & WATCH_ROOT != 0 {
                                self.note(dirs.clone(), ROOT);
                            }
                            self.dirs.remove(&w);
                            self.root(dirs);
                        }
                    }
                    continue;
                }
                let path = dirs.join(std::ffi::OsStr::from_bytes(name));
                let f = if mask & CREATE != 0 {
                    CREATED
                } else if mask & DELETE != 0 {
                    REMOVED
                } else if mask & (FROM | TO) != 0 {
                    RENAMED
                } else if mask & MODIFY != 0 {
                    MODIFIED
                } else {
                    META
                };
                if mask & DIR != 0 {
                    if mask & FROM != 0 {
                        let gone: Vec<i32> = self
                            .dirs
                            .iter()
                            .filter(|x| x.1.starts_with(&path))
                            .map(|x| *x.0)
                            .collect();
                        for g in gone {
                            self.dirs.remove(&g);
                            unsafe {
                                inotify_rm_watch(fd.as_raw_fd(), g);
                            }
                        }
                    }
                    if mask & (CREATE | TO) != 0 {
                        self.tree(&path, mask & CREATE != 0);
                    }
                }
                self.note(
                    path,
                    f | if mask & DIR != 0 {
                        IS_DIR
                    } else if mask & (DELETE | FROM) != 0 {
                        IS_FILE
                    } else {
                        0
                    },
                );
            }
        }
    }
}

unsafe fn deliver(s: Id, run: u64) {
    let (list, back, flags, last) = {
        let mut w = state(s);
        if w.run != run || w.fd.is_none() {
            return;
        }
        w.late = false;
        let mut l = std::mem::take(&mut w.found);

        if w.flags & FILES == 0 {
            let mut o: Vec<(PathBuf, u32)> = vec![];
            for (path, f) in l {
                let own = f & 0xffff & (SCAN | LOST | HISTORY_DONE | ROOT);
                let p = if own != 0 || w.roots.contains(&path) {
                    path
                } else {
                    path.parent().map_or(path.clone(), |x| x.into())
                };
                match o.iter_mut().find(|x| x.0 == p) {
                    Some(x) => x.1 |= own,
                    None => o.push((p, own)),
                }
            }
            l = o;
        }
        if l.is_empty() {
            return;
        }
        w.last = number_after(l.len() as u64);
        (l, w.back, w.flags, w.last)
    };
    let count = list.len();
    let f: Vec<u32> = list.iter().map(|x| x.1).collect();
    let ids: Vec<u64> = (0..count as u64)
        .map(|i| last + 1 + i - count as u64)
        .collect();
    let call: extern "C" fn(Id, usize, usize, usize, *const u32, *const u64) =
        std::mem::transmute(back[0]);
    let show = |path: &Path| {
        let mut bytes = path.as_os_str().as_bytes().to_vec();
        if flags & FILES == 0 && bytes.last() != Some(&b'/') {
            bytes.push(b'/');
        }
        bytes
    };
    if flags & AS_CF != 0 {
        pooled(|| {
            let v: Vec<Id> = list
                .iter()
                .map(|x| string(&String::from_utf8_lossy(&show(&x.0))))
                .collect();
            call(s, back[1], count, array(&v), f.as_ptr(), ids.as_ptr())
        })
    } else {
        let v: Vec<CString> = list
            .iter()
            .map(|x| CString::new(show(&x.0)).unwrap())
            .collect();
        let p: Vec<usize> = v.iter().map(|x| x.as_ptr() as usize).collect();
        call(
            s,
            back[1],
            count,
            p.as_ptr() as usize,
            f.as_ptr(),
            ids.as_ptr(),
        )
    }
}

unsafe fn arrived(object: Id) {
    let (run, wait, queue) = {
        let mut w = state(object);
        w.take();
        if w.found.is_empty() || w.late {
            return;
        }
        w.late = true;
        (w.run, w.latency, w.queue)
    };
    if wait <= 0.0 {
        return deliver(object, run);
    }
    let held = Held(objc_retain(object));
    if queue == 0 {
        timer(wait, false, Box::new(move || deliver(held.get(), run)));
        return;
    }

    unsafe extern "C" fn due(p: usize) {
        let b = Box::from_raw(p as *mut (Held, u64));
        deliver(b.0.get(), b.1);
    }
    let t = c!(
        api("_dispatch_time").unwrap(),
        (u64, i64) -> u64,
        0,
        (wait.min(1e9) * 1e9) as i64
    );
    c!(
        api("_dispatch_after_f").unwrap(),
        (u64, Id, usize, usize) -> (),
        t,
        queue,
        Box::into_raw(Box::new((held, run))) as usize,
        due as *const () as usize
    );
}

struct Held(Id);

impl Held {
    fn get(&self) -> Id {
        self.0
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        unsafe {
            objc_release(self.0);
        }
    }
}

unsafe fn start(object: Id) -> bool {
    let (fd, queue, l) = {
        let mut w = state(object);
        if w.fd.is_some() || w.queue == 0 && w.runloop == 0 {
            return false;
        }
        let f = inotify_init1(crate::sys::CLOSE_ON_START_AND_NEVER_WAIT);
        if f < 0 {
            return false;
        }
        let f = Arc::new(OwnedFd::from_raw_fd(f));
        w.fd = Some(f.clone());
        w.run += 1;
        w.late = false;
        for r in w.roots.clone() {
            w.root(r);
        }

        if w.since != u64::MAX {
            for r in w.roots.clone() {
                w.note(r, SCAN);
            }
            if let Some(r) = w.roots.first().cloned() {
                w.found.push((r, HISTORY_DONE));
            }
        }
        (f, w.queue, w.runloop)
    };
    if queue != 0 {
        type Ctx = (Held, Arc<OwnedFd>);

        unsafe extern "C" fn on_event(p: usize) {
            arrived((*(p as *const Ctx)).0.get())
        }

        unsafe extern "C" fn end(p: usize) {
            drop(Box::from_raw(p as *mut Ctx))
        }
        let src = c!(
            api("_dispatch_source_create").unwrap(),
            (usize, usize, usize, Id) -> Id,
            api("__dispatch_source_type_read").unwrap(),
            fd.as_raw_fd() as usize,
            0,
            queue
        );
        c!(
            api("_dispatch_set_context").unwrap(),
            (Id, usize) -> (),
            src,
            Box::into_raw(Box::<Ctx>::new((Held(objc_retain(object)), fd))) as usize
        );
        c!(
            api("_dispatch_source_set_event_handler_f").unwrap(),
            (Id, usize) -> (),
            src,
            on_event as *const () as usize
        );
        c!(
            api("_dispatch_source_set_cancel_handler_f").unwrap(),
            (Id, usize) -> (),
            src,
            end as *const () as usize
        );
        state(object).source = src;
        c!(api("_dispatch_resume").unwrap(), (Id) -> (), src);
        if !state(object).found.is_empty() {
            unsafe extern "C" fn first(p: usize) {
                let h = Held(p);
                arrived(h.get());
            }
            c!(
                api("_dispatch_async_f").unwrap(),
                (Id, usize, usize) -> (),
                queue,
                objc_retain(object),
                first as *const () as usize
            );
        }
    } else {
        let h = Held(objc_retain(object));
        let t = watch_on(
            l,
            fd.as_raw_fd(),
            Box::new(move || {
                let _open = &fd;
                arrived(h.get())
            }),
        );
        state(object).token = t;
        if !state(object).found.is_empty() {
            let r = state(object).run;
            state(object).late = true;
            let h = Held(objc_retain(object));
            if l == current_loop() {
                timer(0.0, false, Box::new(move || deliver(h.get(), r)));
            } else {
                state(object).late = false;
            }
        }
    }
    true
}

unsafe fn stop(s: Id) {
    let (src, t, l, fd) = {
        let mut w = state(s);
        w.run += 1;
        w.late = false;
        w.dirs.clear();
        w.wait.clear();
        w.missing.clear();
        w.found.clear();
        (
            std::mem::take(&mut w.source),
            std::mem::take(&mut w.token),
            w.runloop,
            w.fd.take(),
        )
    };
    if src != 0 {
        c!(api("_dispatch_source_cancel").unwrap(), (Id) -> (), src);
        objc_release(src);
    }
    if t != 0 {
        super::runloop::unwatch_on(l, t);
    }
    drop(fd);
}

unsafe fn flush(s: Id) {
    let r = {
        let mut w = state(s);
        w.take();
        w.run
    };
    deliver(s, r)
}

crate::apis_c! {
    fn FSEventStreamCreate(
        a: Id,
        f: usize,
        ctx: *const [usize; 5],
        paths: Id,
        since: u64,
        latency: f64,
        flags: u32,
    ) -> Id {
        if flags & 0x40 != 0 {
            crate::partly!("FSEventStreamCreate: extended data does not exist here");
            return 0;
        }
        if flags & 0x28 != 0 {
            crate::partly!(
                "Linux does not tell who changed a file, so a stream also reports changes by this \
                 program"
            );
        }
        let s = create(cls!("__NSCFEventStream"));
        let mut w = state(s);
        w.back[0] = f;
        if !ctx.is_null() {
            let c = *ctx;
            w.back[1] = if c[2] != 0 {
                std::mem::transmute::<usize, extern "C" fn(usize) -> usize>(c[2])(c[1])
            } else {
                c[1]
            };
            w.back[2] = c[3];
        }
        w.roots = items(paths)
            .into_iter()
            .map(|p| {
                let p = PathBuf::from(text(p));
                p.canonicalize().unwrap_or(p)
            })
            .collect();
        w.since = since;
        w.latency = latency;
        w.flags = flags;
        w.last = if since == u64::MAX {
            number_after(0)
        } else {
            since
        };
        drop(w);
        s
    }

    fn FSEventStreamRetain(s: Id) {
        objc_retain(s);
    }

    fn FSEventStreamRelease(s: Id) {
        objc_release(s)
    }

    fn FSEventStreamSetDispatchQueue(s: Id, q: Id) {
        if s == 0 {
            return;
        }
        let old = std::mem::replace(&mut state(s).queue, objc_retain(q));
        objc_release(old);
    }

    fn FSEventStreamScheduleWithRunLoop(s: Id, l: Id, mode: Id) {
        if s == 0 {
            return;
        }
        let old = std::mem::replace(&mut state(s).runloop, objc_retain(l));
        objc_release(old);
    }

    fn FSEventStreamUnscheduleFromRunLoop(s: Id, l: Id, mode: Id) {
        if s == 0 {
            return;
        }
        let (t, object) = {
            let mut w = state(s);
            (std::mem::take(&mut w.token), std::mem::take(&mut w.runloop))
        };
        if t != 0 {
            super::runloop::unwatch_on(object, t);
        }
        objc_release(object);
    }

    fn FSEventStreamStart(s: Id) -> bool {
        s != 0 && start(s)
    }

    fn FSEventStreamStop(s: Id) {
        if s != 0 {
            stop(s)
        }
    }

    fn FSEventStreamInvalidate(s: Id) {
        if s == 0 {
            return;
        }
        stop(s);
        let (object, l) = {
            let mut w = state(s);
            (std::mem::take(&mut w.queue), std::mem::take(&mut w.runloop))
        };
        objc_release(object);
        objc_release(l);
    }

    fn FSEventStreamFlushSync(s: Id) {
        if s != 0 {
            flush(s)
        }
    }

    fn FSEventStreamFlushAsync(s: Id) -> u64 {
        if s == 0 {
            return 0;
        }
        arrived(s);
        state(s).last
    }

    fn FSEventStreamGetLatestEventId(s: Id) -> u64 {
        if s == 0 {
            0
        } else {
            state(s).last
        }
    }

    fn FSEventsGetCurrentEventId() -> u64 {
        number_after(0)
    }
}
