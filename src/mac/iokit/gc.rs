use crate::order::*;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, AtomicUsize};
use std::sync::{Arc, Mutex, OnceLock};

use super::pads::{self, *};
use super::{array, dict, hid, sys};
use crate::mac::cpu::clock;
use crate::mac::objc::{
    _Block_copy, _Block_release, cell, cfstr, class, ivars, objc_autorelease, objc_release,
    objc_retain, pooled, string, string_constants, text, Id, Sel,
};
use crate::util::*;
use crate::{call_block, msg};

#[derive(Default)]
struct Block(Mutex<Id>);

impl Block {
    unsafe fn set(&self, b: Id) {
        let n = if b == 0 { 0 } else { _Block_copy(b) };
        let old = std::mem::replace(&mut *self.0.lock().unwrap(), n);
        if old != 0 {
            _Block_release(old);
        }
    }

    unsafe fn get(&self) -> Id {
        let b = *self.0.lock().unwrap();
        if b == 0 {
            0
        } else {
            objc_autorelease(_Block_copy(b))
        }
    }
}

#[derive(Clone, Copy, Default)]
enum Src {
    #[default]
    None,
    One(usize),
    Up(usize),
    Down(usize),
    Pair(usize, usize),
}

#[derive(Default)]
struct Element {
    pad: OnceLock<Arc<Pad>>,
    src: OnceLock<Src>,
    name: OnceLock<&'static str>,
    parts: OnceLock<[Id; 6]>,
    parent: AtomicUsize,
    value: Block,
    pressed: Block,
    last: AtomicU32,
}

#[derive(Default)]
struct Profile {
    all: OnceLock<HashMap<&'static str, Id>>,
    dicts: OnceLock<[Id; 4]>,
    controller: AtomicUsize,
    value: Block,
}

#[derive(Default)]
struct Controller {
    pad: OnceLock<Arc<Pad>>,
    profile: AtomicUsize,
    haptics: AtomicUsize,
    battery: AtomicUsize,
    player: AtomicI64,
    paused: Block,
    queue: AtomicUsize,
}

static LIST: Mutex<Vec<(Arc<Pad>, Id)>> = Mutex::new(Vec::new());
static BACKGROUND: AtomicBool = AtomicBool::new(false);

unsafe fn new(c: &str) -> Id {
    msg!(msg!(class(c), "alloc", () -> Id), "init", () -> Id)
}

unsafe fn awake() -> bool {
    if BACKGROUND.load(Relaxed) {
        return true;
    }

    static A: OnceLock<usize> = OnceLock::new();
    let a = *A.get_or_init(|| crate::mac::api("_NSApp").unwrap_or(0));
    let app: Id = if a == 0 { 0 } else { read_at(a) };
    app == 0 || msg!(app, "isActive", () -> bool)
}

impl Element {
    unsafe fn read(&self) -> f32 {
        let Some(pad) = self.pad.get() else {
            return 0.0;
        };
        if !pad.alive.load(Relaxed) || !(pad.is_worn || awake()) {
            return 0.0;
        }
        match self.src.get().copied().unwrap_or_default() {
            Src::None => 0.0,
            Src::One(i) => pad.get(i),
            Src::Up(i) => pad.get(i).max(0.0),
            Src::Down(i) => (-pad.get(i)).max(0.0),
            Src::Pair(a, b) => pad.get(a) - pad.get(b),
        }
    }
}

unsafe fn element_of(me: Id) -> &'static Element {
    ivars(me)
}

unsafe fn part(me: Id, i: usize) -> Id {
    element_of(me).parts.get().map_or(0, |p| p[i])
}

unsafe fn watch(me: Id) {
    let Some(pad) = element_of(me).pad.get() else {
        return;
    };
    if pad.watched.swap(true, Relaxed) {
        return;
    }
    pads::hear(heard);
    let c = LIST
        .lock()
        .unwrap()
        .iter()
        .find(|c| Arc::ptr_eq(&c.0, pad))
        .map(|c| c.1);
    let Some(c) = c else { return };
    for e in ivars::<Profile>(ivars::<Controller>(c).profile.load(Relaxed))
        .all
        .get()
        .into_iter()
        .flatten()
        .map(|x| *x.1)
    {
        for e in element_of(e).parts.get().into_iter().flatten().chain([&e]) {
            element_of(*e)
                .last
                .store(element_of(*e).read().to_bits(), Relaxed);
        }
    }
}

unsafe fn make(c: &str, pad: &Arc<Pad>, name: &'static str, src: Src) -> Id {
    let o = new(c);
    let element = element_of(o);
    let _ = element.pad.set(pad.clone());
    let _ = element.src.set(src);
    let _ = element.name.set(name);
    o
}

