use std::cell::RefCell;
use std::io::{PipeReader, Read};
use std::sync::{Mutex, Once};
use std::time::Instant;

use crate::apple::objc::{
    class, in_a_pool, items_of, new_class, selector, send, string, text_of, Id, Selector,
};
use crate::apple::picture::picture;
use crate::graphics::{Point, Rect};
use crate::launcher::window::{Input, Size};

pub const FRAME_TIME: f64 = 1.0 / 60.0;

const EVERY_KIND: usize = usize::MAX;
pub const PRESSED: usize = 1;
pub const RELEASED: usize = 2;
pub const MOVED: usize = 5;
const DRAGGED: usize = 6;
pub const KEY_PRESSED: usize = 10;
const KEY_RELEASED: usize = 11;
const OURS: usize = 15;
const SCROLLED: usize = 22;
const A_NOTCH: f64 = 20.0;
const SHIFT: usize = 1 << 17;
const COMMAND: usize = 1 << 20;

const WAITING: &str = "kCFRunLoopDefaultMode";
const BUTTONS_OF_THE_SYSTEM: (f64, f64) = (78.0, 28.0);

struct Pane {
    window: Id,
    layer: Id,
    width: f64,
    height: f64,
    pressed: Id,
    inside: bool,
}

thread_local! {
    static PANE: RefCell<Option<Pane>> = const { RefCell::new(None) };
}

static LINKS: Mutex<Vec<String>> = Mutex::new(vec![]);

fn application() -> Id {
    unsafe { send!(class("NSApplication"), "sharedApplication", () -> Id) }
}

fn with<T>(work: impl FnOnce(&mut Pane) -> T) -> Option<T> {
    PANE.with_borrow_mut(|pane| pane.as_mut().map(work))
}

pub fn now() -> f64 {
    static BEGIN: Mutex<Option<Instant>> = Mutex::new(None);
    let begin = *BEGIN.lock().unwrap().get_or_insert_with(Instant::now);
    begin.elapsed().as_secs_f64()
}

pub fn post(event: Id) {
    unsafe { send!(application(), "postEvent:atStart:", (Id, i8) -> (), event, 0) };
}

pub fn wake_the_window() {
    in_a_pool(|| unsafe {
        let nothing = send!(
            class("NSEvent"),
            "otherEventWithType:location:modifierFlags:timestamp:windowNumber:context:subtype:\
             data1:data2:",
            (usize, Point, usize, f64, isize, Id, i16, isize, isize) -> Id,
            OURS,
            Point::default(),
            0,
            0.0,
            0,
            0,
            0,
            0,
            0,
        );
        post(nothing);
    });
}

unsafe extern "C" fn did_finish_launching(_me: Id, _name: Selector, _news: Id) {
    send!(application(), "stop:", (Id) -> (), 0);
    wake_the_window();
}

unsafe extern "C" fn open_links(_me: Id, _name: Selector, _application: Id, links: Id) {
    for link in items_of(links) {
        let link = text_of(send!(link, "absoluteString", () -> Id));
        LINKS.lock().unwrap().push(link);
    }
    wake_the_window();
}

unsafe fn give_a_menu(application: Id) {
    let new = |name: &str| send!(send!(class(name), "alloc", () -> Id), "init", () -> Id);
    let bar = new("NSMenu");
    for (title, entries) in [
        (
            "yx",
            &[("Hide yx", "hide:", "h"), ("Quit yx", "terminate:", "q")],
        ),
        (
            "Window",
            &[
                ("Minimize", "performMiniaturize:", "m"),
                ("Close", "performClose:", "w"),
            ],
        ),
    ] {
        let menu = send!(
            send!(class("NSMenu"), "alloc", () -> Id),
            "initWithTitle:",
            (Id) -> Id,
            string(title)
        );
        for (name, action, key) in entries {
            send!(
                menu,
                "addItemWithTitle:action:keyEquivalent:",
                (Id, Selector, Id) -> Id,
                string(name),
                selector(action),
                string(key),
            );
        }
        let holder = new("NSMenuItem");
        send!(holder, "setSubmenu:", (Id) -> (), menu);
        send!(bar, "addItem:", (Id) -> (), holder);
    }
    send!(application, "setMainMenu:", (Id) -> (), bar);
}

