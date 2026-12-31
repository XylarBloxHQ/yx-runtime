use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ffi::c_int;
use std::sync::atomic::Ordering::*;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize};
use std::sync::{Arc, Mutex, OnceLock};

use super::objc::{self, *};
use super::system::{self, sleep_on, uptime};
use crate::sys;
use crate::util::*;
pub use api::*;

const MOST_THREADS: usize = 255;
const IDLE_NS: u64 = 3_000_000_000;
const LATE_MS: u64 = 5;

extern "C" {
    fn eventfd(v: u32, f: c_int) -> c_int;
    fn epoll_create1(f: c_int) -> c_int;
    fn epoll_ctl(e: c_int, op: c_int, fd: c_int, ev: *const EpollEvent) -> c_int;
    fn poll(p: *mut [i32; 2], n: usize, ms: c_int) -> c_int;
    fn ioctl(fd: c_int, r: usize, a: usize) -> c_int;
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct EpollEvent {
    what: u32,
    id: u64,
}

const BLOCK: u32 = 1;
const BARRIER: u32 = 2;
const WAITER: u32 = 4;
const LEVEL: u32 = 8;

#[derive(Clone, Copy)]
struct Item {
    function: usize,
    ctx: usize,
    flags: u32,
    group: Id,
}

unsafe impl Send for Item {}

impl Item {
    fn func(f: usize, ctx: usize) -> Item {
        Item {
            function: f,
            ctx,
            flags: 0,
            group: 0,
        }
    }

    unsafe fn block(b: Id) -> Item {
        let b = objc::_Block_copy(b);
        Item {
            function: read_at(b + 16),
            ctx: b,
            flags: BLOCK,
            group: 0,
        }
    }

    fn with(self, flags: u32) -> Item {
        Item {
            flags: self.flags | flags,
            ..self
        }
    }
}

fn closure<F: FnOnce() + 'static>(f: F) -> Item {
    unsafe extern "C" fn go<F: FnOnce()>(c: usize) {
        Box::from_raw(c as *mut F)();
    }
    Item::func(
        go::<F> as *const () as usize,
        Box::into_raw(Box::new(f)) as usize,
    )
}

unsafe fn call(f: usize, ctx: usize) {
    std::mem::transmute::<usize, unsafe extern "C" fn(usize)>(f)(ctx)
}

thread_local! {
    static CURRENT: Cell<Id> = const { Cell::new(0) };
    static WORKER: Cell<bool> = const { Cell::new(false) };
}

unsafe fn run(i: Item, queue: Id) {
    let old = CURRENT.replace(queue);
    let t = objc_autoreleasePoolPush();
    call(i.function, i.ctx);
    objc_autoreleasePoolPop(t);
    CURRENT.set(old);
    finish(i);
}

unsafe fn finish(i: Item) {
    if i.flags & BLOCK != 0 {
        objc::_Block_release(i.ctx);
    }
    if i.group != 0 {
        dispatch_group_leave(i.group);
        objc_release(i.group);
    }
}

#[repr(C)]
#[derive(Default)]
struct Base {
    ctx: AtomicUsize,
    fin: AtomicUsize,
    target: AtomicUsize,
}

impl Drop for Base {
    fn drop(&mut self) {
        unsafe {
            let (c, f, object) = (
                self.ctx.load(Acquire),
                self.fin.load(Acquire),
                self.target.load(Acquire),
            );
            if c != 0 && f != 0 {
                submit(object, Item::func(f, c));
            }
            objc_release(object);
        }
    }
}

unsafe fn base(o: Id) -> &'static Base {
    &*((o + 16) as *const Base)
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Kind {
    #[default]
    Serial,
    Concurrent,
    Main,
    Global,
}

#[derive(Default)]
struct State {
    items: VecDeque<Item>,
    active: usize,
    taken: bool,
    stopped: u32,
}

#[repr(C)]
#[derive(Default)]
struct Queue {
    base: Base,
    kind: Kind,
    prio: usize,
    label: usize,
    state: Mutex<State>,
    keys: Mutex<Vec<(usize, usize, usize)>>,
}

impl Queue {
    fn new(kind: Kind, prio: usize, label: usize, stopped: bool) -> Queue {
        Queue {
            base: Base::default(),
            kind,
            prio,
            label,
            state: Mutex::new(State {
                stopped: stopped as u32,
                ..Default::default()
            }),
            keys: Mutex::default(),
        }
    }
}

impl Drop for Queue {
    fn drop(&mut self) {
        unsafe {
            for (_, v, f) in self.keys.get_mut().unwrap().drain(..) {
                if f != 0 && v != 0 {
                    submit(0, Item::func(f, v));
                }
            }
            sys::free(self.label as *mut _);
        }
    }
}

unsafe fn queue(q: Id) -> &'static Queue {
    &*((q + 16) as *const Queue)
}

unsafe fn object<T: Default + 'static>(class: &'static str, v: T) -> Id {
    let o = create(objc::class(class));
    let p = (o + 16) as *mut T;
    std::ptr::drop_in_place(p);
    std::ptr::write(p, v);
    o
}

pub fn forever<T>(class: &str, v: T) -> Id {
    unsafe {
        let p = sys::calloc(1, 32 + std::mem::size_of::<T>()) as usize;
        write_at(p + 8, 1i64 << 40);
        write_at(p + 16, objc::class(class));
        std::ptr::write((p + 32) as *mut T, v);
        p + 16
    }
}

fn c_text(text: &str) -> usize {
    unsafe {
        let p = sys::calloc(1, text.len() + 1) as usize;
        std::ptr::copy_nonoverlapping(text.as_ptr(), p as *mut u8, text.len());
        p
    }
}

fn main_queue() -> Id {
    static Q: OnceLock<Id> = OnceLock::new();
    *Q.get_or_init(|| {
        forever(
            "OS_dispatch_queue_main",
            Queue::new(Kind::Main, 4, c_text("com.apple.main-thread"), false),
        )
    })
}

const LEVELS: usize = 5;

fn global(p: usize) -> Id {
    static Q: OnceLock<[Id; LEVELS]> = OnceLock::new();
    Q.get_or_init(|| {
        std::array::from_fn(|p| {
            forever(
                "OS_dispatch_queue_global",
                Queue::new(
                    Kind::Global,
                    p,
                    c_text(&format!(
                        "com.apple.root.{}-qos",
                        [
                            "background",
                            "utility",
                            "default",
                            "user-initiated",
                            "user-interactive"
                        ][p]
                    )),
                    false,
                ),
            )
        })
    })[p]
}

fn level(count: isize) -> usize {
    match count {
        0x21 => 4,
        2 | 0x19 => 3,
        -2 | 0x11 => 1,
        9 | -32768 => 0,
        _ => 2,
    }
}

unsafe fn target(queue: Id) -> Id {
    match base(queue).target.load(Acquire) {
        0 => global(2),
        t => t,
    }
}

struct Pool {
    queues: [VecDeque<Item>; LEVELS],
    idle: Vec<usize>,
    active: usize,
    threads: usize,
    late: bool,
}

static POOL: Mutex<Pool> = Mutex::new(Pool {
    queues: [const { VecDeque::new() }; LEVELS],
    idle: vec![],
    active: 0,
    threads: 0,
    late: false,
});

