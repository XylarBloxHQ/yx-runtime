use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64};
use std::sync::{Arc, Condvar};
use std::time::{SystemTime, UNIX_EPOCH};

use super::*;
use crate::mac::dispatch;
use crate::mac::system::{self, uptime};
use crate::{call_block, sys};

extern "C" {
    fn eventfd(a: u32, f: i32) -> i32;
    fn ppoll(p: *mut Poll, n: u64, t: *const [i64; 2], s: usize) -> i32;
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Poll {
    fd: i32,
    want: i16,
    got: i16,
}

pub const EPOCH_2001: f64 = 978_307_200.0;

pub fn absolute_now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
        - EPOCH_2001
}

fn moment(t: f64) -> u64 {
    later(uptime(), t - absolute_now())
}

fn later(from: u64, s: f64) -> u64 {
    if s.is_nan() || s <= 0.0 {
        from
    } else if s > 4e9 {
        u64::MAX - 1
    } else {
        from + (s * 1e9) as u64
    }
}

fn date_of(t: u64) -> f64 {
    absolute_now() + (t as f64 - uptime() as f64) / 1e9
}

type Mode = u32;

const DEFAULT: Mode = 0;
const COMMON: Mode = 1;

static MODES: Mutex<Vec<(String, Id)>> = Mutex::new(Vec::new());

const FIRST: [&str; 4] = [
    "kCFRunLoopDefaultMode",
    "kCFRunLoopCommonModes",
    "NSEventTrackingRunLoopMode",
    "NSModalPanelRunLoopMode",
];

fn named(m: Mode) -> Id {
    with_modes(|t| t[m as usize].1)
}

fn with_modes<R>(f: impl FnOnce(&mut Vec<(String, Id)>) -> R) -> R {
    let mut modes = MODES.lock().unwrap();
    if modes.is_empty() {
        modes.extend(FIRST.map(|n| (n.to_string(), cfstr(n))));
    }
    f(&mut modes)
}

unsafe fn mode(object: Id) -> Mode {
    if object == 0 {
        return DEFAULT;
    }
    if let Some(i) = with_modes(|t| t.iter().position(|m| m.1 == object)) {
        return i as Mode;
    }
    let name = text(object);
    with_modes(|t| match t.iter().position(|m| m.0 == name) {
        Some(i) => i,
        None => {
            t.push((name.clone(), cfstr(&name)));
            t.len() - 1
        }
    } as Mode)
}

unsafe fn modes(a: Id) -> Vec<Mode> {
    items(a).into_iter().map(|m| mode(m)).collect()
}

struct Own(Id);

impl Own {
    unsafe fn new(o: Id) -> Own {
        Own(objc_retain(o))
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        unsafe {
            objc_release(self.0);
        }
    }
}

type Signal = Arc<(Mutex<bool>, Condvar)>;

struct Tell(Signal);

impl Drop for Tell {
    fn drop(&mut self) {
        *self.0 .0.lock().unwrap() = true;
        self.0 .1.notify_all();
    }
}

enum Work {
    Block(Own),
    Perform {
        target: Own,
        sel: Sel,
        arg: Own,
        _tell: Option<Tell>,
    },
}

struct Todo {
    seq: u64,
    order: usize,
    modes: Vec<Mode>,
    work: Work,
}

struct Entry {
    object: Own,
    modes: Vec<Mode>,
}

type Call = Arc<dyn Fn()>;

struct File {
    fd: i32,
    id: u64,
    callback: Call,
}

struct State {
    common: Vec<Mode>,
    timers: Vec<Entry>,
    sources: Vec<Entry>,
    observers: Vec<Entry>,
    todo: VecDeque<Todo>,
    files: Vec<File>,
    mode: Option<Mode>,
    stopped: bool,
    closed: bool,
    seq: u64,
}

unsafe impl Send for State {}

impl Default for State {
    fn default() -> Self {
        State {
            common: vec![DEFAULT],
            timers: vec![],
            sources: vec![],
            observers: vec![],
            todo: VecDeque::new(),
            files: vec![],
            mode: None,
            stopped: false,
            closed: false,
            seq: 0,
        }
    }
}

impl State {
    fn fits(&self, l: &[Mode], m: Mode) -> bool {
        l.contains(&m) || l.contains(&COMMON) && self.common.contains(&m)
    }

    fn empty(&self, mode: Mode) -> bool {
        self.files.is_empty()
            && !self
                .timers
                .iter()
                .chain(&self.sources)
                .any(|e| self.fits(&e.modes, mode))
            && !self.todo.iter().any(|t| self.fits(&t.modes, mode))
    }

    unsafe fn pick(&self, entries: &[Entry], mode: Mode, f: impl Fn(Id) -> bool) -> Vec<Own> {
        entries
            .iter()
            .filter(|e| f(e.object.0) && self.fits(&e.modes, mode))
            .map(|e| Own::new(e.object.0))
            .collect()
    }
}

const AWAKE: u32 = 0;
const ASLEEP: u32 = 1;
const CALLED: u32 = 2;

#[derive(Default)]
pub struct Loop {
    inner: Mutex<State>,
    state: AtomicU32,
    event: OnceLock<i32>,
    main: AtomicBool,
}

impl Loop {
    fn event(&self) -> i32 {
        *self
            .event
            .get_or_init(|| unsafe { eventfd(0, crate::sys::CLOSE_ON_START_AND_NEVER_WAIT) })
    }

    fn wake(&self) {
        if self.state.swap(CALLED, SeqCst) == ASLEEP {
            unsafe {
                sys::write(self.event(), &1u64 as *const u64 as *const _, 8);
            }
        }
    }
}

impl Drop for Loop {
    fn drop(&mut self) {
        if let Some(event) = self.event.get() {
            unsafe {
                sys::close(*event);
            }
        }
    }
}

pub fn main_loop() -> Id {
    static M: OnceLock<Id> = OnceLock::new();
    *M.get_or_init(|| unsafe {
        let l = create(class("NSRunLoop"));
        let run_loop = ivars::<Loop>(l);
        run_loop.main.store(true, Relaxed);
        run_loop.inner.lock().unwrap().common = vec![DEFAULT, 2, 3];
        l
    })
}

struct Mine(std::cell::Cell<Id>);

impl Drop for Mine {
    fn drop(&mut self) {
        unsafe {
            let object = self.0.get();
            if object == 0 {
                return;
            }
            let old = {
                let mut inner = ivars::<Loop>(object).inner.lock().unwrap();
                let o = std::mem::take(&mut *inner);
                inner.closed = true;
                o
            };
            for timer in &old.timers {
                if let Some(t) = try_ivars::<Timer>(timer.object.0) {
                    t.run_loop.store(0, Release);
                }
            }
            drop(old);
            objc_release(object);
        }
    }
}

thread_local! {
    static MINE: Mine = const { Mine(std::cell::Cell::new(0)) };
}

