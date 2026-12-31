use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32};
use std::sync::Condvar;
use std::time::Duration;

use super::*;
use crate::mac::{dispatch, system};
use crate::{call_block, sys};

#[derive(Default)]
pub struct Gate(AtomicU32);

impl Gate {
    pub fn try_lock(&self) -> bool {
        self.0.compare_exchange(0, 1, Acquire, Relaxed).is_ok()
    }

    pub fn lock(&self) {
        self.lock_until(None);
    }

    fn lock_until(&self, end: Option<u64>) -> bool {
        if self.try_lock() {
            return true;
        }
        for _ in 0..40 {
            std::hint::spin_loop();
            if self.0.load(Relaxed) == 0 && self.try_lock() {
                return true;
            }
        }
        while self.0.swap(2, Acquire) != 0 {
            if end.is_some_and(|e| e <= system::uptime()) {
                return false;
            }
            unsafe {
                system::sleep_on(&self.0 as *const AtomicU32 as usize, 2, end);
            }
        }
        true
    }

    pub fn unlock(&self) {
        if self.0.swap(0, Release) == 2 {
            unsafe {
                sys::futex_wake(&self.0 as *const AtomicU32 as usize, 1);
            }
        }
    }
}

unsafe fn until(object: Id) -> Option<u64> {
    let s = if object == 0 {
        0.0
    } else {
        msg!(object, "timeIntervalSinceNow", () -> f64)
    };
    if s > 4e9 {
        None
    } else {
        Some(system::uptime() + (s.max(0.0) * 1e9) as u64)
    }
}

#[derive(Default)]
pub struct Name(Mutex<Option<String>>);

impl Name {
    unsafe fn get(&self) -> Id {
        let n = self.0.lock().unwrap().clone();
        n.map_or(0, |n| string(&n))
    }

    unsafe fn set(&self, n: Id) {
        let n = (n != 0).then(|| text(n));
        *self.0.lock().unwrap() = n;
    }
}

#[derive(Default)]
pub struct LockVars {
    gate: Gate,
    owner: AtomicU32,
    depth: Cell<u32>,
    seq: AtomicU32,
    name: Name,
}

impl LockVars {
    fn enter(&self, end: Option<Option<u64>>) -> bool {
        let tid = system::tid();
        if self.owner.load(Relaxed) == tid {
            self.depth.set(self.depth.get() + 1);
            return true;
        }
        let ok = match end {
            None => self.gate.try_lock(),
            Some(e) => self.gate.lock_until(e),
        };
        if ok {
            self.owner.store(tid, Relaxed);
            self.depth.set(1);
        }
        ok
    }

    fn leave(&self) {
        if self.owner.load(Relaxed) != system::tid() {
            return;
        }
        let d = self.depth.get() - 1;
        self.depth.set(d);
        if d == 0 {
            self.owner.store(0, Relaxed);
            self.gate.unlock();
        }
    }

    unsafe fn wait(&self, end: Option<u64>) -> bool {
        let seq = self.seq.load(Relaxed);
        self.gate.unlock();
        let r = end.is_none_or(|e| e > system::uptime())
            && system::sleep_on(&self.seq as *const AtomicU32 as usize, seq, end);
        self.gate.lock();
        r || self.seq.load(Relaxed) != seq
    }

    fn wake(&self, count: i32) {
        self.seq.fetch_add(1, Relaxed);
        unsafe {
            sys::futex_wake(&self.seq as *const AtomicU32 as usize, count);
        }
    }
}

#[derive(Default)]
pub struct CondLock {
    state: Mutex<(bool, isize)>,
    changed: Condvar,
    name: Name,
}

impl CondLock {
    unsafe fn lock(&self, want: Option<isize>, end: Option<u64>) -> bool {
        let mut state = self.state.lock().unwrap();
        while state.0 || want.is_some_and(|w| w != state.1) {
            match end {
                None => state = self.changed.wait(state).unwrap(),
                Some(e) => {
                    let uptime = system::uptime();
                    if uptime >= e {
                        return false;
                    }
                    state = self
                        .changed
                        .wait_timeout(state, Duration::from_nanos(e - uptime))
                        .unwrap()
                        .0;
                }
            }
        }
        state.0 = true;
        true
    }
}

#[derive(Default)]
pub struct ThreadVars {
    act: Cell<(Id, Sel, Id)>,
    name: Name,
    dict: AtomicUsize,
    run_loop: AtomicUsize,
    state: AtomicU32,
    cancelled: AtomicBool,
    stack: AtomicUsize,
    qos: AtomicIsize,
    priority: Cell<f64>,
    main: AtomicBool,
}

impl Drop for ThreadVars {
    fn drop(&mut self) {
        unsafe {
            let act = self.act.get();
            for object in [
                act.0,
                act.2,
                self.dict.load(Relaxed),
                self.run_loop.load(Relaxed),
            ] {
                objc_release(object);
            }
        }
    }
}

struct Current(Cell<Id>);

impl Drop for Current {
    fn drop(&mut self) {
        let object = self.0.get();
        if object != 0 {
            unsafe {
                ivars::<ThreadVars>(object).state.store(2, Release);
                objc_release(object);
            }
        }
    }
}

thread_local! {
    static ME: Current = const { Current(Cell::new(0)) };
}

