use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use super::base::*;
use super::ui::{self, Raw};
use super::{app, keys, run, text, window};

#[derive(Default, Clone, Debug)]
pub struct EventData {
    pub kind: usize,
    pub win: Id,
    pub at: Point,
    pub flags: usize,
    pub time: f64,
    pub code: u16,
    pub text: String,
    pub plain: String,
    pub again: bool,
    pub clicks: isize,
    pub button: isize,
    pub moved: (f64, f64),
    pub scrolled: (f64, f64),
    pub precise: bool,
    pub phase: usize,
    pub num: isize,
    pub area: Id,
    pub data: [isize; 2],
    pub sub: i16,
}

#[derive(Default)]
pub struct Event(pub RefCell<EventData>);

#[derive(Debug)]
enum Item {
    New(EventData),
    Object(Id),
}

static QUEUE: Mutex<VecDeque<Item>> = Mutex::new(VecDeque::new());
static PENDING: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct Clicks {
    held: usize,
    count: isize,
    last: Option<(isize, f64, Point)>,
    num: isize,
    ate: bool,
}

thread_local! {
    static CLICKS: RefCell<Clicks> = RefCell::default();
    static INSIDE: Cell<bool> = const { Cell::new(false) };
}

pub unsafe fn data(o: Id) -> EventData {
    ivars::<Event>(o).0.borrow().clone()
}

pub unsafe fn make(event_data: EventData) -> Id {
    let o = create(class("NSEvent"));
    *ivars::<Event>(o).0.borrow_mut() = event_data;
    objc_autorelease(o)
}

fn push(event_data: EventData) {
    let mut queue = QUEUE.lock().unwrap();
    let moves = |k: usize| matches!(k, 5..=7 | 27);

    if let Some(Item::New(l)) = queue.back_mut() {
        if moves(event_data.kind)
            && l.kind == event_data.kind
            && l.win == event_data.win
            && l.flags == event_data.flags
        {
            l.at = event_data.at;
            l.time = event_data.time;
            l.moved = (
                l.moved.0 + event_data.moved.0,
                l.moved.1 + event_data.moved.1,
            );
            return;
        }
        if event_data.kind == 22
            && l.kind == 22
            && l.win == event_data.win
            && l.precise
            && event_data.precise
            && l.phase == 4
            && event_data.phase == 4
        {
            l.time = event_data.time;
            l.scrolled = (
                l.scrolled.0 + event_data.scrolled.0,
                l.scrolled.1 + event_data.scrolled.1,
            );
            return;
        }
    }
    queue.push_back(Item::New(event_data));
    PENDING.store(true, Ordering::Release);
}

pub unsafe fn post_object(object: Id, first: bool) {
    if object == 0 {
        return;
    }
    objc_retain(object);
    {
        let mut queue = QUEUE.lock().unwrap();
        if first {
            queue.push_front(Item::Object(object))
        } else {
            queue.push_back(Item::Object(object))
        }
        PENDING.store(true, Ordering::Release);
    }
    run::wake();
}

unsafe fn kind_of_item(i: &Item) -> usize {
    match i {
        Item::New(e) => e.kind,
        Item::Object(o) => ivars::<Event>(*o).0.borrow().kind,
    }
}

pub unsafe fn take(mask: usize, remove: bool) -> Id {
    if !waiting() {
        return 0;
    }
    let mut queue = QUEUE.lock().unwrap();
    let Some(i) = queue
        .iter()
        .position(|x| mask >> (kind_of_item(x) & 63) & 1 != 0)
    else {
        return 0;
    };
    if let Item::New(event_data) = &mut queue[i] {
        let o = create(class("NSEvent"));
        *ivars::<Event>(o).0.borrow_mut() = std::mem::take(event_data);
        queue[i] = Item::Object(o);
    }
    if remove {
        let Some(Item::Object(object)) = queue.remove(i) else {
            unreachable!()
        };
        if queue.is_empty() {
            PENDING.store(false, Ordering::Release);
        }
        objc_autorelease(object)
    } else {
        let Item::Object(object) = queue[i] else {
            unreachable!()
        };
        objc_autorelease(objc_retain(object))
    }
}

