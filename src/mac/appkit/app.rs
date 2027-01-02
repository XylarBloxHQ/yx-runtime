use crate::order::*;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::OnceLock;

use super::base::*;
use super::{event, run, ui, window, wl};
use crate::mac::{dispatch, foundation};
use crate::props;

#[derive(Default)]
pub struct App {
    delegate: Weak,
    menu: Own,
    now: Own,
    windows_menu: Own,
    services_menu: Own,
    help_menu: Own,
    icon: Own,
    look: Own,
    policy: Cell<i64>,
    options: Cell<usize>,
    running: Cell<bool>,
    stop: Cell<bool>,
    hidden: Cell<bool>,
    launched: Cell<bool>,
    begun: Cell<bool>,
    ending: Cell<bool>,
    reply: Cell<i8>,
    modal: RefCell<Vec<(Id, Option<isize>)>>,
}

static ME: AtomicUsize = AtomicUsize::new(0);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static KEY: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static MONITORS: RefCell<Vec<(usize, Own, Id)>> = const { RefCell::new(vec![]) };
}

fn variable() -> usize {
    static V: OnceLock<usize> = OnceLock::new();
    *V.get_or_init(|| cell(0))
}

pub fn current() -> Id {
    ME.load(Relaxed)
}

fn app_state() -> &'static App {
    unsafe { ivars::<App>(shared()) }
}

pub fn shared() -> Id {
    if current() == 0 {
        unsafe {
            msg!(class("NSApplication"), "sharedApplication", () -> Id);
        }
    }
    current()
}

pub fn active() -> bool {
    ACTIVE.load(Relaxed)
}

pub fn key() -> Id {
    let key = KEY.load(Relaxed);
    if key != 0 && window::exists(key) {
        key
    } else {
        0
    }
}

pub fn free() -> bool {
    ui::with(|u| u.is_free())
}

pub fn contents() -> &'static str {
    static P: OnceLock<String> = OnceLock::new();
    P.get_or_init(|| {
        (|| {
            Some(
                std::path::Path::new(&crate::mac::images()[0].path)
                    .parent()?
                    .parent()?
                    .to_string_lossy()
                    .into_owned(),
            )
        })()
        .unwrap_or_default()
    })
}

pub unsafe fn info(key: &str) -> Id {
    static D: OnceLock<Id> = OnceLock::new();
    let d = *D.get_or_init(|| {
        let path = format!("{}/Info.plist", contents());
        if std::path::Path::new(&path).exists() {
            objc_retain(crate::mac::foundation::plist_file(string(&path)))
        } else {
            0
        }
    });
    if d == 0 {
        0
    } else {
        get(d, key)
    }
}

pub fn name() -> String {
    unsafe {
        for key in ["CFBundleDisplayName", "CFBundleName"] {
            let t = text(info(key));
            if !t.is_empty() {
                return t;
            }
        }
        std::env::args()
            .nth(1)
            .and_then(|path| {
                Some(
                    std::path::Path::new(&path)
                        .file_stem()?
                        .to_string_lossy()
                        .into_owned(),
                )
            })
            .unwrap_or("yx".into())
    }
}

pub unsafe fn news(what: &str) {
    if current() == 0 {
        return;
    }
    let name = format!("NSApplication{what}Notification");
    let delegate = app_state().delegate.get();
    let text = format!("application{what}:");
    if responds(delegate, &text) {
        let n = msg!(
            class("NSNotification"),
            "notificationWithName:object:",
            (Id, Id) -> Id,
            cfstr(&name),
            current()
        );
        tell(delegate, sel(&text), n);
    }
    post(&name, current());
}

pub unsafe fn focus(win: Id) {
    let old = key();
    if old == win && (win != 0) == active() {
        return;
    }
    let on = win != 0;
    let turn = on != active();
    if turn {
        news(if on {
            "WillBecomeActive"
        } else {
            "WillResignActive"
        });
    }
    if old != win {
        let main = window::all()
            .into_iter()
            .find(|w| window::window_of(*w).main.get())
            .unwrap_or(0);
        if old != 0 {
            objc_retain(old);
            window::window_of(old).key.set(false);
            KEY.store(0, Relaxed);
            msg!(old, "resignKeyWindow", () -> ());
            objc_release(old);
        }
        if win != 0 && window::exists(win) && msg!(win, "canBecomeKeyWindow", () -> i8) != 0 {
            KEY.store(win, Relaxed);
            window::window_of(win).key.set(true);
            if turn {
                ACTIVE.store(true, Relaxed);
            }
            msg!(win, "becomeKeyWindow", () -> ());
            if main != win && window::exists(win) && msg!(win, "canBecomeMainWindow", () -> i8) != 0
            {
                if main != 0 && window::exists(main) {
                    window::window_of(main).main.set(false);
                    msg!(main, "resignMainWindow", () -> ());
                }
                window::window_of(win).main.set(true);
                msg!(win, "becomeMainWindow", () -> ());
            }
        } else if main != 0 && window::exists(main) {
            window::window_of(main).main.set(false);
            msg!(main, "resignMainWindow", () -> ());
        }
        super::text::entry(win);
    }
    if turn {
        ACTIVE.store(on, Relaxed);
        news(if on {
            "DidBecomeActive"
        } else {
            "DidResignActive"
        });
    }
}