fn start_the_application() {
    static START: Once = Once::new();
    START.call_once(|| {
        in_a_pool(|| unsafe {
            const WITH_AN_ICON_IN_THE_DOCK: isize = 0;
            let application = application();
            let delegate = new_class(
                "YxDelegate",
                &[
                    (
                        "applicationDidFinishLaunching:",
                        did_finish_launching as *const () as usize,
                        c"v@:@",
                    ),
                    (
                        "application:openURLs:",
                        open_links as *const () as usize,
                        c"v@:@@",
                    ),
                ],
            );
            let delegate = send!(send!(delegate, "alloc", () -> Id), "init", () -> Id);
            send!(application, "setDelegate:", (Id) -> (), delegate);
            send!(
                application,
                "setActivationPolicy:",
                (isize) -> i8,
                WITH_AN_ICON_IN_THE_DOCK
            );
            give_a_menu(application);
            send!(application, "run", () -> ());
        });
    });
}

pub fn link_from_outside() -> Option<String> {
    start_the_application();
    LINKS.lock().unwrap().pop()
}

pub fn open(title: &str, width: i32, height: i32) -> bool {
    start_the_application();
    in_a_pool(|| unsafe {
        const TITLED: usize = 1;
        const CLOSABLE: usize = 2;
        const CAN_BE_MINIMIZED: usize = 4;
        const CONTENT_BELOW_THE_TITLE: usize = 1 << 15;
        const BUFFERED: usize = 2;
        const NO_TITLE: isize = 1;

        let (width, height) = (width as f64, height as f64);
        let place = Rect {
            x: 0.0,
            y: 0.0,
            w: width,
            h: height,
        };
        let window = send!(
            send!(class("NSWindow"), "alloc", () -> Id),
            "initWithContentRect:styleMask:backing:defer:",
            (Rect, usize, usize, i8) -> Id,
            place,
            TITLED | CLOSABLE | CAN_BE_MINIMIZED | CONTENT_BELOW_THE_TITLE,
            BUFFERED,
            0,
        );
        if window == 0 {
            return false;
        }
        let dark = send!(
            class("NSAppearance"),
            "appearanceNamed:",
            (Id) -> Id,
            string("NSAppearanceNameDarkAqua")
        );
        let black = send!(class("NSColor"), "blackColor", () -> Id);
        send!(window, "setReleasedWhenClosed:", (i8) -> (), 0);
        send!(window, "setTitle:", (Id) -> (), string(title));
        send!(window, "setTitleVisibility:", (isize) -> (), NO_TITLE);
        send!(window, "setTitlebarAppearsTransparent:", (i8) -> (), 1);
        send!(window, "setAppearance:", (Id) -> (), dark);
        send!(window, "setBackgroundColor:", (Id) -> (), black);
        send!(window, "setAcceptsMouseMovedEvents:", (i8) -> (), 1);
        send!(window, "center", () -> ());

        let view = send!(window, "contentView", () -> Id);
        send!(view, "setWantsLayer:", (i8) -> (), 1);
        let layer = send!(view, "layer", () -> Id);
        send!(window, "makeKeyAndOrderFront:", (Id) -> (), 0);
        send!(application(), "activateIgnoringOtherApps:", (i8) -> (), 1);
        PANE.set(Some(Pane {
            window,
            layer,
            width,
            height,
            pressed: 0,
            inside: false,
        }));
        true
    })
}

fn scale(window: Id) -> f64 {
    unsafe { send!(window, "backingScaleFactor", () -> f64) }.max(1.0)
}

pub fn size() -> Option<Size> {
    with(|pane| {
        let scale = scale(pane.window);
        Size {
            wide: (pane.width * scale) as i32,
            high: (pane.height * scale) as i32,
            scale,
        }
    })
}

pub fn ready() -> bool {
    const SEEN: usize = 2;
    with(|pane| unsafe { send!(pane.window, "occlusionState", () -> usize) } & SEEN != 0)
        .unwrap_or(false)
}

pub fn show(pixels: &[u32], size: Size) -> bool {
    let picture = picture(pixels, size.wide as usize, size.high as usize);
    in_a_pool(|| unsafe {
        let change = class("CATransaction");
        send!(change, "begin", () -> ());
        send!(change, "setDisableActions:", (i8) -> (), 1);
        with(|pane| {
            send!(pane.layer, "setContentsScale:", (f64) -> (), size.scale);
            send!(pane.layer, "setContents:", (Id) -> (), picture.id());
        });
        send!(change, "commit", () -> ());
    });
    true
}

pub fn show_hand(hand: bool) {
    in_a_pool(|| unsafe {
        let cursors = class("NSCursor");
        let cursor = if hand {
            send!(cursors, "pointingHandCursor", () -> Id)
        } else {
            send!(cursors, "arrowCursor", () -> Id)
        };
        send!(cursor, "set", () -> ());
    });
}

