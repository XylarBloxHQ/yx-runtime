use std::collections::HashMap;
use std::sync::atomic::Ordering::*;
use std::sync::atomic::{fence, AtomicI64, AtomicU32};

use super::errors::*;
use super::except::{self, attempt, resume};
use super::types::{class, first, multi, single, Class, Single};
use super::{delete, new, virt, Pointer, Shared, Var};
use crate::mac::system as os;
use crate::sys;
use crate::util::*;

unsafe fn counter_at(a: usize) -> &'static AtomicI64 {
    &*(a as *const AtomicI64)
}

unsafe fn atomic_at(a: usize) -> &'static AtomicU32 {
    &*(a as *const AtomicU32)
}

#[repr(C)]
pub struct Held {
    mutex: usize,
    owns: bool,
}

#[inline]
unsafe fn locked<R>(m: usize, f: impl FnOnce() -> R) -> R {
    os::pthread_mutex_lock(m);
    let r = f();
    os::pthread_mutex_unlock(m);
    r
}

static TI_COUNT: Class = class(c"NSt3__114__shared_countE");
static TI_WEAK: Shared<([Pointer; 3], [Pointer; 2])> = multi(
    c"NSt3__119__shared_weak_countE",
    1 << 32,
    [&raw const TI_COUNT as Pointer, std::ptr::null()],
);

static VT_COUNT: Shared<[Pointer; 5]> = Shared([
    std::ptr::null(),
    &raw const TI_COUNT as Pointer,
    nothing as Pointer,
    plain_free as Pointer,
    except::pure_virtual as Pointer,
]);

static VT_WEAK: Shared<[Pointer; 7]> = Shared([
    std::ptr::null(),
    &raw const TI_WEAK as Pointer,
    nothing as Pointer,
    plain_free as Pointer,
    except::pure_virtual as Pointer,
    get_deleter as Pointer,
    except::pure_virtual as Pointer,
]);

pub const fn count_type() -> Pointer {
    &raw const TI_COUNT as Pointer
}

unsafe extern "C" fn plain_free(p: usize) {
    delete(p)
}

#[inline]
pub unsafe fn release(p: usize) -> bool {
    if counter_at(p + 8).fetch_sub(1, AcqRel) == 0 {
        virt!(p, 2, () -> ());
        true
    } else {
        false
    }
}

const HAS_VALUE: u32 = 1;
const ATTACHED: u32 = 2;
const READY: u32 = 4;
const DEFERRED: u32 = 8;

static TI_STATE: Single = single(
    c"NSt3__117__assoc_sub_stateE",
    &raw const TI_COUNT as Pointer,
);
static VT_STATE: Shared<[Pointer; 6]> = Shared([
    std::ptr::null(),
    &raw const TI_STATE as Pointer,
    state_end as Pointer,
    state_delete as Pointer,
    state_zero as Pointer,
    state_execute as Pointer,
]);

unsafe extern "C" fn state_end(s: usize) {
    except::ptr_end((s + 16) as *mut usize)
}

unsafe extern "C" fn state_delete(s: usize) {
    state_end(s);
    delete(s)
}

unsafe fn state_new() -> usize {
    let pointer = new(144);
    std::ptr::write_bytes(pointer as *mut u8, 0, 144);
    write_at(pointer, first(&VT_STATE));
    write_at(pointer + 24, 0x32AA_ABA7u64);
    write_at(pointer + 88, 0x3CB0_B1BBu64);
    pointer
}

unsafe fn has_value(s: usize) -> bool {
    read_at::<u32>(s + 136) & HAS_VALUE != 0 || read_at::<usize>(s + 16) != 0
}

unsafe fn settle(s: usize, flags: u32, exception: usize) {
    let ok = locked(s + 24, || {
        if has_value(s) {
            return false;
        }
        if exception != 0 {
            except::ptr_set((s + 16) as *mut usize, &exception);
        }
        write_at(s + 136, read_at::<u32>(s + 136) | flags);
        if flags & READY != 0 {
            os::pthread_cond_broadcast(s + 88);
        }
        true
    });
    if !ok {
        throw_future(2)
    }
}

static KEY: Var<usize> = Var::new(0);

struct AtEnd {
    notify: Vec<(usize, usize)>,
    states: Vec<usize>,
}

unsafe extern "C" fn local_delete(p: usize) {
    local_end(p);
    delete(p)
}