pub unsafe fn monitor(mask: usize, object: Id) -> Id {
    let o = new("NSObject");
    let owned = Own::new(objc_autorelease(msg!(object, "copy", () -> Id)));
    objc_retain(o);
    MONITORS.with_borrow_mut(|l| l.push((mask, owned, o)));
    o
}

pub unsafe fn end_monitor(object: Id) {
    let had = MONITORS.with_borrow_mut(|list| {
        let n = list.len();
        let gone: Vec<_> = list
            .iter()
            .position(|x| x.2 == object)
            .map(|i| list.remove(i))
            .into_iter()
            .collect();
        (n != list.len(), gone)
    });
    if had.0 {
        objc_autorelease(object);
    }
}

pub unsafe fn target(selector: Sel, to: Id) -> Id {
    if to != 0 {
        return to;
    }
    let name = sel_name(selector);
    let mut list = vec![];
    for w in [
        key(),
        window::all()
            .into_iter()
            .find(|w| window::window_of(*w).main.get())
            .unwrap_or(0),
    ] {
        if w == 0 {
            continue;
        }
        let mut object = msg!(w, "firstResponder", () -> Id);
        while object != 0 && !list.contains(&object) {
            list.push(object);
            object = msg!(object, "nextResponder", () -> Id);
        }
        list.push(w);
        list.push(window::delegate(w));
    }
    list.push(current());
    list.push(app_state().delegate.get());
    list.into_iter().find(|r| responds(*r, &name)).unwrap_or(0)
}

pub unsafe fn action(selector: Sel, to: Id, from: Id) -> bool {
    let object = target(selector, to);
    if selector == 0 || !responds(object, &sel_name(selector)) {
        return false;
    }
    objc_retain(object);
    tell(object, selector, from);
    objc_autorelease(object);
    true
}

unsafe fn links(l: impl Iterator<Item = String>) -> Vec<Id> {
    let mut known = vec![];
    for t in each(info("CFBundleURLTypes")) {
        for s in each(get(t, "CFBundleURLSchemes")) {
            known.push(text(s).to_lowercase());
        }
    }
    if known.is_empty() {
        return vec![];
    }
    l.filter(|x| {
        x.split_once(':')
            .is_some_and(|(s, _)| known.contains(&s.to_lowercase()))
    })
    .map(|x| msg!(class("NSURL"), "URLWithString:", (Id) -> Id, string(&x)))
    .filter(|x| *x != 0)
    .collect()
}

unsafe fn give(list: &[Id]) {
    let delegate = app_state().delegate.get();
    if list.is_empty() {
        return;
    }
    if responds(delegate, "application:openURLs:") {
        msg!(delegate, "application:openURLs:", (Id, Id) -> (), current(), list_of(list));
    } else {
        eprintln!("yx: the program does not take links through its delegate");
    }
}

unsafe fn launch() {
    let app = app_state();
    if app.launched.replace(true) {
        return;
    }
    ui::start();
    event::test_input();
    news("WillFinishLaunching");
    give(&links(std::env::args().skip(2)));
    news("DidFinishLaunching");
    if ui::start() {
        app.begun.set(true);
        super::door::quit_when_asked_to_end();
        super::door::open();
    }
}