pub unsafe fn drop_waiting(mask: usize) {
    let mut queue = QUEUE.lock().unwrap();
    queue.retain(|x| {
        let gone = mask >> (kind_of_item(x) & 63) & 1 != 0;
        if let (true, Item::Object(o)) = (gone, x) {
            objc_release(*o);
        }
        !gone
    });
    PENDING.store(!queue.is_empty(), Ordering::Release);
}

pub fn waiting() -> bool {
    PENDING.load(Ordering::Acquire)
}

const KEPT_EVENTS: usize = 64;

fn next_batch(pending: &mut Vec<Raw>, batch: &mut Vec<Raw>) {
    if !pending.is_empty() || pending.capacity() < batch.capacity() {
        std::mem::swap(pending, batch);
    }
}

pub unsafe fn pump() {
    if INSIDE.replace(true) {
        return;
    }
    let mut away = 0;
    let mut raws = Vec::new();
    loop {
        ui::with(|u| next_batch(&mut u.out, &mut raws));
        if raws.is_empty() {
            break;
        }
        for r in raws.drain(..) {
            pooled(|| handle(r, &mut away));
        }
        if raws.capacity() > KEPT_EVENTS {
            raws = Vec::new();
        }
    }

    if away != 0 {
        app::focus(0);
    }
    INSIDE.set(false);
}

#[cfg(test)]
#[test]
fn event_storage_is_reused_without_losing_new_input() {
    let mut pending = Vec::with_capacity(8);
    pending.push(Raw::Screens);
    let storage = pending.as_ptr();
    let mut batch = Vec::new();
    next_batch(&mut pending, &mut batch);
    pending.push(Raw::Clipboard);
    assert!(matches!(batch.pop(), Some(Raw::Screens)));
    next_batch(&mut pending, &mut batch);
    assert!(matches!(batch.pop(), Some(Raw::Clipboard)));
    next_batch(&mut pending, &mut batch);
    assert!(batch.is_empty());
    assert_eq!(pending.as_ptr(), storage);
}

pub unsafe fn settle() {
    for object in window::for_updates() {
        if window::window_of(object).visible.get() {
            objc_retain(object);
            pooled(|| window::settle(object));
            objc_release(object);
        }
    }
}