pub fn current_loop() -> Id {
    if system::is_main() {
        return main_loop();
    }
    MINE.with(|m| {
        if m.0.get() == 0 {
            m.0.set(unsafe { create(class("NSRunLoop")) });
        }
        m.0.get()
    })
}

pub fn new_loop() -> Id {
    unsafe { create(class("NSRunLoop")) }
}

pub fn adopt_loop(object: Id) {
    unsafe {
        MINE.with(|m| m.0.set(objc_retain(object)));
    }
}

#[derive(Default)]
enum Act {
    #[default]
    None,
    Target {
        target: Own,
        sel: Sel,
    },
    Block(Own),
    C {
        f: usize,
        ctx: Context,
    },
    Rust(Call),
    Perform {
        target: Own,
        sel: Sel,
        arg: Own,
    },
    Invoke(Own),
}

struct Context {
    info: usize,
    release: usize,
    words: [usize; 5],
}

impl Context {
    unsafe fn new(p: *const [usize; 5]) -> Context {
        let w = if p.is_null() { [0; 5] } else { *p };
        let info = if w[2] != 0 && w[1] != 0 {
            std::mem::transmute::<usize, extern "C" fn(usize) -> usize>(w[2])(w[1])
        } else {
            w[1]
        };
        Context {
            info,
            release: w[3],
            words: w,
        }
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        if self.release != 0 && self.info != 0 {
            unsafe { std::mem::transmute::<usize, extern "C" fn(usize)>(self.release)(self.info) }
        }
    }
}

struct Plan {
    act: Arc<Act>,
    info: Id,
    every: f64,
    order: isize,
    tolerance: f64,
}

unsafe impl Send for Plan {}

unsafe impl Sync for Plan {}

impl Default for Plan {
    fn default() -> Self {
        Plan {
            act: Arc::new(Act::None),
            info: 0,
            every: 0.0,
            order: 0,
            tolerance: 0.0,
        }
    }
}

impl Drop for Plan {
    fn drop(&mut self) {
        unsafe {
            objc_release(self.info);
        }
    }
}

#[derive(Default)]
pub struct Timer {
    plan: Mutex<Plan>,
    next: AtomicU64,
    repeats: AtomicBool,
    dead: AtomicBool,
    firing: AtomicBool,
    run_loop: AtomicUsize,
}

unsafe fn plan(t: Id, next: u64, every: f64, repeats: bool, act: Act, info: Id) -> Id {
    let timer = ivars::<Timer>(t);
    timer.next.store(next, Relaxed);
    timer.repeats.store(repeats, Relaxed);
    let every = if repeats { every.max(0.0001) } else { 0.0 };
    *timer.plan.lock().unwrap() = Plan {
        act: Arc::new(act),
        info: objc_retain(info),
        every,
        order: 0,
        tolerance: 0.0,
    };
    t
}

unsafe fn new_timer(next: u64, every: f64, repeats: bool, act: Act, info: Id) -> Id {
    plan(create(cls!("NSTimer")), next, every, repeats, act, info)
}

unsafe fn invalidate(object: Id) {
    let timer = ivars::<Timer>(object);
    if timer.dead.swap(true, AcqRel) {
        return;
    }
    objc_retain(object);
    let run_loop = timer.run_loop.swap(0, AcqRel);
    let gone = if run_loop != 0 {
        let mut inner = ivars::<Loop>(run_loop).inner.lock().unwrap();
        inner
            .timers
            .iter()
            .position(|e| e.object.0 == object)
            .map(|i| inner.timers.remove(i))
    } else {
        None
    };
    let plan = std::mem::take(&mut *timer.plan.lock().unwrap());
    drop((gone, plan));
    objc_release(object);
}

unsafe fn fire(t: Id) {
    let timer = ivars::<Timer>(t);
    if timer.dead.load(Acquire) || timer.firing.swap(true, AcqRel) {
        return;
    }
    let old = timer.next.load(Acquire);
    let (act, info) = {
        let p = timer.plan.lock().unwrap();
        (p.act.clone(), Own::new(p.info))
    };
    pooled(|| match &*act {
        Act::None => {}
        Act::Rust(f) => f(),
        Act::Block(b) => call_block!(b.0, (Id) -> (), t),
        Act::Invoke(i) => msg!(i.0, "invoke", () -> ()),
        Act::Target { target, sel } => send(target.0, *sel, t),
        Act::Perform { target, sel, arg } => send(target.0, *sel, arg.0),
        Act::C { f, ctx } => {
            std::mem::transmute::<usize, extern "C" fn(Id, usize)>(*f)(t, ctx.info)
        }
    });
    drop(info);
    if !timer.repeats.load(Relaxed) {
        invalidate(t);
    } else if !timer.dead.load(Acquire) {
        let every = ((timer.plan.lock().unwrap().every * 1e9) as u64).max(1);
        let now = uptime();
        if now >= old {
            let _ = timer.next.compare_exchange(
                old,
                old.saturating_add(((now - old) / every + 1).saturating_mul(every)),
                AcqRel,
                Relaxed,
            );
        }
    }
    timer.firing.store(false, Release);
}

unsafe fn send(object: Id, selector: Sel, a: Id) {
    std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel, Id)>(objc_msgSend as *const ())(
        object, selector, a,
    )
}

unsafe fn add_timer(l: Id, t: Id, mode: Mode) {
    if t == 0 {
        return;
    }
    let timer = ivars::<Timer>(t);
    if timer.dead.load(Acquire) {
        return;
    }
    let run_loop = ivars::<Loop>(l);
    {
        let mut inner = run_loop.inner.lock().unwrap();
        match inner.timers.iter_mut().find(|e| e.object.0 == t) {
            Some(timers) => {
                if !timers.modes.contains(&mode) {
                    timers.modes.push(mode);
                }
            }
            None => {
                if timer
                    .run_loop
                    .compare_exchange(0, l, AcqRel, Relaxed)
                    .is_err()
                {
                    return;
                }
                inner.timers.push(Entry {
                    object: Own::new(t),
                    modes: vec![mode],
                });
            }
        }
    }
    changed(l);
}

unsafe fn changed(l: Id) {
    if ivars::<Loop>(l).state.load(SeqCst) != AWAKE || l != current_loop() {
        ivars::<Loop>(l).wake();
    }
}

pub fn timer(seconds: f64, repeats: bool, f: Box<dyn Fn()>) -> Id {
    unsafe {
        let timer = new_timer(
            later(uptime(), seconds),
            seconds,
            repeats,
            Act::Rust(f.into()),
            0,
        );
        add_timer(current_loop(), timer, COMMON);
        auto(timer)
    }
}

#[derive(Default)]
pub struct Source {
    ctx: Mutex<Option<Box<(Context, [usize; 10])>>>,
    order: std::sync::atomic::AtomicIsize,
    signalled: AtomicBool,
    dead: AtomicBool,
    loops: Mutex<Vec<(Id, Mode)>>,
}