static WAITING: AtomicUsize = AtomicUsize::new(0);

struct Slot {
    word: AtomicU32,
    item: Cell<Item>,
}

fn cpus() -> usize {
    static N: OnceLock<usize> = OnceLock::new();
    *N.get_or_init(|| {
        std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .max(2)
    })
}

impl Pool {
    fn pop(&mut self) -> Option<Item> {
        let i = self.queues.iter_mut().rev().find_map(|q| q.pop_front());
        if i.is_some() {
            WAITING.fetch_sub(1, Relaxed);
        }
        i
    }

    fn grow(&mut self) -> Option<bool> {
        if self.threads >= MOST_THREADS {
            return None;
        }
        if self.active < cpus() {
            self.active += 1;
            self.threads += 1;
            Some(false)
        } else if !self.late {
            self.late = true;
            self.threads += 1;
            Some(true)
        } else {
            None
        }
    }
}

fn spawn(late: bool) {
    std::thread::Builder::new()
        .name("dispatch".into())
        .stack_size(1 << 20)
        .spawn(move || unsafe {
            system::thread_start();
            worker(late)
        })
        .expect("no more threads");
}

fn pool_push(p: usize, i: Item) {
    let i = i.with(p as u32 * LEVEL);
    let mut pool = POOL.lock().unwrap();
    if let Some(idle) = pool.idle.pop() {
        pool.active += 1;
        drop(pool);
        unsafe {
            let slot = &*(idle as *const Slot);
            let word = slot.word.as_ptr() as usize;
            slot.item.set(i);
            slot.word.store(1, Release);
            sys::futex_wake(word, 1);
        }
        return;
    }
    pool.queues[p].push_back(i);
    WAITING.fetch_add(1, Relaxed);
    let n = pool.grow();
    drop(pool);
    if let Some(late) = n {
        spawn(late);
    }
}

unsafe fn worker(mut late: bool) {
    WORKER.set(true);
    let slot = Slot {
        word: AtomicU32::new(0),
        item: Cell::new(Item::func(0, 0)),
    };
    let me = &slot as *const Slot as usize;
    let word = slot.word.as_ptr() as usize;
    let work = |i: Item| run(i, global((i.flags / LEVEL) as usize));
    if late {
        std::thread::sleep(std::time::Duration::from_millis(LATE_MS));
    }
    loop {
        let mut pool = POOL.lock().unwrap();
        if late {
            pool.late = false;
            pool.active += 1;
            late = false;
        }
        if let Some(i) = pool.pop() {
            let more = if WAITING.load(Relaxed) > 0 {
                pool.grow()
            } else {
                None
            };
            drop(pool);
            if let Some(l) = more {
                spawn(l);
            }
            work(i);
            continue;
        }
        pool.active -= 1;
        slot.word.store(0, Relaxed);
        pool.idle.push(me);
        drop(pool);
        let end = uptime() + IDLE_NS;
        while slot.word.load(Acquire) == 0 && sleep_on(word, 0, Some(end)) {}
        if slot.word.load(Acquire) == 0 {
            let mut g = POOL.lock().unwrap();
            if let Some(idle) = g.idle.iter().position(|x| *x == me) {
                g.idle.remove(idle);
                g.threads -= 1;
                return;
            }
            drop(g);
            while slot.word.load(Acquire) == 0 {
                std::hint::spin_loop();
            }
        }
        work(slot.item.get());
    }
}

fn waiting<R>(f: impl FnOnce() -> R) -> R {
    if !WORKER.get() {
        return f();
    }
    let n = {
        let mut pool = POOL.lock().unwrap();
        pool.active -= 1;
        if WAITING.load(Relaxed) > 0 {
            pool.grow()
        } else {
            None
        }
    };
    if let Some(l) = n {
        spawn(l);
    }
    let r = f();
    POOL.lock().unwrap().active += 1;
    r
}

struct Waiter(AtomicU32);

impl Waiter {
    fn item(&self) -> Item {
        Item::func(0, self as *const Waiter as usize).with(WAITER)
    }

    unsafe fn wake(w: usize) {
        (*(w as *const Waiter)).0.store(1, Release);
        sys::futex_wake(w, 1);
    }

    fn wait(&self) {
        waiting(|| unsafe {
            while self.0.load(Acquire) == 0 {
                sleep_on(self as *const Waiter as usize, 0, None);
            }
        })
    }
}

unsafe fn drain_later(q: Id) {
    submit(target(q), Item::func(drain as *const () as usize, q));
}

unsafe extern "C" fn drain(object: usize) {
    let u = queue(object);
    let mut left = u.state.lock().unwrap().items.len();
    let shared = queue(target(object)).kind != Kind::Global;
    loop {
        let i = {
            let mut state = u.state.lock().unwrap();
            let i = if state.stopped > 0 {
                None
            } else {
                state.items.pop_front()
            };
            if i.is_none() {
                state.taken = false;
            }
            i
        };
        let Some(i) = i else { break };
        if i.flags & WAITER != 0 {
            Waiter::wake(i.ctx);
            break;
        }
        run(i, object);

        left = left.saturating_sub(1);
        if left == 0 && (shared || WAITING.load(Relaxed) > 0) {
            return drain_later(object);
        }
    }
    objc_release(object);
}

unsafe extern "C" fn shared_item(c: usize) {
    let (object, i) = *Box::from_raw(c as *mut (Id, Item));
    run(i, object);
    leave(object, i.flags & BARRIER != 0);
    objc_release(object);
}

unsafe fn pump(queue: Id, state: &mut State) {
    while state.stopped == 0 && !state.taken {
        let Some(i) = state.items.front().copied() else {
            break;
        };
        let b = i.flags & BARRIER != 0;
        if b && state.active > 0 {
            break;
        }
        state.items.pop_front();
        if b {
            state.taken = true;
        } else {
            state.active += 1;
        }
        if i.flags & WAITER != 0 {
            Waiter::wake(i.ctx);
        } else {
            objc_retain(queue);
            submit(
                target(queue),
                Item::func(
                    shared_item as *const () as usize,
                    Box::into_raw(Box::new((queue, i))) as usize,
                ),
            );
        }
    }
}

unsafe fn leave(q: Id, barrier: bool) {
    let mut state = queue(q).state.lock().unwrap();
    if barrier {
        state.taken = false;
    } else {
        state.active -= 1;
    }
    pump(q, &mut state);
}

unsafe fn submit(q: Id, i: Item) {
    let object = if q == 0 { global(2) } else { q };
    let u = queue(object);
    if u.kind == Kind::Global {
        return pool_push(u.prio, i);
    }
    let mut state = u.state.lock().unwrap();
    state.items.push_back(i);
    match u.kind {
        Kind::Main => {
            if state.items.len() == 1 && state.stopped == 0 && !DRAINING.load(Relaxed) {
                signal_main();
            }
        }
        Kind::Concurrent => pump(object, &mut state),
        _ => {
            if !state.taken && state.stopped == 0 {
                state.taken = true;
                drop(state);
                objc_retain(object);
                drain_later(object);
            }
        }
    }
}