unsafe fn handle(raw: Raw, away: &mut Id) {
    let at = |win: Id, x: f64, y: f64| Point {
        x,
        y: window::height(win) - y,
    };
    let flags = || ui::with(|u| u.flags());
    let ok = |w: Id| w != 0 && window::exists(w);
    match raw {
        Raw::Motion {
            win,
            x,
            y,
            dx,
            dy,
            t: time,
        } if ok(win) => {
            let k = CLICKS.with_borrow(|clicks| match clicks.held {
                0 => 5,
                h if h & 1 != 0 => 6,
                h if h & 2 != 0 => 7,
                _ => 27,
            });
            push(EventData {
                kind: k,
                win,
                at: at(win, x, y),
                flags: flags(),
                time: time,
                moved: (dx, dy),
                ..EventData::default()
            });
        }
        Raw::Button {
            win,
            n,
            down,
            x,
            y,
            t,
        } if ok(win) => {
            let point = at(win, x, y);
            let event_data = CLICKS.with_borrow_mut(|clicks| {
                let b = n as isize;
                if down {
                    clicks.num += 1;
                    clicks.held |= 1 << n;
                    clicks.count = match clicks.last {
                        Some((o, was, q))
                            if o == b
                                && t - was < 0.5
                                && (q.x - point.x).abs() < 5.0
                                && (q.y - point.y).abs() < 5.0 =>
                        {
                            clicks.count + 1
                        }
                        _ => 1,
                    };
                    clicks.last = Some((b, t, point));
                } else {
                    clicks.held &= !(1 << n);
                }
                EventData {
                    kind: match (n, down) {
                        (0, true) => 1,
                        (0, false) => 2,
                        (1, true) => 3,
                        (1, false) => 4,
                        (_, true) => 25,
                        _ => 26,
                    },
                    win,
                    at: point,
                    flags: 0,
                    time: t,
                    clicks: clicks.count,
                    button: b,
                    num: clicks.num,
                    ..EventData::default()
                }
            });
            push(EventData {
                flags: flags(),
                ..event_data
            });
        }
        Raw::Scroll {
            win,
            x,
            y,
            dx,
            dy,
            precise,
            phase,
            t: time,
        } if ok(win) => push(EventData {
            kind: 22,
            win,
            at: at(win, x, y),
            flags: flags(),
            time: time,
            scrolled: (dx, dy),
            precise,
            phase,
            ..EventData::default()
        }),
        Raw::Enter { win, x, y, t: time } if ok(win) => push(EventData {
            kind: 8,
            win,
            at: at(win, x, y),
            flags: flags(),
            time: time,
            ..EventData::default()
        }),
        Raw::Leave { win, t: time } if ok(win) => push(EventData {
            kind: 9,
            win,
            at: window::mouse(win).unwrap_or(Point { x: -1.0, y: -1.0 }),
            flags: flags(),
            time: time,
            ..EventData::default()
        }),
        Raw::Key {
            win,
            code,
            down,
            again,
            flags,
            text,
            plain,
            t: time,
        } if ok(win) => {
            const F8: u16 = 0x64;
            if code == F8 && flags & 0x1e0000 == keys::SHIFT {
                if down && !again {
                    crate::mac::metal::toggle_counter();
                }
                return;
            }
            if code == 0x67 && flags & 0x1e0000 == 0 {
                if down && !again {
                    CLICKS.with_borrow_mut(|c| c.ate = true);
                    msg!(win, "toggleFullScreen:", (Id) -> (), 0);
                    return;
                }
                if CLICKS.with_borrow_mut(|clicks| {
                    if down {
                        clicks.ate
                    } else {
                        std::mem::take(&mut clicks.ate)
                    }
                }) {
                    return;
                }
            }
            let (flags, text) = if text::takes_shortcut(win, flags, &plain) {
                (
                    flags & !(keys::CTRL | 0x2001) | keys::CMD | 8,
                    plain.clone(),
                )
            } else {
                (flags, text)
            };
            push(EventData {
                kind: if down { 10 } else { 11 },
                win,
                at: window::mouse(win).unwrap_or_default(),
                flags,
                time: time,
                code,
                text,
                plain,
                again,
                ..EventData::default()
            });
        }
        Raw::Flags {
            win,
            code,
            flags,
            t,
        } if ok(win) => push(EventData {
            kind: 12,
            win,
            at: window::mouse(win).unwrap_or_default(),
            flags,
            time: t,
            code,
            ..EventData::default()
        }),
        Raw::Focus { win, on } => {
            if on && ok(win) {
                *away = 0;
                window::woken(win);
                app::focus(win);
            } else if !on {
                *away = win;
            }
        }
        Raw::Resized { win } if ok(win) => window::sync(win),
        Raw::State {
            win,
            full,
            max,
            hidden,
        } if ok(win) => window::state(win, full, max, hidden),
        Raw::Scale { win } if ok(win) => {
            super::view::place(win);
            window::fit_content(win);
            window::rescaled(win);
        }
        Raw::Draw { win } if ok(win) => window::dirty(win),
        Raw::Close { win } if ok(win) => window::want_close(win),
        Raw::Active { win, on } if ok(win) && on => window::woken(win),
        Raw::Screens => super::screen::changed(),
        Raw::Ime {
            before,
            after,
            commit,
            marked,
        } => text::input(before, after, &commit, marked),
        _ => {}
    }
}