unsafe impl Send for Context {}

unsafe impl Send for Act {}

unsafe impl Sync for Act {}

unsafe fn tell_source(object: Id, word: usize, l: Id, mode: Mode) {
    let (f, info) = match &*ivars::<Source>(object).ctx.lock().unwrap() {
        Some(c) => (c.1[word], c.0.info),
        None => return,
    };
    if f != 0 {
        let ms: Vec<Mode> = if mode == COMMON {
            ivars::<Loop>(l).inner.lock().unwrap().common.clone()
        } else {
            vec![mode]
        };
        for m in ms {
            std::mem::transmute::<usize, extern "C" fn(usize, Id, Id)>(f)(info, l, named(m));
        }
    }
}

unsafe fn add_source(l: Id, object: Id, mode: Mode) {
    if object == 0 {
        return;
    }
    if let Some(source) = try_ivars::<Source>(object) {
        if source.dead.load(Acquire) {
            return;
        }
        let mut loops = source.loops.lock().unwrap();
        if loops.contains(&(l, mode)) {
            return;
        }
        loops.push((l, mode));
    }
    {
        let mut inner = ivars::<Loop>(l).inner.lock().unwrap();
        match inner.sources.iter_mut().find(|e| e.object.0 == object) {
            Some(sources) => {
                if !sources.modes.contains(&mode) {
                    sources.modes.push(mode)
                }
            }
            None => inner.sources.push(Entry {
                object: Own::new(object),
                modes: vec![mode],
            }),
        }
    }
    if try_ivars::<Source>(object).is_some() {
        tell_source(object, 7, l, mode);
    }
    changed(l);
}

unsafe fn remove_source(l: Id, object: Id, mode: Mode) {
    let gone = {
        let mut inner = ivars::<Loop>(l).inner.lock().unwrap();
        let Some(i) = inner.sources.iter().position(|e| e.object.0 == object) else {
            return;
        };
        let source = &mut inner.sources[i];
        source.modes.retain(|x| *x != mode);
        if source.modes.is_empty() {
            Some(inner.sources.remove(i))
        } else {
            None
        }
    };
    if let Some(v) = try_ivars::<Source>(object) {
        v.loops.lock().unwrap().retain(|x| *x != (l, mode));
        tell_source(object, 8, l, mode);
    }
    drop(gone);
    changed(l);
}

#[derive(Default)]
struct Watch {
    act: Option<Arc<Act>>,
    mask: usize,
    repeats: bool,
    order: isize,
}

#[derive(Default)]
pub struct Observer {
    w: Mutex<Watch>,
    dead: AtomicBool,
    busy: AtomicBool,
}

unsafe fn notify(l: Id, mode: Mode, what: usize) {
    let mut objects = {
        let inner = ivars::<Loop>(l).inner.lock().unwrap();
        if inner.observers.is_empty() {
            return;
        }
        inner.pick(&inner.observers, mode, |o| {
            let v = ivars::<Observer>(o);
            !v.dead.load(Acquire) && v.w.lock().unwrap().mask & what != 0
        })
    };
    objects.sort_by_key(|o| ivars::<Observer>(o.0).w.lock().unwrap().order);
    for owned in objects {
        let observer = ivars::<Observer>(owned.0);
        if observer.dead.load(Acquire) || observer.busy.swap(true, AcqRel) {
            continue;
        }
        let (act, again) = {
            let w = observer.w.lock().unwrap();
            (w.act.clone(), w.repeats)
        };
        if !again {
            stop_observer(owned.0);
        }
        match act.as_deref() {
            Some(Act::Block(b)) => call_block!(b.0, (Id, usize) -> (), owned.0, what),
            Some(Act::C { f, ctx }) => {
                std::mem::transmute::<usize, extern "C" fn(Id, usize, usize)>(*f)(
                    owned.0, what, ctx.info,
                )
            }
            _ => {}
        }
        observer.busy.store(false, Release);
    }
}

unsafe fn stop_observer(object: Id) {
    let observer = ivars::<Observer>(object);
    if observer.dead.swap(true, AcqRel) {
        return;
    }
    let l = current_loop();
    let entry = {
        let mut inner = ivars::<Loop>(l).inner.lock().unwrap();
        inner
            .observers
            .iter()
            .position(|e| e.object.0 == object)
            .map(|i| inner.observers.remove(i))
    };
    let a = observer.w.lock().unwrap().act.take();
    drop((entry, a));
}

static NEXT: AtomicU64 = AtomicU64::new(1);

pub fn watch(fd: i32, f: Box<dyn Fn()>) -> u64 {
    watch_on(main_loop(), fd, f)
}

pub fn watch_on(l: Id, fd: i32, f: Box<dyn Fn()>) -> u64 {
    let id = NEXT.fetch_add(1, Relaxed);
    unsafe {
        ivars::<Loop>(l).inner.lock().unwrap().files.push(File {
            fd,
            id,
            callback: f.into(),
        });
        changed(l);
    }
    id
}

pub fn unwatch(id: u64) {
    if !unwatch_on(main_loop(), id) {
        unwatch_on(current_loop(), id);
    }
}

pub fn unwatch_on(l: Id, id: u64) -> bool {
    unsafe {
        let file = {
            let mut inner = ivars::<Loop>(l).inner.lock().unwrap();
            inner
                .files
                .iter()
                .position(|f| f.id == id)
                .map(|i| inner.files.remove(i))
        };
        if file.is_some() {
            changed(l);
        }
        file.is_some()
    }
}

type Shared = (i32, fn() -> bool, fn(bool));

static SHARED: Mutex<Vec<Shared>> = Mutex::new(Vec::new());

pub fn watch_shared(fd: i32, before: fn() -> bool, after: fn(bool)) {
    SHARED.lock().unwrap().push((fd, before, after));
    unsafe {
        ivars::<Loop>(main_loop()).wake();
    }
}

unsafe fn work(l: Id, mode: Mode) -> bool {
    let run_loop = ivars::<Loop>(l);
    let end = {
        let inner = run_loop.inner.lock().unwrap();
        if inner.todo.is_empty() {
            return false;
        }
        inner.seq
    };
    let mut did = false;
    loop {
        let todo = {
            let mut inner = run_loop.inner.lock().unwrap();
            let i = (0..inner.todo.len())
                .filter(|i| inner.todo[*i].seq <= end && inner.fits(&inner.todo[*i].modes, mode))
                .min_by_key(|i| (inner.todo[*i].order, inner.todo[*i].seq));
            match i {
                Some(i) => inner.todo.remove(i).unwrap(),
                None => return did,
            }
        };
        pooled(|| match &todo.work {
            Work::Block(b) => call_block!(b.0, () -> ()),
            Work::Perform {
                target, sel, arg, ..
            } => {
                did = true;
                send(target.0, *sel, arg.0)
            }
        });
        drop(todo);
    }
}

