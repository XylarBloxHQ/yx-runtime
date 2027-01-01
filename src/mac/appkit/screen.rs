use std::sync::atomic::AtomicU32;

use super::base::*;
use super::{app, ui};
use crate::mac::foundation;
use crate::order::*;

#[derive(Default)]
pub struct Screen(Cell<u32>);

#[derive(Default)]
pub struct Mode(Cell<(i32, i32, i32, i32, f64)>);

thread_local! {
    static LIST: RefCell<Vec<(u32, Id)>> = const { RefCell::new(vec![]) };
}

pub fn all() -> Vec<(i32, i32, f64, f64)> {
    let screens = outputs();
    let one = |screen: &ui::Output| {
        let rate = screen.mhz as f64 / 1000.0;
        (
            screen.pixel_width,
            screen.pixel_height,
            screen.factor(),
            rate,
        )
    };
    screens.iter().map(one).collect()
}

pub fn sizes() -> Vec<String> {
    let text =
        |(wide, high, _, rate): (i32, i32, f64, f64)| format!("{wide}x{high} at {rate:.0} Hz");
    all().into_iter().map(text).collect()
}

fn outputs() -> Vec<ui::Output> {
    if ui::start() {
        ui::with(|u| u.outputs.clone())
    } else {
        vec![]
    }
}

fn first_height() -> f64 {
    outputs().first().map_or(0.0, |o| o.h as f64)
}

unsafe fn object(name: u32) -> Id {
    LIST.with_borrow_mut(|list| {
        if let Some(x) = list.iter().find(|x| x.0 == name) {
            return x.1;
        }
        let o = create(class("NSScreen"));
        ivars::<Screen>(o).0.set(name);
        list.push((name, o));
        o
    })
}

pub unsafe fn screen_of(win: Id) -> Id {
    if !ui::start() {
        return 0;
    }
    ui::with(|u| u.output_of(win).map(|o| o.name)).map_or(0, |n| object(n))
}

unsafe fn output_of(object: Id) -> ui::Output {
    let n = ivars::<Screen>(object).0.get();
    outputs()
        .into_iter()
        .find(|x| x.name == n)
        .unwrap_or_default()
}

pub fn mouse() -> Point {
    let (x, y) = ui::with(|u| u.global);
    Point {
        x,
        y: first_height() - y,
    }
}

pub unsafe fn changed() {
    app::news("DidChangeScreenParameters");
}

fn display(id: u32) -> Option<ui::Output> {
    outputs().into_iter().find(|o| o.name == id)
}

unsafe fn mode(output: &ui::Output) -> Id {
    let m = create(class("__NSCFDisplayMode"));
    ivars::<Mode>(m).0.set((
        output.w,
        output.h,
        output.pixel_width,
        output.pixel_height,
        rate(output),
    ));
    m
}

const MOST_PICTURES: f64 = 9999.0;

pub fn wish() -> f64 {
    static F: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    *F.get_or_init(|| match std::env::var("YX_FPS").as_deref() {
        Ok("unlimited") => MOST_PICTURES,
        Ok(name) => name
            .parse()
            .ok()
            .filter(|n| *n > 0.0)
            .map_or(0.0, |n: f64| n.clamp(10.0, MOST_PICTURES)),
        _ => 0.0,
    })
}

static RENDER_SCALE: AtomicU32 = AtomicU32::new(0);
const LEAST_PERCENT: u32 = 50;

fn wanted_scale() -> &'static (bool, u32) {
    static WANTED: std::sync::OnceLock<(bool, u32)> = std::sync::OnceLock::new();
    WANTED.get_or_init(|| {
        let text = std::env::var("YX_SCALE").unwrap_or_default();
        let (moves, start) = match text.strip_prefix("auto") {
            Some(start) => (true, start.trim_start_matches(',')),
            None => (false, text.as_str()),
        };
        let percent: u32 = start.parse().unwrap_or(100);
        if crate::mac::vr::wanted() {
            return (false, 100);
        }
        if let Some(percent) = std::env::var("YX_RENDER_SCALE")
            .ok()
            .and_then(|value| value.parse::<u32>().ok())
            .filter(|percent| (LEAST_PERCENT..=100).contains(percent))
        {
            return (false, percent);
        }
        (moves, percent.clamp(LEAST_PERCENT, 100))
    })
}

pub fn sharpness_moves() -> bool {
    wanted_scale().0
}

pub fn may_be_smaller() -> bool {
    sharpness_moves() || render_percent() < 100
}

pub fn render_percent() -> u32 {
    match RENDER_SCALE.load(Relaxed) {
        0 => wanted_scale().1,
        percent => percent,
    }
}