fn main_thread() -> Id {
    static M: OnceLock<Id> = OnceLock::new();
    *M.get_or_init(|| unsafe {
        let t = create(class("NSThread"));
        let vars = ivars::<ThreadVars>(t);
        vars.main.store(true, Relaxed);
        vars.state.store(1, Relaxed);
        vars.run_loop.store(objc_retain(main_loop()), Relaxed);
        vars.priority.set(0.5);
        *vars.name.0.lock().unwrap() = Some("main".into());
        t
    })
}

fn current() -> Id {
    if system::is_main() {
        return main_thread();
    }
    ME.with(|current| {
        if current.0.get() == 0 {
            unsafe {
                let t = create(class("NSThread"));
                let vars = ivars::<ThreadVars>(t);
                vars.state.store(1, Relaxed);
                vars.run_loop.store(objc_retain(current_loop()), Relaxed);
                current.0.set(t);
            }
        }
        current.0.get()
    })
}

fn c_call(n: &str) -> usize {
    crate::mac::api(&format!("_{n}")).unwrap_or_else(|| panic!("{n} is missing"))
}

static MANY: AtomicBool = AtomicBool::new(false);

extern "C" {
    fn pthread_attr_init(a: *mut u64) -> i32;
    fn pthread_attr_destroy(a: *mut u64) -> i32;
    fn pthread_attr_setstacksize(a: *mut u64, n: usize) -> i32;
    fn pthread_attr_setdetachstate(a: *mut u64, v: i32) -> i32;

    fn pthread_create(
        t: *mut usize,
        a: *const u64,
        f: extern "C" fn(usize) -> usize,
        p: usize,
    ) -> i32;
}

#[unsafe(naked)]
unsafe extern "C" fn enter(f: extern "C" fn(usize), a: usize, save: *mut usize) {
    std::arch::naked_asm!(
        "push rbp",
        "push rbx",
        "push r12",
        "push r13",
        "push r14",
        "push r15",
        "sub rsp, 8",
        "mov [rdx], rsp",
        "mov rax, rdi",
        "mov rdi, rsi",
        "call rax",
        "add rsp, 8",
        "pop r15",
        "pop r14",
        "pop r13",
        "pop r12",
        "pop rbx",
        "pop rbp",
        "ret"
    )
}

#[unsafe(naked)]
unsafe extern "C" fn leave(save: usize) -> ! {
    std::arch::naked_asm!(
        "mov rsp, rdi",
        "add rsp, 8",
        "pop r15",
        "pop r14",
        "pop r13",
        "pop r12",
        "pop rbx",
        "pop rbp",
        "ret"
    )
}

thread_local! {
    static WAY_OUT: Cell<usize> = const { Cell::new(0) };
}

extern "C" fn body(t: usize) {
    pooled(|| unsafe { msg!(t, "main", () -> ()) });
}

extern "C" fn entry(t: usize) -> usize {
    unsafe {
        system::thread_start();
        let vars = ivars::<ThreadVars>(t);
        ME.with(|m| m.0.set(t));
        adopt_loop(vars.run_loop.load(Acquire));
        if let Some(n) = vars.name.0.lock().unwrap().clone() {
            system_name(&n);
        }
        let pool = objc_autoreleasePoolPush();
        enter(body, t, WAY_OUT.with(|w| w.as_ptr()));
        finish(t);
        objc_autoreleasePoolPop(pool);
    }
    0
}

unsafe fn system_name(name: &str) {
    let n = std::ffi::CString::new(name.replace('\0', "")).unwrap();
    std::mem::transmute::<usize, extern "C" fn(*const i8) -> i32>(c_call("pthread_setname_np"))(
        n.as_ptr(),
    );
}

unsafe fn finish(t: Id) {
    let vars = ivars::<ThreadVars>(t);
    if vars.state.load(Relaxed) == 2 {
        return;
    }
    pooled(|| post("NSThreadWillExitNotification", t, 0));
    vars.state.store(2, Release);
}

unsafe fn start(object: Id) {
    let vars = ivars::<ThreadVars>(object);
    if vars.state.compare_exchange(0, 1, AcqRel, Relaxed).is_err() {
        raise(
            "NSInvalidArgumentException",
            "*** -[NSThread start]: attempt to start the thread again",
        );
    }
    if !MANY.swap(true, Relaxed) {
        post("NSWillBecomeMultiThreadedNotification", 0, 0);
    }
    vars.run_loop.store(new_loop(), Release);
    objc_retain(object);
    let mut attr = [0u64; 16];
    let a = attr.as_mut_ptr();
    let mut id = 0;
    pthread_attr_init(a);
    pthread_attr_setdetachstate(a, 1);
    pthread_attr_setstacksize(a, vars.stack.load(Relaxed).max(512 << 10));
    let result = pthread_create(&mut id, a, entry, object);
    pthread_attr_destroy(a);
    if result != 0 {
        eprintln!("yx: no thread could be started (error {result})");
        vars.state.store(2, Release);
        objc_release(object);
    }
}

unsafe fn thread(object: Id, target: Id, selector: Sel, a: Id) -> Id {
    ivars::<ThreadVars>(object).act.set((
        if selector == 0 {
            _Block_copy(target)
        } else {
            objc_retain(target)
        },
        selector,
        objc_retain(a),
    ));
    ivars::<ThreadVars>(object).priority.set(0.5);
    object
}

