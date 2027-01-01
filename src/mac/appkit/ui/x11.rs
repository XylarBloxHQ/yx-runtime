use std::ffi::{c_char, CStr};
use std::sync::OnceLock;

use super::*;
use crate::library::{c, library, symbol};
use crate::util::*;

const KEY_PRESS: i32 = 2;
const KEY_RELEASE: i32 = 3;
const BUTTON_PRESS: i32 = 4;
const BUTTON_RELEASE: i32 = 5;
const MOTION: i32 = 6;
const ENTER: i32 = 7;
const LEAVE: i32 = 8;
const FOCUS_IN: i32 = 9;
const FOCUS_OUT: i32 = 10;
const VISIBILITY: i32 = 15;
const UNMAP: i32 = 18;
const MAP: i32 = 19;
const CONFIGURE: i32 = 22;
const PROPERTY: i32 = 28;
const SELECTION_LOST: i32 = 29;
const SELECTION_REQUEST: i32 = 30;
const SELECTION_ANSWER: i32 = 31;
const MESSAGE: i32 = 33;
const GENERIC: i32 = 35;
const RAW_MOTION: i32 = 17;

const WINDOW_EVENTS: usize = 0x63_807f;
const MOUSE_EVENTS: u32 = 0x4c;
const PROPERTY_EVENTS: usize = 1 << 22;
const TO_THE_MANAGER: usize = 0x18_0000;

const GRABBED: u32 = 1;
const UNGRABBED: u32 = 2;
const FROM_A_CHILD: u32 = 2;
const THROUGH_THE_POINTER: i32 = 5;

const CORE_KEYBOARD: u32 = 0x100;
const ALL_POINTERS: i32 = 1;

const MAXIMISED: [&str; 2] = [
    "_NET_WM_STATE_MAXIMIZED_VERT",
    "_NET_WM_STATE_MAXIMIZED_HORZ",
];
const FULLSCREEN: &str = "_NET_WM_STATE_FULLSCREEN";
const PASTED: &str = "YX_CLIPBOARD";

const SHAPES: [(&CStr, u32); 34] = [
    (c"default", 68),
    (c"context-menu", 68),
    (c"help", 92),
    (c"pointer", 60),
    (c"progress", 150),
    (c"wait", 150),
    (c"cell", 90),
    (c"crosshair", 34),
    (c"text", 152),
    (c"vertical-text", 152),
    (c"alias", 68),
    (c"copy", 68),
    (c"move", 52),
    (c"no-drop", 24),
    (c"not-allowed", 24),
    (c"grab", 58),
    (c"grabbing", 52),
    (c"e-resize", 96),
    (c"n-resize", 138),
    (c"ne-resize", 136),
    (c"nw-resize", 134),
    (c"s-resize", 16),
    (c"se-resize", 14),
    (c"sw-resize", 12),
    (c"w-resize", 70),
    (c"ew-resize", 108),
    (c"ns-resize", 116),
    (c"nesw-resize", 136),
    (c"nwse-resize", 134),
    (c"col-resize", 108),
    (c"row-resize", 116),
    (c"all-scroll", 52),
    (c"zoom-in", 68),
    (c"zoom-out", 68),
];

fn function(name: &str) -> usize {
    let file = match name {
        name if name.starts_with("XRR") => "libXrandr.so.2",
        name if name.starts_with("Xcursor") => "libXcursor.so.1",
        name if name.starts_with("XShape") => "libXext.so.6",
        "XIQueryVersion" | "XISelectEvents" => "libXi.so.6",
        _ => "libX11.so.6",
    };
    symbol(library(file), name)
}

macro_rules! x {
    ($name:literal, ($($kind:ty),*) -> $result:ty, $($value:expr),*) => {{
        static FUNCTION: OnceLock<usize> = OnceLock::new();
        let function = *FUNCTION.get_or_init(|| function($name));
        #[allow(unused_unsafe)]
        unsafe {
            c!(function, ($($kind),*) -> $result, $($value),*)
        }
    }};
}

#[repr(C, align(8))]
struct Event([u8; 192]);