pub fn change_render_percent(percent: u32) {
    crate::mac::dispatch::on_main(move || {
        RENDER_SCALE.store(percent.clamp(LEAST_PERCENT, 100), Relaxed);
        for window in ui::with(|ui| ui.wins.iter().map(|win| win.key).collect::<Vec<_>>()) {
            unsafe {
                super::window::fit_content(window);
            }
        }
    });
}

pub fn render_scale() -> f64 {
    render_percent() as f64 / 100.0
}

pub fn rate(output: &ui::Output) -> f64 {
    if wish() > 0.0 {
        wish()
    } else {
        output.mhz.max(1) as f64 / 1000.0
    }
}

fn mode_of(o: Id) -> (i32, i32, i32, i32, f64) {
    unsafe { try_ivars::<Mode>(o).map_or(Default::default(), |m| m.0.get()) }
}

classes! {
    class NSScreen: NSObject [Screen] {
        + "screens" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let l: Vec<Id> = outputs().iter().map(|o| object(o.name)).collect();
            list_of(&l)
        }

        + "mainScreen" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let key = app::key();
            if key != 0 {
                screen_of(key)
            } else {
                outputs().first().map_or(0, |o| object(o.name))
            }
        }

        + "deepestScreen" "@@:"
        fn(me: Id, s: Sel) -> Id {
            outputs().first().map_or(0, |o| object(o.name))
        }

        + "screensHaveSeparateSpaces" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        - "frame" "{CGRect={CGPoint=dd}{CGSize=dd}}@:"
        fn(me: Id, s: Sel) -> Rect {
            let output = super::screen::output_of(me);
            Rect {
                x: output.x as f64,
                y: first_height() - (output.y + output.h) as f64,
                w: output.w as f64,
                h: output.h as f64,
            }
        }

        - "visibleFrame" "{CGRect={CGPoint=dd}{CGSize=dd}}@:"
        fn(me: Id, s: Sel) -> Rect {
            msg!(me, "frame", () -> Rect)
        }

        - "backingScaleFactor" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            super::screen::output_of(me).factor() * super::screen::render_scale()
        }

        - "depth" "i@:"
        fn(me: Id, s: Sel) -> i32 {
            520
        }

        - "maximumFramesPerSecond" "q@:"
        fn(me: Id, s: Sel) -> isize {
            rate(&super::screen::output_of(me)).round() as isize
        }

        - "minimumRefreshInterval" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            1.0 / rate(&super::screen::output_of(me))
        }

        - "maximumRefreshInterval" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            1.0 / rate(&super::screen::output_of(me))
        }

        - "displayUpdateGranularity" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            1.0 / rate(&super::screen::output_of(me))
        }

        - "lastDisplayUpdateTimestamp" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            ui::now()
        }

        - "localizedName" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&super::screen::output_of(me).title)
        }

        - "safeAreaInsets" "{NSEdgeInsets=dddd}@:"
        fn(me: Id, s: Sel) -> Insets {
            Insets::default()
        }

        - "auxiliaryTopLeftArea" "{CGRect={CGPoint=dd}{CGSize=dd}}@:"
        fn(me: Id, s: Sel) -> Rect {
            Rect::default()
        }

        - "auxiliaryTopRightArea" "{CGRect={CGPoint=dd}{CGSize=dd}}@:"
        fn(me: Id, s: Sel) -> Rect {
            Rect::default()
        }

        - "maximumExtendedDynamicRangeColorComponentValue" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            1.0
        }

        - "maximumPotentialExtendedDynamicRangeColorComponentValue" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            1.0
        }

        - "maximumReferenceExtendedDynamicRangeColorComponentValue" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            0.0
        }

        - "colorSpace" "@@:"
        fn(me: Id, s: Sel) -> Id {
            new("NSColorSpace")
        }

        - "convertRectToBacking:" "{CGRect={CGPoint=dd}{CGSize=dd}}@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) -> Rect {
            let factor = super::screen::output_of(me).factor() * super::screen::render_scale();
            Rect {
                x: r.x * factor,
                y: r.y * factor,
                w: r.w * factor,
                h: r.h * factor,
            }
        }

        - "deviceDescription" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let output = super::screen::output_of(me);
            let factor = output.factor();
            let value = |z: Size| msg!(class("NSValue"), "valueWithSize:", (Size) -> Id, z);
            foundation::dict(&[
                (cfstr("NSScreenNumber"), foundation::unsigned(output.name as u64)),
                (
                    cfstr("NSDeviceSize"),
                    value(Size {
                        w: output.pixel_width as f64,
                        h: output.pixel_height as f64,
                    }),
                ),
                (
                    cfstr("NSDeviceResolution"),
                    value(Size {
                        w: 72.0 * factor,
                        h: 72.0 * factor,
                    }),
                ),
                (cfstr("NSDeviceIsScreen"), cfstr("YES")),
                (cfstr("NSDeviceBitsPerSample"), foundation::integer(8)),
                (
                    cfstr("NSDeviceColorSpaceName"),
                    cfstr("NSDeviceRGBColorSpace"),
                ),
            ])
        }

        - "displayLinkWithTarget:selector:" "@@:@:"
        fn(me: Id, s: Sel, t: Id, a: Sel) -> Id {
            super::link::make(t, a, 0)
        }
    }

    class NSColorSpace: NSObject [()] {
        + "sRGBColorSpace" "@@:"
        fn(me: Id, s: Sel) -> Id {
            new("NSColorSpace")
        }

        + "deviceRGBColorSpace" "@@:"
        fn(me: Id, s: Sel) -> Id {
            new("NSColorSpace")
        }

        + "genericRGBColorSpace" "@@:"
        fn(me: Id, s: Sel) -> Id {
            new("NSColorSpace")
        }

        - "CGColorSpace" "^{CGColorSpace=}@:"
        fn(me: Id, s: Sel) -> Id {
            crate::mac::graphics::cg::space(3)
        }

        - "numberOfColorComponents" "q@:"
        fn(me: Id, s: Sel) -> isize {
            3
        }
    }

    class __NSCFDisplayMode: NSObject [Mode] {}
}