pub unsafe fn test_input() {
    let Ok(path) = std::env::var("YX_TEST_INPUT") else {
        return;
    };
    use std::os::fd::IntoRawFd;
    let Ok(file) = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
    else {
        eprintln!("yx: YX_TEST_INPUT: cannot open {path}");
        return;
    };
    let fd = file.into_raw_fd();
    eprintln!("yx: test input from {path}");
    fcntl(fd, 4, crate::sys::NEVER_WAIT);
    let left = RefCell::new(Vec::new());
    crate::mac::foundation::watch(
        fd,
        Box::new(move || {
            let mut left = left.borrow_mut();
            let mut b = [0u8; 4096];
            loop {
                let n = crate::sys::read(fd, b.as_mut_ptr() as *mut _, b.len());
                if n <= 0 {
                    break;
                }
                left.extend_from_slice(&b[..n as usize]);
            }
            while let Some(i) = left.iter().position(|c| *c == b'\n') {
                let l: Vec<u8> = left.drain(..=i).collect();
                command(&String::from_utf8_lossy(&l));
            }
        }),
    );
}

extern "C" {
    fn fcntl(fd: i32, op: i32, ...) -> i32;
}

unsafe fn command(line: &str) {
    let mut w = line.split_whitespace();
    match w.next() {
        Some("quit") => {
            msg!(app::shared(), "terminate:", (Id) -> (), 0);
        }
        Some("trace") => {
            crate::mac::trace::command(w.next().unwrap_or("off"), w.next().unwrap_or("1"))
        }
        _ => act(line),
    }
}

pub fn act(line: &str) {
    let mut w = line.split_whitespace();
    let Some(c) = w.next() else { return };
    let a: Vec<f64> = w.filter_map(|x| x.parse().ok()).collect();
    let n = |i: usize| a.get(i).copied().unwrap_or(0.0);
    let now = ui::now();
    ui::with(|ui| {
        let Some(win) = ui.wins.last().map(|w| w.key) else {
            return;
        };
        if ui.over() != win {
            ui.enter(win, 0.0, 0.0, now);
        }
        if ui.focus != win {
            if ui.focus == 0 {
                ui.no_layout();
            } else {
                ui.leave_keyboard();
            }
            ui.enter_keyboard(win, &[]);
        }
        let mut key = |c: u32, down: bool| {
            ui.key(c, down, now);
            let flags = ui.flags();
            let on = |b: usize, m: u32| if flags & b != 0 { m } else { 0 };
            ui.modifiers(
                on(keys::SHIFT, 1) | on(keys::CTRL, 4) | on(keys::ALT, 8) | on(keys::CMD, 64),
                0,
                0,
                0,
            );
        };
        match c {
            "key" => {
                key(n(0) as u32, true);
                key(n(0) as u32, false);
            }
            "press" => key(n(0) as u32, true),
            "release" => key(n(0) as u32, false),
            "move" => ui.motion(n(0), n(1), now),
            "rel" => ui.relative(n(0), n(1), now),
            "down" | "up" => ui.button(
                [0x110, 0x110, 0x112, 0x111, 0x113, 0x114][n(0) as usize % 6],
                c == "down",
                now,
            ),
            "wheel" => {
                ui.wheel((n(0) * 120.0) as i32, (n(1) * 120.0) as i32);
                ui.scroll(now);
            }
            "scale" => {
                super::screen::change_render_percent(n(0) as u32);
            }
            _ => eprintln!("yx: test input: unknown command {line:?}"),
        }
    });
}

unsafe fn with<T>(o: Id, f: impl FnOnce(&EventData) -> T) -> T {
    f(&ivars::<Event>(o).0.borrow())
}