unsafe fn sleep(s: f64) {
    if s > 0.0 {
        let end = system::uptime() + (s.min(4e9) * 1e9) as u64;
        let z = AtomicU32::new(0);
        while system::uptime() < end {
            system::sleep_on(&z as *const AtomicU32 as usize, 0, Some(end));
        }
    }
}

unsafe fn go(object: Id) {
    if object != 0 {
        start(object);
        objc_release(object);
    }
}

crate::classes! {
    class NSThread: NSObject [ThreadVars] {
        + "currentThread" "@@:"
        fn(me: Id, s: Sel) -> Id {
            current()
        }

        + "mainThread" "@@:"
        fn(me: Id, s: Sel) -> Id {
            main_thread()
        }

        + "isMainThread" "c@:"
        fn(me: Id, s: Sel) -> bool {
            system::is_main()
        }

        + "isMultiThreaded" "c@:"
        fn(me: Id, s: Sel) -> bool {
            MANY.load(Relaxed)
        }

        + "detachNewThreadSelector:toTarget:withObject:" "v@::@@"
        fn(me: Id, s: Sel, q: Sel, t: Id, a: Id) {
            go(thread(create(me), t, q, a))
        }

        + "detachNewThreadWithBlock:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            go(thread(create(me), b, 0, 0))
        }

        + "sleepForTimeInterval:" "v@:d"
        fn(me: Id, s: Sel, t: f64) {
            sleep(t)
        }

        + "sleepUntilDate:" "v@:@"
        fn(me: Id, s: Sel, d: Id) {
            sleep(msg!(d, "timeIntervalSinceNow", () -> f64))
        }

        + "exit" "v@:"
        fn(me: Id, s: Sel) {
            let w = WAY_OUT.get();
            if w != 0 {
                leave(w)
            }
            finish(current());
            std::mem::transmute::<usize, extern "C" fn(usize)>(c_call("pthread_exit"))(0)
        }

        + "threadPriority" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            ivars::<ThreadVars>(current()).priority.get()
        }

        + "setThreadPriority:" "c@:d"
        fn(me: Id, s: Sel, p: f64) -> bool {
            ivars::<ThreadVars>(current()).priority.set(p);
            true
        }

        + "callStackSymbols" "@@:"
        fn(me: Id, s: Sel) -> Id {
            array(&[])
        }

        + "callStackReturnAddresses" "@@:"
        fn(me: Id, s: Sel) -> Id {
            array(&[])
        }

        - "init" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<ThreadVars>(me).priority.set(0.5);
            me
        }

        - "initWithTarget:selector:object:" "@@:@:@"
        fn(me: Id, s: Sel, t: Id, q: Sel, a: Id) -> Id {
            thread(me, t, q, a)
        }

        - "initWithBlock:" "@@:@?"
        fn(me: Id, s: Sel, b: Id) -> Id {
            thread(me, b, 0, 0)
        }

        - "start" "v@:"
        fn(me: Id, s: Sel) {
            start(me)
        }

        - "main" "v@:"
        fn(me: Id, s: Sel) {
            let (t, q, a) = ivars::<ThreadVars>(me).act.get();
            if q != 0 {
                std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel, Id)>(
                    objc_msgSend as *const (),
                )(t, q, a)
            } else if t != 0 {
                call_block!(t, () -> ())
            }
        }

        - "cancel" "v@:"
        fn(me: Id, s: Sel) {
            ivars::<ThreadVars>(me).cancelled.store(true, Release)
        }

        - "isCancelled" "c@:"
        fn(me: Id, s: Sel) -> bool {
            ivars::<ThreadVars>(me).cancelled.load(Acquire)
        }

        - "isExecuting" "c@:"
        fn(me: Id, s: Sel) -> bool {
            ivars::<ThreadVars>(me).state.load(Acquire) == 1
        }

        - "isFinished" "c@:"
        fn(me: Id, s: Sel) -> bool {
            ivars::<ThreadVars>(me).state.load(Acquire) == 2
        }

        - "isMainThread" "c@:"
        fn(me: Id, s: Sel) -> bool {
            ivars::<ThreadVars>(me).main.load(Relaxed)
        }

        - "name" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let n = ivars::<ThreadVars>(me).name.get();
            if n == 0 {
                cfstr("")
            } else {
                n
            }
        }

        - "setName:" "v@:@"
        fn(me: Id, s: Sel, n: Id) {
            ivars::<ThreadVars>(me).name.set(n);
            if n != 0 && me == current() && !system::is_main() {
                system_name(&text(n));
            }
        }

        - "threadDictionary" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let vars = ivars::<ThreadVars>(me);
            let dict = vars.dict.load(Acquire);
            if dict != 0 {
                return dict;
            }
            let object = objc_retain(mutable_dict(&[]));
            match vars.dict.compare_exchange(0, object, AcqRel, Acquire) {
                Ok(_) => object,
                Err(o) => {
                    objc_release(object);
                    o
                }
            }
        }

        - "stackSize" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            ivars::<ThreadVars>(me).stack.load(Relaxed).max(512 << 10)
        }

        - "setStackSize:" "v@:Q"
        fn(me: Id, s: Sel, n: usize) {
            ivars::<ThreadVars>(me)
                .stack
                .store((n + 4095) & !4095, Relaxed)
        }

        - "qualityOfService" "q@:"
        fn(me: Id, s: Sel) -> isize {
            ivars::<ThreadVars>(me).qos.load(Relaxed)
        }

        - "setQualityOfService:" "v@:q"
        fn(me: Id, s: Sel, q: isize) {
            ivars::<ThreadVars>(me).qos.store(q, Relaxed)
        }

        - "threadPriority" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            ivars::<ThreadVars>(me).priority.get()
        }

        - "setThreadPriority:" "v@:d"
        fn(me: Id, s: Sel, p: f64) {
            ivars::<ThreadVars>(me).priority.set(p)
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let vars = ivars::<ThreadVars>(me);
            string(&format!(
                "<NSThread: {me:#x}>{{main = {}, name = {}}}",
                vars.main.load(Relaxed),
                vars.name.0.lock().unwrap().as_deref().unwrap_or("(null)")
            ))
        }
    }

    class NSLock: NSObject [LockVars] {
        - "lock" "v@:"
        fn(me: Id, s: Sel) {
            ivars::<LockVars>(me).gate.lock()
        }

        - "unlock" "v@:"
        fn(me: Id, s: Sel) {
            ivars::<LockVars>(me).gate.unlock()
        }

        - "tryLock" "c@:"
        fn(me: Id, s: Sel) -> bool {
            ivars::<LockVars>(me).gate.try_lock()
        }

        - "lockBeforeDate:" "c@:@"
        fn(me: Id, s: Sel, d: Id) -> bool {
            ivars::<LockVars>(me).gate.lock_until(until(d))
        }

        - "name" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<LockVars>(me).name.get()
        }

        - "setName:" "v@:@"
        fn(me: Id, s: Sel, n: Id) {
            ivars::<LockVars>(me).name.set(n)
        }
    }

    class NSRecursiveLock: NSObject [LockVars] {
        - "lock" "v@:"
        fn(me: Id, s: Sel) {
            ivars::<LockVars>(me).enter(Some(None));
        }

        - "unlock" "v@:"
        fn(me: Id, s: Sel) {
            ivars::<LockVars>(me).leave()
        }

        - "tryLock" "c@:"
        fn(me: Id, s: Sel) -> bool {
            ivars::<LockVars>(me).enter(None)
        }

        - "lockBeforeDate:" "c@:@"
        fn(me: Id, s: Sel, d: Id) -> bool {
            ivars::<LockVars>(me).enter(Some(until(d)))
        }

        - "name" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<LockVars>(me).name.get()
        }

        - "setName:" "v@:@"
        fn(me: Id, s: Sel, n: Id) {
            ivars::<LockVars>(me).name.set(n)
        }
    }

    class NSCondition: NSObject [LockVars] {
        - "lock" "v@:"
        fn(me: Id, s: Sel) {
            ivars::<LockVars>(me).gate.lock()
        }

        - "unlock" "v@:"
        fn(me: Id, s: Sel) {
            ivars::<LockVars>(me).gate.unlock()
        }

        - "wait" "v@:"
        fn(me: Id, s: Sel) {
            ivars::<LockVars>(me).wait(None);
        }

        - "waitUntilDate:" "c@:@"
        fn(me: Id, s: Sel, d: Id) -> bool {
            ivars::<LockVars>(me).wait(until(d))
        }

        - "signal" "v@:"
        fn(me: Id, s: Sel) {
            ivars::<LockVars>(me).wake(1)
        }

        - "broadcast" "v@:"
        fn(me: Id, s: Sel) {
            ivars::<LockVars>(me).wake(i32::MAX)
        }

        - "name" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<LockVars>(me).name.get()
        }

        - "setName:" "v@:@"
        fn(me: Id, s: Sel, n: Id) {
            ivars::<LockVars>(me).name.set(n)
        }
    }

    class NSConditionLock: NSObject [CondLock] {
        - "initWithCondition:" "@@:q"
        fn(me: Id, s: Sel, c: isize) -> Id {
            ivars::<CondLock>(me).state.lock().unwrap().1 = c;
            me
        }

        - "condition" "q@:"
        fn(me: Id, s: Sel) -> isize {
            ivars::<CondLock>(me).state.lock().unwrap().1
        }

        - "lock" "v@:"
        fn(me: Id, s: Sel) {
            ivars::<CondLock>(me).lock(None, None);
        }

        - "lockWhenCondition:" "v@:q"
        fn(me: Id, s: Sel, c: isize) {
            ivars::<CondLock>(me).lock(Some(c), None);
        }

        - "tryLock" "c@:"
        fn(me: Id, s: Sel) -> bool {
            ivars::<CondLock>(me).lock(None, Some(0))
        }

        - "tryLockWhenCondition:" "c@:q"
        fn(me: Id, s: Sel, c: isize) -> bool {
            ivars::<CondLock>(me).lock(Some(c), Some(0))
        }

        - "lockBeforeDate:" "c@:@"
        fn(me: Id, s: Sel, d: Id) -> bool {
            ivars::<CondLock>(me).lock(None, until(d))
        }

        - "lockWhenCondition:beforeDate:" "c@:q@"
        fn(me: Id, s: Sel, c: isize, d: Id) -> bool {
            ivars::<CondLock>(me).lock(Some(c), until(d))
        }

        - "unlock" "v@:"
        fn(me: Id, s: Sel) {
            let v = ivars::<CondLock>(me);
            v.state.lock().unwrap().0 = false;
            v.changed.notify_all();
        }

        - "unlockWithCondition:" "v@:q"
        fn(me: Id, s: Sel, c: isize) {
            let v = ivars::<CondLock>(me);
            *v.state.lock().unwrap() = (false, c);
            v.changed.notify_all();
        }

        - "name" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<CondLock>(me).name.get()
        }

        - "setName:" "v@:@"
        fn(me: Id, s: Sel, n: Id) {
            ivars::<CondLock>(me).name.set(n)
        }
    }
}