unsafe fn sources(l: Id, mode: Mode, once: bool) -> bool {
    let mut objects = {
        let inner = ivars::<Loop>(l).inner.lock().unwrap();
        inner.pick(&inner.sources, mode, |o| {
            try_ivars::<Source>(o).is_some_and(|v| v.signalled.load(Acquire))
        })
    };
    if objects.is_empty() {
        return false;
    }
    objects.sort_by_key(|o| ivars::<Source>(o.0).order.load(Relaxed));
    let mut did = false;
    for owned in objects {
        let source = ivars::<Source>(owned.0);
        if source.dead.load(Acquire) || !source.signalled.swap(false, AcqRel) {
            continue;
        }
        let ctx = source
            .ctx
            .lock()
            .unwrap()
            .as_ref()
            .map(|c| (c.1[9], c.0.info));
        if let Some((f, info)) = ctx {
            if f != 0 {
                pooled(|| std::mem::transmute::<usize, extern "C" fn(usize)>(f)(info));
            }
            did = true;
            if once {
                break;
            }
        }
    }
    did
}

fn next_timer(l: Id, mode: Mode) -> u64 {
    unsafe {
        let inner = ivars::<Loop>(l).inner.lock().unwrap();
        inner
            .timers
            .iter()
            .filter(|e| inner.fits(&e.modes, mode))
            .map(|e| ivars::<Timer>(e.object.0))
            .filter(|t| !t.firing.load(Relaxed))
            .map(|t| t.next.load(Acquire))
            .min()
            .unwrap_or(u64::MAX)
    }
}

unsafe fn timers(l: Id, mode: Mode) {
    let now = uptime();
    let mut objects = {
        let inner = ivars::<Loop>(l).inner.lock().unwrap();
        if inner.timers.is_empty() {
            return;
        }
        inner.pick(&inner.timers, mode, |o| {
            ivars::<Timer>(o).next.load(Acquire) <= now
        })
    };
    objects.sort_by_key(|o| ivars::<Timer>(o.0).next.load(Relaxed));
    for o in objects {
        fire(o.0);
    }
}

unsafe fn sleep(l: Id, main: bool, until: u64) -> Option<bool> {
    let run_loop = ivars::<Loop>(l);
    let mut polls = vec![Poll {
        fd: run_loop.event(),
        want: 1,
        got: 0,
    }];
    let mut until = until;
    let files: Vec<(u64, Call)> = {
        let inner = run_loop.inner.lock().unwrap();
        polls.extend(inner.files.iter().map(|file| Poll {
            fd: file.fd,
            want: 1,
            got: 0,
        }));
        inner
            .files
            .iter()
            .map(|f| (f.id, f.callback.clone()))
            .collect()
    };
    let first = polls.len();
    let shared: Vec<Shared> = if run_loop.main.load(Relaxed) {
        SHARED
            .lock()
            .unwrap()
            .iter()
            .copied()
            .filter(|s| {
                let ok = s.1();
                if !ok {
                    until = 0;
                }
                ok
            })
            .collect()
    } else {
        vec![]
    };
    polls.extend(shared.iter().map(|s| Poll {
        fd: s.0,
        want: 1,
        got: 0,
    }));
    if main {
        polls.push(Poll {
            fd: dispatch::main_fd(),
            want: 1,
            got: 0,
        });
    }
    if run_loop
        .state
        .compare_exchange(AWAKE, ASLEEP, SeqCst, SeqCst)
        .is_err()
    {
        until = 0;
    }
    let now = uptime();
    let ns = until.saturating_sub(now);
    let t = [(ns / 1_000_000_000) as i64, (ns % 1_000_000_000) as i64];
    let n = ppoll(
        polls.as_mut_ptr(),
        polls.len() as u64,
        if until >= u64::MAX - 1 {
            std::ptr::null()
        } else {
            &t
        },
        0,
    );
    run_loop.state.store(AWAKE, SeqCst);
    if n < 0 {
        polls.iter_mut().for_each(|p| p.got = 0);
    }
    if polls[0].got != 0 {
        let mut b = 0u64;
        sys::read(polls[0].fd, &mut b as *mut u64 as *mut _, 8);
    }
    for (i, s) in shared.iter().enumerate() {
        s.2(polls[first + i].got != 0);
    }

    thread_local! {
        static SINCE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    }

    if main {
        if run_loop.inner.lock().unwrap().stopped {
            let now = uptime();
            if SINCE.get() == 0 {
                SINCE.set(now);
            }
            if now - SINCE.get() < 2_000_000 {
                return None;
            }
        }
        SINCE.set(0);
    }
    let mut did = false;
    if main && polls[polls.len() - 1].got != 0 {
        did = true;
        pooled(dispatch::main_drain);
    }
    for (i, (id, f)) in files.iter().enumerate() {
        if polls[i + 1].got != 0
            && run_loop
                .inner
                .lock()
                .unwrap()
                .files
                .iter()
                .any(|f| f.id == *id)
        {
            did = true;
            pooled(|| f());
        }
    }
    Some(did)
}

const FINISHED: i32 = 1;
const STOPPED: i32 = 2;
const TIMED_OUT: i32 = 3;
const HANDLED: i32 = 4;

unsafe fn run(l: Id, mode: Mode, seconds: f64, once: bool) -> i32 {
    let run_loop = ivars::<Loop>(l);
    let main = run_loop.main.load(Relaxed) && run_loop.inner.lock().unwrap().common.contains(&mode);
    let old = {
        let mut inner = run_loop.inner.lock().unwrap();
        if !main && inner.empty(mode) {
            return FINISHED;
        }
        (inner.mode.replace(mode), std::mem::take(&mut inner.stopped))
    };
    let end = if seconds <= 0.0 {
        0
    } else {
        later(uptime(), seconds)
    };
    notify(l, mode, 1);
    let result = loop {
        notify(l, mode, 2);
        notify(l, mode, 4);
        let mut did = work(l, mode);
        if sources(l, mode, once) {
            did = true;
            work(l, mode);
        }
        let doze = !did && end != 0;
        if doze {
            notify(l, mode, 32);
        }
        let r = sleep(
            l,
            main,
            if doze {
                end.min(next_timer(l, mode))
            } else {
                0
            },
        );
        if doze {
            notify(l, mode, 64);
        }
        let Some(r) = r else { break STOPPED };
        did |= r;
        timers(l, mode);
        did |= work(l, mode);
        let inner = run_loop.inner.lock().unwrap();
        if did && once {
            break HANDLED;
        }
        if end == 0 || end < u64::MAX - 1 && uptime() >= end {
            break TIMED_OUT;
        }
        if inner.stopped {
            break STOPPED;
        }
        if !main && inner.empty(mode) {
            break FINISHED;
        }
    };
    notify(l, mode, 128);
    let mut s = run_loop.inner.lock().unwrap();
    (s.mode, s.stopped) = old;
    result
}