unsafe fn holding(object: Id, barrier: bool, f: &mut dyn FnMut()) {
    let u = queue(object);
    let w = Waiter(AtomicU32::new(0));
    match u.kind {
        Kind::Global | Kind::Main => f(),
        Kind::Serial => {
            let mut state = u.state.lock().unwrap();
            if state.taken || state.stopped > 0 {
                if state.taken && CURRENT.get() == object {
                    eprintln!(
                        "yx: dispatch_sync on the queue that is already running would wait forever"
                    );
                    sys::_exit(133);
                }
                state.items.push_back(w.item());
                drop(state);
                w.wait();
            } else {
                state.taken = true;
                drop(state);
            }
            holding(target(object), false, f);
            let mut s = u.state.lock().unwrap();
            if s.stopped > 0 || s.items.is_empty() {
                s.taken = false;
            } else if s.items[0].flags & WAITER != 0 {
                let w = s.items.pop_front().unwrap();
                drop(s);
                Waiter::wake(w.ctx);
            } else {
                drop(s);
                objc_retain(object);
                drain_later(object);
            }
        }
        Kind::Concurrent => {
            let mut state = u.state.lock().unwrap();
            if state.stopped > 0
                || state.taken
                || !state.items.is_empty()
                || barrier && state.active > 0
            {
                state
                    .items
                    .push_back(w.item().with(if barrier { BARRIER } else { 0 }));
                drop(state);
                w.wait();
            } else {
                if barrier {
                    state.taken = true;
                } else {
                    state.active += 1;
                }
                drop(state);
            }
            holding(target(object), false, f);
            leave(object, barrier);
        }
    }
}

unsafe fn ends_on_main(mut q: Id) -> bool {
    loop {
        match queue(q).kind {
            Kind::Main => return true,
            Kind::Global => return false,
            _ => q = target(q),
        }
    }
}

unsafe fn sync(queue: Id, f: usize, ctx: usize, barrier: bool) {
    if ends_on_main(queue) && !system::is_main() {
        #[repr(C)]
        struct Job {
            w: Waiter,
            function: usize,
            ctx: usize,
        }

        unsafe extern "C" fn go(j: usize) {
            let (f, c) = {
                let j = &*(j as *const Job);
                (j.function, j.ctx)
            };
            call(f, c);
            Waiter::wake(j);
        }
        let j = Job {
            w: Waiter(AtomicU32::new(0)),
            function: f,
            ctx,
        };
        submit(
            queue,
            Item::func(go as *const () as usize, &j as *const Job as usize).with(if barrier {
                BARRIER
            } else {
                0
            }),
        );
        return j.w.wait();
    }
    objc_retain(queue);
    holding(queue, barrier, &mut || {
        let old = CURRENT.replace(queue);
        call(f, ctx);
        CURRENT.set(old);
    });
    objc_release(queue);
}

static DRAINING: AtomicBool = AtomicBool::new(false);

pub fn main_fd() -> i32 {
    static F: OnceLock<i32> = OnceLock::new();
    *F.get_or_init(|| unsafe { eventfd(0, 0x80800) })
}

fn signal(fd: i32) {
    unsafe {
        sys::write(fd, &1u64 as *const u64 as *const _, 8);
    }
}

fn signal_main() {
    signal(main_fd())
}

fn unsignal(fd: i32) {
    let mut pointer = 0u64;
    unsafe {
        sys::read(fd, &mut pointer as *mut u64 as *mut _, 8);
    }
}

pub fn main_drain() {
    unsafe {
        unsignal(main_fd());
        if DRAINING.swap(true, Relaxed) {
            return;
        }
        let q = main_queue();
        let u = queue(q);
        let mut count = u.state.lock().unwrap().items.len();
        while count > 0 {
            count -= 1;
            let i = {
                let mut state = u.state.lock().unwrap();
                if state.stopped > 0 {
                    None
                } else {
                    state.items.pop_front()
                }
            };
            let Some(i) = i else { break };
            run(i, q);
        }
        DRAINING.store(false, Relaxed);
        let state = u.state.lock().unwrap();
        if !state.items.is_empty() && state.stopped == 0 {
            signal_main();
        }
    }
}

pub fn meanwhile<R>(f: impl FnOnce() -> R) -> R {
    let old = DRAINING.swap(false, Relaxed);
    if old {
        signal_main();
    }
    let r = f();
    DRAINING.store(old, Relaxed);
    r
}

pub fn on_main(f: impl FnOnce() + Send + 'static) {
    unsafe {
        submit(main_queue(), closure(f));
    }
}

pub unsafe fn on_queue(q: Id, f: impl FnOnce() + 'static) {
    submit(q, closure(f));
}

fn wall() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64
}

fn from_wall(ns: u64) -> u64 {
    (ns.clamp(3, i64::MAX as u64) as i64).wrapping_neg() as u64
}

pub fn deadline(t: u64) -> Option<u64> {
    match t {
        u64::MAX => None,
        t if (t as i64) < 0 => Some((uptime() + (t as i64).unsigned_abs()).saturating_sub(wall())),
        t => Some(t),
    }
}

enum Job {
    Later(Id, Item),
    Timer(usize, u64),
    Forget(usize),
}

struct Clock {
    jobs: BTreeMap<(u64, u64), Job>,
    seq: u64,
    files: usize,
    running: bool,
}

static CLOCK: Mutex<Clock> = Mutex::new(Clock {
    jobs: BTreeMap::new(),
    seq: 0,
    files: 0,
    running: false,
});

fn clock_fds() -> (i32, i32) {
    static F: OnceLock<(i32, i32)> = OnceLock::new();
    *F.get_or_init(|| unsafe {
        let (e, w) = (epoll_create1(0x80000), eventfd(0, 0x80800));
        epoll_ctl(e, 1, w, &EpollEvent { what: 1, id: 0 });
        (e, w)
    })
}

impl Clock {
    fn kick(&mut self) {
        if self.running {
            signal(clock_fds().1);
        } else {
            self.running = true;
            std::thread::Builder::new()
                .name("dispatch-timer".into())
                .stack_size(256 << 10)
                .spawn(clock_thread)
                .expect("no more threads");
        }
    }
}

fn clock_add(at: u64, j: Job) {
    let mut clock = CLOCK.lock().unwrap();
    let first = clock.jobs.keys().next().is_none_or(|k| at < k.0);
    clock.seq += 1;
    let n = clock.seq;
    clock.jobs.insert((at, n), j);
    if first || !clock.running {
        clock.kick();
    }
}