pub unsafe fn again(link: &str, token: &str) {
    if link.is_empty() {
        let delegate = app_state().delegate.get();
        let seen = window::all()
            .iter()
            .any(|w| window::window_of(*w).visible.get());
        if responds(delegate, "applicationShouldHandleReopen:hasVisibleWindows:") {
            msg!(
                delegate,
                "applicationShouldHandleReopen:hasVisibleWindows:",
                (Id, i32) -> i8,
                current(),
                seen as i32
            );
        }
    } else {
        crate::mac::misc::web::finish(&window::all());
        give(&links(std::iter::once(link.into())));
    }
    let list = window::all();
    let see = |w: &&Id| window::window_of(**w).visible.get();
    if let Some(w) = list
        .iter()
        .filter(see)
        .find(|w| window::window_of(**w).main.get())
        .or(list.iter().find(see))
    {
        ui::with(|u| u.raise(*w, token));
    }
}

pub fn quit(code: i32) -> ! {
    wl::flush();
    crate::mac::system::quit(code)
}

unsafe fn terminate(_from: Id) {
    let app = app_state();
    let delegate = app.delegate.get();
    if app.ending.replace(true) {
        return;
    }
    if responds(delegate, "applicationShouldTerminate:") {
        app.reply.set(-1);
        if !match msg!(delegate, "applicationShouldTerminate:", (Id) -> usize, current()) {
            0 => false,
            2 => dispatch::meanwhile(|| answer()),
            _ => true,
        } {
            app.ending.set(false);
            return;
        }
    }
    news("WillTerminate");
    quit(0)
}

unsafe fn answer() -> bool {
    const MOST: f64 = 15.0;
    let app = app_state();
    let mut end = f64::INFINITY;
    while app.reply.get() < 0 {
        let now = ui::now();
        if seen() {
            end = f64::INFINITY;
        } else if end == f64::INFINITY {
            end = now + MOST;
        } else if now >= end {
            eprintln!(
                "yx: the program wanted to finish something before it ends, but did not in {MOST} \
                 seconds"
            );
            return true;
        }
        step(end, cfstr("NSModalPanelRunLoopMode"), true);
    }
    app.reply.get() != 0
}

pub fn ending() -> bool {
    current() != 0 && app_state().ending.get()
}

pub fn seen() -> bool {
    window::all()
        .iter()
        .any(|w| window::window_of(*w).visible.get())
}

pub unsafe fn closed(_: Id) {
    if current() != 0 && !seen() {
        foundation::timer(
            0.0,
            false,
            Box::new(|| unsafe {
                let delegate = app_state().delegate.get();
                if !seen()
                    && app_state().running.get()
                    && !ending()
                    && responds(delegate, "applicationShouldTerminateAfterLastWindowClosed:")
                    && msg!(
                        delegate,
                        "applicationShouldTerminateAfterLastWindowClosed:",
                        (Id) -> i8,
                        current()
                    ) != 0
                {
                    msg!(current(), "terminate:", (Id) -> (), current());
                }
            }),
        );
    }
}

unsafe fn next(mask: usize, until: f64, mode: Id, remove: bool) -> Id {
    thread_local! {
        static LAST: Cell<f64> = const { Cell::new(0.0) };
    }
    let look_around = |now: f64| {
        let due = now - LAST.get() > 0.002;
        if due {
            run::wait(0.0, mode);
            LAST.set(ui::now());
        }
        due
    };

    if event::waiting() {
        look_around(ui::now());
    }
    loop {
        event::pump();
        let e = event::take(mask, remove);
        if e != 0 {
            return e;
        }
        let now = ui::now();
        if now < until {
            run::wait(until, mode);
            LAST.set(ui::now());
        } else if !look_around(now) {
            return 0;
        }
    }
}

unsafe fn step(until: f64, mode: Id, all: bool) -> bool {
    pooled(|| {
        let name = "nextEventMatchingMask:untilDate:inMode:dequeue:";
        let own = method(isa(current()), sel(name)) == method(class("NSApplication"), sel(name));
        let e = if own {
            next(usize::MAX, until, mode, all)
        } else {
            msg!(
                current(),
                "nextEventMatchingMask:untilDate:inMode:dequeue:",
                (usize, Id, Id, i32) -> Id,
                usize::MAX,
                if until == f64::INFINITY {
                    distant()
                } else if until <= ui::now() {
                    0
                } else {
                    msg!(
                        class("NSDate"),
                        "dateWithTimeIntervalSinceNow:",
                        (f64) -> Id,
                        until - ui::now()
                    )
                },
                if mode == 0 {
                    cfstr("kCFRunLoopDefaultMode")
                } else {
                    mode
                },
                all as i32
            )
        };
        if e != 0 {
            msg!(current(), "sendEvent:", (Id) -> (), e);
        }
        e != 0
    })
}

unsafe fn distant() -> Id {
    msg!(class("NSDate"), "distantFuture", () -> Id)
}

