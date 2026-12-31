use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering::*;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub enum Kind {
    File {
        fd: i32,
        path: PathBuf,
        delete: bool,
        dir: Mutex<Option<std::vec::IntoIter<String>>>,
    },
    Event {
        manual: bool,
    },
    Mutex {
        owner: AtomicUsize,
        depth: AtomicI64,
    },
    Semaphore {
        count: AtomicI64,
        max: i64,
    },
    Thread {
        tid: u32,
        exit: AtomicUsize,
    },
    Timer {
        manual: bool,
        due: Mutex<Option<(Instant, Duration)>>,
    },
    Mapping {
        fd: i32,
        size: u64,
    },
    Find {
        dir: PathBuf,
        rest: Mutex<std::vec::IntoIter<String>>,
    },
    Snapshot {
        next: AtomicUsize,
    },
}

pub type Gate = Arc<(Mutex<i32>, Condvar)>;

pub struct Obj {
    pub kind: Kind,
    pub set: AtomicBool,
    pub gate: Mutex<Option<Gate>>,
}

static HANDLES: Mutex<Option<(usize, HashMap<usize, Arc<Obj>>)>> = Mutex::new(None);
static NAMES: Mutex<Vec<(String, Arc<Obj>)>> = Mutex::new(Vec::new());
static LOCK: Mutex<()> = Mutex::new(());
static CHANGED: Condvar = Condvar::new();

impl Obj {
    pub fn new(kind: Kind) -> Arc<Obj> {
        Arc::new(Obj {
            kind,
            set: AtomicBool::new(false),
            gate: Mutex::new(None),
        })
    }

    pub fn signal(&self) {
        let _g = LOCK.lock().unwrap();
        self.set.store(true, SeqCst);
        CHANGED.notify_all();
    }

    fn ready(&self, me: usize) -> bool {
        match &self.kind {
            Kind::Mutex { owner, .. } => {
                let o = owner.load(SeqCst);
                o == 0 || o == me
            }
            Kind::Semaphore { count, .. } => count.load(SeqCst) > 0,
            Kind::Timer { due, .. } => {
                self.set.load(SeqCst) || due.lock().unwrap().is_some_and(|d| d.0 <= Instant::now())
            }
            Kind::Event { .. } | Kind::Thread { .. } => self.set.load(SeqCst),
            _ => true,
        }
    }

    fn take(&self, me: usize) {
        match &self.kind {
            Kind::Event { manual: false } => self.set.store(false, SeqCst),
            Kind::Mutex { owner, depth } => {
                owner.store(me, SeqCst);
                depth.fetch_add(1, SeqCst);
            }
            Kind::Semaphore { count, .. } => {
                count.fetch_sub(1, SeqCst);
            }
            Kind::Timer { manual, due } => {
                let mut d = due.lock().unwrap();
                if let Some((start, time)) = *d {
                    if start <= Instant::now() {
                        *d = if time.is_zero() {
                            None
                        } else {
                            Some((start + time, time))
                        };
                        self.set.store(*manual, SeqCst);
                    }
                } else if !manual {
                    self.set.store(false, SeqCst);
                }
            }
            _ => {}
        }
    }
}

impl Drop for Obj {
    fn drop(&mut self) {
        match &self.kind {
            Kind::File {
                fd, path, delete, ..
            } => unsafe {
                if *fd > 2 {
                    crate::sys::close(*fd);
                }
                if *delete {
                    let _ = std::fs::remove_file(path);
                }
            },
            Kind::Mapping { fd, .. } if *fd >= 0 => unsafe {
                crate::sys::close(*fd);
            },
            _ => {}
        }
    }
}

pub fn add(object: Arc<Obj>) -> usize {
    let mut h = HANDLES.lock().unwrap();
    let t = h.get_or_insert_with(|| (0x40, HashMap::new()));
    t.0 += 4;
    let n = t.0;
    t.1.insert(n, object);
    n
}

pub fn put(at: usize, object: Arc<Obj>) {
    HANDLES
        .lock()
        .unwrap()
        .get_or_insert_with(|| (0x40, HashMap::new()))
        .1
        .insert(at, object);
}

pub fn get(h: usize) -> Option<Arc<Obj>> {
    if h == !1 {
        return crate::windows::thread::current();
    }
    HANDLES.lock().unwrap().as_ref()?.1.get(&h).cloned()
}

pub fn close(h: usize) -> bool {
    let handles = HANDLES
        .lock()
        .unwrap()
        .as_mut()
        .and_then(|t| t.1.remove(&h));
    handles.is_some()
}

pub fn named(name: &str, make: impl FnOnce() -> Arc<Obj>) -> (Arc<Obj>, bool) {
    if name.is_empty() {
        return (make(), false);
    }
    let mut names = NAMES.lock().unwrap();
    if let Some(o) = names.iter().find(|x| x.0 == name) {
        return (o.1.clone(), true);
    }
    let o = make();
    names.push((name.into(), o.clone()));
    (o, false)
}

pub fn update<T>(f: impl FnOnce() -> T) -> T {
    let _g = LOCK.lock().unwrap();
    let r = f();
    CHANGED.notify_all();
    r
}

pub fn wait(objects: &[Arc<Obj>], all: bool, ms: u32) -> Option<usize> {
    let me = crate::sys::gettid() as usize;
    let end = (ms != u32::MAX).then(|| Instant::now() + Duration::from_millis(ms as u64));
    let mut lock = LOCK.lock().unwrap();
    loop {
        if all {
            if objects.iter().all(|x| x.ready(me)) {
                objects.iter().for_each(|x| x.take(me));
                return Some(0);
            }
        } else if let Some(i) = objects.iter().position(|x| x.ready(me)) {
            objects[i].take(me);
            return Some(i);
        }
        let now = Instant::now();
        if end.is_some_and(|e| e <= now) {
            return None;
        }
        let next = objects
            .iter()
            .filter_map(|x| {
                if let Kind::Timer { due, .. } = &x.kind {
                    due.lock().unwrap().map(|d| d.0).filter(|d| *d > now)
                } else {
                    None
                }
            })
            .chain(end)
            .min();
        lock = match next {
            Some(t) => CHANGED.wait_timeout(lock, t - now).unwrap().0,
            None => CHANGED.wait(lock).unwrap(),
        };
    }
}