fn clock_thread() {
    unsafe {
        system::thread_start();
        let (ep, wake) = clock_fds();
        loop {
            let now = uptime();
            let mut due = vec![];
            let (next, files) = {
                let mut clock = CLOCK.lock().unwrap();
                while let Some(first_entry) = clock.jobs.first_entry() {
                    if first_entry.key().0 > now {
                        break;
                    }
                    due.push(first_entry.remove());
                }
                (clock.jobs.keys().next().map(|k| k.0), clock.files)
            };
            if !due.is_empty() {
                due.sort_by_key(|j| matches!(j, Job::Forget(_)));
                for j in due {
                    match j {
                        Job::Later(object, i) => {
                            submit(object, i);
                            objc_release(object);
                        }
                        Job::Timer(slot, gen) => {
                            with_source(slot, |o| fire_timer(o, slot, gen, now))
                        }
                        Job::Forget(slot) => {
                            CLOCK
                                .lock()
                                .unwrap()
                                .jobs
                                .retain(|_, j| !matches!(j, Job::Timer(s, _) if *s == slot));
                            objc_destroyWeak(slot);
                            drop(Box::from_raw(slot as *mut usize));
                        }
                    }
                }
                continue;
            }
            let idle = next.is_none() && files == 0;
            let ns = match next {
                Some(t) => t - now,
                None if idle => IDLE_NS,
                None => 1 << 60,
            };
            let ts = [(ns / 1_000_000_000) as i64, (ns % 1_000_000_000) as i64];
            let mut events = [EpollEvent { what: 0, id: 0 }; 16];
            let count = sys::syscall(
                441,
                ep as i64,
                events.as_mut_ptr(),
                16i64,
                ts.as_ptr(),
                0i64,
                8i64,
            );
            for event in &events[..count.max(0) as usize] {
                let id = event.id;
                if id == 0 {
                    unsignal(wake);
                } else {
                    with_source(id as usize, |o| fire_file(o));
                }
            }
            if count == 0 && idle {
                let mut clock = CLOCK.lock().unwrap();
                if clock.jobs.is_empty() && clock.files == 0 {
                    clock.running = false;
                    return;
                }
            }
        }
    }
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Watch {
    #[default]
    Add,
    Or,
    Replace,
    Timer,
    Read,
    Write,
    Port,
}

#[derive(Default)]
struct Src {
    on: Option<Item>,
    stop: Option<Item>,
    ready: Option<Item>,
    stopped: u32,
    cancelled: bool,
    cancel_done: bool,
    queued: bool,
    gen: u64,
    next: u64,
    every: u64,
    slot: usize,
    fd: Option<i32>,
}

#[repr(C)]
#[derive(Default)]
struct Source {
    base: Base,
    what: Watch,
    handle: usize,
    mask: usize,
    data: AtomicU64,
    seen: AtomicU64,
    state: Mutex<Src>,
}

unsafe fn source(o: Id) -> &'static Source {
    &*((o + 16) as *const Source)
}

impl Src {
    unsafe fn slot(&mut self, object: Id) -> usize {
        if self.slot == 0 {
            self.slot = Box::into_raw(Box::new(0usize)) as usize;
            objc_initWeak(self.slot, object);
        }
        self.slot
    }

    unsafe fn unwatch(&mut self) {
        if let Some(f) = self.fd.take() {
            epoll_ctl(clock_fds().0, 2, f, std::ptr::null());
            sys::close(f);
            CLOCK.lock().unwrap().files -= 1;
        }
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        unsafe {
            let state = self.state.get_mut().unwrap();
            state.unwatch();
            if state.slot != 0 {
                clock_add(0, Job::Forget(state.slot));
            }
            for i in [state.on.take(), state.stop.take(), state.ready.take()]
                .into_iter()
                .flatten()
            {
                finish(i);
            }
        }
    }
}

unsafe fn with_source(slot: usize, f: impl FnOnce(Id)) {
    let object = objc_loadWeakRetained(slot);
    if object != 0 {
        f(object);
        objc_release(object);
    }
}

unsafe fn poke(object: Id) {
    let u = source(object);
    {
        let mut state = u.state.lock().unwrap();
        if state.queued
            || state.stopped > 0
            || !(state.ready.is_some()
                || state.cancelled && !state.cancel_done
                || !state.cancelled && state.on.is_some() && u.data.load(Acquire) != 0)
        {
            return;
        }
        state.queued = true;
    }
    objc_retain(object);
    submit(
        base(object).target.load(Acquire),
        Item::func(source_run as *const () as usize, object),
    );
}

unsafe extern "C" fn source_run(object: usize) {
    unsafe fn tell(o: Id, i: Item) {
        call(
            i.function,
            if i.flags & BLOCK != 0 {
                i.ctx
            } else {
                base(o).ctx.load(Acquire)
            },
        );
        finish(i);
    }
    let u = source(object);
    let mut old = None;
    let (ready, on, stop) = {
        let mut state = u.state.lock().unwrap();
        if state.stopped > 0 {
            (None, None, None)
        } else if state.cancelled {
            old = state.on.take();
            let first = !std::mem::replace(&mut state.cancel_done, true);
            (None, None, if first { state.stop.take() } else { None })
        } else {
            let on = state.on;
            if let Some(i) = on {
                if i.flags & BLOCK != 0 {
                    objc::_Block_copy(i.ctx);
                }
            }
            (state.ready.take(), on, None)
        }
    };
    if let Some(i) = ready {
        tell(object, i);
    }
    if let Some(i) = on {
        let d = u.data.swap(0, AcqRel);
        if d != 0 {
            u.seen.store(d, Release);
            tell(object, i);
        } else {
            finish(i);
        }
        if matches!(u.what, Watch::Read | Watch::Write | Watch::Port) {
            arm(object);
        }
    }
    if let Some(i) = old {
        finish(i);
    }
    if let Some(i) = stop {
        tell(object, i);
    }
    u.state.lock().unwrap().queued = false;
    poke(object);
    objc_release(object);
}

unsafe fn fire_timer(object: Id, slot: usize, gen: u64, now: u64) {
    let u = source(object);
    {
        let mut state = u.state.lock().unwrap();
        if state.gen != gen || state.cancelled {
            return;
        }
        let mut n = 1;
        if state.every > 0 {
            n += now.saturating_sub(state.next) / state.every;
            state.next += n * state.every;
            clock_add(state.next, Job::Timer(slot, gen));
        }
        u.data.fetch_add(n, AcqRel);
    }
    poke(object);
}

unsafe fn arm(object: Id) {
    let u = source(object);
    let mut state = u.state.lock().unwrap();
    if state.cancelled || state.stopped > 0 {
        return;
    }
    let event = EpollEvent {
        what: 1 << 30 | if u.what == Watch::Write { 4 } else { 1 },
        id: state.slot(object) as u64,
    };
    let (ep, _) = clock_fds();
    if let Some(f) = state.fd {
        epoll_ctl(ep, 3, f, &event);
        return;
    }
    let f = if u.what == Watch::Port {
        super::posix::mach::event(u.handle as u32)
    } else {
        sys::dup(u.handle as i32)
    };
    if f < 0 {
        return;
    }
    {
        let mut clock = CLOCK.lock().unwrap();
        clock.files += 1;
        if !clock.running {
            clock.kick();
        }
    }
    state.fd = Some(f);
    if epoll_ctl(ep, 1, f, &event) != 0 {
        drop(state);
        u.data.store(1, Release);
        poke(object);
    }
}

unsafe fn fire_file(object: Id) {
    let u = source(object);
    if u.state.lock().unwrap().cancelled {
        return;
    }
    if u.what == Watch::Port && super::posix::mach::waiting_port(u.handle as u32).is_none() {
        return arm(object);
    }
    let mut n = 0i32;
    if u.what == Watch::Read {
        ioctl(u.handle as i32, 0x541b, &mut n as *mut i32 as usize);
    }
    u.data.store(n.max(1) as u64, Release);
    poke(object);
}