pub unsafe fn run_mode(m: Id, seconds: f64, return_after_source: bool) -> i32 {
    run(current_loop(), mode(m), seconds, return_after_source)
}

unsafe fn stop(l: Id) {
    let v = ivars::<Loop>(l);
    v.inner.lock().unwrap().stopped = true;
    v.wake();
}

pub fn stop_main() {
    unsafe { stop(main_loop()) }
}

pub fn wake_main() {
    unsafe { ivars::<Loop>(main_loop()).wake() }
}

unsafe fn enqueue(l: Id, modes: Vec<Mode>, order: usize, w: Work) {
    let run_loop = ivars::<Loop>(l);
    {
        let mut inner = run_loop.inner.lock().unwrap();
        if inner.closed {
            drop(inner);
            return drop(w);
        }
        inner.seq += 1;
        let seq = inner.seq;
        inner.todo.push_back(Todo {
            seq,
            order,
            modes,
            work: w,
        });
    }
    changed(l);
}

pub unsafe fn perform_on(l: Id, target: Id, sel: Sel, arg: Id, wait: bool, m: Id) {
    let ms = if m == 0 { vec![COMMON] } else { modes(m) };
    if ms.is_empty() {
        return;
    }
    if wait && l == current_loop() {
        return send(target, sel, arg);
    }
    let done: Option<Signal> = wait.then(Default::default);
    enqueue(
        l,
        ms,
        0,
        Work::Perform {
            target: Own::new(target),
            sel,
            arg: Own::new(arg),
            _tell: done.clone().map(Tell),
        },
    );
    if let Some(d) = done {
        let mut g = d.0.lock().unwrap();
        while !*g {
            g = d.1.wait(g).unwrap();
        }
    }
}

unsafe fn perform_later(object: Id, selector: Sel, a: Id, d: f64, ms: Vec<Mode>) {
    let timer = new_timer(
        later(uptime(), d),
        0.0,
        false,
        Act::Perform {
            target: Own::new(object),
            sel: selector,
            arg: Own::new(a),
        },
        0,
    );
    for m in ms {
        add_timer(current_loop(), timer, m);
    }
    objc_release(timer);
}

unsafe fn cancel_later(target: Id, what: Option<(Sel, Id)>) {
    let objects: Vec<Own> = {
        let s = ivars::<Loop>(current_loop()).inner.lock().unwrap();
        s.timers.iter().map(|e| Own::new(e.object.0)).collect()
    };
    for owned in objects {
        let act = ivars::<Timer>(owned.0).plan.lock().unwrap().act.clone();
        if let Act::Perform {
            target: o,
            sel,
            arg,
        } = &*act
        {
            if o.0 == target
                && what.is_none_or(|(q, a)| q == *sel && (a == arg.0 || equal(a, arg.0)))
            {
                invalidate(owned.0);
            }
        }
    }
}

unsafe fn when(object: Id) -> f64 {
    if object == 0 {
        absolute_now()
    } else {
        msg!(object, "timeIntervalSinceReferenceDate", () -> f64)
    }
}

unsafe fn block_of(b: Id) -> Own {
    Own(_Block_copy(b))
}