constants! { constants_plain;
    "_ZTINSt3__114__shared_countE" = TI_COUNT,
    "_ZTVNSt3__114__shared_countE" = VT_COUNT,
    "_ZTINSt3__119__shared_weak_countE" = TI_WEAK,
    "_ZTVNSt3__119__shared_weak_countE" = VT_WEAK,
    "_ZTINSt3__117__assoc_sub_stateE" = TI_STATE,
    "_ZTVNSt3__117__assoc_sub_stateE" = VT_STATE
}

pub fn constants(v: &mut HashMap<&'static str, usize>) {
    constants_plain(v);
}

const WRITER: u32 = 1 << 31;
const WAITING: u32 = 1 << 30;

unsafe fn rw_wait(atomic: &AtomicU32, busy: impl Fn(u32) -> bool) {
    for _ in 0..40 {
        if !busy(atomic.load(Relaxed)) {
            return;
        }
        std::hint::spin_loop();
    }
    let value = atomic.load(Relaxed);
    if busy(value)
        && (value & WAITING != 0
            || atomic
                .compare_exchange(value, value | WAITING, Relaxed, Relaxed)
                .is_ok())
    {
        sys::futex_wait(atomic as *const _ as usize, value | WAITING, u32::MAX);
    }
}

symbols! { list;
    "_ZNSt3__114__shared_countD1Ev" | "_ZNSt3__114__shared_countD2Ev"
    | "_ZNSt3__119__shared_weak_countD1Ev" | "_ZNSt3__119__shared_weak_countD2Ev"
    fn nothing(_p: usize) {}

    "_ZNSt3__114__shared_count12__add_sharedEv" | "_ZNSt3__119__shared_weak_count12__add_sharedEv"
    fn add_shared(p: usize) {
        counter_at(p + 8).fetch_add(1, Relaxed);
    }

    "_ZNSt3__119__shared_weak_count10__add_weakEv"
    fn add_weak(p: usize) {
        counter_at(p + 16).fetch_add(1, Relaxed);
    }

    "_ZNSt3__114__shared_count16__release_sharedEv"
    fn release_shared(p: usize) -> bool {
        release(p)
    }

    "_ZNSt3__119__shared_weak_count16__release_sharedEv"
    fn release_both(p: usize) {
        if release(p) {
            release_weak(p)
        }
    }

    "_ZNSt3__119__shared_weak_count14__release_weakEv"
    fn release_weak(p: usize) {
        if counter_at(p + 16).load(Acquire) == 0 || counter_at(p + 16).fetch_sub(1, AcqRel) == 0 {
            virt!(p, 4, () -> ());
        }
    }

    "_ZNSt3__119__shared_weak_count4lockEv"
    fn weak_lock(p: usize) -> usize {
        let mut counter = counter_at(p + 8).load(SeqCst);
        while counter != -1 {
            match counter_at(p + 8).compare_exchange_weak(counter, counter + 1, SeqCst, SeqCst) {
                Ok(_) => return p,
                Err(v) => counter = v,
            }
        }
        0
    }

    "_ZNKSt3__119__shared_weak_count13__get_deleterERKSt9type_info"
    fn get_deleter(_p: usize, _t: usize) -> usize {
        0
    }

    "_ZNSt3__112__get_sp_mutEPKv"
    fn sp_mut(p: usize) -> usize {
        static LOCKS: Var<[u32; 32]> = Var::new([0; 32]);
        static MUTS: Var<[usize; 32]> = Var::new([0; 32]);
        let k = (p >> 4 ^ p >> 12) & 31;
        let m = MUTS.pointer() as usize + k * 8;
        write_at(m, LOCKS.pointer() as usize + k * 4);
        m
    }

    "_ZNSt3__18__sp_mut4lockEv"
    fn sp_lock(m: usize) {
        os::os_unfair_lock_lock(read_at(m))
    }

    "_ZNSt3__18__sp_mut6unlockEv"
    fn sp_unlock(m: usize) {
        os::os_unfair_lock_unlock(read_at(m))
    }

    "_ZNSt3__15mutex4lockEv"
    fn mutex_lock(m: usize) {
        let error = os::pthread_mutex_lock(m);
        if error != 0 {
            throw_system_error(error, "mutex lock failed")
        }
    }

    "_ZNSt3__15mutex8try_lockEv" | "_ZNSt3__115recursive_mutex8try_lockEv"
    fn mutex_try(m: usize) -> bool {
        os::pthread_mutex_trylock(m) == 0
    }

    "_ZNSt3__15mutex6unlockEv" | "_ZNSt3__115recursive_mutex6unlockEv"
    fn mutex_unlock(m: usize) {
        os::pthread_mutex_unlock(m);
    }

    "_ZNSt3__15mutexD1Ev" | "_ZNSt3__15mutexD2Ev" | "_ZNSt3__115recursive_mutexD1Ev"
    | "_ZNSt3__115recursive_mutexD2Ev"
    fn mutex_end(m: usize) {
        os::pthread_mutex_destroy(m);
    }

    "_ZNSt3__115recursive_mutexC1Ev" | "_ZNSt3__115recursive_mutexC2Ev"
    fn recursive_new(m: usize) {
        let mut a = [0u64; 2];
        let a = a.as_mut_ptr() as usize;
        os::pthread_mutexattr_init(a);
        os::pthread_mutexattr_settype(a, 2);
        os::pthread_mutex_init(m, a);
    }

    "_ZNSt3__115recursive_mutex4lockEv"
    fn recursive_lock(m: usize) {
        let error = os::pthread_mutex_lock(m);
        if error != 0 {
            throw_system_error(error, "recursive_mutex lock failed")
        }
    }

    "_ZNSt3__118condition_variableD1Ev" | "_ZNSt3__118condition_variableD2Ev"
    fn cond_end(c: usize) {
        os::pthread_cond_destroy(c);
    }

    "_ZNSt3__118condition_variable10notify_oneEv"
    fn notify_one(c: usize) {
        os::pthread_cond_signal(c);
    }

    "_ZNSt3__118condition_variable10notify_allEv"
    fn notify_all(c: usize) {
        os::pthread_cond_broadcast(c);
    }

    "_ZNSt3__118condition_variable4waitERNS_11unique_lockINS_5mutexEEE"
    fn cond_wait(c: usize, l: *const Held) {
        if !(*l).owns {
            throw_system_error(1, "condition_variable::wait: mutex not locked")
        }
        let error = os::pthread_cond_wait(c, (*l).mutex);
        if error != 0 {
            throw_system_error(error, "condition_variable wait failed")
        }
    }

    "_ZNSt3__118condition_variable15__do_timed_waitERNS_11unique_lockINS_5mutexEEENS_6chrono10time_pointINS5_12system_clockENS5_8durationIxNS_5ratioILl1ELl1000000000EEEEEEE"
    fn cond_wait_until(c: usize, l: *const Held, end: i64) {
        if !(*l).owns {
            throw_system_error(1, "condition_variable::timed wait: mutex not locked")
        }
        let end = end.max(0);
        let error = os::pthread_cond_timedwait(c, (*l).mutex, &[end / 1_000_000_000, end % 1_000_000_000]);
        if error != 0 && error != 60 {
            throw_system_error(error, "condition_variable timed_wait failed")
        }
    }

    "_ZNSt3__119__shared_mutex_baseC1Ev" | "_ZNSt3__119__shared_mutex_baseC2Ev"
    fn rw_new(m: usize) {
        std::ptr::write_bytes(m as *mut u8, 0, 164);
        write_at(m, 0x32AA_ABA7u64);
        write_at(m + 64, 0x3CB0_B1BBu64);
        write_at(m + 112, 0x3CB0_B1BBu64);
    }

    "_ZNSt3__119__shared_mutex_base4lockEv"
    fn rw_lock(m: usize) {
        let atomic = atomic_at(m + 160);
        while !rw_try(m) {
            rw_wait(atomic, |v| v & !WAITING != 0);
        }
    }

    "_ZNSt3__119__shared_mutex_base8try_lockEv"
    fn rw_try(m: usize) -> bool {
        let s = atomic_at(m + 160);
        let v = s.load(Relaxed);
        v & !WAITING == 0 && s.compare_exchange(v, v | WRITER, Acquire, Relaxed).is_ok()
    }

    "_ZNSt3__119__shared_mutex_base6unlockEv"
    fn rw_unlock(m: usize) {
        if atomic_at(m + 160).swap(0, Release) & WAITING != 0 {
            sys::futex_wake(m + 160, i32::MAX);
        }
    }

    "_ZNSt3__119__shared_mutex_base11lock_sharedEv"
    fn rw_lock_shared(m: usize) {
        let atomic = atomic_at(m + 160);
        while !rw_try_shared(m) {
            rw_wait(atomic, |v| v >= WAITING);
        }
    }

    "_ZNSt3__119__shared_mutex_base15try_lock_sharedEv"
    fn rw_try_shared(m: usize) -> bool {
        let atomic = atomic_at(m + 160);
        let mut value = atomic.load(Relaxed);
        while value < WAITING {
            match atomic.compare_exchange_weak(value, value + 1, Acquire, Relaxed) {
                Ok(_) => return true,
                Err(n) => value = n,
            }
        }
        false
    }

    "_ZNSt3__119__shared_mutex_base13unlock_sharedEv"
    fn rw_unlock_shared(m: usize) {
        if atomic_at(m + 160).fetch_sub(1, Release) == WAITING | 1
            && atomic_at(m + 160)
                .compare_exchange(WAITING, 0, Relaxed, Relaxed)
                .is_ok()
        {
            sys::futex_wake(m + 160, i32::MAX);
        }
    }

    "_ZNSt3__111__call_onceERVmPvPFvS2_E"
    fn call_once(flag: usize, arg: usize, f: unsafe extern "C" fn(usize)) {
        loop {
            match atomic_at(flag).compare_exchange(0, 1, Acquire, Acquire) {
                Ok(_) => {
                    let r = attempt(|| f(arg));
                    fence(Release);
                    let done = if r.is_ok() { u32::MAX } else { 0 };
                    write_at(flag + 4, done);
                    if atomic_at(flag).swap(done, AcqRel) == 2 {
                        sys::futex_wake(flag, i32::MAX);
                    }
                    if let Err(e) = r {
                        resume(e)
                    }
                    return;
                }
                Err(u32::MAX) => return,
                Err(value) => {
                    if value == 2 || atomic_at(flag).compare_exchange(1, 2, Acquire, Acquire).is_ok() {
                        sys::futex_wait(flag, 2, u32::MAX);
                    }
                }
            }
        }
    }

    "_ZNSt3__16threadD1Ev" | "_ZNSt3__16threadD2Ev"
    fn thread_end(t: *const usize) {
        if *t != 0 {
            except::terminate()
        }
    }

    "_ZNSt3__16thread4joinEv"
    fn thread_join(t: *mut usize) {
        extern "C" {
            fn pthread_join(t: usize, r: *mut usize) -> i32;
        }
        let error = if *t == 0 {
            22
        } else {
            pthread_join(*t, std::ptr::null_mut())
        };
        if error != 0 {
            throw_system_error(if error == 35 { 11 } else { error }, "thread::join failed")
        }
        *t = 0;
    }

    "_ZNSt3__16thread6detachEv"
    fn thread_detach(t: *mut usize) {
        extern "C" {
            fn pthread_detach(t: usize) -> i32;
        }
        let error = if *t == 0 { 22 } else { pthread_detach(*t) };
        if error != 0 {
            throw_system_error(error, "thread::detach failed")
        }
        *t = 0;
    }

    "_ZNSt3__16thread20hardware_concurrencyEv"
    fn cores() -> u32 {
        static N: AtomicU32 = AtomicU32::new(0);
        let c = N.load(Relaxed);
        if c != 0 {
            return c;
        }
        let c = std::thread::available_parallelism().map_or(1, |c| c.get() as u32);
        N.store(c, Relaxed);
        c
    }

    "_ZNSt3__111this_thread9sleep_forERKNS_6chrono8durationIxNS_5ratioILl1ELl1000000000EEEEE"
    fn sleep_for(d: *const i64) {
        if *d > 0 {
            std::thread::sleep(std::time::Duration::from_nanos(*d as u64));
        }
    }

    "_ZNSt3__119__thread_local_dataEv"
    fn thread_local_data() -> usize {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            os::pthread_key_create(KEY.pointer(), local_delete as *const () as usize);
        });
        KEY.pointer() as usize
    }

    "_ZNSt3__115__thread_structC1Ev" | "_ZNSt3__115__thread_structC2Ev"
    fn local_new(p: *mut usize) {
        *p = Box::into_raw(Box::new(AtEnd {
            notify: vec![],
            states: vec![],
        })) as usize;
    }

    "_ZNSt3__115__thread_structD1Ev" | "_ZNSt3__115__thread_structD2Ev"
    fn local_end(p: usize) {
        let at_end = Box::from_raw(read_at::<usize>(p) as *mut AtEnd);
        for (c, m) in &at_end.notify {
            os::pthread_mutex_unlock(*m);
            os::pthread_cond_broadcast(*c);
        }
        for s in &at_end.states {
            state_ready(*s);
            release(*s);
        }
    }

    "_ZNSt3__115__thread_struct25notify_all_at_thread_exitEPNS_18condition_variableEPNS_5mutexE"
    fn local_notify(p: usize, c: usize, m: usize) {
        (*(read_at::<usize>(p) as *mut AtEnd)).notify.push((c, m));
    }

    "_ZNSt3__125notify_all_at_thread_exitERNS_18condition_variableENS_11unique_lockINS_5mutexEEE"
    fn notify_at_end(c: usize, l: *mut usize) {
        let m = *l;
        write_at(l as usize + 8, false);
        let p = os::pthread_getspecific(read_at(thread_local_data()));
        if p != 0 {
            local_notify(p, c, m);
        }
    }

    "_ZNSt3__115__thread_struct27__make_ready_at_thread_exitEPNS_17__assoc_sub_stateE"
    fn local_state(p: usize, s: usize) {
        add_shared(s);
        (*(read_at::<usize>(p) as *mut AtEnd)).states.push(s);
    }

    "_ZNSt3__117__assoc_sub_state16__on_zero_sharedEv"
    fn state_zero(s: usize) {
        virt!(s, 1, () -> ())
    }

    "_ZNSt3__117__assoc_sub_state9__executeEv"
    fn state_execute(_s: usize) {
        throw_future(3)
    }

    "_ZNSt3__117__assoc_sub_state9set_valueEv"
    fn state_value(s: usize) {
        settle(s, HAS_VALUE | READY, 0)
    }

    "_ZNSt3__117__assoc_sub_state24set_value_at_thread_exitEv"
    fn state_value_later(s: usize) {
        settle(s, HAS_VALUE, 0);
        later(s)
    }

    "_ZNSt3__117__assoc_sub_state13set_exceptionESt13exception_ptr"
    fn state_exception(s: usize, e: *const usize) {
        settle(s, READY, *e)
    }

    "_ZNSt3__117__assoc_sub_state28set_exception_at_thread_exitESt13exception_ptr"
    fn state_exception_later(s: usize, e: *const usize) {
        settle(s, 0, *e);
        later(s)
    }

    "_ZNSt3__117__assoc_sub_state12__make_readyEv"
    fn state_ready(s: usize) {
        locked(s + 24, || {
            write_at(s + 136, read_at::<u32>(s + 136) | READY);
            os::pthread_cond_broadcast(s + 88);
        })
    }

    "_ZNSt3__117__assoc_sub_state4waitEv"
    fn state_wait(s: usize) {
        let mut held = Held {
            mutex: s + 24,
            owns: true,
        };
        os::pthread_mutex_lock(s + 24);
        state_sub_wait(s, &mut held);
        if held.owns {
            os::pthread_mutex_unlock(s + 24);
        }
    }

    "_ZNSt3__117__assoc_sub_state10__sub_waitERNS_11unique_lockINS_5mutexEEE"
    fn state_sub_wait(s: usize, l: *mut Held) {
        let flags = read_at::<u32>(s + 136);
        if flags & READY != 0 {
            return;
        }
        if flags & DEFERRED != 0 {
            write_at(s + 136, flags & !DEFERRED);
            (*l).owns = false;
            os::pthread_mutex_unlock((*l).mutex);
            virt!(s, 3, () -> ());
        } else {
            while read_at::<u32>(s + 136) & READY == 0 {
                os::pthread_cond_wait(s + 88, (*l).mutex);
            }
        }
    }

    "_ZNSt3__117__assoc_sub_state4copyEv"
    fn state_copy(s: usize) {
        state_wait(s);
        if read_at::<usize>(s + 16) != 0 {
            except::rethrow_primary(read_at(s + 16));
        }
    }

    "_ZNSt3__16futureIvEC1EPNS_17__assoc_sub_stateE"
    | "_ZNSt3__16futureIvEC2EPNS_17__assoc_sub_stateE"
    fn future_new(f: *mut usize, s: usize) {
        *f = s;
        if !locked(s + 24, || {
            let v: u32 = read_at(s + 136);
            write_at(s + 136, v | ATTACHED);
            v & ATTACHED == 0
        }) {
            throw_future(1)
        }
        add_shared(s);
    }

    "_ZNSt3__16futureIvED1Ev" | "_ZNSt3__113shared_futureIvED1Ev"
    | "_ZNSt3__113shared_futureIvED2Ev" | "_ZNSt3__16futureIvED2Ev"
    fn future_end(f: *const usize) {
        if *f != 0 {
            release(*f);
        }
    }

    "_ZNSt3__16futureIvE3getEv"
    fn future_get(f: *mut usize) {
        let object = std::mem::take(&mut *f);
        state_wait(object);
        let mut e = 0;
        except::ptr_copy(&mut e, (object + 16) as *const usize);
        release(object);
        if e != 0 {
            let o = e;
            except::rethrow_ptr(o)
        }
    }

    "_ZNSt3__113shared_futureIvEaSERKS1_"
    fn shared_future_assign(f: *mut usize, o: *const usize) -> *mut usize {
        let n = *o;
        if n != 0 {
            add_shared(n);
        }
        let old = std::mem::replace(&mut *f, n);
        if old != 0 {
            release(old);
        }
        f
    }

    "_ZNSt3__17promiseIvEC1Ev" | "_ZNSt3__17promiseIvEC2Ev"
    fn promise_new(p: *mut usize) {
        *p = state_new();
    }

    "_ZNSt3__17promiseIvED1Ev" | "_ZNSt3__17promiseIvED2Ev"
    fn promise_end(p: *const usize) {
        let object = *p;
        if object == 0 {
            return;
        }
        if !has_value(object) && counter_at(object + 8).load(Acquire) > 0 {
            let unthrown = except::unthrown(
                32,
                &raw const TI_FUTURE as usize,
                except::text_end_address(),
                |e| {
                    future_error(
                        e,
                        Code {
                            val: 4,
                            cat: future_category(),
                        },
                    )
                },
            );
            settle(object, READY, unthrown);
            except::exc_release(unthrown);
        }
        release(object);
    }

    "_ZNSt3__17promiseIvE10get_futureEv"
    fn promise_future(r: *mut usize, p: *const usize) -> *mut usize {
        if *p == 0 {
            throw_future(3)
        }
        future_new(r, *p);
        r
    }

    "_ZNSt3__17promiseIvE9set_valueEv"
    fn promise_value(p: *const usize) {
        if *p == 0 {
            throw_future(3)
        }
        state_value(*p)
    }

    "_ZNSt3__17promiseIvE13set_exceptionESt13exception_ptr"
    fn promise_exception(p: *const usize, e: *const usize) {
        if *p == 0 {
            throw_future(3)
        }
        state_exception(*p, e)
    }

    "_ZNSt3__17promiseIvE24set_value_at_thread_exitEv"
    fn promise_value_later(p: *const usize) {
        if *p == 0 {
            throw_future(3)
        }
        state_value_later(*p)
    }

    "_ZNSt3__17promiseIvE28set_exception_at_thread_exitESt13exception_ptr"
    fn promise_exception_later(p: *const usize, e: *const usize) {
        if *p == 0 {
            throw_future(3)
        }
        state_exception_later(*p, e)
    }

    "_ZNSt3__16chrono12steady_clock3nowEv"
    fn steady_now() -> i64 {
        os::uptime() as i64
    }

    "_ZNSt3__16chrono12system_clock3nowEv"
    fn system_now() -> i64 {
        let mut t = [0i64; 2];
        os::clock_gettime(0, &mut t);
        t[0] * 1_000_000 + t[1] / 1000
    }

    "_ZNSt3__16chrono12system_clock9to_time_tERKNS0_10time_pointIS1_NS0_8durationIxNS_5ratioILl1ELl1000000EEEEEEE"
    fn to_time_t(t: *const i64) -> i64 {
        *t / 1_000_000
    }

    "_ZNSt3__16chrono12system_clock11from_time_tEl"
    fn from_time_t(t: i64) -> i64 {
        t * 1_000_000
    }
}

unsafe fn later(s: usize) {
    let k = read_at::<usize>(thread_local_data());
    let mut pointer = os::pthread_getspecific(k);
    if pointer == 0 {
        pointer = new(8);
        local_new(pointer as *mut usize);
        os::pthread_setspecific(k, pointer);
    }
    local_state(pointer, s)
}
