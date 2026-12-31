use crate::order::*;
use std::sync::atomic::AtomicBool;

use super::base::*;
use super::{event, ui, wl};
use crate::mac::{foundation, system};

static WANTED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static READY: Cell<(bool, bool)> = const { Cell::new((false, false)) };
}

unsafe fn look() -> bool {
    pooled(|| event::pump());
    if WANTED.load(Acquire) && event::waiting() {
        foundation::stop_main();
        return true;
    }
    false
}

fn before() -> bool {
    unsafe {
        if look() {
            return false;
        }
        event::settle();
        !look()
    }
}

fn after_x11(readable: bool) {
    wl::after_sleep(readable);
    unsafe {
        look();
    }
}

fn after_wayland(rung: bool) {
    wl::take_collected(rung);
    unsafe {
        look();
    }
}

fn prepare() {
    let (hooks, desk) = READY.get();
    if !hooks {
        foundation::watch_shared(-1, before, |_| {});
    }
    if !desk && wl::is_loaded() {
        if ui::x11::on().is_some() {
            foundation::watch_shared(wl::connection_fd(), wl::before_sleep, after_x11);
        } else {
            foundation::watch_shared(wl::collector(), wl::nothing_collected, after_wayland);
        }
        let fd = ui::with(|u| u.repeat_fd());
        if fd >= 0 {
            foundation::watch(
                fd,
                Box::new(|| {
                    ui::with(|u| u.repeat());
                    unsafe {
                        look();
                    }
                }),
            );
        }
    }
    READY.set((true, wl::is_loaded()));
}

pub fn wake() {
    if WANTED.load(Acquire) {
        foundation::stop_main();
    } else if !system::is_main() {
        foundation::wake_main();
    }
}

pub unsafe fn wait(until: f64, mode: Id) {
    prepare();
    let left = (until - ui::now()).max(0.0);
    let mode = if mode == 0 {
        cfstr("kCFRunLoopDefaultMode")
    } else {
        mode
    };
    let old = WANTED.swap(left > 0.0, AcqRel);
    if left == 0.0 || !event::waiting() {
        foundation::run_mode(mode, if left > 1e9 { 1e10 } else { left }, false);
    }
    WANTED.store(old, Release);
}