crate::classes! {
    class NSRunLoop: NSObject [Loop] {
        + "currentRunLoop" "@@:"
        fn(me: Id, s: Sel) -> Id {
            current_loop()
        }

        + "mainRunLoop" "@@:"
        fn(me: Id, s: Sel) -> Id {
            main_loop()
        }

        - "getCFRunLoop" "^{__CFRunLoop=}@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        - "currentMode" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let m = ivars::<Loop>(me).inner.lock().unwrap().mode;
            m.map_or(0, named)
        }

        - "run" "v@:"
        fn(me: Id, s: Sel) {
            while !matches!(run(me, DEFAULT, 1e10, false), FINISHED | STOPPED) {}
        }

        - "runUntilDate:" "v@:@"
        fn(me: Id, s: Sel, d: Id) {
            let end = when(d);
            loop {
                let left = end - absolute_now();
                if run(me, DEFAULT, left, false) == FINISHED || left <= 0.0 || end <= absolute_now()
                {
                    return;
                }
            }
        }

        - "runMode:beforeDate:" "c@:@@"
        fn(me: Id, s: Sel, m: Id, d: Id) -> bool {
            run(me, mode(m), when(d) - absolute_now(), true) != FINISHED
        }

        - "acceptInputForMode:beforeDate:" "v@:@@"
        fn(me: Id, s: Sel, m: Id, d: Id) {
            run(me, mode(m), when(d) - absolute_now(), true);
        }

        - "limitDateForMode:" "@@:@"
        fn(me: Id, s: Sel, m: Id) -> Id {
            let m = mode(m);
            timers(me, m);
            if !ivars::<Loop>(me).main.load(Relaxed) && ivars::<Loop>(me).inner.lock().unwrap().empty(m) {
                return 0;
            }
            let timer = next_timer(me, m);
            if timer >= u64::MAX - 1 {
                msg!(cls!("NSDate"), "distantFuture", () -> Id)
            } else {
                msg!(
                    cls!("NSDate"),
                    "dateWithTimeIntervalSinceReferenceDate:",
                    (f64) -> Id,
                    date_of(timer)
                )
            }
        }

        - "addTimer:forMode:" "v@:@@"
        fn(me: Id, s: Sel, t: Id, m: Id) {
            add_timer(me, t, mode(m))
        }

        - "addPort:forMode:" "v@:@@"
        fn(me: Id, s: Sel, p: Id, m: Id) {
            add_source(me, p, mode(m))
        }

        - "removePort:forMode:" "v@:@@"
        fn(me: Id, s: Sel, p: Id, m: Id) {
            remove_source(me, p, mode(m))
        }

        - "performBlock:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            if b != 0 {
                enqueue(me, vec![COMMON], 0, Work::Block(block_of(b)))
            }
        }

        - "performInModes:block:" "v@:@@?"
        fn(me: Id, s: Sel, m: Id, b: Id) {
            if b != 0 {
                enqueue(me, modes(m), 0, Work::Block(block_of(b)))
            }
        }

        - "performSelector:target:argument:order:modes:" "v@::@@Q@"
        fn(me: Id, s: Sel, q: Sel, t: Id, a: Id, order: usize, m: Id) {
            enqueue(
                me,
                modes(m),
                order,
                Work::Perform {
                    target: Own::new(t),
                    sel: q,
                    arg: Own::new(a),
                    _tell: None,
                },
            )
        }

        - "cancelPerformSelector:target:argument:" "v@::@@"
        fn(me: Id, s: Sel, q: Sel, t: Id, a: Id) {
            forget(me, t, Some((q, a)))
        }

        - "cancelPerformSelectorsWithTarget:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            forget(me, t, None)
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let text = {
                let inner = ivars::<Loop>(me).inner.lock().unwrap();
                format!(
                    "<NSRunLoop {me:#x}>{{main = {}, timers = {}, sources = {}, observers = {}}}",
                    ivars::<Loop>(me).main.load(Relaxed),
                    inner.timers.len(),
                    inner.sources.len(),
                    inner.observers.len()
                )
            };
            string(&text)
        }
    }

    class NSTimer: NSObject [Timer] {
        + "timerWithTimeInterval:target:selector:userInfo:repeats:" "@@:d@:@c"
        fn(me: Id, s: Sel, d: f64, t: Id, q: Sel, i: Id, r: i8) -> Id {
            auto(new_timer(
                later(uptime(), d.max(0.0001)),
                d,
                r != 0,
                Act::Target {
                    target: Own::new(t),
                    sel: q,
                },
                i,
            ))
        }

        + "scheduledTimerWithTimeInterval:target:selector:userInfo:repeats:" "@@:d@:@c"
        fn(me: Id, s: Sel, d: f64, t: Id, q: Sel, i: Id, r: i8) -> Id {
            scheduled(new_timer(
                later(uptime(), d.max(0.0001)),
                d,
                r != 0,
                Act::Target {
                    target: Own::new(t),
                    sel: q,
                },
                i,
            ))
        }

        + "timerWithTimeInterval:invocation:repeats:" "@@:d@c"
        fn(me: Id, s: Sel, d: f64, i: Id, r: i8) -> Id {
            auto(new_timer(
                later(uptime(), d.max(0.0001)),
                d,
                r != 0,
                Act::Invoke(Own::new(i)),
                0,
            ))
        }

        + "scheduledTimerWithTimeInterval:invocation:repeats:" "@@:d@c"
        fn(me: Id, s: Sel, d: f64, i: Id, r: i8) -> Id {
            scheduled(new_timer(
                later(uptime(), d.max(0.0001)),
                d,
                r != 0,
                Act::Invoke(Own::new(i)),
                0,
            ))
        }

        + "timerWithTimeInterval:repeats:block:" "@@:dc@?"
        fn(me: Id, s: Sel, d: f64, r: i8, b: Id) -> Id {
            auto(new_timer(
                later(uptime(), d.max(0.0001)),
                d,
                r != 0,
                Act::Block(block_of(b)),
                0,
            ))
        }

        + "scheduledTimerWithTimeInterval:repeats:block:" "@@:dc@?"
        fn(me: Id, s: Sel, d: f64, r: i8, b: Id) -> Id {
            scheduled(new_timer(
                later(uptime(), d.max(0.0001)),
                d,
                r != 0,
                Act::Block(block_of(b)),
                0,
            ))
        }

        - "initWithFireDate:interval:target:selector:userInfo:repeats:" "@@:@d@:@c"
        fn(me: Id, s: Sel, f: Id, d: f64, t: Id, q: Sel, i: Id, r: i8) -> Id {
            plan(
                me,
                moment(when(f)),
                d,
                r != 0,
                Act::Target {
                    target: Own::new(t),
                    sel: q,
                },
                i,
            )
        }

        - "initWithFireDate:interval:repeats:block:" "@@:@dc@?"
        fn(me: Id, s: Sel, f: Id, d: f64, r: i8, b: Id) -> Id {
            plan(me, moment(when(f)), d, r != 0, Act::Block(block_of(b)), 0)
        }

        - "fire" "v@:"
        fn(me: Id, s: Sel) {
            let timer = ivars::<Timer>(me);
            let at = timer.next.load(Acquire);
            fire(me);
            if !timer.dead.load(Acquire) && at > uptime() {
                timer.next.store(at, Release);
            }
        }

        - "fireDate" "@@:"
        fn(me: Id, s: Sel) -> Id {
            msg!(
                cls!("NSDate"),
                "dateWithTimeIntervalSinceReferenceDate:",
                (f64) -> Id,
                date_of(ivars::<Timer>(me).next.load(Acquire))
            )
        }

        - "setFireDate:" "v@:@"
        fn(me: Id, s: Sel, d: Id) {
            set_next(me, when(d))
        }

        - "timeInterval" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            ivars::<Timer>(me).plan.lock().unwrap().every
        }

        - "tolerance" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            ivars::<Timer>(me).plan.lock().unwrap().tolerance
        }

        - "setTolerance:" "v@:d"
        fn(me: Id, s: Sel, t: f64) {
            ivars::<Timer>(me).plan.lock().unwrap().tolerance = t;
        }

        - "userInfo" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let o = objc_retain(ivars::<Timer>(me).plan.lock().unwrap().info);
            auto(o)
        }

        - "isValid" "c@:"
        fn(me: Id, s: Sel) -> bool {
            !ivars::<Timer>(me).dead.load(Acquire)
        }

        - "invalidate" "v@:"
        fn(me: Id, s: Sel) {
            invalidate(me)
        }
    }

    class __NSCFRunLoopSource: NSObject [Source] {}

    class __NSCFRunLoopObserver: NSObject [Observer] {}

    class NSPort: NSObject [()] {
        + "port" "@@:"
        fn(me: Id, s: Sel) -> Id {
            auto(create(me))
        }

        - "scheduleInRunLoop:forMode:" "v@:@@"
        fn(me: Id, s: Sel, l: Id, m: Id) {
            add_source(l, me, mode(m))
        }

        - "removeFromRunLoop:forMode:" "v@:@@"
        fn(me: Id, s: Sel, l: Id, m: Id) {
            remove_source(l, me, mode(m))
        }

        - "invalidate" "v@:"
        fn(me: Id, s: Sel) {}

        - "isValid" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        - "setDelegate:" "v@:@"
        fn(me: Id, s: Sel, d: Id) {
            partly!("NSPort only keeps a run loop alive, messages do not arrive")
        }
    }

    class NSMachPort: NSPort [()] {
        + "portWithMachPort:" "@@:I"
        fn(me: Id, s: Sel, p: u32) -> Id {
            auto(create(me))
        }

        - "machPort" "I@:"
        fn(me: Id, s: Sel) -> u32 {
            0
        }
    }

    class NSMessagePort: NSPort [()] {}
}

unsafe fn scheduled(t: Id) -> Id {
    add_timer(current_loop(), t, DEFAULT);
    auto(t)
}

unsafe fn set_next(t: Id, at: f64) {
    let timer = ivars::<Timer>(t);
    if timer.dead.load(Acquire) {
        return;
    }
    timer.next.store(moment(at), Release);
    let run_loop = timer.run_loop.load(Acquire);
    if run_loop != 0 {
        changed(run_loop);
    }
}