crate::extend! { register_more,
    NSObject {
        - "performSelectorInBackground:withObject:" "v@::@"
        fn(me: Id, s: Sel, q: Sel, a: Id) {
            go(thread(create(cls!("NSThread")), me, q, a))
        }

        - "performSelector:onThread:withObject:waitUntilDone:" "v@::@@c"
        fn(me: Id, s: Sel, q: Sel, t: Id, a: Id, w: i8) {
            let run_loop = ivars::<ThreadVars>(t).run_loop.load(Acquire);
            if run_loop != 0 {
                perform_on(run_loop, me, q, a, w != 0, 0)
            }
        }

        - "performSelector:onThread:withObject:waitUntilDone:modes:" "v@::@@c@"
        fn(me: Id, s: Sel, q: Sel, t: Id, a: Id, w: i8, m: Id) {
            let run_loop = ivars::<ThreadVars>(t).run_loop.load(Acquire);
            if run_loop != 0 {
                perform_on(run_loop, me, q, a, w != 0, m)
            }
        }
    }
}

#[derive(Default)]
struct OpState {
    deps: Vec<Id>,
    then: Vec<Id>,
    blocks: Vec<Id>,
    done: Id,
    queue: Id,
    cancelled: bool,
    executing: bool,
    finished: bool,
    started: bool,
    told: bool,
    priority: isize,
    qos: isize,
    result: Id,
}