unsafe fn wake() {
    event::post_object(
        event::make(event::EventData {
            kind: 13,
            ..Default::default()
        }),
        true,
    )
}

pub unsafe fn modal(win: Id) -> isize {
    app_state().modal.borrow_mut().push((win, None));
    if win != 0 {
        objc_retain(win);
        window::show(win);
    }
    let modal = app_state().modal.borrow().len();
    loop {
        step(f64::INFINITY, cfstr("NSModalPanelRunLoopMode"), true);
        let top = app_state().modal.borrow().get(modal - 1).copied();
        if let Some((_, Some(c))) = top {
            app_state().modal.borrow_mut().truncate(modal - 1);
            if win != 0 {
                objc_autorelease(win);
            }
            return c;
        }
    }
}

pub unsafe fn stop_modal(code: isize) -> bool {
    let Some(modal) = app_state()
        .modal
        .borrow_mut()
        .iter_mut()
        .rev()
        .find(|m| m.1.is_none())
        .map(|m| {
            m.1 = Some(code);
        })
    else {
        return false;
    };
    let () = modal;
    wake();
    true
}

unsafe fn send(e: Id) {
    let mut e = e;
    let mut event_data = event::data(e);
    let list: Vec<(usize, Own)> =
        MONITORS.with_borrow(|l| l.iter().map(|x| (x.0, x.1.clone())).collect());
    for (m, owned) in list {
        if m >> event_data.kind & 1 != 0 {
            e = crate::call_block!(owned.get(), (Id) -> Id, e);
            if e == 0 {
                return;
            }
            event_data = event::data(e);
        }
    }
    app_state().now.set(e);
    let win = event_data.win;
    if win != 0 && !window::exists(win) {
        return;
    }
    let top = app_state()
        .modal
        .borrow()
        .last()
        .filter(|m| m.1.is_none())
        .map_or(0, |m| m.0);
    if top != 0
        && win != 0
        && win != top
        && window::window_of(win).above.get() != top
        && matches!(event_data.kind, 1..=4 | 6 | 7 | 10 | 11 | 22 | 25..=27)
    {
        return;
    }

    const CMD: usize = 1 << 20;
    if event_data.kind == 10 && event_data.flags & (CMD | 1 << 18) != 0 {
        let object = if win != 0 { win } else { key() };
        if object != 0 && msg!(object, "performKeyEquivalent:", (Id) -> i8, e) != 0 {
            return;
        }
        let m = msg!(current(), "mainMenu", () -> Id);
        if m != 0 && msg!(m, "performKeyEquivalent:", (Id) -> i8, e) != 0 {
            return;
        }
    }

    if event_data.kind == 11 && event_data.flags & CMD != 0 {
        return;
    }
    if win != 0 && win != usize::MAX {
        objc_retain(win);
        msg!(win, "sendEvent:", (Id) -> (), e);
        objc_release(win);
    }
}

props! { more, NSApplication, App {
    w "delegate" "setDelegate:" delegate Id,
    o "mainMenu" "setMainMenu:" menu Id,
    o "windowsMenu" "setWindowsMenu:" windows_menu Id,
    o "servicesMenu" "setServicesMenu:" services_menu Id,
    o "helpMenu" "setHelpMenu:" help_menu Id,
    o "applicationIconImage" "setApplicationIconImage:" icon Id,
    o "appearance" "setAppearance:" look Id,
    n "activationPolicy" "setPolicy:" policy i64,
    n "presentationOptions" "setPresentationOptions:" options usize
} }

pub fn setup() {
    register();
    more();
}