#[repr(C)]
#[derive(Clone, Copy)]
struct Any {
    kind: i32,
    serial: usize,
    sent: i32,
    display: usize,
    window: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Input {
    any: Any,
    root: usize,
    child: usize,
    time: usize,
    x: i32,
    y: i32,
    root_x: i32,
    root_y: i32,
    state: u32,
    code: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Focus {
    any: Any,
    mode: i32,
    detail: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Configure {
    any: Any,
    window: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Property {
    any: Any,
    atom: usize,
    time: usize,
    state: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Message {
    any: Any,
    name: usize,
    format: i32,
    data: [usize; 5],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Request {
    any: Any,
    from: usize,
    selection: usize,
    target: usize,
    property: usize,
    time: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Answer {
    any: Any,
    selection: usize,
    target: usize,
    property: usize,
    time: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Generic {
    kind: i32,
    serial: usize,
    sent: i32,
    display: usize,
    extension: i32,
    event: i32,
    cookie: u32,
    data: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RawMotion {
    kind: i32,
    serial: usize,
    sent: i32,
    display: usize,
    extension: i32,
    event: i32,
    time: usize,
    device: i32,
    source: i32,
    detail: i32,
    flags: i32,
    mask_length: i32,
    mask: usize,
    values: usize,
    raw_values: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct KeyState {
    kind: i32,
    serial: usize,
    sent: i32,
    display: usize,
    time: usize,
    what: i32,
    device: i32,
    changed: u32,
    group: i32,
    groups: [i32; 3],
    all: u32,
    base: u32,
    latched: u32,
    locked: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Monitor {
    name: usize,
    primary: i32,
    automatic: i32,
    output_count: i32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    millimeters: (i32, i32),
    outputs: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Resources {
    times: [usize; 2],
    crtc_count: i32,
    crtcs: usize,
    output_count: i32,
    outputs: usize,
    mode_count: i32,
    modes: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Mode {
    id: usize,
    size: [u32; 2],
    clock: usize,
    line: [u32; 2],
    whole_line: u32,
    skew: u32,
    column: [u32; 2],
    whole_column: u32,
    name: usize,
    name_length: u32,
    flags: usize,
}

#[repr(C)]
#[derive(Default)]
struct SizeHints {
    flags: usize,
    place: [i32; 4],
    min: [i32; 2],
    max: [i32; 2],
    others: [i32; 8],
    gravity: i32,
}

impl Event {
    fn new() -> Event {
        Event([0; 192])
    }

    fn of<T>(value: T) -> Event {
        let mut event = Event::new();
        assert!(std::mem::size_of::<T>() <= 192);
        unsafe {
            std::ptr::write(&raw mut event as *mut T, value);
        }
        event
    }

    fn read<T: Copy>(&self) -> T {
        assert!(std::mem::size_of::<T>() <= 192);
        unsafe { std::ptr::read(&raw const *self as *const T) }
    }
}

pub struct Desk {
    display: usize,
    screen: i32,
    root: usize,
    visual: usize,
    depth: i32,
    scale: u32,
    helper: usize,
    keyboard_events: i32,
    screen_events: i32,
    raw_motion: i32,
    cursors: Mutex<HashMap<u32, usize>>,
}

static DESK: OnceLock<Option<Desk>> = OnceLock::new();

pub fn desk() -> Option<&'static Desk> {
    DESK.get_or_init(connect).as_ref()
}

pub fn on() -> Option<&'static Desk> {
    DESK.get().and_then(|desk| desk.as_ref())
}

unsafe extern "C" fn refused(_: usize, error: *const u8) -> i32 {
    const GONE: [u8; 2] = [3, 9];
    let (code, request) = (*error.add(32), *error.add(33));
    if !GONE.contains(&code) {
        static TOLD: AtomicU32 = AtomicU32::new(0);
        if TOLD.fetch_add(1, Relaxed) < 5 {
            eprintln!("yx: the desktop refused request {request} (error {code})");
        }
    }
    0
}

unsafe extern "C" fn lost(_: usize) -> i32 {
    eprintln!("yx: the connection to the desktop was lost");
    _exit(1)
}

fn connect() -> Option<Desk> {
    let wanted = std::env::var("YX_DESK").unwrap_or_default();
    if wl::lib().is_some() || wanted == "wayland" || std::env::var_os("DISPLAY").is_none() {
        return None;
    }
    if library("libX11.so.6") == 0 {
        eprintln!("yx: libX11.so.6 was not found, so no window can open");
        return None;
    }
    x!("XInitThreads", () -> i32,);
    let display = x!("XOpenDisplay", (usize) -> usize, 0);
    if display == 0 {
        return None;
    }
    x!("XSetErrorHandler", (usize) -> usize, refused as *const () as usize);
    x!("XSetIOErrorHandler", (usize) -> usize, lost as *const () as usize);
    let screen = x!("XDefaultScreen", (usize) -> i32, display);
    let mut desk = Desk {
        display,
        screen,
        root: x!("XDefaultRootWindow", (usize) -> usize, display),
        visual: x!("XDefaultVisual", (usize, i32) -> usize, display, screen),
        depth: x!("XDefaultDepth", (usize, i32) -> i32, display, screen),
        scale: 120,
        helper: 0,
        keyboard_events: -1,
        screen_events: -1,
        raw_motion: -1,
        cursors: Mutex::default(),
    };
    desk.scale = desk.wanted_scale();
    desk.watch();
    Some(desk)
}

impl Desk {
    fn wanted_scale(&self) -> u32 {
        let text = x!(
            "XGetDefault",
            (usize, *const c_char, *const c_char) -> *const u8,
            self.display,
            c"Xft".as_ptr(),
            c"dpi".as_ptr()
        );
        let text = if text.is_null() {
            String::new()
        } else {
            unsafe { astr(text) }
        };
        let dots = text.trim().parse().unwrap_or(96.0f64);
        ((dots / 24.0).round() as u32 * 30).clamp(120, 480)
    }

    fn extension(&self, name: &CStr) -> Option<[i32; 3]> {
        let mut numbers = [0; 3];
        let [code, event, error] = &mut numbers;
        let there = x!(
            "XQueryExtension",
            (usize, *const c_char, *mut i32, *mut i32, *mut i32) -> i32,
            self.display,
            name.as_ptr(),
            code,
            event,
            error
        );
        (there != 0).then_some(numbers)
    }

    fn watch(&mut self) {
        if let Some([code, ..]) = self
            .extension(c"XInputExtension")
            .filter(|_| library("libXi.so.6") != 0)
        {
            let mut version = [2, 2];
            let [major, minor] = &mut version;
            let answer = x!(
                "XIQueryVersion",
                (usize, *mut i32, *mut i32) -> i32,
                self.display,
                major,
                minor
            );
            if answer == 0 {
                self.raw_motion = code;
            }
        }
        if let Some([_, event, _]) = self
            .extension(c"RANDR")
            .filter(|_| library("libXrandr.so.2") != 0)
        {
            let mut version = [0, 0];
            let [major, minor] = &mut version;
            x!(
                "XRRQueryVersion",
                (usize, *mut i32, *mut i32) -> i32,
                self.display,
                major,
                minor
            );
            if version >= [1, 5] {
                self.screen_events = event;
                x!("XRRSelectInput", (usize, usize, i32) -> (), self.display, self.root, 1);
            }
        }
        let mut numbers = [0, 0, 0, 1, 0];
        let [code, event, error, major, minor] = &mut numbers;
        let there = x!(
            "XkbQueryExtension",
            (usize, *mut i32, *mut i32, *mut i32, *mut i32, *mut i32) -> i32,
            self.display,
            code,
            event,
            error,
            major,
            minor
        );
        if there != 0 {
            const NEW_KEYBOARD_AND_MAP: u32 = 3;
            const STATE: u32 = 2;
            const MODIFIERS_AND_GROUPS: usize = 0xff;
            self.keyboard_events = numbers[1];
            x!(
                "XkbSelectEvents",
                (usize, u32, u32, u32) -> i32,
                self.display,
                CORE_KEYBOARD,
                NEW_KEYBOARD_AND_MAP,
                NEW_KEYBOARD_AND_MAP
            );
            x!(
                "XkbSelectEventDetails",
                (usize, u32, u32, usize, usize) -> i32,
                self.display,
                CORE_KEYBOARD,
                STATE,
                MODIFIERS_AND_GROUPS,
                MODIFIERS_AND_GROUPS
            );
            x!(
                "XkbSetDetectableAutoRepeat",
                (usize, i32, usize) -> i32,
                self.display,
                1,
                0
            );
        }
        x!(
            "XSelectInput",
            (usize, usize, usize) -> i32,
            self.display,
            self.root,
            PROPERTY_EVENTS
        );
        const INPUT_ONLY: u32 = 2;
        self.helper = x!(
            "XCreateWindow",
            (usize, usize, i32, i32, u32, u32, u32, i32, u32, usize, usize, usize) -> usize,
            self.display,
            self.root,
            -9,
            -9,
            1,
            1,
            0,
            0,
            INPUT_ONLY,
            0,
            0,
            0
        );
        x!(
            "XSelectInput",
            (usize, usize, usize) -> i32,
            self.display,
            self.helper,
            PROPERTY_EVENTS
        );
    }

    pub fn pictures(&self) -> usize {
        static PICTURES: OnceLock<usize> = OnceLock::new();
        *PICTURES.get_or_init(|| x!("XOpenDisplay", (usize) -> usize, 0))
    }

    pub fn visual_number(&self) -> i32 {
        x!("XVisualIDFromVisual", (usize) -> usize, self.visual) as i32
    }

    pub fn connection_fd(&self) -> i32 {
        x!("XConnectionNumber", (usize) -> i32, self.display)
    }

    pub fn flush(&self) {
        x!("XFlush", (usize) -> i32, self.display);
    }

    pub fn round(&self) {
        x!("XSync", (usize, i32) -> i32, self.display, 0);
        if !self.events() {
            self.rest(5);
            self.events();
        }
    }

    fn rest(&self, milliseconds: i32) {
        let mut wait = [self.connection_fd() as u64 | 1 << 32];
        unsafe {
            poll(wait.as_mut_ptr() as usize, 1, milliseconds);
        }
    }

    pub fn events(&self) -> bool {
        let mut any = false;
        let mut event = Event::new();
        while x!("XPending", (usize) -> i32, self.display) > 0 {
            x!("XNextEvent", (usize, *mut Event) -> i32, self.display, &mut event);
            with(|ui| ui.handle(self, &mut event));
            any = true;
        }
        any
    }

    fn atom(&self, name: &str) -> usize {
        let name = CString::new(name).unwrap();
        x!(
            "XInternAtom",
            (usize, *const c_char, i32) -> usize,
            self.display,
            name.as_ptr(),
            0
        )
    }

    fn write<T>(&self, window: usize, property: usize, kind: usize, values: &[T]) {
        let bits = match std::mem::size_of::<T>() {
            1 => 8,
            _ => 32,
        };
        x!(
            "XChangeProperty",
            (usize, usize, usize, usize, i32, i32, *const T, i32) -> i32,
            self.display,
            window,
            property,
            kind,
            bits,
            0,
            values.as_ptr(),
            values.len() as i32
        );
    }

    fn set<T>(&self, window: usize, name: &str, kind: &str, values: &[T]) {
        self.write(window, self.atom(name), self.atom(kind), values);
    }

    fn read(&self, window: usize, property: usize, delete: bool) -> Option<(usize, Vec<u8>)> {
        const EVERYTHING: isize = 0x1fff_ffff;
        let (mut kind, mut bits, mut count, mut rest, mut data) = (0, 0, 0usize, 0usize, 0usize);
        let answer = x!(
            "XGetWindowProperty",
            (
                usize,
                usize,
                usize,
                isize,
                isize,
                i32,
                usize,
                *mut usize,
                *mut i32,
                *mut usize,
                *mut usize,
                *mut usize
            ) -> i32,
            self.display,
            window,
            property,
            0,
            EVERYTHING,
            delete as i32,
            0,
            &mut kind,
            &mut bits,
            &mut count,
            &mut rest,
            &mut data
        );
        if answer != 0 || data == 0 {
            return None;
        }
        let size = match bits {
            32 => 8,
            bits => bits as usize / 8,
        };
        let bytes = unsafe { std::slice::from_raw_parts(data as *const u8, count * size) }.to_vec();
        x!("XFree", (usize) -> i32, data);
        (kind != 0).then_some((kind, bytes))
    }

    fn list(&self, window: usize, name: &str) -> Vec<usize> {
        let (_, bytes) = self
            .read(window, self.atom(name), false)
            .unwrap_or_default();
        let whole = bytes.chunks_exact(8);
        whole
            .map(|part| usize::from_ne_bytes(part.try_into().unwrap()))
            .collect()
    }

    fn send(&self, to: usize, events: usize, event: &Event) {
        x!(
            "XSendEvent",
            (usize, usize, i32, usize, *const Event) -> i32,
            self.display,
            to,
            0,
            events,
            event
        );
    }

    fn ask(&self, window: usize, name: &str, data: [usize; 5]) {
        let message = Message {
            any: Any {
                kind: MESSAGE,
                serial: 0,
                sent: 1,
                display: self.display,
                window,
            },
            name: self.atom(name),
            format: 32,
            data,
        };
        self.send(self.root, TO_THE_MANAGER, &Event::of(message));
        self.flush();
    }

    fn is_managed(&self) -> bool {
        !self.list(self.root, "_NET_SUPPORTING_WM_CHECK").is_empty()
    }

    fn pixels(&self, points: i32) -> i32 {
        (points as f64 * self.scale as f64 / 120.0).round() as i32
    }

    fn points(&self, pixels: i32) -> f64 {
        pixels as f64 * 120.0 / self.scale as f64
    }

    fn create(&self, parent: usize, at: (i32, i32), size: (u32, u32), events: usize) -> usize {
        const BLACK_AND_KEPT_ON_RESIZE: usize = 2 | 8 | 16 | 2048;
        const INPUT_AND_OUTPUT: u32 = 1;
        let mut attributes = [0usize; 14];
        attributes[4] = 1;
        attributes[9] = events;
        x!(
            "XCreateWindow",
            (
                usize,
                usize,
                i32,
                i32,
                u32,
                u32,
                u32,
                i32,
                u32,
                usize,
                usize,
                *const usize
            ) -> usize,
            self.display,
            parent,
            at.0,
            at.1,
            size.0.max(1),
            size.1.max(1),
            0,
            self.depth,
            INPUT_AND_OUTPUT,
            self.visual,
            BLACK_AND_KEPT_ON_RESIZE,
            attributes.as_ptr()
        )
    }

    pub fn child(&self, parent: usize) -> usize {
        let child = self.create(parent, (0, 0), (1, 1), 0);
        x!("XMapWindow", (usize, usize) -> i32, self.display, child);
        self.let_other_connections_see_it();
        child
    }

    fn let_other_connections_see_it(&self) {
        x!("XSync", (usize, i32) -> i32, self.display, 0);
    }

    pub fn place(&self, window: usize, at: (i32, i32), size: (u32, u32)) {
        x!(
            "XMoveResizeWindow",
            (usize, usize, i32, i32, u32, u32) -> i32,
            self.display,
            window,
            self.pixels(at.0),
            self.pixels(at.1),
            size.0,
            size.1
        );
        self.flush();
    }

    pub fn hide(&self, window: usize) {
        x!("XUnmapWindow", (usize, usize) -> i32, self.display, window);
        self.flush();
    }

    pub fn destroy(&self, window: usize) {
        x!("XDestroyWindow", (usize, usize) -> i32, self.display, window);
        self.flush();
    }

    pub fn title(&self, window: usize, text: &str) {
        for name in ["_NET_WM_NAME", "WM_NAME"] {
            self.set(window, name, "UTF8_STRING", text.as_bytes());
        }
    }

    pub fn limits(&self, window: usize, min: (i32, i32), max: (i32, i32)) {
        const PLACE: usize = 1 | 4;
        const MIN: usize = 16;
        const MAX: usize = 32;
        let sizes = |size: (i32, i32)| [size.0, size.1].map(|side| self.pixels(side));
        let limited = max.0 > 0 && max.1 > 0;
        let hints = SizeHints {
            flags: PLACE | MIN | if limited { MAX } else { 0 },
            min: sizes(min),
            max: sizes(max),
            ..Default::default()
        };
        x!(
            "XSetWMNormalHints",
            (usize, usize, *const SizeHints) -> (),
            self.display,
            window,
            &hints
        );
    }

    fn state(&self, window: usize, on: bool, names: &[&str]) {
        let mut data = [on as usize, 0, 0, 1, 0];
        for (place, name) in data[1..].iter_mut().zip(names) {
            *place = self.atom(name);
        }
        self.ask(window, "_NET_WM_STATE", data);
    }

    pub fn fullscreen(&self, window: usize, on: bool) {
        if self.is_managed() {
            return self.state(window, on, &[FULLSCREEN]);
        }
        let full = [self.atom(FULLSCREEN)];
        self.set(window, "_NET_WM_STATE", "ATOM", &full[..on as usize]);
        if on {
            let side = |name: bool| match name {
                true => x!("XDisplayWidth", (usize, i32) -> i32, self.display, self.screen),
                false => x!("XDisplayHeight", (usize, i32) -> i32, self.display, self.screen),
            };
            self.place(window, (0, 0), (side(true) as u32, side(false) as u32));
        }
    }

    pub fn maximise(&self, window: usize, on: bool) {
        self.state(window, on, &MAXIMISED);
    }

    pub fn border(&self, window: usize, on: bool) {
        const DECORATIONS: usize = 2;
        self.set(
            window,
            "_MOTIF_WM_HINTS",
            "_MOTIF_WM_HINTS",
            &[DECORATIONS, 0, on as usize, 0, 0],
        );
    }

    pub fn minimise(&self, window: usize) {
        x!(
            "XIconifyWindow",
            (usize, usize, i32) -> i32,
            self.display,
            window,
            self.screen
        );
    }

    pub fn resize(&self, window: usize, size: (u32, u32)) {
        x!(
            "XResizeWindow",
            (usize, usize, u32, u32) -> i32,
            self.display,
            window,
            size.0,
            size.1
        );
        self.flush();
    }

    pub fn raise(&self, window: usize, time: u32) {
        self.ask(window, "_NET_ACTIVE_WINDOW", [1, time as usize, 0, 0, 0]);
        x!("XRaiseWindow", (usize, usize) -> i32, self.display, window);
        self.flush();
    }

    pub fn start_move(&self, window: usize) {
        const MOVE: usize = 8;
        let (mut root, mut child, mut at, mut inside, mut buttons) =
            (0usize, 0usize, [0; 2], [0; 2], 0u32);
        let [x, y] = &mut at;
        let [inside_x, inside_y] = &mut inside;
        x!(
            "XQueryPointer",
            (
                usize,
                usize,
                *mut usize,
                *mut usize,
                *mut i32,
                *mut i32,
                *mut i32,
                *mut i32,
                *mut u32
            ) -> i32,
            self.display,
            self.root,
            &mut root,
            &mut child,
            x,
            y,
            inside_x,
            inside_y,
            &mut buttons
        );
        x!("XUngrabPointer", (usize, usize) -> i32, self.display, 0);
        let data = [at[0] as usize, at[1] as usize, MOVE, 1, 1];
        self.ask(window, "_NET_WM_MOVERESIZE", data);
        self.flush();
    }

    pub fn icon(&self, window: usize) {
        let mut data = vec![];
        for size in [16, 32, 48, 128] {
            data.extend([size as usize, size as usize]);
            let logo = crate::launcher::logo(size);
            data.extend(logo.iter().map(|pixel| *pixel as usize));
        }
        self.set(window, "_NET_WM_ICON", "CARDINAL", &data);
    }

    pub fn taken(&self, window: usize) {
        x!(
            "XSetWindowBackgroundPixmap",
            (usize, usize, usize) -> i32,
            self.display,
            window,
            0
        );
    }

    fn leave_alone(&self, window: usize, on: bool) {
        self.set(
            window,
            "_NET_WM_BYPASS_COMPOSITOR",
            "CARDINAL",
            &[on as usize],
        );
    }

    pub fn stay_awake(&self) {
        static LAST: AtomicU32 = AtomicU32::new(0);
        let time = now() as u32;
        if time - LAST.load(Relaxed) > 30 {
            LAST.store(time, Relaxed);
            let display = self.pictures();
            x!("XResetScreenSaver", (usize) -> i32, display);
            x!("XFlush", (usize) -> i32, display);
        }
    }

    pub fn is_on_the_screen(&self, window: usize) -> bool {
        const MAP_STATE: usize = 23;
        const VIEWABLE: i32 = 2;
        const EVERY_DESKTOP: usize = 0xffff_ffff;
        let mut attributes = [0i32; 34];
        let there = x!(
            "XGetWindowAttributes",
            (usize, usize, *mut i32) -> i32,
            self.pictures(),
            window,
            attributes.as_mut_ptr()
        );
        if there != 0 && attributes[MAP_STATE] != VIEWABLE {
            return false;
        }
        let ours = self.list(window, "_NET_WM_DESKTOP");
        let shown = self.list(self.root, "_NET_CURRENT_DESKTOP");
        match (ours.first(), shown.first()) {
            (Some(ours), Some(shown)) => ours & EVERY_DESKTOP == EVERY_DESKTOP || ours == shown,
            _ => true,
        }
    }

    pub fn new_picture(&self, w: i32, h: i32) -> usize {
        x!(
            "XCreatePixmap",
            (usize, usize, u32, u32, u32) -> usize,
            self.display,
            self.root,
            w as u32,
            h as u32,
            self.depth as u32
        )
    }

    pub fn free_picture(&self, picture: usize) {
        x!("XFreePixmap", (usize, usize) -> i32, self.display, picture);
    }

    pub fn fill(&self, picture: usize, pixels: &[u32], w: i32, h: i32) {
        const BY_PIXEL: i32 = 2;
        let deep: Vec<u32>;
        let mut data = pixels.as_ptr();
        if self.depth == 30 {
            let wide = |pixel: u32, at: u32| {
                let part = pixel >> at & 0xff;
                part << 2 | part >> 6
            };
            deep = pixels
                .iter()
                .map(|p| wide(*p, 16) << 20 | wide(*p, 8) << 10 | wide(*p, 0))
                .collect();
            data = deep.as_ptr();
        }
        let image = x!(
            "XCreateImage",
            (usize, usize, u32, i32, i32, *const u32, u32, u32, i32, i32) -> usize,
            self.display,
            self.visual,
            self.depth as u32,
            BY_PIXEL,
            0,
            data,
            w as u32,
            h as u32,
            32,
            w * 4
        );
        if image == 0 {
            return;
        }
        let pen = x!("XDefaultGC", (usize, i32) -> usize, self.display, self.screen);
        x!(
            "XPutImage",
            (usize, usize, usize, usize, i32, i32, i32, i32, u32, u32) -> i32,
            self.display,
            picture,
            pen,
            image,
            0,
            0,
            0,
            0,
            w as u32,
            h as u32
        );
        x!("XFree", (usize) -> i32, image);
    }

    pub fn show(&self, window: usize, picture: usize) {
        x!(
            "XSetWindowBackgroundPixmap",
            (usize, usize, usize) -> i32,
            self.display,
            window,
            picture
        );
        x!("XClearWindow", (usize, usize) -> i32, self.display, window);
    }

    pub fn cut_out(&self, window: usize, pixels: &[u32], w: i32, h: i32) {
        if library("libXext.so.6") == 0 || w <= 0 {
            return;
        }
        let line = (w as usize).div_ceil(8);
        let mut bits = vec![0u8; line * h as usize];
        let mut holes = false;
        for (row, marks) in pixels.chunks(w as usize).zip(bits.chunks_mut(line)) {
            for (place, pixel) in row.iter().enumerate() {
                if pixel >> 24 > 127 {
                    marks[place / 8] |= 1 << (place % 8);
                } else {
                    holes = true;
                }
            }
        }
        let mask = if holes {
            x!(
                "XCreateBitmapFromData",
                (usize, usize, *const u8, u32, u32) -> usize,
                self.display,
                window,
                bits.as_ptr(),
                w as u32,
                h as u32
            )
        } else {
            0
        };
        x!(
            "XShapeCombineMask",
            (usize, usize, i32, i32, i32, usize, i32) -> (),
            self.display,
            window,
            0,
            0,
            0,
            mask,
            0
        );
        if mask != 0 {
            self.free_picture(mask);
        }
    }

    fn listen_to_raw_motion(&self, on: bool) {
        #[repr(C)]
        struct Wanted {
            device: i32,
            length: i32,
            mask: *const u8,
        }
        let mut mask = [0u8; 4];
        if on {
            mask[RAW_MOTION as usize / 8] |= 1 << (RAW_MOTION % 8);
        }
        let wanted = Wanted {
            device: ALL_POINTERS,
            length: mask.len() as i32,
            mask: mask.as_ptr(),
        };
        x!(
            "XISelectEvents",
            (usize, usize, *const Wanted, i32) -> i32,
            self.display,
            self.root,
            &wanted,
            1
        );
    }

    pub fn hold_mouse(&self, window: usize) -> bool {
        const ASYNC: i32 = 1;
        const ONLY_TO_THIS_WINDOW: i32 = 0;
        if self.raw_motion < 0 {
            static TOLD: Once = Once::new();
            TOLD.call_once(|| eprintln!("yx: without libXi the mouse cannot turn the camera"));
            return false;
        }
        let answer = x!(
            "XGrabPointer",
            (usize, usize, i32, u32, i32, i32, usize, usize, usize) -> i32,
            self.display,
            window,
            ONLY_TO_THIS_WINDOW,
            MOUSE_EVENTS,
            ASYNC,
            ASYNC,
            window,
            self.cursor(&Cursor::Hidden),
            0
        );
        if answer == 0 {
            self.listen_to_raw_motion(true);
        }
        answer == 0
    }

    pub fn free_mouse(&self, window: usize, at: (f64, f64)) {
        self.listen_to_raw_motion(false);
        self.warp(window, at);
        x!("XUngrabPointer", (usize, usize) -> i32, self.display, 0);
        self.flush();
    }

    pub fn warp(&self, window: usize, at: (f64, f64)) {
        let [x, y] = [at.0, at.1].map(|side| (side * self.scale as f64 / 120.0).round() as i32);
        x!(
            "XWarpPointer",
            (usize, usize, usize, i32, i32, u32, u32, i32, i32) -> i32,
            self.display,
            0,
            window,
            0,
            0,
            0,
            0,
            x,
            y
        );
    }

    fn cursor(&self, want: &Cursor) -> usize {
        const INVISIBLE: u32 = 0;
        let number = match want {
            Cursor::Hidden => INVISIBLE,
            Cursor::Arrow => 1,
            Cursor::Shape(number) => (*number).clamp(1, SHAPES.len() as u32),
            Cursor::Image(image) => return self.picture_cursor(image),
        };
        let mut cursors = self.cursors.lock().unwrap();
        *cursors.entry(number).or_insert_with(|| {
            if number == INVISIBLE {
                return self.no_cursor();
            }
            let (name, glyph) = SHAPES[number as usize - 1];
            let themed = if library("libXcursor.so.1") != 0 {
                x!(
                    "XcursorLibraryLoadCursor",
                    (usize, *const c_char) -> usize,
                    self.display,
                    name.as_ptr()
                )
            } else {
                0
            };
            if themed != 0 {
                themed
            } else {
                x!("XCreateFontCursor", (usize, u32) -> usize, self.display, glyph)
            }
        })
    }

    fn no_cursor(&self) -> usize {
        let (nothing, black) = ([0u8; 8], [0u64; 2]);
        let empty = x!(
            "XCreateBitmapFromData",
            (usize, usize, *const u8, u32, u32) -> usize,
            self.display,
            self.root,
            nothing.as_ptr(),
            1,
            1
        );
        let cursor = x!(
            "XCreatePixmapCursor",
            (usize, usize, usize, *const u64, *const u64, u32, u32) -> usize,
            self.display,
            empty,
            empty,
            black.as_ptr(),
            black.as_ptr(),
            0,
            0
        );
        self.free_picture(empty);
        cursor
    }

    fn picture_cursor(&self, image: &(Vec<u32>, (i32, i32), (i32, i32), (i32, i32))) -> usize {
        #[repr(C)]
        #[derive(Clone, Copy)]
        struct Picture {
            version: u32,
            size: u32,
            w: u32,
            h: u32,
            hot_x: u32,
            hot_y: u32,
            delay: u32,
            pixels: usize,
        }
        let (pixels, (from_w, from_h), size, hot) = image;
        if library("libXcursor.so.1") == 0 {
            return self.cursor(&Cursor::Arrow);
        }
        let (w, h) = (self.pixels(size.0).max(1), self.pixels(size.1).max(1));
        let picture = x!("XcursorImageCreate", (i32, i32) -> usize, w, h);
        if picture == 0 {
            return self.cursor(&Cursor::Arrow);
        }
        unsafe {
            let head = &mut *(picture as *mut Picture);
            head.hot_x = self.pixels(hot.0).clamp(0, w - 1) as u32;
            head.hot_y = self.pixels(hot.1).clamp(0, h - 1) as u32;
            let out = std::slice::from_raw_parts_mut(head.pixels as *mut u32, (w * h) as usize);
            let span = |at: i32, to: i32, from: i32| {
                let start = at * from / to;
                start..((at + 1) * from / to).clamp(start + 1, from.max(start + 1))
            };
            for y in 0..h {
                for x in 0..w {
                    let mut sums = [0u32; 4];
                    let mut count = 0;
                    for from_y in span(y, h, *from_h) {
                        for from_x in span(x, w, *from_w) {
                            let place = (from_y * from_w + from_x) as usize;
                            let pixel = pixels.get(place).copied().unwrap_or(0);
                            for (sum, part) in sums.iter_mut().zip(pixel.to_ne_bytes()) {
                                *sum += part as u32;
                            }
                            count += 1;
                        }
                    }
                    out[(y * w + x) as usize] =
                        u32::from_ne_bytes(sums.map(|sum| (sum / count) as u8));
                }
            }
        }
        let cursor = x!(
            "XcursorImageLoadCursor",
            (usize, usize) -> usize,
            self.display,
            picture
        );
        x!("XcursorImageDestroy", (usize) -> (), picture);
        cursor
    }

    pub fn show_cursor(&self, window: usize, want: &Cursor) {
        let cursor = self.cursor(want);
        x!(
            "XDefineCursor",
            (usize, usize, usize) -> i32,
            self.display,
            window,
            cursor
        );
        if matches!(want, Cursor::Image(_)) {
            x!("XFreeCursor", (usize, usize) -> i32, self.display, cursor);
        }
        self.flush();
    }

    pub fn load_keys(&self, keys: &mut Keys) {
        let connect = symbol(library("libX11-xcb.so.1"), "XGetXCBConnection");
        let connection = match connect {
            0 => 0,
            connect => unsafe { c!(connect, (usize) -> usize, self.display) },
        };
        let (_, names) = self
            .read(self.root, self.atom("_XKB_RULES_NAMES"), false)
            .unwrap_or_default();
        let names: Vec<_> = names
            .split(|byte| *byte == 0)
            .map(|name| CString::new(name).unwrap())
            .collect();
        keys.load_for_x11(connection, &names);

        let (mut delay, mut pause) = (0u32, 0u32);
        let known = x!(
            "XkbGetAutoRepeatRate",
            (usize, u32, *mut u32, *mut u32) -> i32,
            self.display,
            CORE_KEYBOARD,
            &mut delay,
            &mut pause
        );
        if known != 0 && delay > 0 && pause > 0 {
            keys.rate = ((1000 / pause).max(1) as i32, delay as i32);
        }
    }

    fn pressed(&self) -> Vec<u32> {
        let mut keys = [0u8; 32];
        x!("XQueryKeymap", (usize, *mut u8) -> i32, self.display, keys.as_mut_ptr());
        (8..256u32)
            .filter(|code| keys[*code as usize / 8] >> (code % 8) & 1 != 0)
            .map(|code| code - 8)
            .collect()
    }

    fn modifiers(&self) -> [u32; 4] {
        let mut state = [0u8; 20];
        x!(
            "XkbGetState",
            (usize, u32, *mut u8) -> i32,
            self.display,
            CORE_KEYBOARD,
            state.as_mut_ptr()
        );
        [state[7], state[8], state[9], state[0]].map(|part| part as u32)
    }

    fn position(&self, window: usize) -> (i32, i32) {
        let (mut x, mut y, mut child) = (0, 0, 0usize);
        x!(
            "XTranslateCoordinates",
            (usize, usize, usize, i32, i32, *mut i32, *mut i32, *mut usize) -> i32,
            self.display,
            window,
            self.root,
            0,
            0,
            &mut x,
            &mut y,
            &mut child
        );
        (x, y)
    }

    fn rate(&self, resources: usize, output: usize) -> Option<i32> {
        const CRTC: usize = 8;
        const MODE: usize = 24;
        let output = x!(
            "XRRGetOutputInfo",
            (usize, usize, usize) -> usize,
            self.display,
            resources,
            output
        );
        if output == 0 {
            return None;
        }
        let crtc: usize = unsafe { read_at(output + CRTC) };
        x!("XRRFreeOutputInfo", (usize) -> (), output);
        let crtc = x!(
            "XRRGetCrtcInfo",
            (usize, usize, usize) -> usize,
            self.display,
            resources,
            crtc
        );
        if crtc == 0 {
            return None;
        }
        let mode: usize = unsafe { read_at(crtc + MODE) };
        x!("XRRFreeCrtcInfo", (usize) -> (), crtc);
        let resources: Resources = unsafe { read_at(resources) };
        (0..resources.mode_count as usize)
            .map(|number| unsafe {
                read_at::<Mode>(resources.modes + number * std::mem::size_of::<Mode>())
            })
            .find(|found| found.id == mode && found.whole_line > 0 && found.whole_column > 0)
            .map(|mode| {
                let dots = mode.whole_line as f64 * mode.whole_column as f64;
                (mode.clock as f64 * 1000.0 / dots).round() as i32
            })
    }

    pub fn outputs(&self) -> Vec<Output> {
        let mut outputs = vec![];
        if self.screen_events >= 0 {
            let mut count = 0;
            let monitors = x!(
                "XRRGetMonitors",
                (usize, usize, i32, *mut i32) -> usize,
                self.display,
                self.root,
                1,
                &mut count
            );
            let resources = x!(
                "XRRGetScreenResourcesCurrent",
                (usize, usize) -> usize,
                self.display,
                self.root
            );
            for number in 0..count.max(0) as usize {
                let monitor: Monitor =
                    unsafe { read_at(monitors + number * std::mem::size_of::<Monitor>()) };
                let rate = if monitor.output_count > 0 && resources != 0 {
                    self.rate(resources, unsafe { read_at(monitor.outputs) })
                } else {
                    None
                };
                let name = x!(
                    "XGetAtomName",
                    (usize, usize) -> *const u8,
                    self.display,
                    monitor.name
                );
                let title = if name.is_null() {
                    String::new()
                } else {
                    unsafe { astr(name) }
                };
                x!("XFree", (usize) -> i32, name as usize);
                let output = Output {
                    pixel_width: monitor.w,
                    pixel_height: monitor.h,
                    millimeters: monitor.millimeters,
                    mhz: rate.unwrap_or(60000),
                    title,
                    ..self.output(monitor.x, monitor.y, monitor.w, monitor.h)
                };
                if monitor.primary != 0 {
                    outputs.insert(0, output);
                } else {
                    outputs.push(output);
                }
            }
            if resources != 0 {
                x!("XRRFreeScreenResources", (usize) -> (), resources);
            }
            if monitors != 0 {
                x!("XRRFreeMonitors", (usize) -> (), monitors);
            }
        }
        if outputs.is_empty() {
            let w = x!("XDisplayWidth", (usize, i32) -> i32, self.display, self.screen);
            let h = x!("XDisplayHeight", (usize, i32) -> i32, self.display, self.screen);
            outputs.push(self.output(0, 0, w, h));
        }
        for (number, output) in outputs.iter_mut().enumerate() {
            (output.name, output.proxy) = (number as u32 + 1, number + 1);
        }
        outputs
    }

    fn output(&self, x: i32, y: i32, w: i32, h: i32) -> Output {
        let points = |side| self.points(side).round() as i32;
        Output {
            x: points(x),
            y: points(y),
            w: points(w),
            h: points(h),
            pixel_width: w,
            pixel_height: h,
            mhz: 60000,
            scale: 1,
            ..Default::default()
        }
    }

    fn wait_for(&self, kind: i32, end: f64) -> Option<Event> {
        let mut event = Event::new();
        loop {
            let found = x!(
                "XCheckTypedWindowEvent",
                (usize, usize, i32, *mut Event) -> i32,
                self.display,
                self.helper,
                kind,
                &mut event
            );
            if found != 0 {
                return Some(event);
            }
            let left = end - now();
            if left <= 0.0 {
                return None;
            }
            self.rest((left * 1000.0) as i32 + 1);
        }
    }

    pub fn paste(&self, time: u32) -> Option<String> {
        let property = self.atom(PASTED);
        for name in ["UTF8_STRING", "STRING"] {
            x!(
                "XConvertSelection",
                (usize, usize, usize, usize, usize, usize) -> i32,
                self.display,
                self.atom("CLIPBOARD"),
                self.atom(name),
                property,
                self.helper,
                time as usize
            );
            let answer: Answer = self.wait_for(SELECTION_ANSWER, now() + 1.0)?.read();
            if answer.property == 0 {
                continue;
            }
            let (kind, mut bytes) = self.read(self.helper, property, true)?;
            if kind == self.atom("INCR") {
                bytes = self.paste_in_parts(property)?;
            }
            return Some(if name == "STRING" {
                bytes.iter().map(|byte| *byte as char).collect()
            } else {
                String::from_utf8_lossy(&bytes).into_owned()
            });
        }
        None
    }

    fn paste_in_parts(&self, property: usize) -> Option<Vec<u8>> {
        const WRITTEN: i32 = 0;
        let mut bytes = vec![];
        loop {
            let change: Property = self.wait_for(PROPERTY, now() + 1.0)?.read();
            if change.atom != property || change.state != WRITTEN {
                continue;
            }
            match self.read(self.helper, property, true) {
                Some((_, part)) if part.is_empty() => return Some(bytes),
                Some((_, part)) => bytes.extend(part),
                None => {}
            }
        }
    }

    pub fn offer(&self, time: u32) -> usize {
        x!(
            "XSetSelectionOwner",
            (usize, usize, usize, usize) -> i32,
            self.display,
            self.atom("CLIPBOARD"),
            self.helper,
            time as usize
        );
        self.flush();
        self.helper
    }

    pub fn has_text(&self) -> bool {
        x!(
            "XGetSelectionOwner",
            (usize, usize) -> usize,
            self.display,
            self.atom("CLIPBOARD")
        ) != 0
    }

    fn give(&self, request: Request, text: &str) {
        let property = match request.property {
            0 => request.target,
            property => property,
        };
        let kinds = TEXT.map(|kind| self.atom(kind));
        let targets = self.atom("TARGETS");
        let given = if request.target == targets {
            let mut list = vec![targets];
            list.extend(kinds);
            self.write(request.from, property, self.atom("ATOM"), &list);
            true
        } else if request.target == self.atom("STRING") {
            let bytes: Vec<u8> = text
                .chars()
                .map(|letter| u8::try_from(letter as u32).unwrap_or(b'?'))
                .collect();
            self.write(request.from, property, request.target, &bytes);
            true
        } else if kinds.contains(&request.target) {
            let kind = if request.target == self.atom("TEXT") {
                self.atom("UTF8_STRING")
            } else {
                request.target
            };
            self.write(request.from, property, kind, text.as_bytes());
            true
        } else {
            false
        };
        let answer = Answer {
            any: Any {
                kind: SELECTION_ANSWER,
                window: request.from,
                ..request.any
            },
            selection: request.selection,
            target: request.target,
            property: if given { property } else { 0 },
            time: request.time,
        };
        self.send(request.from, 0, &Event::of(answer));
    }

    fn introduce(&self, window: usize, parent: usize) {
        #[repr(C)]
        struct Names {
            name: *const c_char,
            class: *const c_char,
        }
        let names = Names {
            name: c"yx".as_ptr(),
            class: c"yx".as_ptr(),
        };
        x!(
            "XSetClassHint",
            (usize, usize, *const Names) -> i32,
            self.display,
            window,
            &names
        );
        let mut protocols = ["WM_DELETE_WINDOW", "_NET_WM_PING"].map(|name| self.atom(name));
        x!(
            "XSetWMProtocols",
            (usize, usize, *mut usize, i32) -> i32,
            self.display,
            window,
            protocols.as_mut_ptr(),
            protocols.len() as i32
        );
        const TAKES_KEYS_AND_OPENS_NORMALLY: usize = 1 | 2;
        let hints = [TAKES_KEYS_AND_OPENS_NORMALLY, 1 | 1 << 32, 0, 0, 0, 0, 0];
        x!(
            "XSetWMHints",
            (usize, usize, *const usize) -> i32,
            self.display,
            window,
            hints.as_ptr()
        );
        let machine = crate::sys::host_name();
        self.set(window, "WM_CLIENT_MACHINE", "STRING", machine.as_bytes());
        self.set(
            window,
            "_NET_WM_PID",
            "CARDINAL",
            &[std::process::id() as usize],
        );
        let normal = [self.atom("_NET_WM_WINDOW_TYPE_NORMAL")];
        self.set(window, "_NET_WM_WINDOW_TYPE", "ATOM", &normal);
        if parent != 0 {
            x!(
                "XSetTransientForHint",
                (usize, usize, usize) -> i32,
                self.display,
                window,
                parent
            );
        }
    }
}

impl Ui {
    pub fn open_on_x11(&mut self, desk: &Desk, wish: &Wish) {
        let parent = self
            .wins
            .iter()
            .find(|w| w.key == wish.parent)
            .map_or(0, |w| w.area.surface);
        let output = self.outputs.first().cloned().unwrap_or_default();
        let size = (pixels(wish.w, desk.scale), pixels(wish.h, desk.scale));
        let x = output.x + ((output.w - wish.w) / 2).max(0);
        let y = output.y + ((output.h - wish.h) / 2).max(0);
        let at = (desk.pixels(x), desk.pixels(y));
        let window = desk.create(desk.root, at, size, WINDOW_EVENTS);
        desk.introduce(window, parent);

        let area = Area::new(window, output.mhz as u32);
        let mut w = Win::new(wish, area, &output, desk.scale);
        w.exact = Some(size);
        w.title(wish.title);
        w.limits(wish.min, wish.max);
        if wish.borderless {
            w.border(false);
        }
        if wish.full {
            let full = [desk.atom(FULLSCREEN)];
            desk.set(window, "_NET_WM_STATE", "ATOM", &full);
        }
        self.wins.push(w);
        x!("XMapRaised", (usize, usize) -> i32, desk.display, window);
        if !desk.is_managed() {
            desk.fullscreen(window, wish.full);
        }
        desk.flush();
    }

    fn handle(&mut self, desk: &Desk, event: &mut Event) {
        let any: Any = event.read();
        if any.kind == desk.keyboard_events {
            return self.keyboard_changed(desk, event.read());
        }
        if any.kind == desk.screen_events {
            x!("XRRUpdateConfiguration", (*mut Event) -> i32, event);
            self.outputs = desk.outputs();
            self.out.push(Raw::Screens);
            for key in self.wins.iter().map(|w| w.key).collect::<Vec<_>>() {
                self.settle(key);
            }
            return;
        }
        let target = self.input_target(any.window);
        let key = target.map_or(0, |(key, _)| key);
        let offset = target.map_or((0.0, 0.0), |(_, offset)| offset);
        match any.kind {
            KEY_PRESS | KEY_RELEASE => {
                let input: Input = event.read();
                let (code, down) = (input.code.wrapping_sub(8), any.kind == KEY_PRESS);
                self.serial = input.time as u32;
                if !down || !self.keys.holds(code) {
                    self.key(code, down, stamp(input.time as u64));
                }
            }
            BUTTON_PRESS | BUTTON_RELEASE => self.pressed(event.read()),
            MOTION | ENTER | LEAVE => self.moved_on_x11(desk, key, offset, event.read()),
            FOCUS_IN | FOCUS_OUT if key != 0 => self.focused(desk, key, event.read()),
            VISIBILITY => {
                const COVERED: i32 = 2;
                let state = event.read::<Focus>().mode;
                self.seen(key, state != COVERED);
            }
            MAP | UNMAP if key != 0 => {
                let there = any.kind == MAP;
                self.seen(key, there);
                if let Some(w) = self.win(key) {
                    w.next.2[3] = !there;
                }
                self.configure(key);
                self.settle(key);
                if there && !desk.is_managed() {
                    x!(
                        "XSetInputFocus",
                        (usize, usize, i32, usize) -> i32,
                        desk.display,
                        any.window,
                        2,
                        0
                    );
                }
            }
            CONFIGURE if key != 0 => self.placed(desk, key, event.read()),
            PROPERTY => {
                let change: Property = event.read();
                if key != 0 && change.atom == desk.atom("_NET_WM_STATE") {
                    self.state_changed(desk, key, any.window);
                }
            }
            SELECTION_LOST if any.window == desk.helper => {
                self.clip.mine = 0;
                self.clip.count += 1;
                self.out.push(Raw::Clipboard);
            }
            SELECTION_REQUEST => desk.give(event.read(), &self.clip.text),
            MESSAGE => {
                let message: Message = event.read();
                if message.name != desk.atom("WM_PROTOCOLS") {
                    return;
                }
                if message.data[0] == desk.atom("WM_DELETE_WINDOW") {
                    self.out.push(Raw::Close { win: key });
                } else if message.data[0] == desk.atom("_NET_WM_PING") {
                    let window = desk.root;
                    let any = Any { window, ..any };
                    let alive = Event::of(Message { any, ..message });
                    desk.send(desk.root, TO_THE_MANAGER, &alive);
                }
            }
            GENERIC => self.raw_motion(desk, event),
            _ => {}
        }
    }

    fn keyboard_changed(&mut self, desk: &Desk, state: KeyState) {
        const STATE: i32 = 2;
        if state.what == STATE {
            self.modifiers(state.base, state.latched, state.locked, state.group as u32);
        } else {
            desk.load_keys(&mut self.keys);
        }
    }

    fn pressed(&mut self, input: Input) {
        let (time, down) = (stamp(input.time as u64), input.any.kind == BUTTON_PRESS);
        self.serial = input.time as u32;
        match input.code {
            wheel @ 4..=7 => {
                if down {
                    let step = if wheel % 2 == 0 { -120 } else { 120 };
                    if wheel < 6 {
                        self.wheel(step, 0);
                    } else {
                        self.wheel(0, step);
                    }
                    self.scroll(time);
                }
            }
            1 => self.button(0x110, down, time),
            2 => self.button(0x112, down, time),
            3 => self.button(0x111, down, time),
            other => self.button(0x113 + other.saturating_sub(8), down, time),
        }
    }

    fn moved_on_x11(&mut self, desk: &Desk, key: usize, offset: (f64, f64), input: Input) {
        let (x, y) = (
            desk.points(input.x) + offset.0,
            desk.points(input.y) + offset.1,
        );
        let crossing = input.any.kind != MOTION;
        if key == 0 || crossing && (input.state == GRABBED || input.code == FROM_A_CHILD) {
            return;
        }
        if input.any.kind == LEAVE {
            if self.mouse.over == key && self.mouse.lock == 0 {
                self.leave(now());
            }
            return;
        }
        if self.mouse.over != key {
            return self.enter_at(
                key,
                input.any.window,
                desk.points(input.x),
                desk.points(input.y),
                offset,
                now(),
            );
        }
        self.mouse.surface = input.any.window;
        self.mouse.offset = offset;
        self.update_lock();
        self.motion(x, y, stamp(input.time as u64));
    }

    fn raw_motion(&mut self, desk: &Desk, event: &mut Event) {
        let head: Generic = event.read();
        if head.extension != desk.raw_motion {
            return;
        }
        let there = x!(
            "XGetEventData",
            (usize, *mut Event) -> i32,
            desk.display,
            event
        );
        if there == 0 {
            return;
        }
        let head: Generic = event.read();
        if head.event == RAW_MOTION && self.mouse.locked {
            let motion: RawMotion = unsafe { read_at(head.data) };
            let mask: u8 = if motion.mask_length > 0 {
                unsafe { read_at(motion.mask) }
            } else {
                0
            };
            let mut values = motion.raw_values;
            let [dx, dy] = [1, 2].map(|bit| {
                if mask & bit == 0 {
                    return 0.0;
                }
                let value: f64 = unsafe { read_at(values) };
                values += 8;
                value
            });
            self.relative(dx, dy, stamp(motion.time as u64));
        }
        x!("XFreeEventData", (usize, *mut Event) -> (), desk.display, event);
    }

    fn focused(&mut self, desk: &Desk, key: usize, focus: Focus) {
        if focus.detail == THROUGH_THE_POINTER {
            return;
        }
        match (focus.any.kind, focus.mode as u32) {
            (FOCUS_IN, UNGRABBED) => {
                let pressed = desk.pressed();
                for code in self.keys.all_held() {
                    if !pressed.contains(&code) {
                        self.key(code, false, now());
                    }
                }
                self.focus_in(desk, key);
            }
            (_, GRABBED | UNGRABBED) => {}
            (FOCUS_IN, _) if self.focus != key => self.focus_in(desk, key),
            (FOCUS_OUT, _) if self.focus == key => {
                self.unlock();
                self.leave_keyboard();
                self.activate(key, false);
            }
            _ => {}
        }
    }

    fn focus_in(&mut self, desk: &Desk, key: usize) {
        if self.focus == key {
            return;
        }
        let [base, latched, locked, group] = desk.modifiers();
        self.modifiers(base, latched, locked, group);
        self.enter_keyboard(key, &desk.pressed());
        self.clip.count += (self.clip.mine == 0) as usize;
        self.activate(key, true);
        self.update_lock();
    }

    fn activate(&mut self, key: usize, on: bool) {
        let ready = self.win(key).is_some_and(|w| {
            w.next.2[2] = on;
            w.ready
        });
        if ready {
            self.configure(key);
        }
    }

    fn seen(&mut self, key: usize, on: bool) {
        if let Some(w) = self.win(key) {
            for area in std::iter::once(&w.area).chain(w.parts.iter().map(|part| &part.area)) {
                area.visible.store(on, Release);
            }
        }
    }

    fn placed(&mut self, desk: &Desk, key: usize, place: Configure) {
        let (x, y) = if place.any.sent != 0 {
            (place.x, place.y)
        } else {
            desk.position(place.any.window)
        };
        let points = |side: i32| desk.points(side).round() as i32;
        let Some(w) = self.win(key) else { return };
        w.exact = Some((place.w.max(1) as u32, place.h.max(1) as u32));
        (w.next.0, w.next.1) = (points(place.w).max(1), points(place.h).max(1));
        (w.x, w.y) = (points(x), points(y));
        if w.ready {
            self.configure(key);
        }
        self.settle(key);
    }

    fn state_changed(&mut self, desk: &Desk, key: usize, window: usize) {
        let states = desk.list(window, "_NET_WM_STATE");
        let has = |name: &str| states.contains(&desk.atom(name));
        let full = has(FULLSCREEN);
        let Some(w) = self.win(key) else { return };
        let before = w.next.2[1];
        w.next.2[0] = MAXIMISED.iter().all(|name| has(name));
        w.next.2[1] = full;
        w.next.2[3] = has("_NET_WM_STATE_HIDDEN");
        if full != before {
            desk.leave_alone(window, full);
            if !full && !desk.is_managed() {
                desk.resize(
                    window,
                    (pixels(w.free.0, w.scale), pixels(w.free.1, w.scale)),
                );
            }
        }
        if w.ready {
            self.configure(key);
        }
    }

    fn settle(&mut self, key: usize) {
        let Some(w) = self.wins.iter().find(|w| w.key == key) else {
            return;
        };
        let (x, y) = (w.x + w.w / 2, w.y + w.h / 2);
        let on = self
            .outputs
            .iter()
            .find(|o| (o.x..o.x + o.w).contains(&x) && (o.y..o.y + o.h).contains(&y))
            .map(|output| output.proxy);
        if let Some(w) = self.win(key) {
            w.on = on.into_iter().collect();
        }
        self.refresh_areas();
    }
}

pub fn start(desk: &Desk) {
    with(|ui| {
        ui.outputs = desk.outputs();
        desk.load_keys(&mut ui.keys);
        let [base, latched, locked, group] = desk.modifiers();
        ui.modifiers(base, latched, locked, group);
    });
    desk.flush();
}