unsafe fn cross(pad: &Arc<Pad>, name: &'static str, sources: [Src; 6]) -> Id {
    let o = make("GCControllerDirectionPad", pad, name, Src::None);
    let mut list = [0; 6];
    for i in 0..6 {
        list[i] = make(
            if i < 2 {
                "GCControllerAxisInput"
            } else {
                "GCControllerButtonInput"
            },
            pad,
            name,
            sources[i],
        );
        element_of(list[i]).parent.store(o, Relaxed);
    }
    let _ = element_of(o).parts.set(list);
    o
}

fn stick(x: usize, y: usize) -> [Src; 6] {
    [
        Src::One(x),
        Src::One(y),
        Src::Up(y),
        Src::Down(y),
        Src::Down(x),
        Src::Up(x),
    ]
}

const TOUCHPADS: [&str; 2] = ["Touchpad 1", "Touchpad 2"];
const BUTTONS: [(&str, usize); 19] = [
    ("Button A", A),
    ("Button B", B),
    ("Button X", X),
    ("Button Y", Y),
    ("Left Shoulder", LB),
    ("Right Shoulder", RB),
    ("Left Trigger", LT),
    ("Right Trigger", RT),
    ("Button Menu", MENU),
    ("Button Options", OPTIONS),
    ("Button Home", HOME),
    ("Left Thumbstick Button", L3),
    ("Right Thumbstick Button", R3),
    ("Touchpad Button", TOUCH),
    ("Button Share", SHARE),
    ("Paddle 1", P1),
    ("Paddle 2", P1 + 1),
    ("Paddle 3", P1 + 2),
    ("Paddle 4", P1 + 3),
];

unsafe fn profile(pad: &Arc<Pad>) -> Id {
    let mut map = HashMap::new();
    for (name, i) in BUTTONS {
        if pad.has(i) {
            map.insert(
                name,
                make("GCControllerButtonInput", pad, name, Src::One(i)),
            );
        }
    }
    map.insert(
        "Direction Pad",
        cross(
            pad,
            "Direction Pad",
            [
                Src::Pair(RIGHT, LEFT),
                Src::Pair(UP, DOWN),
                Src::One(UP),
                Src::One(DOWN),
                Src::One(LEFT),
                Src::One(RIGHT),
            ],
        ),
    );
    map.insert(
        "Left Thumbstick",
        cross(pad, "Left Thumbstick", stick(LX, LY)),
    );
    map.insert(
        "Right Thumbstick",
        cross(pad, "Right Thumbstick", stick(RX, RY)),
    );

    if pad.has(TOUCH) {
        for n in TOUCHPADS {
            map.insert(n, cross(pad, n, [Src::None; 6]));
        }
    }
    let o = new(match pad.kind {
        Kind::Xbox => "GCXboxGamepad",
        Kind::DualShock => "GCDualShockGamepad",
        Kind::DualSense => "GCDualSenseGamepad",
        _ => "GCExtendedGamepad",
    });
    let _ = ivars::<Profile>(o).all.set(map);
    o
}

unsafe fn named(me: Id, name: &str) -> Id {
    ivars::<Profile>(me)
        .all
        .get()
        .and_then(|m| m.get(name))
        .copied()
        .unwrap_or(0)
}

unsafe fn dicts(me: Id, i: usize) -> Id {
    ivars::<Profile>(me).dicts.get_or_init(|| {
        let d = [(); 4].map(|_| objc_retain(dict()));
        for (name, e) in ivars::<Profile>(me).all.get().into_iter().flatten() {
            let k = if element_of(*e).parts.get().is_some() {
                3
            } else {
                1
            };
            for i in [0, k] {
                super::put(d[i], name, *e);
            }
        }
        d
    })[i]
}

fn controllers() -> Vec<(Arc<Pad>, Id)> {
    let now: Vec<_> = pads::all()
        .into_iter()
        .chain(pads::worn())
        .filter(|p| p.layout)
        .collect();
    pads::hear(heard);
    let mut l = LIST.lock().unwrap();
    for pad in now {
        if !l.iter().any(|c| Arc::ptr_eq(&c.0, &pad)) {
            let o = unsafe {
                let o = new("GCController");
                let controller = ivars::<Controller>(o);
                let _ = controller.pad.set(pad.clone());
                controller.player.store(-1, Relaxed);
                let f = profile(&pad);
                ivars::<Profile>(f).controller.store(o, Relaxed);
                controller.profile.store(f, Relaxed);
                o
            };
            l.push((pad, o));
        }
    }
    l.iter()
        .filter(|c| c.0.alive.load(Relaxed))
        .cloned()
        .collect()
}

unsafe fn on_main(f: unsafe extern "C" fn(usize), c: usize, q: usize) {
    let q = if q != 0 {
        q
    } else {
        crate::mac::api("__dispatch_main_q").unwrap_or(0)
    };
    if q != 0 {
        sys!(
            "dispatch_async_f",
            (usize, usize, usize) -> (),
            q,
            c,
            f as *const () as usize
        );
    }
}