#[derive(Default)]
pub struct OpVars {
    state: Mutex<OpState>,
    changed: Condvar,
    name: Name,
}

impl Drop for OpVars {
    fn drop(&mut self) {
        let state = self.state.get_mut().unwrap();
        unsafe {
            for o in state
                .deps
                .iter()
                .chain(&state.then)
                .chain(&state.blocks)
                .chain([&state.done, &state.result])
            {
                objc_release(*o);
            }
        }
    }
}

#[derive(Default)]
struct QueueState {
    ops: Vec<Id>,
    running: isize,
    max: isize,
    stopped: bool,
    under: Id,
    qos: isize,
    main: bool,
}

#[derive(Default)]
pub struct QueueVars {
    state: Mutex<QueueState>,
    changed: Condvar,
    name: Name,
}

impl Drop for QueueVars {
    fn drop(&mut self) {
        let state = self.state.get_mut().unwrap();
        unsafe {
            for o in &state.ops {
                objc_release(*o);
            }
            objc_release(state.under);
        }
    }
}

unsafe fn operation_of(o: Id) -> &'static OpVars {
    ivars::<OpVars>(o)
}

unsafe fn yes(object: Id, name: &str) -> bool {
    std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel) -> i8>(objc_msgSend as *const ())(
        object,
        sel(name),
    ) != 0
}

thread_local! {
    static QUEUE: Cell<Id> = const { Cell::new(0) };
}

fn main_ops() -> Id {
    static M: OnceLock<Id> = OnceLock::new();
    *M.get_or_init(|| unsafe {
        let q = create(class("NSOperationQueue"));
        let mut state = ivars::<QueueVars>(q).state.lock().unwrap();
        state.main = true;
        state.max = 1;
        *ivars::<QueueVars>(q).name.0.lock().unwrap() = Some("NSOperationQueue Main Queue".into());
        q
    })
}

pub fn here(q: Id) -> bool {
    q == QUEUE.get() || q == main_ops() && system::is_main()
}

unsafe fn pump(queue: Id) {
    let vars = ivars::<QueueVars>(queue);
    loop {
        let list: Vec<Id> = {
            let state = vars.state.lock().unwrap();
            if state.stopped || state.max >= 0 && state.running >= state.max {
                return;
            }
            state
                .ops
                .iter()
                .filter(|o| !operation_of(**o).state.lock().unwrap().started)
                .map(|o| objc_retain(*o))
                .collect()
        };
        if list.is_empty() {
            return;
        }
        let mut best = 0;
        let mut top = isize::MIN;
        for o in &list {
            let priority = operation_of(*o).state.lock().unwrap().priority;
            if priority > top && yes(*o, "isReady") {
                (best, top) = (*o, priority);
            }
        }
        let go = best != 0 && {
            let mut state = vars.state.lock().unwrap();
            let free = !state.stopped
                && (state.max < 0 || state.running < state.max)
                && state.ops.contains(&best);
            if free
                && !std::mem::replace(&mut operation_of(best).state.lock().unwrap().started, true)
            {
                state.running += 1;
                true
            } else {
                false
            }
        };
        if go {
            let (main, under) = {
                let s = vars.state.lock().unwrap();
                (s.main, s.under)
            };
            let (object, q) = (objc_retain(best), objc_retain(queue));
            let f = move || {
                let old = QUEUE.replace(q);
                pooled(|| msg!(object, "start", () -> ()));
                QUEUE.set(old);
                objc_release(object);
                objc_release(q);
            };
            if main {
                dispatch::on_main(f);
            } else {
                dispatch::on_queue(under, f);
            }
        }
        for o in list {
            objc_release(o);
        }
        if best == 0 {
            return;
        }
    }
}