classes! {
    class NSEvent: NSObject [Event] {
        + "mouseEventWithType:location:modifierFlags:timestamp:windowNumber:context:eventNumber:clickCount:pressure:" "@@:Q{CGPoint=dd}Qdq@qqf"
        fn(
            me: Id,
            s: Sel,
            k: usize,
            p: Point,
            f: usize,
            t: f64,
            w: isize,
            c: Id,
            n: isize,
            clicks: isize,
            force: f32,
        ) -> Id {
            make(EventData {
                kind: k,
                at: p,
                flags: f,
                time: t,
                win: by_number(w),
                num: n,
                clicks,
                button: match k {
                    3 | 4 | 7 => 1,
                    25..=27 => 2,
                    _ => 0,
                },
                ..EventData::default()
            })
        }

        + "keyEventWithType:location:modifierFlags:timestamp:windowNumber:context:characters:charactersIgnoringModifiers:isARepeat:keyCode:" "@@:Q{CGPoint=dd}Qdq@@@cS"
        fn(
            me: Id,
            s: Sel,
            k: usize,
            p: Point,
            f: usize,
            t: f64,
            w: isize,
            c: Id,
            a: Id,
            b: Id,
            again: i8,
            code: u16,
        ) -> Id {
            make(EventData {
                kind: k,
                at: p,
                flags: f,
                time: t,
                win: by_number(w),
                text: text(a),
                plain: text(b),
                again: again != 0,
                code,
                ..EventData::default()
            })
        }

        + "otherEventWithType:location:modifierFlags:timestamp:windowNumber:context:subtype:data1:data2:" "@@:Q{CGPoint=dd}Qdq@sqq"
        fn(
            me: Id,
            s: Sel,
            k: usize,
            p: Point,
            f: usize,
            t: f64,
            w: isize,
            c: Id,
            sub: i16,
            a: isize,
            b: isize,
        ) -> Id {
            make(EventData {
                kind: k,
                at: p,
                flags: f,
                time: t,
                win: by_number(w),
                sub,
                data: [a, b],
                ..EventData::default()
            })
        }

        + "mouseLocation" "{CGPoint=dd}@:"
        fn(me: Id, s: Sel) -> Point {
            super::screen::mouse()
        }

        + "modifierFlags" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            ui::with(|u| u.flags()) & !0xffff
        }

        + "pressedMouseButtons" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            ui::with(|u| u.mouse_down())
        }

        + "doubleClickInterval" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            0.5
        }

        + "keyRepeatDelay" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            0.4
        }

        + "keyRepeatInterval" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            0.04
        }

        + "isMouseCoalescingEnabled" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        + "setMouseCoalescingEnabled:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {}

        + "addLocalMonitorForEventsMatchingMask:handler:" "@@:Q@?"
        fn(me: Id, s: Sel, m: usize, b: Id) -> Id {
            app::monitor(m, b)
        }

        + "addGlobalMonitorForEventsMatchingMask:handler:" "@@:Q@?"
        fn(me: Id, s: Sel, m: usize, b: Id) -> Id {
            crate::partly!("events of other programs cannot be watched on this desktop");
            0
        }

        + "removeMonitor:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            app::end_monitor(o)
        }

        + "startPeriodicEventsAfterDelay:withPeriod:" "v@:dd"
        fn(me: Id, s: Sel, a: f64, b: f64) {
            crate::partly!("NSEvent: periodic events are not supported");
        }

        + "stopPeriodicEvents" "v@:"
        fn(me: Id, s: Sel) {}

        - "type" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            with(me, |e| e.kind)
        }

        - "subtype" "s@:"
        fn(me: Id, s: Sel) -> i32 {
            with(me, |e| e.sub) as i32
        }

        - "modifierFlags" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            with(me, |e| e.flags)
        }

        - "timestamp" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            with(me, |e| e.time)
        }

        - "window" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let o = with(me, |e| e.win);
            if window::exists(o) {
                o
            } else {
                0
            }
        }

        - "windowNumber" "q@:"
        fn(me: Id, s: Sel) -> isize {
            let object = with(me, |e| e.win);
            if window::exists(object) {
                msg!(object, "windowNumber", () -> isize)
            } else {
                0
            }
        }

        - "context" "@@:"
        fn(me: Id, s: Sel) -> Id {
            0
        }

        - "locationInWindow" "{CGPoint=dd}@:"
        fn(me: Id, s: Sel) -> Point {
            with(me, |e| e.at)
        }

        - "absoluteX" "q@:"
        fn(me: Id, s: Sel) -> isize {
            with(me, |e| e.at.x as isize)
        }

        - "absoluteY" "q@:"
        fn(me: Id, s: Sel) -> isize {
            with(me, |e| e.at.y as isize)
        }

        - "allTouches" "@@:"
        fn(me: Id, s: Sel) -> Id {
            msg!(class("NSSet"), "set", () -> Id)
        }

        - "touchesMatchingPhase:inView:" "@@:Q@"
        fn(me: Id, s: Sel, p: usize, v: Id) -> Id {
            msg!(class("NSSet"), "set", () -> Id)
        }

        - "clickCount" "q@:"
        fn(me: Id, s: Sel) -> isize {
            with(me, |e| e.clicks)
        }

        - "buttonNumber" "q@:"
        fn(me: Id, s: Sel) -> isize {
            with(me, |event_data| match event_data.kind {
                7 => 1,
                27 => 2,
                _ => event_data.button,
            })
        }

        - "eventNumber" "q@:"
        fn(me: Id, s: Sel) -> isize {
            with(me, |e| e.num)
        }

        - "pressure" "f@:"
        fn(me: Id, s: Sel) -> f32 {
            with(me, |event_data| {
                if matches!(event_data.kind, 1 | 3 | 6 | 7 | 25 | 27) {
                    1.0
                } else {
                    0.0
                }
            })
        }

        - "deltaX" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            with(me, |event_data| {
                if event_data.kind == 22 {
                    if event_data.precise {
                        event_data.scrolled.0 / 10.0
                    } else {
                        event_data.scrolled.0
                    }
                } else {
                    event_data.moved.0
                }
            })
        }

        - "deltaY" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            with(me, |event_data| {
                if event_data.kind == 22 {
                    if event_data.precise {
                        event_data.scrolled.1 / 10.0
                    } else {
                        event_data.scrolled.1
                    }
                } else {
                    event_data.moved.1
                }
            })
        }

        - "deltaZ" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            0.0
        }

        - "scrollingDeltaX" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            with(me, |e| e.scrolled.0)
        }

        - "scrollingDeltaY" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            with(me, |e| e.scrolled.1)
        }

        - "hasPreciseScrollingDeltas" "c@:"
        fn(me: Id, s: Sel) -> bool {
            with(me, |e| e.precise)
        }

        - "isDirectionInvertedFromDevice" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "phase" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            with(me, |e| e.phase)
        }

        - "momentumPhase" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            0
        }

        - "magnification" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            0.0
        }

        - "rotation" "f@:"
        fn(me: Id, s: Sel) -> f32 {
            0.0
        }

        - "keyCode" "S@:"
        fn(me: Id, s: Sel) -> u32 {
            with(me, |e| e.code) as u32
        }

        - "characters" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let t = with(me, |e| e.text.clone());
            string(&t)
        }

        - "charactersIgnoringModifiers" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let t = with(me, |e| e.plain.clone());
            string(&t)
        }

        - "isARepeat" "c@:"
        fn(me: Id, s: Sel) -> bool {
            with(me, |e| e.again)
        }

        - "trackingArea" "@@:"
        fn(me: Id, s: Sel) -> Id {
            with(me, |e| e.area)
        }

        - "trackingNumber" "q@:"
        fn(me: Id, s: Sel) -> Id {
            with(me, |e| e.area)
        }

        - "userData" "^v@:"
        fn(me: Id, s: Sel) -> usize {
            0
        }

        - "data1" "q@:"
        fn(me: Id, s: Sel) -> isize {
            with(me, |e| e.data[0])
        }

        - "data2" "q@:"
        fn(me: Id, s: Sel) -> isize {
            with(me, |e| e.data[1])
        }

        - "CGEvent" "^{__CGEvent=}@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            objc_retain(me)
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let e = with(me, |event_data| {
                format!(
                    "NSEvent: type={} loc=({},{}) time={:.3} flags={:#x} window={:#x}",
                    event_data.kind, event_data.at.x, event_data.at.y, event_data.time, event_data.flags, event_data.win
                )
            });
            string(&e)
        }
    }
}

unsafe fn by_number(count: isize) -> Id {
    window::all()
        .into_iter()
        .find(|w| msg!(*w, "windowNumber", () -> isize) == count)
        .unwrap_or(0)
}