fn heard(pad: Option<&Arc<Pad>>) {
    unsafe {
        match pad {
            Some(p) => {
                let o = LIST
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|c| Arc::ptr_eq(&c.0, p))
                    .map(|c| c.1);
                if let Some(o) = o {
                    on_main(moved, o, ivars::<Controller>(o).queue.load(Relaxed));
                }
            }
            None => {
                let old: Vec<Id> = LIST.lock().unwrap().iter().map(|c| c.1).collect();
                for controller in controllers() {
                    if !old.contains(&controller.1) {
                        on_main(came, controller.1, 0);
                    }
                }

                LIST.lock().unwrap().retain(|c| {
                    c.0.alive.load(Relaxed) || {
                        on_main(went, c.1, 0);
                        false
                    }
                });
            }
        }
    }
}

unsafe fn post(name: &str, object: Id) {
    msg!(
        msg!(class("NSNotificationCenter"), "defaultCenter", () -> Id),
        "postNotificationName:object:",
        (Id, Id) -> (),
        cfstr(name),
        object
    );
}

unsafe extern "C" fn came(o: usize) {
    post("GCControllerDidConnectNotification", o);
}

unsafe extern "C" fn went(o: usize) {
    post("GCControllerDidDisconnectNotification", o);
}

unsafe extern "C" fn moved(o: usize) {
    pooled(|| {
        let controller = ivars::<Controller>(o);
        let prof = controller.profile.load(Relaxed);
        let mut any: Vec<Id> = vec![];
        for e in ivars::<Profile>(prof)
            .all
            .get()
            .into_iter()
            .flatten()
            .map(|x| *x.1)
        {
            let i = element_of(e);
            if let Some(parts) = i.parts.get() {
                let mut hit = false;
                for p in parts {
                    hit |= tell(*p);
                }
                if hit {
                    any.push(e);
                    let value = i.value.get();
                    if value != 0 {
                        call_block!(
                            value,
                            (Id, f32, f32) -> (),
                            e,
                            element_of(parts[0]).read(),
                            element_of(parts[1]).read()
                        );
                    }
                }
            } else if tell(e) {
                any.push(e);
                if i.name.get() == Some(&"Button Menu") && i.read() > 0.5 {
                    let paused = controller.paused.get();
                    if paused != 0 {
                        call_block!(paused, (Id) -> (), o);
                    }
                }
            }
        }
        for e in any {
            let value = ivars::<Profile>(prof).value.get();
            if value != 0 {
                call_block!(value, (Id, Id) -> (), prof, e);
            }
        }
    })
}

unsafe fn tell(object: Id) -> bool {
    let i = element_of(object);
    let value = i.read();
    let old = f32::from_bits(i.last.swap(value.to_bits(), Relaxed));
    if value == old {
        return false;
    }
    let button = crate::mac::objc::is_kind(object, "GCControllerButtonInput");
    let b = i.value.get();
    if b != 0 {
        if button {
            call_block!(b, (Id, f32, bool) -> (), object, value, value > 0.0);
        } else {
            call_block!(b, (Id, f32) -> (), object, value);
        }
    }
    if button && (value > 0.0) != (old > 0.0) {
        let pressed = i.pressed.get();
        if pressed != 0 {
            call_block!(pressed, (Id, f32, bool) -> (), object, value, value > 0.0);
        }
    }
    true
}

#[derive(Default)]
struct Engine {
    pad: OnceLock<Arc<Pad>>,
    side: OnceLock<(bool, bool)>,
    stopped: Block,
    reset: Block,
}

#[derive(Default)]
struct Event {
    strength: AtomicU32,
    time: AtomicU64,
    length: AtomicU64,
}

#[derive(Default)]
struct Param {
    id: OnceLock<String>,
    value: AtomicU32,
}

#[derive(Default)]
struct Pattern {
    hit: OnceLock<(f32, f64)>,
}

#[derive(Default)]
struct Player {
    engine: OnceLock<Id>,
    hit: OnceLock<(f32, f64)>,
    factor: AtomicU32,
    run: Arc<AtomicU64>,
}

impl Drop for Player {
    fn drop(&mut self) {
        if let Some(engine) = self.engine.get() {
            unsafe {
                objc_release(*engine);
            }
        }
    }
}

static MOTORS: Mutex<Vec<(u32, [f32; 2])>> = Mutex::new(Vec::new());

unsafe fn drive(e: Id, value: f32) -> bool {
    let i = ivars::<Engine>(e);
    let (Some(pad), Some((s, w))) = (i.pad.get(), i.side.get()) else {
        return false;
    };
    let m = {
        let mut motors = MOTORS.lock().unwrap();
        let index = motors
            .iter()
            .position(|m| m.0 == pad.id)
            .unwrap_or_else(|| {
                motors.push((pad.id, [0.0; 2]));
                motors.len() - 1
            });
        if *s {
            motors[index].1[0] = value;
        }
        if *w {
            motors[index].1[1] = value;
        }
        motors[index].1
    };
    pad.shake(m[0], m[1])
}