unsafe fn ended(object: Id) {
    if !yes(object, "isFinished") {
        return;
    }
    let operation = operation_of(object);
    let (q, done, then) = {
        let mut state = operation.state.lock().unwrap();
        if std::mem::replace(&mut state.told, true) {
            return;
        }
        (
            std::mem::take(&mut state.queue),
            std::mem::take(&mut state.done),
            std::mem::take(&mut state.then),
        )
    };
    objc_retain(object);
    operation.changed.notify_all();
    if done != 0 {
        dispatch::on_queue(0, move || {
            pooled(|| call_block!(done, () -> ()));
            _Block_release(done);
        });
    }
    if q != 0 {
        let vars = ivars::<QueueVars>(q);
        let had = {
            let mut state = vars.state.lock().unwrap();
            if operation.state.lock().unwrap().started {
                state.running -= 1;
            }
            state
                .ops
                .iter()
                .position(|x| *x == object)
                .map(|i| state.ops.remove(i))
        };
        vars.changed.notify_all();
        if let Some(o) = had {
            objc_release(o);
        }
        pump(q);
    }
    for t in then {
        let queue = operation_of(t).state.lock().unwrap().queue;
        if queue != 0 {
            pump(queue);
        }
        objc_release(t);
    }
    objc_release(object);
}

unsafe fn flag(object: Id, key: &str, f: impl FnOnce(&mut OpState)) {
    let k = string(key);
    msg!(object, "willChangeValueForKey:", (Id) -> (), k);
    f(&mut operation_of(object).state.lock().unwrap());
    msg!(object, "didChangeValueForKey:", (Id) -> (), k);
}

unsafe fn add(queue: Id, object: Id) {
    {
        let mut state = operation_of(object).state.lock().unwrap();
        if state.queue != 0 || state.finished || state.executing {
            drop(state);
            raise(
                "NSInvalidArgumentException",
                "*** -[NSOperationQueue addOperation:]: operation is finished, executing or \
                 already enqueued",
            );
        }
        state.queue = queue;
    }
    ivars::<QueueVars>(queue)
        .state
        .lock()
        .unwrap()
        .ops
        .push(objc_retain(object));
}

unsafe fn queue_wait(queue: Id) {
    let vars = ivars::<QueueVars>(queue);
    let mut state = vars.state.lock().unwrap();
    while !state.ops.is_empty() {
        state = vars.changed.wait(state).unwrap();
    }
}

unsafe fn op_wait(object: Id) {
    let operation = operation_of(object);
    let mut state = operation.state.lock().unwrap();
    while !state.told {
        state = operation.changed.wait(state).unwrap();
    }
}

unsafe fn block_op(b: Id) -> Id {
    let o = create(cls!("NSBlockOperation"));
    if b != 0 {
        operation_of(o)
            .state
            .lock()
            .unwrap()
            .blocks
            .push(_Block_copy(b));
    }
    o
}

mod ops {
    use super::*;