unsafe fn set_handler(object: Id, i: Option<Item>, pick: fn(&mut Src) -> &mut Option<Item>) {
    let old = std::mem::replace(pick(&mut source(object).state.lock().unwrap()), i);
    if let Some(i) = old {
        finish(i);
    }
    poke(object);
}

unsafe fn some_block(b: Id) -> Option<Item> {
    (b != 0).then(|| Item::block(b))
}

fn some_func(f: usize) -> Option<Item> {
    (f != 0).then(|| Item::func(f, 0))
}

fn source_kind(i: usize) -> usize {
    static K: [u64; 8] = [1; 8];
    K.as_ptr() as usize + i * 8
}

#[derive(Default)]
struct GroupState {
    count: usize,
    then: Vec<(Id, Item)>,
}

#[repr(C)]
#[derive(Default)]
struct Group {
    base: Base,
    word: AtomicU32,
    state: Mutex<GroupState>,
}

unsafe fn group(o: Id) -> &'static Group {
    &*((o + 16) as *const Group)
}

#[repr(C)]
#[derive(Default)]
struct Semaphore {
    base: Base,
    count: AtomicU32,
    waiters: AtomicU32,
}

unsafe fn semaphore(o: Id) -> &'static Semaphore {
    &*((o + 16) as *const Semaphore)
}

#[repr(C)]
#[derive(Default)]
struct Attr {
    base: Base,
    concurrent: bool,
    qos: usize,
    inactive: bool,
}

fn attr(concurrent: bool, qos: usize, inactive: bool) -> Id {
    static T: Mutex<Vec<((bool, usize, bool), Id)>> = Mutex::new(vec![]);
    let k = (concurrent, qos, inactive);
    let mut t = T.lock().unwrap();
    if let Some(a) = t.iter().find(|a| a.0 == k) {
        return a.1;
    }
    let o = forever(
        "OS_dispatch_queue_attr",
        Attr {
            base: Base::default(),
            concurrent,
            qos,
            inactive,
        },
    );
    t.push((k, o));
    o
}

unsafe fn attr_of(a: Id) -> (bool, usize, bool) {
    if a == 0 {
        return (false, 2, false);
    }
    let a = &*((a + 16) as *const Attr);
    (a.concurrent, a.qos, a.inactive)
}

struct Memory {
    at: usize,
    size: usize,
    free: usize,
    queue: Id,
}

const FREE: usize = 1;
const UNMAP: usize = 2;
const KEEP: usize = 3;

impl Drop for Memory {
    fn drop(&mut self) {
        unsafe {
            match self.free {
                FREE => super::free(self.at),
                UNMAP => {
                    sys::munmap(self.at as *mut _, self.size);
                }
                KEEP => {}
                free => submit(
                    self.queue,
                    Item {
                        function: read_at(free + 16),
                        ctx: free,
                        flags: BLOCK,
                        group: 0,
                    },
                ),
            }
            objc_release(self.queue);
        }
    }
}

type Piece = (Arc<Memory>, usize, usize);

#[derive(Default)]
struct Data {
    size: usize,
    parts: Mutex<Vec<Piece>>,
}

fn destructor(k: usize) -> Id {
    static D: OnceLock<[Id; 3]> = OnceLock::new();
    D.get_or_init(|| {
        std::array::from_fn(|_| {
            unsafe extern "C" fn none(_: usize) {}
            Box::leak(Box::new([
                objc::class("__NSGlobalBlock__"),
                1 << 28,
                none as *const () as usize,
                0,
            ]))
            .as_ptr() as usize
        })
    })[k - 1]
}

unsafe fn data_object(parts: Vec<Piece>) -> Id {
    let o = create(objc::class("OS_dispatch_data"));
    let data = ivars::<Data>(o) as *const Data as *mut Data;
    (*data).size = parts.iter().map(|p| p.2).sum();
    (*data).parts = Mutex::new(parts);
    o
}

unsafe fn pieces(o: Id) -> Vec<Piece> {
    ivars::<Data>(o).parts.lock().unwrap().clone()
}

fn owned(at: usize, count: usize) -> Arc<Memory> {
    Arc::new(Memory {
        at,
        size: count,
        free: FREE,
        queue: 0,
    })
}

pub unsafe fn data_bytes(object: Id) -> &'static [u8] {
    let data = ivars::<Data>(object);
    let mut parts = data.parts.lock().unwrap();
    if parts.len() > 1 {
        let at = super::malloc(data.size);
        let mut to = at;
        for (m, o, n) in parts.iter() {
            std::ptr::copy_nonoverlapping((m.at + o) as *const u8, to as *mut u8, *n);
            to += n;
        }
        *parts = vec![(owned(at, data.size), 0, data.size)];
    }
    parts.first().map_or(&[], |(m, o, n)| {
        std::slice::from_raw_parts((m.at + o) as *const u8, *n)
    })
}

unsafe fn new_queue(l: *const u8, a: Id, t: Id) -> Id {
    let (concurrent, qos, inactive) = attr_of(a);
    let t = if t == 0 { global(qos) } else { t };
    let kind = if concurrent {
        Kind::Concurrent
    } else {
        Kind::Serial
    };
    let q = object(
        if concurrent {
            "OS_dispatch_queue_concurrent"
        } else {
            "OS_dispatch_queue_serial"
        },
        Queue::new(
            kind,
            qos,
            if l.is_null() { 0 } else { c_text(&astr(l)) },
            inactive,
        ),
    );
    base(q).target.store(objc_retain(t), Release);
    q
}

unsafe extern "C" fn create_with_target(l: *const u8, a: Id, t: Id) -> Id {
    new_queue(l, a, t)
}

unsafe fn is_source(o: Id) -> bool {
    is_kind(o, "OS_dispatch_source")
}

unsafe fn later(t: u64, queue: Id, i: Item) {
    match deadline(t) {
        None => finish(i),
        Some(at) if at <= uptime() => submit(queue, i),
        Some(at) => clock_add(at, Job::Later(objc_retain(queue), i)),
    }
}

unsafe fn notify(g: Id, queue: Id, i: Item) {
    let mut state = group(g).state.lock().unwrap();
    if state.count == 0 {
        drop(state);
        submit(queue, i);
    } else {
        state.then.push((objc_retain(queue), i));
    }
}

unsafe fn in_group(object: Id, i: Item) -> Item {
    dispatch_group_enter(object);
    Item {
        group: objc_retain(object),
        ..i
    }
}

unsafe fn once(pointer: usize, f: usize, ctx: usize) {
    let w = &*(pointer as *const AtomicU32);
    let high = &*((pointer + 4) as *const AtomicU32);
    loop {
        match w.compare_exchange(0, 1, Acquire, Acquire) {
            Ok(_) => {
                call(f, ctx);
                high.store(!0, Relaxed);
                if w.swap(!0, AcqRel) == 2 {
                    sys::futex_wake(pointer, i32::MAX);
                }
                return;
            }
            Err(u32::MAX) => return,
            Err(value) => {
                if value == 2 || w.compare_exchange(1, 2, AcqRel, Relaxed).is_ok() {
                    sleep_on(pointer, 2, None);
                }
            }
        }
    }
}