unsafe fn strength(object: Id) -> f32 {
    let count = if object == 0 {
        0
    } else {
        msg!(object, "count", () -> usize)
    };
    let mut value = 1.0;
    for i in 0..count {
        let param = ivars::<Param>(msg!(object, "objectAtIndex:", (usize) -> Id, i));
        if param
            .id
            .get()
            .is_some_and(|s| s.starts_with("HapticIntensity"))
        {
            value = f32::from_bits(param.value.load(Relaxed));
        }
    }
    value
}

unsafe fn play(me: Id, on: bool) -> bool {
    let player = ivars::<Player>(me);
    let Some(engine) = player.engine.get().copied() else {
        return false;
    };
    let turn = player.run.fetch_add(1, Relaxed) + 1;
    if !on {
        return drive(engine, 0.0);
    }
    let (s, len) = player.hit.get().copied().unwrap_or((0.0, 0.0));
    let ok = drive(
        engine,
        (s * f32::from_bits(player.factor.load(Relaxed))).clamp(0.0, 1.0),
    );
    if len < 3600.0 {
        let run = player.run.clone();
        objc_retain(engine);
        std::thread::spawn(move || {
            crate::mac::system::thread_start();
            std::thread::sleep(std::time::Duration::from_secs_f64(len.max(0.03)));
            if run.load(Relaxed) == turn {
                drive(engine, 0.0);
            }
            objc_release(engine);
        });
    }
    ok
}

unsafe fn fail(e: usize) -> bool {
    if e != 0 {
        write_at(
            e,
            msg!(
                class("NSError"),
                "errorWithDomain:code:userInfo:",
                (Id, i64, Id) -> Id,
                cfstr("com.apple.CoreHaptics"),
                -4805,
                0
            ),
        );
    }
    false
}

unsafe fn done(ok: bool, e: usize) -> bool {
    if ok {
        true
    } else {
        fail(e)
    }
}