    crate::classes! {
        class NSOperation: NSObject [OpVars] {
            - "start" "v@:"
            fn(me: Id, s: Sel) {
                if operation_of(me).state.lock().unwrap().finished {
                    return;
                }
                if !yes(me, "isCancelled") {
                    flag(me, "isExecuting", |s| s.executing = true);
                    pooled(|| msg!(me, "main", () -> ()));
                    flag(me, "isExecuting", |s| s.executing = false);
                }
                flag(me, "isFinished", |s| s.finished = true);
            }

            - "main" "v@:"
            fn(me: Id, s: Sel) {}

            - "cancel" "v@:"
            fn(me: Id, s: Sel) {
                if operation_of(me).state.lock().unwrap().cancelled {
                    return;
                }
                flag(me, "isCancelled", |s| s.cancelled = true);
                flag(me, "isReady", |_| {});
            }

            - "isCancelled" "c@:"
            fn(me: Id, s: Sel) -> bool {
                operation_of(me).state.lock().unwrap().cancelled
            }

            - "isExecuting" "c@:"
            fn(me: Id, s: Sel) -> bool {
                operation_of(me).state.lock().unwrap().executing
            }

            - "isFinished" "c@:"
            fn(me: Id, s: Sel) -> bool {
                operation_of(me).state.lock().unwrap().finished
            }

            - "isConcurrent" "c@:"
            fn(me: Id, s: Sel) -> bool {
                false
            }

            - "isAsynchronous" "c@:"
            fn(me: Id, s: Sel) -> bool {
                msg!(me, "isConcurrent", () -> i8) != 0
            }

            - "isReady" "c@:"
            fn(me: Id, s: Sel) -> bool {
                let d = {
                    let state = operation_of(me).state.lock().unwrap();
                    if state.cancelled {
                        return true;
                    }
                    state.deps.clone()
                };
                d.into_iter().all(|d| yes(d, "isFinished"))
            }

            - "addDependency:" "v@:@"
            fn(me: Id, s: Sel, d: Id) {
                operation_of(me).state.lock().unwrap().deps.push(objc_retain(d));
                let mut state = operation_of(d).state.lock().unwrap();
                if !state.told {
                    state.then.push(objc_retain(me));
                }
            }

            - "removeDependency:" "v@:@"
            fn(me: Id, s: Sel, d: Id) {
                let g = {
                    let mut state = operation_of(me).state.lock().unwrap();
                    state.deps
                        .iter()
                        .position(|x| *x == d)
                        .map(|i| state.deps.remove(i))
                };
                if let Some(object) = g {
                    let t = {
                        let mut state = operation_of(object).state.lock().unwrap();
                        state.then
                            .iter()
                            .position(|x| *x == me)
                            .map(|i| state.then.remove(i))
                    };
                    objc_release(t.unwrap_or(0));
                    objc_release(object);
                    let queue = operation_of(me).state.lock().unwrap().queue;
                    if queue != 0 {
                        pump(queue);
                    }
                }
            }

            - "dependencies" "@@:"
            fn(me: Id, s: Sel) -> Id {
                let v = operation_of(me).state.lock().unwrap().deps.clone();
                array(&v)
            }

            - "completionBlock" "@?@:"
            fn(me: Id, s: Sel) -> Id {
                operation_of(me).state.lock().unwrap().done
            }

            - "setCompletionBlock:" "v@:@?"
            fn(me: Id, s: Sel, b: Id) {
                let b = if b == 0 { 0 } else { _Block_copy(b) };
                let o = std::mem::replace(&mut operation_of(me).state.lock().unwrap().done, b);
                if o != 0 {
                    _Block_release(o);
                }
            }

            - "queuePriority" "q@:"
            fn(me: Id, s: Sel) -> isize {
                operation_of(me).state.lock().unwrap().priority
            }

            - "setQueuePriority:" "v@:q"
            fn(me: Id, s: Sel, p: isize) {
                operation_of(me).state.lock().unwrap().priority = p
            }

            - "qualityOfService" "q@:"
            fn(me: Id, s: Sel) -> isize {
                operation_of(me).state.lock().unwrap().qos
            }

            - "setQualityOfService:" "v@:q"
            fn(me: Id, s: Sel, p: isize) {
                operation_of(me).state.lock().unwrap().qos = p
            }

            - "setThreadPriority:" "v@:d"
            fn(me: Id, s: Sel, p: f64) {}

            - "waitUntilFinished" "v@:"
            fn(me: Id, s: Sel) {
                op_wait(me)
            }

            - "name" "@@:"
            fn(me: Id, s: Sel) -> Id {
                operation_of(me).name.get()
            }

            - "setName:" "v@:@"
            fn(me: Id, s: Sel, n: Id) {
                operation_of(me).name.set(n)
            }

            - "didChangeValueForKey:" "v@:@"
            fn(me: Id, s: Sel, k: Id) {
                let key = text(k);
                did_change(me, &key);
                match &*key {
                    "isFinished" | "finished" => ended(me),
                    "isReady" | "ready" => {
                        let queue = operation_of(me).state.lock().unwrap().queue;
                        if queue != 0 {
                            pump(queue);
                        }
                    }
                    _ => {}
                }
            }
        }

        class NSBlockOperation: NSOperation [()] {
            + "blockOperationWithBlock:" "@@:@?"
            fn(me: Id, s: Sel, b: Id) -> Id {
                auto(block_op(b))
            }

            - "addExecutionBlock:" "v@:@?"
            fn(me: Id, s: Sel, b: Id) {
                operation_of(me).state.lock().unwrap().blocks.push(_Block_copy(b))
            }

            - "executionBlocks" "@@:"
            fn(me: Id, s: Sel) -> Id {
                let v = operation_of(me).state.lock().unwrap().blocks.clone();
                array(&v)
            }

            - "main" "v@:"
            fn(me: Id, s: Sel) {
                let blocks = operation_of(me).state.lock().unwrap().blocks.clone();
                for b in blocks {
                    pooled(|| call_block!(b, () -> ()));
                }
            }
        }

        class NSInvocationOperation: NSOperation [Invoked] {
            - "initWithTarget:selector:object:" "@@:@:@"
            fn(me: Id, s: Sel, t: Id, q: Sel, a: Id) -> Id {
                ivars::<Invoked>(me).0.set((objc_retain(t), q, objc_retain(a)));
                me
            }

            - "main" "v@:"
            fn(me: Id, s: Sel) {
                let (object, q, a) = ivars::<Invoked>(me).0.get();
                let e = encoding(isa(object), q).unwrap_or_default();
                let r = std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel, Id) -> Id>(
                    objc_msgSend as *const (),
                )(object, q, a);
                if e.starts_with('@') {
                    operation_of(me).state.lock().unwrap().result = objc_retain(r);
                }
            }

            - "result" "@@:"
            fn(me: Id, s: Sel) -> Id {
                operation_of(me).state.lock().unwrap().result
            }
        }

