use super::base::*;
use super::layer::Rates;
use super::ui;
use crate::mac::{foundation, metal};
use crate::sys::*;

const USUAL_MOST: f64 = 1000.0;
const SECONDS_BETWEEN_LOOKS: f64 = 0.25;

pub struct Link {
    target: Own,
    sel: Cell<Sel>,
    win: Cell<Id>,
    fd: Cell<i32>,
    id: Cell<u64>,
    last: Cell<f64>,
    every: Cell<f64>,
    looked: Cell<(f64, u64)>,
    most: Cell<f64>,
    off: Cell<bool>,
    on: Cell<bool>,
    wish: Cell<Rates>,
}

impl Default for Link {
    fn default() -> Link {
        Link {
            target: Own::default(),
            sel: Cell::new(0),
            win: Cell::new(0),
            fd: Cell::new(-1),
            id: Cell::new(0),
            last: Cell::new(0.0),
            every: Cell::new(1.0 / 60.0),
            looked: Cell::new((0.0, 0)),
            most: Cell::new(USUAL_MOST),
            off: Cell::new(false),
            on: Cell::new(false),
            wish: Cell::new(Rates {
                min: 0.0,
                max: 0.0,
                best: 0.0,
            }),
        }
    }
}

extern "C" {
    fn timerfd_create(c: i32, f: i32) -> i32;
    fn timerfd_settime(t: i32, f: i32, n: *const [i64; 4], o: *mut [i64; 4]) -> i32;
}

fn link_of(o: Id) -> &'static Link {
    unsafe { ivars::<Link>(o) }
}

pub unsafe fn make(target: Id, selector: Sel, win: Id) -> Id {
    let o = new("CADisplayLink");
    link_of(o).target.set(target);
    link_of(o).sel.set(selector);
    link_of(o).win.set(win);
    link_of(o).every.set(period(o));
    o
}

fn period(object: Id) -> f64 {
    let hz = if ui::start() {
        ui::with(|u| {
            u.output_of(link_of(object).win.get())
                .map_or(60.0, super::screen::rate)
        })
    } else {
        60.0
    };
    let hz = hz.min(link_of(object).most.get());
    let rates = link_of(object).wish.get();
    let want = if rates.best > 0.0 {
        rates.best as f64
    } else if rates.max > 0.0 {
        rates.max as f64
    } else {
        hz
    };
    (hz / want).round().max(1.0) / hz
}

fn keep_up_with_the_pictures(link: &Link) {
    let ((before, shown_before), now) = (link.looked.get(), ui::now());
    let passed = now - before;
    if passed < SECONDS_BETWEEN_LOOKS {
        return;
    }
    let shown = metal::shown();
    let pictures = (shown - shown_before) as f64 / passed;
    link.most.set(USUAL_MOST.max(2.0 * pictures));
    link.looked.set((now, shown));
}

unsafe fn arm(object: Id) {
    let link = link_of(object);
    if link.fd.get() < 0 {
        return;
    }
    let run = link.on.get() && !link.off.get();
    let n = (link.every.get() * 1e9).round() as i64;
    let t = if run { [0, n, 0, n] } else { [0; 4] };
    timerfd_settime(link.fd.get(), 0, &t, std::ptr::null_mut());
}

unsafe fn tick(object: Id) {
    let link = link_of(object);
    let mut number = 0u64;
    if read(link.fd.get(), &mut number as *mut _ as *mut _, 8) != 8
        || link.off.get()
        || !link.on.get()
    {
        return;
    }
    link.last.set(ui::now());
    keep_up_with_the_pictures(link);
    let p = period(object);
    if (p - link.every.get()).abs() > 1e-7 {
        link.every.set(p);
        arm(object);
    }
    objc_retain(object);
    pooled(|| tell(link.target.get(), link.sel.get(), object));
    objc_release(object);
}

unsafe fn stop(object: Id) {
    let link = link_of(object);
    let fd = link.fd.replace(-1);
    if fd >= 0 {
        foundation::unwatch(link.id.get());
        close(fd);
        link.on.set(false);
        link.target.set(0);
        objc_autorelease(object);
    }
}

classes! {
    class CADisplayLink: NSObject [Link] {
        + "displayLinkWithTarget:selector:" "@@:@:"
        fn(me: Id, s: Sel, t: Id, a: Sel) -> Id {
            make(t, a, 0)
        }

        - "addToRunLoop:forMode:" "v@:@@"
        fn(me: Id, s: Sel, r: Id, m: Id) {
            let link = link_of(me);
            if link.fd.get() >= 0 {
                return;
            }
            link.fd.set(timerfd_create(crate::sys::CLOCK_MONOTONIC, crate::sys::CLOSE_ON_START_AND_NEVER_WAIT));
            link.on.set(true);
            objc_retain(me);
            link.last.set(ui::now());
            link.id.set(foundation::watch_on(
                if r == 0 { foundation::main_loop() } else { r },
                link.fd.get(),
                Box::new(move || tick(me)),
            ));
            arm(me);
        }

        - "removeFromRunLoop:forMode:" "v@:@@"
        fn(me: Id, s: Sel, r: Id, m: Id) {
            stop(me)
        }

        - "invalidate" "v@:"
        fn(me: Id, s: Sel) {
            stop(me)
        }

        - "isPaused" "c@:"
        fn(me: Id, s: Sel) -> bool {
            link_of(me).off.get()
        }

        - "setPaused:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            if link_of(me).off.replace(on != 0) != (on != 0) {
                arm(me);
            }
        }

        - "timestamp" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            link_of(me).last.get()
        }

        - "targetTimestamp" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            link_of(me).last.get() + link_of(me).every.get()
        }

        - "duration" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            link_of(me).every.get()
        }

        - "preferredFrameRateRange" "{CAFrameRateRange=fff}@:"
        fn(me: Id, s: Sel) -> Rates {
            link_of(me).wish.get()
        }

        - "setPreferredFrameRateRange:" "v@:{CAFrameRateRange=fff}"
        fn(me: Id, s: Sel, r: Rates) {
            link_of(me).wish.set(r);
            link_of(me).every.set(period(me));
            arm(me);
        }

        - "preferredFramesPerSecond" "q@:"
        fn(me: Id, s: Sel) -> isize {
            link_of(me).wish.get().best as isize
        }

        - "setPreferredFramesPerSecond:" "v@:q"
        fn(me: Id, s: Sel, n: isize) {
            msg!(
                me,
                "setPreferredFrameRateRange:",
                (Rates) -> (),
                Rates {
                    min: 0.0,
                    max: n as f32,
                    best: n as f32
                }
            )
        }
    }
}