unsafe fn apply(count: usize, q: Id, f: usize, ctx: usize) {
    struct Job {
        next: AtomicUsize,
        count: usize,
        function: usize,
        ctx: usize,
    }

    unsafe extern "C" fn go(j: usize) {
        let j = &*(j as *const Job);
        loop {
            let i = j.next.fetch_add(1, Relaxed);
            if i >= j.count {
                return;
            }
            std::mem::transmute::<usize, unsafe extern "C" fn(usize, usize)>(j.function)(j.ctx, i);
        }
    }
    if count == 0 {
        return;
    }
    let j = Job {
        next: AtomicUsize::new(0),
        count: count,
        function: f,
        ctx,
    };
    let a = &j as *const Job as usize;
    let q = if q == 0 { global(2) } else { q };
    if matches!(queue(q).kind, Kind::Serial | Kind::Main) || count == 1 {
        return sync(q, go as *const () as usize, a, false);
    }
    let object = dispatch_group_create();
    for _ in 1..count.min(cpus()) {
        submit(q, in_group(object, Item::func(go as *const () as usize, a)));
    }
    go(a);
    dispatch_group_wait(object, u64::MAX);
    objc_release(object);
}

mod api {
    use super::*;

    crate::apis_c! {
        fn dispatch_get_main_queue() -> Id {
            main_queue()
        }

        fn dispatch_get_global_queue(p: isize, f: usize) -> Id {
            global(level(p))
        }

        fn dispatch_get_current_queue() -> Id {
            match CURRENT.get() {
                0 if system::is_main() => main_queue(),
                0 => global(2),
                q => q,
            }
        }

        fn dispatch_queue_create(l: *const u8, a: Id) -> Id {
            new_queue(l, a, 0)
        }

        fn dispatch_queue_attr_make_with_qos_class(a: Id, q: u32, rel: c_int) -> Id {
            let (c, _, i) = attr_of(a);
            attr(c, level(q as isize), i)
        }

        fn dispatch_queue_attr_make_with_autorelease_frequency(a: Id, f: usize) -> Id {
            a
        }

        fn dispatch_queue_attr_make_initially_inactive(a: Id) -> Id {
            let (c, q, _) = attr_of(a);
            attr(c, q, true)
        }

        fn dispatch_queue_get_label(q: Id) -> usize {
            let q = if q == 0 {
                dispatch_get_current_queue()
            } else {
                q
            };
            match queue(q).label {
                0 => c"".as_ptr() as usize,
                l => l,
            }
        }

        fn dispatch_queue_get_qos_class(q: Id, rel: *mut c_int) -> u32 {
            if !rel.is_null() {
                *rel = 0;
            }
            let mut k = q;
            while !matches!(queue(k).kind, Kind::Global | Kind::Main) {
                k = target(k);
            }
            [9, 0x11, 0x15, 0x19, 0x21][queue(k).prio]
        }

        fn dispatch_set_target_queue(o: Id, q: Id) {
            if is_kind(o, "OS_dispatch_queue") && matches!(queue(o).kind, Kind::Global | Kind::Main)
            {
                return;
            }
            objc_retain(q);
            let old = base(o).target.swap(q, AcqRel);
            objc_release(old);
        }

        fn dispatch_set_context(o: Id, c: usize) {
            base(o).ctx.store(c, Release);
        }

        fn dispatch_get_context(o: Id) -> usize {
            base(o).ctx.load(Acquire)
        }

        fn dispatch_set_finalizer_f(o: Id, f: usize) {
            base(o).fin.store(f, Release);
        }

        fn dispatch_queue_set_specific(q: Id, k: usize, v: usize, f: usize) {
            let mut keys = queue(q).keys.lock().unwrap();
            if let Some(i) = keys.iter().position(|x| x.0 == k) {
                let (_, v, f) = keys.swap_remove(i);
                if f != 0 && v != 0 {
                    submit(0, Item::func(f, v));
                }
            }
            if v != 0 {
                keys.push((k, v, f));
            }
        }

        fn dispatch_queue_get_specific(q: Id, k: usize) -> usize {
            queue(q)
                .keys
                .lock()
                .unwrap()
                .iter()
                .find(|x| x.0 == k)
                .map_or(0, |x| x.1)
        }

        fn dispatch_get_specific(k: usize) -> usize {
            let mut q = dispatch_get_current_queue();
            loop {
                let specific = dispatch_queue_get_specific(q, k);
                if specific != 0 || matches!(queue(q).kind, Kind::Global | Kind::Main) {
                    return specific;
                }
                q = target(q);
            }
        }

        fn dispatch_retain(o: Id) {
            objc_retain(o);
        }

        fn dispatch_release(o: Id) {
            objc_release(o);
        }

        fn os_retain(o: Id) -> Id {
            objc_retain(o)
        }

        fn os_release(o: Id) {
            objc_release(o);
        }

        fn dispatch_suspend(o: Id) {
            if is_source(o) {
                source(o).state.lock().unwrap().stopped += 1;
            } else {
                queue(o).state.lock().unwrap().stopped += 1;
            }
        }

        fn dispatch_resume(o: Id) {
            if is_source(o) {
                let go = {
                    let mut s = source(o).state.lock().unwrap();
                    s.stopped = s.stopped.saturating_sub(1);
                    s.stopped == 0
                };
                if go {
                    if matches!(source(o).what, Watch::Read | Watch::Write | Watch::Port) {
                        arm(o);
                    }
                    poke(o);
                }
                return;
            }
            let u = queue(o);
            let mut state = u.state.lock().unwrap();
            state.stopped = state.stopped.saturating_sub(1);
            if state.stopped > 0 || state.items.is_empty() {
                return;
            }
            match u.kind {
                Kind::Main => signal_main(),
                Kind::Concurrent => pump(o, &mut state),
                Kind::Serial if !state.taken => {
                    state.taken = true;
                    let w = if state.items[0].flags & WAITER != 0 {
                        state.items.pop_front()
                    } else {
                        None
                    };
                    drop(state);
                    if let Some(w) = w {
                        Waiter::wake(w.ctx);
                    } else {
                        objc_retain(o);
                        drain_later(o);
                    }
                }
                _ => {}
            }
        }

        fn dispatch_activate(o: Id) {
            if if is_source(o) {
                source(o).state.lock().unwrap().stopped
            } else {
                queue(o).state.lock().unwrap().stopped
            } > 0
            {
                dispatch_resume(o);
            }
        }

        fn dispatch_main() {
            loop {
                let mut p = [main_fd(), 1];
                poll(&mut p, 1, -1);
                main_drain();
            }
        }

        fn dispatch_async(q: Id, b: Id) {
            submit(q, Item::block(b));
        }

        fn dispatch_async_f(q: Id, c: usize, f: usize) {
            submit(q, Item::func(f, c));
        }

        fn dispatch_barrier_async(q: Id, b: Id) {
            submit(q, Item::block(b).with(BARRIER));
        }

        fn dispatch_barrier_async_f(q: Id, c: usize, f: usize) {
            submit(q, Item::func(f, c).with(BARRIER));
        }

        fn dispatch_sync(q: Id, b: Id) {
            sync(q, read_at(b + 16), b, false);
        }

        fn dispatch_sync_f(q: Id, c: usize, f: usize) {
            sync(q, f, c, false);
        }

        fn dispatch_barrier_sync(q: Id, b: Id) {
            sync(q, read_at(b + 16), b, true);
        }

        fn dispatch_barrier_sync_f(q: Id, c: usize, f: usize) {
            sync(q, f, c, true);
        }

        fn dispatch_async_and_wait(q: Id, b: Id) {
            sync(q, read_at(b + 16), b, false);
        }

        fn dispatch_async_and_wait_f(q: Id, c: usize, f: usize) {
            sync(q, f, c, false);
        }

        fn dispatch_after(t: u64, q: Id, b: Id) {
            later(t, q, Item::block(b));
        }

        fn dispatch_after_f(t: u64, q: Id, c: usize, f: usize) {
            later(t, q, Item::func(f, c));
        }

        fn dispatch_apply(n: usize, q: Id, b: Id) {
            apply(n, q, read_at(b + 16), b);
        }

        fn dispatch_apply_f(n: usize, q: Id, c: usize, f: usize) {
            apply(n, q, f, c);
        }

        fn dispatch_once(p: usize, b: Id) {
            once(p, read_at(b + 16), b);
        }

        fn dispatch_once_f(p: usize, c: usize, f: usize) {
            once(p, f, c);
        }

        fn dispatch_time(w: u64, d: i64) -> u64 {
            match w {
                u64::MAX => w,
                0 => uptime().saturating_add_signed(d).clamp(1, i64::MAX as u64),
                w if (w as i64) < 0 => from_wall(
                    if w == u64::MAX - 1 {
                        wall()
                    } else {
                        (w as i64).unsigned_abs()
                    }
                    .saturating_add_signed(d),
                ),
                w => match w.saturating_add_signed(d) {
                    t if t > i64::MAX as u64 => u64::MAX,
                    t => t.max(1),
                },
            }
        }

        fn dispatch_walltime(t: *const [i64; 2], d: i64) -> u64 {
            from_wall(
                if t.is_null() {
                    wall()
                } else {
                    (*t)[0] as u64 * 1_000_000_000 + (*t)[1] as u64
                }
                .saturating_add_signed(d),
            )
        }

        fn dispatch_group_create() -> Id {
            object("OS_dispatch_group", Group::default())
        }

        fn dispatch_group_enter(g: Id) {
            let mut state = group(g).state.lock().unwrap();
            state.count += 1;
            if state.count == 1 {
                objc_retain(g);
            }
        }

        fn dispatch_group_leave(g: Id) {
            let u = group(g);
            let then = {
                let mut state = u.state.lock().unwrap();
                if state.count == 0 {
                    eprintln!("yx: dispatch_group_leave without dispatch_group_enter");
                    sys::_exit(133);
                }
                state.count -= 1;
                if state.count > 0 {
                    return;
                }
                u.word.fetch_add(1, Release);
                std::mem::take(&mut state.then)
            };
            sys::futex_wake(u.word.as_ptr() as usize, i32::MAX);
            for (q, i) in then {
                submit(q, i);
                objc_release(q);
            }
            objc_release(g);
        }

        fn dispatch_group_wait(g: Id, t: u64) -> isize {
            let u = group(g);
            let value = {
                let state = u.state.lock().unwrap();
                if state.count == 0 {
                    return 0;
                }
                u.word.load(Acquire)
            };
            if t == 0 {
                return 1;
            }
            let end = deadline(t);
            waiting(|| {
                while u.word.load(Acquire) == value {
                    if !sleep_on(u.word.as_ptr() as usize, value, end) && u.word.load(Acquire) == value {
                        return 1;
                    }
                }
                0
            })
        }

        fn dispatch_group_notify(g: Id, q: Id, b: Id) {
            notify(g, q, Item::block(b));
        }

        fn dispatch_group_notify_f(g: Id, q: Id, c: usize, f: usize) {
            notify(g, q, Item::func(f, c));
        }

        fn dispatch_group_async(g: Id, q: Id, b: Id) {
            submit(q, in_group(g, Item::block(b)));
        }

        fn dispatch_group_async_f(g: Id, q: Id, c: usize, f: usize) {
            submit(q, in_group(g, Item::func(f, c)));
        }

        fn dispatch_semaphore_create(n: isize) -> Id {
            if n < 0 {
                return 0;
            }
            object(
                "OS_dispatch_semaphore",
                Semaphore {
                    count: AtomicU32::new(n as u32),
                    ..Default::default()
                },
            )
        }

        fn dispatch_semaphore_signal(o: Id) -> isize {
            let s = semaphore(o);
            let count = s.count.as_ptr() as usize;
            s.count.fetch_add(1, SeqCst);
            if s.waiters.load(SeqCst) == 0 {
                return 0;
            }
            sys::futex_wake(count, 1);
            1
        }

        fn dispatch_semaphore_wait(o: Id, t: u64) -> isize {
            let s = semaphore(o);
            let take = || s.count.try_update(SeqCst, SeqCst, |v| v.checked_sub(1)).is_ok();
            if take() {
                return 0;
            }
            if t == 0 {
                return 1;
            }
            for _ in 0..100 {
                std::hint::spin_loop();
                if s.count.load(Relaxed) > 0 && take() {
                    return 0;
                }
            }
            let end = deadline(t);
            waiting(|| {
                s.waiters.fetch_add(1, SeqCst);
                let result = loop {
                    if take() {
                        break 0;
                    }
                    if !sleep_on(s.count.as_ptr() as usize, 0, end) {
                        break !take() as isize;
                    }
                };
                s.waiters.fetch_sub(1, SeqCst);
                result
            })
        }

        fn dispatch_source_create(k: usize, h: usize, m: usize, q: Id) -> Id {
            let what = match k.wrapping_sub(source_kind(0)) / 8 {
                0 => Watch::Add,
                1 => Watch::Or,
                2 => Watch::Replace,
                3 => Watch::Timer,
                4 => Watch::Read,
                5 => Watch::Write,
                6 => Watch::Port,
                _ => {
                    static S: std::sync::Once = std::sync::Once::new();
                    S.call_once(|| {
                        eprintln!("yx: this kind of dispatch source is not written yet")
                    });
                    return 0;
                }
            };
            let o = object(
                "OS_dispatch_source",
                Source {
                    base: Base::default(),
                    what,
                    handle: h,
                    mask: m,
                    data: AtomicU64::new(0),
                    seen: AtomicU64::new(0),
                    state: Mutex::new(Src {
                        stopped: 1,
                        ..Default::default()
                    }),
                },
            );
            base(o).target.store(objc_retain(q), Release);
            o
        }

        fn dispatch_source_set_event_handler(o: Id, b: Id) {
            set_handler(o, some_block(b), |s| &mut s.on);
        }

        fn dispatch_source_set_event_handler_f(o: Id, f: usize) {
            set_handler(o, some_func(f), |s| &mut s.on);
        }

        fn dispatch_source_set_cancel_handler(o: Id, b: Id) {
            set_handler(o, some_block(b), |s| &mut s.stop);
        }

        fn dispatch_source_set_cancel_handler_f(o: Id, f: usize) {
            set_handler(o, some_func(f), |s| &mut s.stop);
        }

        fn dispatch_source_set_registration_handler(o: Id, b: Id) {
            set_handler(o, some_block(b), |s| &mut s.ready);
        }

        fn dispatch_source_set_timer(o: Id, start: u64, every: u64, leeway: u64) {
            let (slot, number, g) = {
                let mut state = source(o).state.lock().unwrap();
                if state.cancelled {
                    return;
                }
                state.gen += 1;
                source(o).data.store(0, Release);
                state.every = if every >= i64::MAX as u64 { 0 } else { every };
                let Some(at) = deadline(start) else { return };
                state.next = if at == 0 { uptime() } else { at };
                (state.slot(o), state.next, state.gen)
            };
            clock_add(number, Job::Timer(slot, g));
        }

        fn dispatch_source_merge_data(o: Id, v: usize) {
            let u = source(o);
            match u.what {
                Watch::Add => {
                    u.data.fetch_add(v as u64, AcqRel);
                }
                Watch::Or => {
                    u.data.fetch_or(v as u64, AcqRel);
                }
                Watch::Replace => u.data.store(v as u64, Release),
                _ => return,
            }
            poke(o);
        }

        fn dispatch_source_get_data(o: Id) -> usize {
            source(o).seen.load(Acquire) as usize
        }

        fn dispatch_source_get_handle(o: Id) -> usize {
            source(o).handle
        }

        fn dispatch_source_get_mask(o: Id) -> usize {
            source(o).mask
        }

        fn dispatch_source_testcancel(o: Id) -> isize {
            source(o).state.lock().unwrap().cancelled as isize
        }

        fn dispatch_source_cancel(o: Id) {
            {
                let mut state = source(o).state.lock().unwrap();
                if state.cancelled {
                    return;
                }
                state.cancelled = true;
                state.gen += 1;
                state.unwatch();
            }
            poke(o);
        }

        fn dispatch_data_create(p: usize, n: usize, q: Id, d: Id) -> Id {
            let memory = if d == 0 {
                let at = crate::mac::malloc(n.max(1));
                std::ptr::copy_nonoverlapping(p as *const u8, at as *mut u8, n);
                owned(at, n)
            } else {
                Arc::new(Memory {
                    at: p,
                    size: n,
                    free: (1..=3)
                        .find(|k| destructor(*k) == d)
                        .unwrap_or_else(|| objc::_Block_copy(d)),
                    queue: objc_retain(q),
                })
            };
            data_object(if n == 0 { vec![] } else { vec![(memory, 0, n)] })
        }

        fn dispatch_data_get_size(o: Id) -> usize {
            ivars::<Data>(o).size
        }

        fn dispatch_data_create_map(o: Id, p: *mut usize, n: *mut usize) -> Id {
            let bytes = data_bytes(o);
            if !p.is_null() {
                *p = bytes.as_ptr() as usize;
            }
            if !n.is_null() {
                *n = bytes.len();
            }
            objc_retain(o)
        }

        fn dispatch_data_create_concat(a: Id, b: Id) -> Id {
            let mut p = pieces(a);
            p.extend(pieces(b));
            data_object(p)
        }

        fn dispatch_data_create_subrange(o: Id, off: usize, n: usize) -> Id {
            let mut at = 0;
            let end = off.saturating_add(n);
            data_object(
                pieces(o)
                    .into_iter()
                    .filter_map(|(memory, o, n)| {
                        let (s, e) = (off.max(at), end.min(at + n));
                        let r = (s < e).then(|| (memory, o + s - at, e - s));
                        at += n;
                        r
                    })
                    .collect(),
            )
        }

        fn dispatch_data_apply(o: Id, b: Id) -> bool {
            let mut at = 0;
            for (memory, off, n) in pieces(o) {
                let from = memory.at + off;
                let one = data_object(vec![(memory, off, n)]);
                let go = crate::call_block!(b, (Id, usize, usize, usize) -> bool, one, at, from, n);
                objc_release(one);
                if !go {
                    return false;
                }
                at += n;
            }
            true
        }

        fn dispatch_data_copy_region(o: Id, at: usize, off: *mut usize) -> Id {
            let mut p = 0;
            for (memory, s, n) in pieces(o) {
                if at < p + n {
                    *off = p;
                    return data_object(vec![(memory, s, n)]);
                }
                p += n;
            }
            *off = p;
            data_object(vec![])
        }
    }
}