        class NSOperationQueue: NSObject [QueueVars] {
            + "mainQueue" "@@:"
            fn(me: Id, s: Sel) -> Id {
                main_ops()
            }

            + "currentQueue" "@@:"
            fn(me: Id, s: Sel) -> Id {
                let queue = QUEUE.get();
                if queue != 0 {
                    queue
                } else if system::is_main() {
                    main_ops()
                } else {
                    0
                }
            }

            - "init" "@@:"
            fn(me: Id, s: Sel) -> Id {
                ivars::<QueueVars>(me).state.lock().unwrap().max = -1;
                me
            }

            - "addOperation:" "v@:@"
            fn(me: Id, s: Sel, o: Id) {
                add(me, o);
                pump(me)
            }

            - "addOperationWithBlock:" "v@:@?"
            fn(me: Id, s: Sel, b: Id) {
                let object = block_op(b);
                add(me, object);
                objc_release(object);
                pump(me)
            }

            - "addOperations:waitUntilFinished:" "v@:@c"
            fn(me: Id, s: Sel, v: Id, w: i8) {
                let list = items(v);
                for o in &list {
                    add(me, *o);
                }
                pump(me);
                if w != 0 {
                    for o in list {
                        op_wait(o);
                    }
                }
            }

            - "addBarrierBlock:" "v@:@?"
            fn(me: Id, s: Sel, b: Id) {
                let object = block_op(b);
                let all = ivars::<QueueVars>(me).state.lock().unwrap().ops.clone();
                for d in all {
                    msg!(object, "addDependency:", (Id) -> (), d);
                }
                add(me, object);
                objc_release(object);
                pump(me)
            }

            - "maxConcurrentOperationCount" "q@:"
            fn(me: Id, s: Sel) -> isize {
                ivars::<QueueVars>(me).state.lock().unwrap().max
            }

            - "setMaxConcurrentOperationCount:" "v@:q"
            fn(me: Id, s: Sel, n: isize) {
                ivars::<QueueVars>(me).state.lock().unwrap().max = n;
                pump(me)
            }

            - "isSuspended" "c@:"
            fn(me: Id, s: Sel) -> bool {
                ivars::<QueueVars>(me).state.lock().unwrap().stopped
            }

            - "setSuspended:" "v@:c"
            fn(me: Id, s: Sel, v: i8) {
                ivars::<QueueVars>(me).state.lock().unwrap().stopped = v != 0;
                pump(me)
            }

            - "cancelAllOperations" "v@:"
            fn(me: Id, s: Sel) {
                let held = {
                    let s = ivars::<QueueVars>(me).state.lock().unwrap();
                    Held(s.ops.iter().map(|o| objc_retain(*o)).collect())
                };
                for o in &held.0 {
                    msg!(*o, "cancel", () -> ());
                }
            }

            - "waitUntilAllOperationsAreFinished" "v@:"
            fn(me: Id, s: Sel) {
                queue_wait(me)
            }

            - "operations" "@@:"
            fn(me: Id, s: Sel) -> Id {
                let list = {
                    let state = ivars::<QueueVars>(me).state.lock().unwrap();
                    for o in &state.ops {
                        objc_retain(*o);
                    }
                    state.ops.clone()
                };
                owned_array(list)
            }

            - "operationCount" "Q@:"
            fn(me: Id, s: Sel) -> usize {
                ivars::<QueueVars>(me).state.lock().unwrap().ops.len()
            }

            - "underlyingQueue" "@@:"
            fn(me: Id, s: Sel) -> Id {
                ivars::<QueueVars>(me).state.lock().unwrap().under
            }

            - "setUnderlyingQueue:" "v@:@"
            fn(me: Id, s: Sel, q: Id) {
                let object = std::mem::replace(
                    &mut ivars::<QueueVars>(me).state.lock().unwrap().under,
                    objc_retain(q),
                );
                objc_release(object);
            }

            - "qualityOfService" "q@:"
            fn(me: Id, s: Sel) -> isize {
                ivars::<QueueVars>(me).state.lock().unwrap().qos
            }

            - "setQualityOfService:" "v@:q"
            fn(me: Id, s: Sel, q: isize) {
                ivars::<QueueVars>(me).state.lock().unwrap().qos = q
            }

            - "name" "@@:"
            fn(me: Id, s: Sel) -> Id {
                ivars::<QueueVars>(me).name.get()
            }

            - "setName:" "v@:@"
            fn(me: Id, s: Sel, n: Id) {
                ivars::<QueueVars>(me).name.set(n)
            }
        }
    }
}

#[derive(Default)]
pub struct Invoked(Cell<(Id, Sel, Id)>);

impl Drop for Invoked {
    fn drop(&mut self) {
        let (object, _, a) = self.0.get();
        unsafe {
            objc_release(object);
            objc_release(a);
        }
    }
}

pub fn register_ops() {
    ops::register();
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    string_constants(
        map,
        "NSThreadWillExitNotification NSWillBecomeMultiThreadedNotification \
         NSDidBecomeSingleThreadedNotification",
    );
}