pub fn start_move() {
    with(|pane| {
        if pane.pressed != 0 {
            unsafe {
                send!(pane.window, "performWindowDragWithEvent:", (Id) -> (), pane.pressed);
            }
        }
    });
}

fn next_event(milliseconds: i32, take: bool) -> Id {
    unsafe {
        let until = if milliseconds < 0 {
            send!(class("NSDate"), "distantFuture", () -> Id)
        } else {
            send!(
                class("NSDate"),
                "dateWithTimeIntervalSinceNow:",
                (f64) -> Id,
                milliseconds as f64 / 1000.0
            )
        };
        send!(
            application(),
            "nextEventMatchingMask:untilDate:inMode:dequeue:",
            (usize, Id, Id, i8) -> Id,
            EVERY_KIND,
            until,
            string(WAITING),
            take as i8,
        )
    }
}

impl Pane {
    fn keep_pressed(&mut self, event: Id) {
        unsafe {
            send!(event, "retain", () -> Id);
            if self.pressed != 0 {
                send!(self.pressed, "release", () -> ());
            }
        }
        self.pressed = event;
    }

    fn translate(&mut self, kind: usize, event: Id) -> Option<Input> {
        let place = || {
            let at = unsafe { send!(event, "locationInWindow", () -> Point) };
            (at.x, self.height - at.y)
        };
        match kind {
            PRESSED | RELEASED => {
                let (x, y) = place();
                let system = BUTTONS_OF_THE_SYSTEM;
                if kind == PRESSED && x < system.0 && y < system.1 {
                    return None;
                }
                self.keep_pressed(event);
                Some(Input::Button(kind == PRESSED, x, y))
            }
            MOVED | DRAGGED => {
                let (x, y) = place();
                let inside = x >= 0.0 && y >= 0.0 && x < self.width && y < self.height;
                if inside {
                    self.inside = true;
                    return Some(Input::Move(x, y));
                }
                std::mem::take(&mut self.inside).then_some(Input::Leave)
            }
            SCROLLED => unsafe {
                let precise = send!(event, "hasPreciseScrollingDeltas", () -> i8) != 0;
                let by = send!(event, "scrollingDeltaY", () -> f64);
                Some(Input::Wheel(-by * if precise { 1.0 } else { A_NOTCH }))
            },
            KEY_PRESSED => unsafe {
                let flags = send!(event, "modifierFlags", () -> usize);
                let again = send!(event, "isARepeat", () -> i8) != 0;
                let code = send!(event, "keyCode", () -> u16);
                (!again && flags & COMMAND == 0).then_some(Input::Key(code, flags & SHIFT != 0))
            },
            _ => None,
        }
    }

    fn was_closed(&self) -> bool {
        let is = |answer: i8| answer != 0;
        unsafe {
            !is(send!(self.window, "isVisible", () -> i8))
                && !is(send!(self.window, "isMiniaturized", () -> i8))
                && !is(send!(application(), "isHidden", () -> i8))
        }
    }
}

fn is_for_the_system(kind: usize, event: Id) -> bool {
    let command = || unsafe { send!(event, "modifierFlags", () -> usize) } & COMMAND != 0;
    !matches!(kind, KEY_PRESSED | KEY_RELEASED) || command()
}

pub fn inputs() -> Vec<Input> {
    let mut inputs = vec![];
    in_a_pool(|| {
        with(|pane| {
            let number = unsafe { send!(pane.window, "windowNumber", () -> isize) };
            super::test_events::obey(number, pane.height);
        });
        for link in std::mem::take(&mut *LINKS.lock().unwrap()) {
            inputs.push(Input::Link(link));
        }
        loop {
            let event = next_event(0, true);
            if event == 0 {
                break;
            }
            let kind = unsafe { send!(event, "type", () -> usize) };
            inputs.extend(with(|pane| pane.translate(kind, event)).flatten());
            if is_for_the_system(kind, event) {
                unsafe { send!(application(), "sendEvent:", (Id) -> (), event) };
            }
        }
        if with(|pane| pane.was_closed()).unwrap_or(true) {
            inputs.push(Input::Close);
        }
    });
    inputs
}

pub fn wait(bell: &'static PipeReader, milliseconds: i32) {
    static LISTEN: Once = Once::new();
    LISTEN.call_once(|| {
        std::thread::spawn(move || {
            let mut bell = bell;
            while bell.read(&mut [0; 64]).is_ok_and(|count| count > 0) {
                wake_the_window();
            }
        });
        super::test_events::listen();
    });
    in_a_pool(|| next_event(milliseconds, false));
}