unsafe fn forget(l: Id, target: Id, what: Option<(Sel, Id)>) {
    let mut gone = vec![];
    let mut inner = ivars::<Loop>(l).inner.lock().unwrap();
    let mut i = 0;
    while i < inner.todo.len() {
        let hit = match &inner.todo[i].work {
            Work::Perform {
                target: owned,
                sel,
                arg,
                ..
            } => owned.0 == target && what.is_none_or(|(q, a)| q == *sel && a == arg.0),
            _ => false,
        };
        if hit {
            gone.push(inner.todo.remove(i));
        } else {
            i += 1;
        }
    }
    drop(inner);
}

crate::extend! { register_more,
    NSObject {
        - "performSelectorOnMainThread:withObject:waitUntilDone:" "v@::@c"
        fn(me: Id, s: Sel, q: Sel, a: Id, w: i8) {
            perform_on(main_loop(), me, q, a, w != 0, 0)
        }

        - "performSelectorOnMainThread:withObject:waitUntilDone:modes:" "v@::@c@"
        fn(me: Id, s: Sel, q: Sel, a: Id, w: i8, m: Id) {
            perform_on(main_loop(), me, q, a, w != 0, m)
        }

        - "performSelector:withObject:afterDelay:" "v@::@d"
        fn(me: Id, s: Sel, q: Sel, a: Id, d: f64) {
            perform_later(me, q, a, d, vec![DEFAULT])
        }

        - "performSelector:withObject:afterDelay:inModes:" "v@::@d@"
        fn(me: Id, s: Sel, q: Sel, a: Id, d: f64, m: Id) {
            perform_later(me, q, a, d, modes(m))
        }

        + "cancelPreviousPerformRequestsWithTarget:selector:object:" "v@:@:@"
        fn(me: Id, s: Sel, t: Id, q: Sel, a: Id) {
            cancel_later(t, Some((q, a)))
        }

        + "cancelPreviousPerformRequestsWithTarget:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            cancel_later(t, None)
        }
    }
}