crate::classes! {
    class GCControllerElement: NSObject [Element] {
        - "value" "f@:"
        fn(me: Id, s: Sel) -> f32 {
            element_of(me).read()
        }

        - "isAnalog" "c@:"
        fn(me: Id, s: Sel) -> bool {
            !matches!(element_of(me).src.get(), Some(Src::One(i)) if *i < 17 && *i != LT && *i != RT)
        }

        - "collection" "@@:"
        fn(me: Id, s: Sel) -> Id {
            element_of(me).parent.load(Relaxed)
        }

        - "localizedName" "@@:"
        fn(me: Id, s: Sel) -> Id {
            cfstr(element_of(me).name.get().unwrap_or(&""))
        }

        - "unmappedLocalizedName" "@@:"
        fn(me: Id, s: Sel) -> Id {
            cfstr(element_of(me).name.get().unwrap_or(&""))
        }

        - "sfSymbolsName" "@@:"
        fn(me: Id, s: Sel) -> Id {
            0
        }

        - "unmappedSfSymbolsName" "@@:"
        fn(me: Id, s: Sel) -> Id {
            0
        }

        - "aliases" "@@:"
        fn(me: Id, s: Sel) -> Id {
            msg!(
                class("NSSet"),
                "setWithArray:",
                (Id) -> Id,
                array(&[cfstr(element_of(me).name.get().unwrap_or(&""))])
            )
        }

        - "isBoundToSystemGesture" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "preferredSystemGestureState" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            0
        }

        - "setPreferredSystemGestureState:" "v@:q"
        fn(me: Id, s: Sel, v: i64) {}

        - "valueChangedHandler" "@?@:"
        fn(me: Id, s: Sel) -> Id {
            element_of(me).value.get()
        }

        - "setValueChangedHandler:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            element_of(me).value.set(b);
            watch(me);
        }
    }

    class GCControllerButtonInput: GCControllerElement [()] {
        - "isPressed" "c@:"
        fn(me: Id, s: Sel) -> bool {
            element_of(me).read() > 0.0
        }

        - "isTouched" "c@:"
        fn(me: Id, s: Sel) -> bool {
            element_of(me).read() > 0.0
        }

        - "pressedChangedHandler" "@?@:"
        fn(me: Id, s: Sel) -> Id {
            element_of(me).pressed.get()
        }

        - "setPressedChangedHandler:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            element_of(me).pressed.set(b);
            watch(me);
        }
    }

    class GCControllerAxisInput: GCControllerElement [()] {}

    class GCControllerDirectionPad: GCControllerElement [()] {
        - "xAxis" "@@:"
        fn(me: Id, s: Sel) -> Id {
            part(me, 0)
        }

        - "yAxis" "@@:"
        fn(me: Id, s: Sel) -> Id {
            part(me, 1)
        }

        - "up" "@@:"
        fn(me: Id, s: Sel) -> Id {
            part(me, 2)
        }

        - "down" "@@:"
        fn(me: Id, s: Sel) -> Id {
            part(me, 3)
        }

        - "left" "@@:"
        fn(me: Id, s: Sel) -> Id {
            part(me, 4)
        }

        - "right" "@@:"
        fn(me: Id, s: Sel) -> Id {
            part(me, 5)
        }
    }

    class GCPhysicalInputProfile: NSObject [Profile] {
        - "elements" "@@:"
        fn(me: Id, s: Sel) -> Id {
            dicts(me, 0)
        }

        - "buttons" "@@:"
        fn(me: Id, s: Sel) -> Id {
            dicts(me, 1)
        }

        - "axes" "@@:"
        fn(me: Id, s: Sel) -> Id {
            dicts(me, 2)
        }

        - "dpads" "@@:"
        fn(me: Id, s: Sel) -> Id {
            dicts(me, 3)
        }

        - "touchpads" "@@:"
        fn(me: Id, s: Sel) -> Id {
            dicts(me, 2)
        }

        - "allElements" "@@:"
        fn(me: Id, s: Sel) -> Id {
            msg!(
                class("NSSet"),
                "setWithArray:",
                (Id) -> Id,
                msg!(dicts(me, 0), "allValues", () -> Id)
            )
        }

        - "allButtons" "@@:"
        fn(me: Id, s: Sel) -> Id {
            msg!(
                class("NSSet"),
                "setWithArray:",
                (Id) -> Id,
                msg!(dicts(me, 1), "allValues", () -> Id)
            )
        }

        - "allDpads" "@@:"
        fn(me: Id, s: Sel) -> Id {
            msg!(
                class("NSSet"),
                "setWithArray:",
                (Id) -> Id,
                msg!(dicts(me, 3), "allValues", () -> Id)
            )
        }

        - "objectForKeyedSubscript:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            named(me, &text(k))
        }

        - "device" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Profile>(me).controller.load(Relaxed)
        }

        - "controller" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Profile>(me).controller.load(Relaxed)
        }

        - "hasRemappedElements" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "lastEventTimestamp" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            clock::mac_uptime() as f64 / 1e9
        }
    }

    class GCExtendedGamepad: GCPhysicalInputProfile [()] {
        - "buttonA" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Button A")
        }

        - "buttonB" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Button B")
        }

        - "buttonX" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Button X")
        }

        - "buttonY" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Button Y")
        }

        - "buttonMenu" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Button Menu")
        }

        - "buttonOptions" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Button Options")
        }

        - "buttonHome" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Button Home")
        }

        - "leftShoulder" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Left Shoulder")
        }

        - "rightShoulder" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Right Shoulder")
        }

        - "leftTrigger" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Left Trigger")
        }

        - "rightTrigger" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Right Trigger")
        }

        - "leftThumbstickButton" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Left Thumbstick Button")
        }

        - "rightThumbstickButton" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Right Thumbstick Button")
        }

        - "dpad" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Direction Pad")
        }

        - "leftThumbstick" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Left Thumbstick")
        }

        - "rightThumbstick" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Right Thumbstick")
        }

        - "valueChangedHandler" "@?@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Profile>(me).value.get()
        }

        - "setValueChangedHandler:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            ivars::<Profile>(me).value.set(b);
            watch(named(me, "Button A"));
        }
    }

    class GCMicroGamepad: GCPhysicalInputProfile [()] {}

    class GCXboxGamepad: GCExtendedGamepad [()] {
        - "paddleButton1" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Paddle 1")
        }

        - "paddleButton2" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Paddle 2")
        }

        - "paddleButton3" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Paddle 3")
        }

        - "paddleButton4" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Paddle 4")
        }

        - "buttonShare" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Button Share")
        }
    }

    class GCDualShockGamepad: GCExtendedGamepad [()] {
        - "touchpadButton" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Touchpad Button")
        }

        - "touchpadPrimary" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Touchpad 1")
        }

        - "touchpadSecondary" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Touchpad 2")
        }
    }

    class GCDualSenseGamepad: GCExtendedGamepad [()] {
        - "touchpadButton" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Touchpad Button")
        }

        - "touchpadPrimary" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Touchpad 1")
        }

        - "touchpadSecondary" "@@:"
        fn(me: Id, s: Sel) -> Id {
            named(me, "Touchpad 2")
        }
    }

    class GCController: NSObject [Controller] {
        + "controllers" "@@:"
        fn(me: Id, s: Sel) -> Id {
            array(&controllers().iter().map(|c| c.1).collect::<Vec<_>>())
        }

        + "current" "@@:"
        fn(me: Id, s: Sel) -> Id {
            controllers().last().map_or(0, |c| c.1)
        }

        + "supportsHIDDevice:" "c@:@"
        fn(me: Id, s: Sel, d: Id) -> bool {
            d != 0 && hid::pad_of(d).is_some_and(|p| p.layout)
        }

        + "shouldMonitorBackgroundEvents" "c@:"
        fn(me: Id, s: Sel) -> bool {
            BACKGROUND.load(Relaxed)
        }

        + "setShouldMonitorBackgroundEvents:" "v@:c"
        fn(me: Id, s: Sel, v: bool) {
            BACKGROUND.store(v, Relaxed);
        }

        + "startWirelessControllerDiscoveryWithCompletionHandler:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            if b != 0 {
                call_block!(b, () -> ());
            }
        }

        + "stopWirelessControllerDiscovery" "v@:"
        fn(me: Id, s: Sel) {}

        - "vendorName" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Controller>(me)
                .pad
                .get()
                .map_or(0, |p| string(&p.name))
        }

        - "productCategory" "@@:"
        fn(me: Id, s: Sel) -> Id {
            cfstr(match ivars::<Controller>(me).pad.get().map(|p| p.kind) {
                Some(Kind::Xbox) => "Xbox One",
                Some(Kind::DualShock) => "DualShock 4",
                Some(Kind::DualSense) => "DualSense",
                Some(Kind::Switch) => "Switch Pro Controller",
                _ => "MFi",
            })
        }

        - "extendedGamepad" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Controller>(me).profile.load(Relaxed)
        }

        - "physicalInputProfile" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Controller>(me).profile.load(Relaxed)
        }

        - "gamepad" "@@:"
        fn(me: Id, s: Sel) -> Id {
            0
        }

        - "microGamepad" "@@:"
        fn(me: Id, s: Sel) -> Id {
            0
        }

        - "motion" "@@:"
        fn(me: Id, s: Sel) -> Id {
            0
        }

        - "light" "@@:"
        fn(me: Id, s: Sel) -> Id {
            0
        }

        - "isAttachedToDevice" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "isSnapshot" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "playerIndex" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            ivars::<Controller>(me).player.load(Relaxed)
        }

        - "setPlayerIndex:" "v@:q"
        fn(me: Id, s: Sel, v: i64) {
            ivars::<Controller>(me).player.store(v, Relaxed);
        }

        - "handlerQueue" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let queue = ivars::<Controller>(me).queue.load(Relaxed);
            if queue != 0 {
                queue
            } else {
                crate::mac::api("__dispatch_main_q").unwrap_or(0)
            }
        }

        - "setHandlerQueue:" "v@:@"
        fn(me: Id, s: Sel, q: Id) {
            let old = ivars::<Controller>(me).queue.swap(objc_retain(q), Relaxed);
            objc_release(old);
        }

        - "controllerPausedHandler" "@?@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Controller>(me).paused.get()
        }

        - "setControllerPausedHandler:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            ivars::<Controller>(me).paused.set(b);
            watch(named(
                ivars::<Controller>(me).profile.load(Relaxed),
                "Button A",
            ));
        }

        - "battery" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let controller = ivars::<Controller>(me);
            if controller.pad.get().and_then(|p| p.battery()).is_none() {
                return 0;
            }
            if controller.battery.load(Relaxed) == 0 {
                let b = new("GCDeviceBattery");
                let _ = ivars::<OnceLock<Arc<Pad>>>(b).set(controller.pad.get().unwrap().clone());
                controller.battery.store(b, Relaxed);
            }
            controller.battery.load(Relaxed)
        }

        - "haptics" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let controller = ivars::<Controller>(me);
            if !controller.pad.get().is_some_and(|p| p.rumbles) {
                return 0;
            }
            if controller.haptics.load(Relaxed) == 0 {
                let b = new("GCDeviceHaptics");
                let _ = ivars::<OnceLock<Arc<Pad>>>(b).set(controller.pad.get().unwrap().clone());
                controller.haptics.store(b, Relaxed);
            }
            controller.haptics.load(Relaxed)
        }
    }

    class GCDeviceBattery: NSObject [OnceLock<Arc<Pad>>] {
        - "batteryLevel" "f@:"
        fn(me: Id, s: Sel) -> f32 {
            ivars::<OnceLock<Arc<Pad>>>(me)
                .get()
                .and_then(|p| p.battery())
                .map_or(0.0, |b| b.0)
        }

        - "batteryState" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            ivars::<OnceLock<Arc<Pad>>>(me)
                .get()
                .and_then(|p| p.battery())
                .map_or(-1, |b| b.1)
        }
    }

    class GCDeviceHaptics: NSObject [OnceLock<Arc<Pad>>] {
        - "supportedLocalities" "@@:"
        fn(me: Id, s: Sel) -> Id {
            msg!(
                class("NSSet"),
                "setWithArray:",
                (Id) -> Id,
                array(
                    &["Default", "All", "Handles", "LeftHandle", "RightHandle"]
                        .map(|n| cfstr(&format!("GCHapticsLocality{n}")))
                )
            )
        }

        - "createEngineWithLocality:" "@@:@"
        fn(me: Id, s: Sel, l: Id) -> Id {
            let side = match text(l).strip_prefix("GCHapticsLocality") {
                Some("LeftHandle") => (true, false),
                Some("RightHandle") => (false, true),
                Some("Default" | "All" | "Handles") => (true, true),
                _ => return 0,
            };
            let Some(pad) = ivars::<OnceLock<Arc<Pad>>>(me).get() else {
                return 0;
            };
            let object = new("CHHapticEngine");
            let _ = ivars::<Engine>(object).pad.set(pad.clone());
            let _ = ivars::<Engine>(object).side.set(side);
            objc_autorelease(object)
        }
    }

    class GCColor: NSObject [Mutex<[f32; 3]>] {
        - "initWithRed:green:blue:" "@@:fff"
        fn(me: Id, s: Sel, r: f32, g: f32, b: f32) -> Id {
            *ivars::<Mutex<[f32; 3]>>(me).lock().unwrap() = [r, g, b];
            me
        }

        - "red" "f@:"
        fn(me: Id, s: Sel) -> f32 {
            ivars::<Mutex<[f32; 3]>>(me).lock().unwrap()[0]
        }

        - "green" "f@:"
        fn(me: Id, s: Sel) -> f32 {
            ivars::<Mutex<[f32; 3]>>(me).lock().unwrap()[1]
        }

        - "blue" "f@:"
        fn(me: Id, s: Sel) -> f32 {
            ivars::<Mutex<[f32; 3]>>(me).lock().unwrap()[2]
        }
    }

    class CHHapticEngine: NSObject [Engine] {
        - "startAndReturnError:" "c@:^@"
        fn(me: Id, s: Sel, e: usize) -> bool {
            done(
                ivars::<Engine>(me)
                    .pad
                    .get()
                    .is_some_and(|p| p.alive.load(Relaxed)),
                e,
            )
        }

        - "startWithCompletionHandler:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            if b != 0 {
                call_block!(b, (Id) -> (), 0);
            }
        }

        - "stopWithCompletionHandler:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            drive(me, 0.0);
            if b != 0 {
                call_block!(b, (Id) -> (), 0);
            }
        }

        - "createPlayerWithPattern:error:" "@@:@^@"
        fn(me: Id, s: Sel, p: Id, e: usize) -> Id {
            if p == 0 {
                fail(e);
                return 0;
            }
            let object = new("YXHapticPlayer");
            let i = ivars::<Player>(object);
            let _ = i.engine.set(objc_retain(me));
            let _ = i
                .hit
                .set(ivars::<Pattern>(p).hit.get().copied().unwrap_or((0.0, 0.0)));
            i.factor.store(1f32.to_bits(), Relaxed);
            objc_autorelease(object)
        }

        - "createAdvancedPlayerWithPattern:error:" "@@:@^@"
        fn(me: Id, s: Sel, p: Id, e: usize) -> Id {
            msg!(
                me,
                "createPlayerWithPattern:error:",
                (Id, usize) -> Id,
                p,
                e
            )
        }

        - "setStoppedHandler:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            ivars::<Engine>(me).stopped.set(b);
        }

        - "stoppedHandler" "@?@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Engine>(me).stopped.get()
        }

        - "setResetHandler:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            ivars::<Engine>(me).reset.set(b);
        }

        - "resetHandler" "@?@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Engine>(me).reset.get()
        }

        - "setPlaysHapticsOnly:" "v@:c"
        fn(me: Id, s: Sel, v: bool) {}

        - "playsHapticsOnly" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        - "setAutoShutdownEnabled:" "v@:c"
        fn(me: Id, s: Sel, v: bool) {}

        - "isAutoShutdownEnabled" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "currentTime" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            clock::mac_uptime() as f64 / 1e9
        }
    }

    class YXHapticPlayer: NSObject [Player] {
        - "startAtTime:error:" "c@:d^@"
        fn(me: Id, s: Sel, t: f64, e: usize) -> bool {
            done(play(me, true), e)
        }

        - "stopAtTime:error:" "c@:d^@"
        fn(me: Id, s: Sel, t: f64, e: usize) -> bool {
            done(play(me, false), e)
        }

        - "cancelAndReturnError:" "c@:^@"
        fn(me: Id, s: Sel, e: usize) -> bool {
            done(play(me, false), e)
        }

        - "isMuted" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "sendParameters:atTime:error:" "c@:@d^@"
        fn(me: Id, s: Sel, l: Id, t: f64, e: usize) -> bool {
            ivars::<Player>(me)
                .factor
                .store(strength(l).to_bits(), Relaxed);
            done(play(me, true), e)
        }
    }

    class CHHapticEventParameter: NSObject [Param] {
        - "initWithParameterID:value:" "@@:@f"
        fn(me: Id, s: Sel, id: Id, v: f32) -> Id {
            let param = ivars::<Param>(me);
            let _ = param.id.set(text(id));
            param.value.store(v.to_bits(), Relaxed);
            me
        }

        - "value" "f@:"
        fn(me: Id, s: Sel) -> f32 {
            f32::from_bits(ivars::<Param>(me).value.load(Relaxed))
        }
    }

    class CHHapticDynamicParameter: NSObject [Param] {
        - "initWithParameterID:value:relativeTime:" "@@:@fd"
        fn(me: Id, s: Sel, id: Id, v: f32, t: f64) -> Id {
            let param = ivars::<Param>(me);
            let _ = param.id.set(text(id));
            param.value.store(v.to_bits(), Relaxed);
            me
        }

        - "value" "f@:"
        fn(me: Id, s: Sel) -> f32 {
            f32::from_bits(ivars::<Param>(me).value.load(Relaxed))
        }
    }

    class CHHapticEvent: NSObject [Event] {
        - "initWithEventType:parameters:relativeTime:duration:" "@@:@@dd"
        fn(me: Id, s: Sel, k: Id, l: Id, t: f64, d: f64) -> Id {
            let event = ivars::<Event>(me);
            event.strength.store(strength(l).to_bits(), Relaxed);
            event.time.store(t.to_bits(), Relaxed);
            event.length.store(d.to_bits(), Relaxed);
            me
        }

        - "initWithEventType:parameters:relativeTime:" "@@:@@d"
        fn(me: Id, s: Sel, k: Id, l: Id, t: f64) -> Id {
            msg!(
                me,
                "initWithEventType:parameters:relativeTime:duration:",
                (Id, Id, f64, f64) -> Id,
                k,
                l,
                t,
                0.05
            )
        }
    }

    class CHHapticPattern: NSObject [Pattern] {
        - "initWithEvents:parameters:error:" "@@:@@^@"
        fn(me: Id, s: Sel, l: Id, p: Id, e: usize) -> Id {
            let count = if l == 0 {
                0
            } else {
                msg!(l, "count", () -> usize)
            };
            let mut hit = (0f32, 0f64);
            for i in 0..count {
                let event = ivars::<Event>(msg!(l, "objectAtIndex:", (usize) -> Id, i));
                hit.0 = hit.0.max(f32::from_bits(event.strength.load(Relaxed)));
                hit.1 = hit.1.max(
                    f64::from_bits(event.time.load(Relaxed)) + f64::from_bits(event.length.load(Relaxed)),
                );
            }
            hit.0 *= strength(p);
            let _ = ivars::<Pattern>(me).hit.set(hit);
            me
        }
    }
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    string_constants(
        map,
        "GCControllerDidConnectNotification GCControllerDidDisconnectNotification \
         GCControllerDidBecomeCurrentNotification GCControllerDidStopBeingCurrentNotification \
         GCHapticsLocalityDefault GCHapticsLocalityAll GCHapticsLocalityHandles \
         GCHapticsLocalityLeftHandle GCHapticsLocalityRightHandle GCHapticsLocalityTriggers \
         GCHapticsLocalityLeftTrigger GCHapticsLocalityRightTrigger",
    );
    string_constants(
        map,
        "CHHapticEventTypeHapticContinuous=HapticContinuous \
         CHHapticEventTypeHapticTransient=HapticTransient \
         CHHapticEventParameterIDHapticIntensity=HapticIntensity \
         CHHapticEventParameterIDHapticSharpness=HapticSharpness \
         CHHapticDynamicParameterIDHapticIntensityControl=HapticIntensityControl",
    );
    for (name, text) in [
        ("GCInputButtonA", "Button A"),
        ("GCInputButtonB", "Button B"),
        ("GCInputButtonX", "Button X"),
        ("GCInputButtonY", "Button Y"),
        ("GCInputButtonMenu", "Button Menu"),
        ("GCInputButtonOptions", "Button Options"),
        ("GCInputButtonHome", "Button Home"),
        ("GCInputButtonShare", "Button Share"),
        ("GCInputDirectionPad", "Direction Pad"),
        ("GCInputLeftShoulder", "Left Shoulder"),
        ("GCInputRightShoulder", "Right Shoulder"),
        ("GCInputLeftTrigger", "Left Trigger"),
        ("GCInputRightTrigger", "Right Trigger"),
        ("GCInputLeftThumbstick", "Left Thumbstick"),
        ("GCInputRightThumbstick", "Right Thumbstick"),
        ("GCInputLeftThumbstickButton", "Left Thumbstick Button"),
        ("GCInputRightThumbstickButton", "Right Thumbstick Button"),
        ("GCInputDualShockTouchpadButton", "Touchpad Button"),
        ("GCInputDualShockTouchpadOne", "Touchpad 1"),
        ("GCInputDualShockTouchpadTwo", "Touchpad 2"),
        ("GCInputXboxPaddleOne", "Paddle 1"),
        ("GCInputXboxPaddleTwo", "Paddle 2"),
        ("GCInputXboxPaddleThree", "Paddle 3"),
        ("GCInputXboxPaddleFour", "Paddle 4"),
    ] {
        map.insert(name, cell(cfstr(text)));
    }
    map.insert(
        "GCHapticDurationInfinite",
        cell(f32::MAX.to_bits() as usize),
    );
}