classes! {
    class NSApplication: NSResponder [App] {
        + "sharedApplication" "@@:"
        fn(me: Id, s: Sel) -> Id {
            if ME.load(Relaxed) == 0 {
                let object = create(me);
                ME.store(object, Relaxed);
                crate::util::write_at(variable(), object);
                let i = msg!(object, "init", () -> Id);
                if i != object {
                    ME.store(i, Relaxed);
                    crate::util::write_at(variable(), i);
                }
            }
            ME.load(Relaxed)
        }

        + "detachDrawingThread:toTarget:withObject:" "v@::@@"
        fn(me: Id, s: Sel, a: Sel, t: Id, o: Id) {
            msg!(
                class("NSThread"),
                "detachNewThreadSelector:toTarget:withObject:",
                (Sel, Id, Id) -> (),
                a,
                t,
                o
            )
        }

        - "run" "v@:"
        fn(me: Id, s: Sel) {
            let app = ivars::<App>(me);
            app.running.set(true);
            app.stop.set(false);
            msg!(me, "finishLaunching", () -> ());
            while !app.stop.replace(false) {
                step(f64::INFINITY, 0, true);
            }
            app.running.set(false);
        }

        - "finishLaunching" "v@:"
        fn(me: Id, s: Sel) {
            pooled(|| launch())
        }

        - "isRunning" "c@:"
        fn(me: Id, s: Sel) -> bool {
            ivars::<App>(me).running.get()
        }

        - "stop:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            if !stop_modal(-1000) {
                ivars::<App>(me).stop.set(true);
                wake();
            }
        }

        - "terminate:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            terminate(o)
        }

        - "replyToApplicationShouldTerminate:" "v@:c"
        fn(me: Id, s: Sel, yes: i8) {
            ivars::<App>(me).reply.set((yes != 0) as i8);
            wake();
        }

        - "nextEventMatchingMask:untilDate:inMode:dequeue:" "@@:Q@@c"
        fn(me: Id, s: Sel, m: usize, until: Id, mode: Id, remove: i8) -> Id {
            let time = if until == 0 {
                0.0
            } else {
                let n = msg!(until, "timeIntervalSinceNow", () -> f64);
                if n > 1e9 {
                    f64::INFINITY
                } else {
                    ui::now() + n
                }
            };
            next(m, time, mode, remove != 0)
        }

        - "discardEventsMatchingMask:beforeEvent:" "v@:Q@"
        fn(me: Id, s: Sel, m: usize, e: Id) {
            event::drop_waiting(m)
        }

        - "postEvent:atStart:" "v@:@c"
        fn(me: Id, s: Sel, e: Id, first: i8) {
            event::post_object(e, first != 0)
        }

        - "sendEvent:" "v@:@"
        fn(me: Id, s: Sel, e: Id) {
            send(e)
        }

        - "currentEvent" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<App>(me).now.get()
        }

        - "updateWindows" "v@:"
        fn(me: Id, s: Sel) {
            event::settle()
        }

        - "isActive" "c@:"
        fn(me: Id, s: Sel) -> bool {
            active()
        }

        - "isHidden" "c@:"
        fn(me: Id, s: Sel) -> bool {
            ivars::<App>(me).hidden.get()
        }

        - "setActivationPolicy:" "c@:q"
        fn(me: Id, s: Sel, p: i64) -> bool {
            ivars::<App>(me).policy.set(p);
            true
        }

        - "activateIgnoringOtherApps:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {}

        - "activate" "v@:"
        fn(me: Id, s: Sel) {}

        - "deactivate" "v@:"
        fn(me: Id, s: Sel) {}

        - "hide:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            news("WillHide");
            for w in window::all() {
                if window::window_of(w).visible.get() {
                    msg!(w, "miniaturize:", (Id) -> (), 0);
                }
            }
            ivars::<App>(me).hidden.set(true);
            news("DidHide");
        }

        - "unhide:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            if ivars::<App>(me).hidden.replace(false) {
                news("WillUnhide");
                news("DidUnhide");
            }
        }

        - "unhideWithoutActivation" "v@:"
        fn(me: Id, s: Sel) {
            msg!(me, "unhide:", (Id) -> (), 0)
        }

        - "hideOtherApplications:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            crate::partly!("other programs cannot be hidden on this desktop");
        }

        - "unhideAllApplications:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {}

        - "windows" "@@:"
        fn(me: Id, s: Sel) -> Id {
            list_of(&window::all())
        }

        - "orderedWindows" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let mut list: Vec<Id> = window::all()
                .into_iter()
                .filter(|w| window::window_of(*w).visible.get())
                .collect();
            let k = key();
            if let Some(i) = list.iter().position(|w| *w == k) {
                let w = list.remove(i);
                list.insert(0, w);
            }
            list_of(&list)
        }

        - "windowWithWindowNumber:" "@@:q"
        fn(me: Id, s: Sel, count: isize) -> Id {
            window::all()
                .into_iter()
                .find(|w| msg!(*w, "windowNumber", () -> isize) == count)
                .unwrap_or(0)
        }

        - "keyWindow" "@@:"
        fn(me: Id, s: Sel) -> Id {
            key()
        }

        - "mainWindow" "@@:"
        fn(me: Id, s: Sel) -> Id {
            window::all()
                .into_iter()
                .find(|w| window::window_of(*w).main.get())
                .unwrap_or(0)
        }

        - "modalWindow" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<App>(me).modal.borrow().last().map_or(0, |m| m.0)
        }

        - "runModalForWindow:" "q@:@"
        fn(me: Id, s: Sel, w: Id) -> isize {
            modal(w)
        }

        - "stopModal" "v@:"
        fn(me: Id, s: Sel) {
            stop_modal(-1000);
        }

        - "stopModalWithCode:" "v@:q"
        fn(me: Id, s: Sel, c: isize) {
            stop_modal(c);
        }

        - "abortModal" "v@:"
        fn(me: Id, s: Sel) {
            stop_modal(-1001);
        }

        - "beginSheet:modalForWindow:modalDelegate:didEndSelector:contextInfo:" "v@:@@@:^v"
        fn(me: Id, s: Sel, o: Id, w: Id, d: Id, e: Sel, c: usize) {
            msg!(w, "beginSheet:completionHandler:", (Id, Id) -> (), o, 0)
        }

        - "endSheet:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            msg!(
                window::window_of(o).above.get(),
                "endSheet:returnCode:",
                (Id, isize) -> (),
                o,
                0
            )
        }

        - "sendAction:to:from:" "c@::@@"
        fn(me: Id, s: Sel, a: Sel, to: Id, from: Id) -> bool {
            action(a, to, from)
        }

        - "targetForAction:" "@@::"
        fn(me: Id, s: Sel, a: Sel) -> Id {
            target(a, 0)
        }

        - "targetForAction:to:from:" "@@::@@"
        fn(me: Id, s: Sel, a: Sel, to: Id, from: Id) -> Id {
            target(a, to)
        }

        - "arrangeInFront:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {}

        - "miniaturizeAll:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            for w in window::all() {
                if window::window_of(w).visible.get() {
                    msg!(w, "miniaturize:", (Id) -> (), 0);
                }
            }
        }

        - "orderFrontStandardAboutPanel:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            let object = new("NSAlert");
            msg!(object, "setMessageText:", (Id) -> (), string(&name()));
            let value = text(info("CFBundleShortVersionString"));
            msg!(
                object,
                "setInformativeText:",
                (Id) -> (),
                string(&format!("Version {value}, on yx"))
            );
            msg!(object, "runModal", () -> isize);
        }

        - "requestUserAttention:" "q@:Q"
        fn(me: Id, s: Sel, k: usize) -> isize {
            0
        }

        - "cancelUserAttentionRequest:" "v@:q"
        fn(me: Id, s: Sel, n: isize) {}

        - "dockTile" "@@:"
        fn(me: Id, s: Sel) -> Id {
            0
        }

        - "effectiveAppearance" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let l = ivars::<App>(me).look.get();
            if l != 0 {
                l
            } else {
                super::look::appearance()
            }
        }

        - "occlusionState" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            if window::all()
                .iter()
                .any(|w| msg!(*w, "occlusionState", () -> usize) != 0)
            {
                2
            } else {
                0
            }
        }

        - "disableRelaunchOnLogin" "v@:"
        fn(me: Id, s: Sel) {}

        - "enableRelaunchOnLogin" "v@:"
        fn(me: Id, s: Sel) {}

        - "registerForRemoteNotifications" "v@:"
        fn(me: Id, s: Sel) {
            crate::partly!("there are no Apple push notifications here");
        }

        - "isAutomaticCustomizeTouchBarMenuItemEnabled" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "userInterfaceLayoutDirection" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            0
        }

        - "context" "@@:"
        fn(me: Id, s: Sel) -> Id {
            0
        }
    }
}

mod c {
    use super::*;

    crate::apis_c! {
        fn NSApplicationMain(n: i32, argv: usize) -> i32 {
            pooled(|| {
                let key = text(info("NSPrincipalClass"));
                let object = class_named(&key).unwrap_or(class("NSApplication"));
                let app = msg!(object, "sharedApplication", () -> Id);
                let nib = text(info("NSMainNibFile"));
                if !nib.is_empty() && !super::super::nib::load_main(&nib, app) {
                    eprintln!("yx: the program's main window file {nib} could not be read");
                }
            });
            msg!(current(), "run", () -> ());
            0
        }

        fn NSApplicationLoad() -> bool {
            shared();
            true
        }

        fn NSBeep() {
            crate::partly!("NSBeep: no sound");
        }
    }
}

pub fn list(v: &mut std::collections::HashMap<&'static str, usize>) {
    c::list(v);
    v.insert("NSApp", variable());
}