unsafe fn fill(outputs: &[ui::Output], most: u32, ids: *mut u32, count: *mut u32) -> i32 {
    let k = outputs.len().min(most as usize);
    if !ids.is_null() {
        for (i, o) in outputs.iter().take(k).enumerate() {
            *ids.add(i) = o.name;
        }
    }
    if !count.is_null() {
        *count = if ids.is_null() {
            outputs.len() as u32
        } else {
            k as u32
        };
    }
    0
}

const BAD_DISPLAY: i32 = 1001;

mod c {
    use super::*;

    crate::apis_c! {
        fn CGWindowListCopyWindowInfo(which: u32, beside: u32) -> Id {
            objc_retain(foundation::array(&[]))
        }

        fn CGMainDisplayID() -> u32 {
            outputs().first().map_or(0, |o| o.name)
        }

        fn CGGetOnlineDisplayList(most: u32, ids: *mut u32, n: *mut u32) -> i32 {
            fill(&outputs(), most, ids, n)
        }

        fn CGGetActiveDisplayList(most: u32, ids: *mut u32, n: *mut u32) -> i32 {
            fill(&outputs(), most, ids, n)
        }

        fn CGGetDisplaysWithPoint(point: Point, most: u32, ids: *mut u32, n: *mut u32) -> i32 {
            let list: Vec<_> = outputs()
                .into_iter()
                .filter(|output| {
                    Rect {
                        x: output.x as f64,
                        y: output.y as f64,
                        w: output.w as f64,
                        h: output.h as f64,
                    }
                    .has(point)
                })
                .collect();
            fill(&list, most, ids, n)
        }

        fn CGDisplayBounds(d: u32) -> Rect {
            display(d).map_or(Rect::default(), |output| Rect {
                x: output.x as f64,
                y: output.y as f64,
                w: output.w as f64,
                h: output.h as f64,
            })
        }

        fn CGDisplayScreenSize(d: u32) -> Size {
            display(d).map_or(Size::default(), |o| Size {
                w: o.millimeters.0 as f64,
                h: o.millimeters.1 as f64,
            })
        }

        fn CGDisplayPixelsWide(d: u32) -> usize {
            display(d).map_or(0, |o| o.w as usize)
        }

        fn CGDisplayPixelsHigh(d: u32) -> usize {
            display(d).map_or(0, |o| o.h as usize)
        }

        fn CGDisplayIsMain(d: u32) -> i32 {
            (d != 0 && d == CGMainDisplayID()) as i32
        }

        fn CGDisplayIsActive(d: u32) -> i32 {
            display(d).is_some() as i32
        }

        fn CGDisplayIsOnline(d: u32) -> i32 {
            display(d).is_some() as i32
        }

        fn CGDisplayIsBuiltin(d: u32) -> i32 {
            0
        }

        fn CGDisplayRotation(d: u32) -> f64 {
            0.0
        }

        fn CGDisplayIDToOpenGLDisplayMask(d: u32) -> u32 {
            outputs()
                .iter()
                .position(|o| o.name == d)
                .map_or(0, |i| 1 << i)
        }

        fn CGOpenGLDisplayMaskToDisplayID(k: u32) -> u32 {
            outputs()
                .get(k.trailing_zeros() as usize)
                .map_or(0, |o| o.name)
        }

        fn CGDisplayIOServicePort(d: u32) -> u32 {
            crate::mac::iokit::screen()
        }

        fn CGDisplayCopyDisplayMode(d: u32) -> Id {
            display(d).map_or(0, |o| mode(&o))
        }

        fn CGDisplayCopyAllDisplayModes(d: u32, o: Id) -> Id {
            let Some(output) = display(d) else { return 0 };
            let object = mode(&output);
            let l = list_of(&[object]);
            objc_release(object);
            objc_retain(l)
        }

        fn CGDisplaySetDisplayMode(d: u32, m: Id, o: Id) -> i32 {
            crate::partly!("the screen mode is left alone; the desktop decides it");
            1000
        }

        fn CGDisplayModeGetWidth(o: Id) -> usize {
            mode_of(o).0 as usize
        }

        fn CGDisplayModeGetHeight(o: Id) -> usize {
            mode_of(o).1 as usize
        }

        fn CGDisplayModeGetPixelWidth(o: Id) -> usize {
            mode_of(o).2 as usize
        }

        fn CGDisplayModeGetPixelHeight(o: Id) -> usize {
            mode_of(o).3 as usize
        }

        fn CGDisplayModeGetRefreshRate(o: Id) -> f64 {
            mode_of(o).4
        }

        fn CGDisplayModeIsUsableForDesktopGUI(o: Id) -> bool {
            o != 0
        }

        fn CGDisplayModeGetIOFlags(o: Id) -> u32 {
            7
        }

        fn CGDisplayModeRetain(o: Id) -> Id {
            objc_retain(o)
        }

        fn CGDisplayModeRelease(o: Id) {
            objc_release(o)
        }

        fn CGDisplayRegisterReconfigurationCallback(f: usize, a: usize) -> i32 {
            crate::partly!(
                "CGDisplayRegisterReconfigurationCallback: only NSApplication tells about changed \
                 screens"
            );
            0
        }

        fn CGDisplayRemoveReconfigurationCallback(f: usize, a: usize) -> i32 {
            0
        }

        fn CGDisplayHideCursor(d: u32) -> i32 {
            ui::with(|u| {
                u.hides += 1;
                u.update_cursor()
            });
            0
        }

        fn CGDisplayShowCursor(d: u32) -> i32 {
            ui::with(|u| {
                u.hides = (u.hides - 1).max(0);
                u.update_cursor()
            });
            0
        }

        fn CGCursorIsVisible() -> i32 {
            ui::with(|u| u.hides == 0) as i32
        }

        fn CGAssociateMouseAndMouseCursorPosition(on: i32) -> i32 {
            ui::with(|u| u.associate(on != 0));
            0
        }

        fn CGWarpMouseCursorPosition(p: Point) -> i32 {
            ui::with(|u| u.warp(p.x, p.y));
            0
        }

        fn CGDisplayMoveCursorToPoint(d: u32, p: Point) -> i32 {
            let Some(output) = display(d) else {
                return BAD_DISPLAY;
            };
            ui::with(|u| u.warp(output.x as f64 + p.x, output.y as f64 + p.y));
            0
        }

        fn CGEventSourceKeyState(state: i32, key: u16) -> bool {
            ui::with(|u| u.is_down(key))
        }

        fn CGEventSourceButtonState(state: i32, b: u32) -> bool {
            ui::with(|u| {
                u.mouse_down() >> [0, 1, 2, 3, 4].get(b as usize).copied().unwrap_or(63) & 1 != 0
            })
        }

        fn CGEventSourceFlagsState(state: i32) -> u64 {
            ui::with(|u| u.flags()) as u64
        }

        fn CGEventSourceSecondsSinceLastEventType(state: i32, k: u32) -> f64 {
            0.0
        }

        fn CGEventCreate(source: Id) -> Id {
            objc_retain(super::super::event::make(super::super::event::EventData {
                at: mouse(),
                flags: ui::with(|u| u.flags()),
                time: ui::now(),
                ..Default::default()
            }))
        }

        fn CGEventGetLocation(e: Id) -> Point {
            let point = try_ivars::<super::super::event::Event>(e).map_or(Point::default(), |event| {
                let event_data = event.0.borrow();
                if event_data.win != 0 && super::super::window::exists(event_data.win) {
                    let frame = super::super::window::frame(event_data.win);
                    Point {
                        x: event_data.at.x + frame.x,
                        y: event_data.at.y + frame.y,
                    }
                } else {
                    event_data.at
                }
            });
            Point {
                x: point.x,
                y: first_height() - point.y,
            }
        }

        fn CGEventGetFlags(e: Id) -> u64 {
            try_ivars::<super::super::event::Event>(e).map_or(0, |e| e.0.borrow().flags as u64)
        }

        fn CGEventGetType(e: Id) -> u32 {
            try_ivars::<super::super::event::Event>(e).map_or(0, |e| e.0.borrow().kind as u32)
        }

        fn CGEventGetTimestamp(e: Id) -> u64 {
            try_ivars::<super::super::event::Event>(e).map_or(0, |e| (e.0.borrow().time * 1e9) as u64)
        }
    }
}

pub fn list(v: &mut std::collections::HashMap<&'static str, usize>) {
    c::list(v);
}