crate::apis_c! {
    fn CFRunLoopGetCurrent() -> Id {
        current_loop()
    }

    fn CFRunLoopGetMain() -> Id {
        main_loop()
    }

    fn CFRunLoopRun() {
        while !matches!(
            run(current_loop(), DEFAULT, 1e10, false),
            FINISHED | STOPPED
        ) {}
    }

    fn CFRunLoopRunInMode(m: Id, seconds: f64, once: u8) -> i32 {
        run_mode(m, seconds, once != 0)
    }

    fn CFRunLoopStop(l: Id) {
        stop(l)
    }

    fn CFRunLoopWakeUp(l: Id) {
        ivars::<Loop>(l).wake()
    }

    fn CFRunLoopIsWaiting(l: Id) -> bool {
        ivars::<Loop>(l).state.load(SeqCst) == ASLEEP
    }

    fn CFRunLoopCopyCurrentMode(l: Id) -> Id {
        let m = ivars::<Loop>(l).inner.lock().unwrap().mode;
        m.map_or(0, named)
    }

    fn CFRunLoopCopyAllModes(l: Id) -> Id {
        let list: Vec<Id> = {
            let inner = ivars::<Loop>(l).inner.lock().unwrap();
            let mut common = inner.common.clone();
            for e in inner.timers.iter().chain(&inner.sources).chain(&inner.observers) {
                common.extend(e.modes.iter().filter(|x| **x != COMMON));
            }
            common.sort();
            common.dedup();
            common.into_iter().map(named).collect()
        };
        objc_retain(array(&list))
    }

    fn CFRunLoopAddCommonMode(l: Id, m: Id) {
        let m = mode(m);
        let mut inner = ivars::<Loop>(l).inner.lock().unwrap();
        if !inner.common.contains(&m) {
            inner.common.push(m);
        }
    }

    fn CFRunLoopPerformBlock(l: Id, m: Id, b: Id) {
        if b == 0 {
            return;
        }
        let ms = if is!(m, "NSString") || m == 0 {
            vec![mode(m)]
        } else {
            modes(m)
        };
        enqueue(l, ms, 0, Work::Block(block_of(b)))
    }

    fn CFRunLoopGetNextTimerFireDate(l: Id, m: Id) -> f64 {
        let timer = next_timer(l, mode(m));
        if timer == u64::MAX {
            0.0
        } else {
            date_of(timer)
        }
    }

    fn CFRunLoopSourceCreate(a: Id, order: isize, c: *const [usize; 10]) -> Id {
        let c = *c;
        if c[0] != 0 {
            partly!("run loop sources with a mach port never fire");
        }
        let o = create(cls!("__NSCFRunLoopSource"));
        let source = ivars::<Source>(o);
        source.order.store(order, Relaxed);
        let mut w = c;
        if c[0] != 0 {
            w[7] = 0;
            w[8] = 0;
            w[9] = 0;
        }
        *source.ctx.lock().unwrap() = Some(Box::new((Context::new(c.as_ptr() as *const _), w)));
        o
    }

    fn CFRunLoopSourceGetOrder(o: Id) -> isize {
        ivars::<Source>(o).order.load(Relaxed)
    }

    fn CFRunLoopSourceGetContext(o: Id, c: *mut [usize; 10]) {
        if let Some(x) = &*ivars::<Source>(o).ctx.lock().unwrap() {
            let mut w = x.1;
            w[0] = (*c)[0];
            w[1] = x.0.info;
            *c = w;
        }
    }

    fn CFRunLoopSourceSignal(o: Id) {
        ivars::<Source>(o).signalled.store(true, Release)
    }

    fn CFRunLoopSourceIsSignalled(o: Id) -> bool {
        ivars::<Source>(o).signalled.load(Acquire)
    }

    fn CFRunLoopSourceIsValid(o: Id) -> bool {
        !ivars::<Source>(o).dead.load(Acquire)
    }

    fn CFRunLoopSourceInvalidate(o: Id) {
        let source = ivars::<Source>(o);
        if source.dead.swap(true, AcqRel) {
            return;
        }
        objc_retain(o);
        let loops = source.loops.lock().unwrap().clone();
        for (l, m) in loops {
            remove_source(l, o, m);
        }
        let c = source.ctx.lock().unwrap().take();
        drop(c);
        objc_release(o);
    }

    fn CFRunLoopAddSource(l: Id, o: Id, m: Id) {
        add_source(l, o, mode(m))
    }

    fn CFRunLoopRemoveSource(l: Id, o: Id, m: Id) {
        remove_source(l, o, mode(m))
    }

    fn CFRunLoopContainsSource(l: Id, object: Id, m: Id) -> bool {
        let m = mode(m);
        let s = ivars::<Loop>(l).inner.lock().unwrap();
        s.sources.iter().any(|e| e.object.0 == object && s.fits(&e.modes, m))
    }

    fn CFRunLoopObserverCreate(
        a: Id,
        mask: usize,
        again: u8,
        order: isize,
        f: usize,
        c: *const [usize; 5],
    ) -> Id {
        let o = create(cls!("__NSCFRunLoopObserver"));
        *ivars::<Observer>(o).w.lock().unwrap() = Watch {
            act: Some(Arc::new(Act::C {
                f,
                ctx: Context::new(c),
            })),
            mask,
            repeats: again != 0,
            order,
        };
        o
    }

    fn CFRunLoopObserverCreateWithHandler(
        a: Id,
        mask: usize,
        again: u8,
        order: isize,
        b: Id,
    ) -> Id {
        let o = create(cls!("__NSCFRunLoopObserver"));
        *ivars::<Observer>(o).w.lock().unwrap() = Watch {
            act: Some(Arc::new(Act::Block(block_of(b)))),
            mask,
            repeats: again != 0,
            order,
        };
        o
    }

    fn CFRunLoopObserverInvalidate(o: Id) {
        stop_observer(o)
    }

    fn CFRunLoopObserverIsValid(o: Id) -> bool {
        !ivars::<Observer>(o).dead.load(Acquire)
    }

    fn CFRunLoopObserverGetActivities(o: Id) -> usize {
        ivars::<Observer>(o).w.lock().unwrap().mask
    }

    fn CFRunLoopObserverGetOrder(o: Id) -> isize {
        ivars::<Observer>(o).w.lock().unwrap().order
    }

    fn CFRunLoopObserverDoesRepeat(o: Id) -> bool {
        ivars::<Observer>(o).w.lock().unwrap().repeats
    }

    fn CFRunLoopAddObserver(l: Id, object: Id, m: Id) {
        if object == 0 || ivars::<Observer>(object).dead.load(Acquire) {
            return;
        }
        let m = mode(m);
        let mut inner = ivars::<Loop>(l).inner.lock().unwrap();
        match inner.observers.iter_mut().find(|e| e.object.0 == object) {
            Some(observers) => {
                if !observers.modes.contains(&m) {
                    observers.modes.push(m);
                }
            }
            None => inner.observers.push(Entry {
                object: Own::new(object),
                modes: vec![m],
            }),
        }
    }

    fn CFRunLoopRemoveObserver(l: Id, object: Id, m: Id) {
        let m = mode(m);
        let entry = {
            let mut inner = ivars::<Loop>(l).inner.lock().unwrap();
            let Some(i) = inner.observers.iter().position(|e| e.object.0 == object) else {
                return;
            };
            let observer = &mut inner.observers[i];
            observer.modes.retain(|x| *x != m);
            if observer.modes.is_empty() {
                Some(inner.observers.remove(i))
            } else {
                None
            }
        };
        drop(entry);
    }

    fn CFRunLoopContainsObserver(l: Id, object: Id, m: Id) -> bool {
        let m = mode(m);
        let inner = ivars::<Loop>(l).inner.lock().unwrap();
        inner.observers
            .iter()
            .any(|e| e.object.0 == object && inner.fits(&e.modes, m))
    }

    fn CFRunLoopTimerCreate(
        a: Id,
        at: f64,
        every: f64,
        flags: usize,
        order: isize,
        f: usize,
        c: *const [usize; 5],
    ) -> Id {
        let timer = new_timer(
            moment(at),
            every,
            every > 0.0,
            Act::C {
                f,
                ctx: Context::new(c),
            },
            0,
        );
        ivars::<Timer>(timer).plan.lock().unwrap().order = order;
        timer
    }

    fn CFRunLoopTimerCreateWithHandler(
        a: Id,
        at: f64,
        every: f64,
        flags: usize,
        order: isize,
        b: Id,
    ) -> Id {
        let t = new_timer(moment(at), every, every > 0.0, Act::Block(block_of(b)), 0);
        ivars::<Timer>(t).plan.lock().unwrap().order = order;
        t
    }

    fn CFRunLoopTimerGetContext(t: Id, c: *mut [usize; 5]) {
        if let Act::C { ctx, .. } = &*ivars::<Timer>(t).plan.lock().unwrap().act {
            *c = ctx.words;
            (*c)[1] = ctx.info;
        }
    }

    fn CFRunLoopTimerGetNextFireDate(t: Id) -> f64 {
        date_of(ivars::<Timer>(t).next.load(Acquire))
    }

    fn CFRunLoopTimerSetNextFireDate(t: Id, at: f64) {
        set_next(t, at)
    }

    fn CFRunLoopTimerGetInterval(t: Id) -> f64 {
        ivars::<Timer>(t).plan.lock().unwrap().every
    }

    fn CFRunLoopTimerGetOrder(t: Id) -> isize {
        ivars::<Timer>(t).plan.lock().unwrap().order
    }

    fn CFRunLoopTimerDoesRepeat(t: Id) -> bool {
        ivars::<Timer>(t).repeats.load(Relaxed)
    }

    fn CFRunLoopTimerSetTolerance(t: Id, v: f64) {
        ivars::<Timer>(t).plan.lock().unwrap().tolerance = v;
    }

    fn CFRunLoopTimerGetTolerance(t: Id) -> f64 {
        ivars::<Timer>(t).plan.lock().unwrap().tolerance
    }

    fn CFRunLoopTimerInvalidate(t: Id) {
        invalidate(t)
    }

    fn CFRunLoopTimerIsValid(t: Id) -> bool {
        !ivars::<Timer>(t).dead.load(Acquire)
    }

    fn CFRunLoopAddTimer(l: Id, t: Id, m: Id) {
        add_timer(l, t, mode(m))
    }

    fn CFRunLoopRemoveTimer(l: Id, t: Id, m: Id) {
        let m = mode(m);
        let entry = {
            let mut inner = ivars::<Loop>(l).inner.lock().unwrap();
            let Some(i) = inner.timers.iter().position(|e| e.object.0 == t) else {
                return;
            };
            let timer = &mut inner.timers[i];
            timer.modes.retain(|x| *x != m);
            if timer.modes.is_empty() {
                ivars::<Timer>(t).run_loop.store(0, Release);
                Some(inner.timers.remove(i))
            } else {
                None
            }
        };
        drop(entry);
    }

    fn CFRunLoopContainsTimer(l: Id, t: Id, m: Id) -> bool {
        let m = mode(m);
        let s = ivars::<Loop>(l).inner.lock().unwrap();
        s.timers.iter().any(|e| e.object.0 == t && s.fits(&e.modes, m))
    }

    fn CFAbsoluteTimeGetCurrent() -> f64 {
        absolute_now()
    }
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    for (name, m) in [
        ("kCFRunLoopDefaultMode", 0),
        ("kCFRunLoopCommonModes", 1),
        ("NSDefaultRunLoopMode", 0),
        ("NSRunLoopCommonModes", 1),
    ] {
        map.insert(name, cell(named(m)));
    }
}