static EMPTY: OnceLock<Id> = OnceLock::new();

pub fn list(map: &mut HashMap<&'static str, usize>) {
    api::list(map);
    map.insert(
        "dispatch_queue_create_with_target$V2",
        create_with_target as *const () as usize,
    );
    map.insert("_dispatch_main_q", main_queue());
    map.insert("_dispatch_queue_attr_concurrent", attr(true, 2, false));
    for (i, name) in [
        "_dispatch_source_type_data_add",
        "_dispatch_source_type_data_or",
        "_dispatch_source_type_data_replace",
        "_dispatch_source_type_timer",
        "_dispatch_source_type_read",
        "_dispatch_source_type_write",
        "_dispatch_source_type_mach_recv",
    ]
    .into_iter()
    .enumerate()
    {
        map.insert(name, source_kind(i));
    }
    for (k, name) in [
        (FREE, "_dispatch_data_destructor_free"),
        (UNMAP, "_dispatch_data_destructor_munmap"),
        (KEEP, "_dispatch_data_destructor_none"),
    ] {
        map.insert(name, cell(destructor(k)));
    }
    if let Some(e) = EMPTY.get() {
        map.insert("_dispatch_data_empty", *e);
    }
}

mod kinds {
    use super::*;

    crate::classes! {
        class OS_object: NSObject [()] {}

        class OS_dispatch_object: OS_object [()] {}

        class OS_dispatch_queue: OS_dispatch_object [()] {}

        class OS_dispatch_queue_main: OS_dispatch_queue [Queue] {}

        class OS_dispatch_queue_global: OS_dispatch_queue [Queue] {}

        class OS_dispatch_queue_serial: OS_dispatch_queue [Queue] {}

        class OS_dispatch_queue_concurrent: OS_dispatch_queue [Queue] {}

        class OS_dispatch_queue_attr: OS_dispatch_object [Attr] {}

        class OS_dispatch_group: OS_dispatch_object [Group] {}

        class OS_dispatch_semaphore: OS_dispatch_object [Semaphore] {}

        class OS_dispatch_source: OS_dispatch_object [Source] {}
    }
}

pub fn register() {
    kinds::register();
    super::posix::text::register();

    unsafe extern "C" fn length(me: Id, _: Sel) -> usize {
        ivars::<Data>(me).size
    }

    unsafe extern "C" fn bytes(me: Id, _: Sel) -> usize {
        data_bytes(me).as_ptr() as usize
    }
    objc::define::<Data>(
        "OS_dispatch_data",
        if class_named("NSData").is_some() {
            "NSData"
        } else {
            "OS_dispatch_object"
        },
        vec![
            Method {
                sel: "length",
                enc: "Q@:",
                imp: length as *const () as usize,
            },
            Method {
                sel: "bytes",
                enc: "^v@:",
                imp: bytes as *const () as usize,
            },
        ],
        vec![],
    );
    EMPTY.get_or_init(|| unsafe {
        let e = data_object(vec![]);
        write_at(e - 8, 1i64 << 40);
        e
    });
}
