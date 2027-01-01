use std::sync::{Arc, OnceLock};

use super::base::*;
use super::ui::{self, Cursor};
use super::view;
use crate::mac::foundation;
use crate::mac::graphics::codec::{self, Pic};
use crate::mac::graphics::draw::{Path, Rgba};
use crate::mac::graphics::{cg, font};

#[derive(Default)]
pub struct Color(Cell<Rgba>, Own);

pub unsafe fn color(rgba: Rgba) -> Id {
    let o = create(class("NSColor"));
    ivars::<Color>(o).0.set(rgba);
    objc_autorelease(o)
}

unsafe fn rgba(o: Id) -> Rgba {
    try_ivars::<Color>(o).map_or([0.0; 4], |c| c.0.get())
}

pub fn dark() -> bool {
    static D: OnceLock<bool> = OnceLock::new();
    *D.get_or_init(|| {
        if let Some(d) = crate::mac::net::dbus::Bus::dark() {
            return d;
        }
        let h = std::env::var("XDG_CONFIG_HOME")
            .unwrap_or(std::env::var("HOME").unwrap_or_default() + "/.config");
        std::env::var("GTK_THEME").is_ok_and(|t| t.to_lowercase().contains("dark"))
            || ["gtk-4.0", "gtk-3.0"].iter().any(|d| {
                std::fs::read_to_string(format!("{h}/{d}/settings.ini")).is_ok_and(|text| {
                    text.lines().any(|line| {
                        let l = line.replace(' ', "").to_lowercase();
                        l == "gtk-application-prefer-dark-theme=1"
                            || l == "gtk-application-prefer-dark-theme=true"
                            || l.starts_with("gtk-theme-name=") && l.contains("dark")
                    })
                })
            })
    })
}

fn pick(light: [f64; 4], night: [f64; 4]) -> [f64; 4] {
    if dark() {
        night
    } else {
        light
    }
}

pub fn label() -> Rgba {
    pick([0.0, 0.0, 0.0, 0.85], [1.0, 1.0, 1.0, 0.85])
}

pub fn field() -> Rgba {
    pick([1.0; 4], [0.09, 0.09, 0.09, 1.0])
}

macro_rules! colors {
    ($($n:literal $v:expr),* $(,)?) => {
        fn named(n: &str) -> Option<Rgba> { Some(match n { $($n => $v,)* _ => return None }) }

        const COLORS: &str = concat!($($n, " "),*);
    };
}
colors! {
    "whiteColor" [1.0; 4],
    "blackColor" [0.0, 0.0, 0.0, 1.0],
    "clearColor" [0.0; 4],
    "redColor" [1.0, 0.0, 0.0, 1.0],
    "greenColor" [0.0, 1.0, 0.0, 1.0],
    "blueColor" [0.0, 0.0, 1.0, 1.0],
    "yellowColor" [1.0, 1.0, 0.0, 1.0],
    "cyanColor" [0.0, 1.0, 1.0, 1.0],
    "magentaColor" [1.0, 0.0, 1.0, 1.0],
    "orangeColor" [1.0, 0.5, 0.0, 1.0],
    "purpleColor" [0.5, 0.0, 0.5, 1.0],
    "brownColor" [0.6, 0.4, 0.2, 1.0],
    "grayColor" [0.5, 0.5, 0.5, 1.0],
    "lightGrayColor" [0.667, 0.667, 0.667, 1.0],
    "darkGrayColor" [0.333, 0.333, 0.333, 1.0],
    "windowBackgroundColor" pick([0.93, 0.93, 0.93, 1.0], [0.12, 0.12, 0.12, 1.0]),
    "controlBackgroundColor" field(),
    "textBackgroundColor" field(),
    "controlColor" pick([1.0; 4], [0.3, 0.3, 0.3, 1.0]),
    "labelColor" label(),
    "textColor" label(),
    "controlTextColor" label(),
    "windowFrameTextColor" label(),
    "secondaryLabelColor" pick([0.0, 0.0, 0.0, 0.5], [1.0, 1.0, 1.0, 0.55]),
    "tertiaryLabelColor" pick([0.0, 0.0, 0.0, 0.26], [1.0, 1.0, 1.0, 0.25]),
    "placeholderTextColor" pick([0.0, 0.0, 0.0, 0.25], [1.0, 1.0, 1.0, 0.25]),
    "disabledControlTextColor" pick([0.0, 0.0, 0.0, 0.25], [1.0, 1.0, 1.0, 0.25]),
    "separatorColor" pick([0.0, 0.0, 0.0, 0.1], [1.0, 1.0, 1.0, 0.1]),
    "gridColor" pick([0.9, 0.9, 0.9, 1.0], [0.2, 0.2, 0.2, 1.0]),
    "controlAccentColor" [0.0, 0.478, 1.0, 1.0],
    "selectedTextBackgroundColor" pick([0.7, 0.84, 1.0, 1.0], [0.25, 0.4, 0.6, 1.0]),
    "selectedControlColor" pick([0.7, 0.84, 1.0, 1.0], [0.25, 0.4, 0.6, 1.0]),
    "linkColor" pick([0.0, 0.4, 0.85, 1.0], [0.25, 0.61, 1.0, 1.0]),
    "shadowColor" [0.0, 0.0, 0.0, 1.0],
    "systemRedColor" [1.0, 0.23, 0.19, 1.0],
    "systemGreenColor" [0.16, 0.8, 0.25, 1.0],
    "systemBlueColor" [0.0, 0.478, 1.0, 1.0],
    "systemOrangeColor" [1.0, 0.58, 0.0, 1.0],
    "systemYellowColor" [1.0, 0.8, 0.0, 1.0],
    "systemGrayColor" [0.56, 0.56, 0.58, 1.0],
    "systemPurpleColor" [0.69, 0.32, 0.87, 1.0],
    "systemPinkColor" [1.0, 0.18, 0.33, 1.0]
}

unsafe extern "C" fn by_name(_: Id, s: Sel) -> Id {
    color(named(&sel_name(s)).unwrap())
}

pub struct Font {
    pub name: RefCell<String>,
    pub size: Cell<f64>,
    pub bold: Cell<bool>,
}

impl Default for Font {
    fn default() -> Font {
        Font {
            name: RefCell::new("sans-serif".into()),
            size: Cell::new(13.0),
            bold: Cell::new(false),
        }
    }
}

pub unsafe fn font(name: &str, size: f64, bold: bool) -> Id {
    let object = create(class("NSFont"));
    let font = ivars::<Font>(object);
    *font.name.borrow_mut() = name.into();
    font.size.set(if size > 0.0 { size } else { 13.0 });
    font.bold.set(bold);
    objc_autorelease(object)
}

pub unsafe fn font_of(object: Id) -> (String, f64, bool) {
    try_ivars::<Font>(object).map_or(("sans-serif".into(), 13.0, false), |f| {
        (f.name.borrow().clone(), f.size.get(), f.bold.get())
    })
}

pub unsafe fn write(text: &str, x: f64, y: f64, f: Id, rgba: Rgba) {
    let (name, z, b) = font_of(f);
    view::on_target(|state, to| {
        let k = state.matrix.scale();
        let p = state.matrix.apply(Point { x, y });
        font::draw(state, to, &name, b, z * k, text, p.x, p.y, rgba);
    })
}

#[derive(Default)]
pub struct Image {
    size: Cell<Size>,
    reps: RefCell<Vec<Own>>,
    block: Own,
    flip: Cell<bool>,
    template: Cell<bool>,
    name: Own,
}

#[derive(Default)]
pub struct Rep {
    data: Cell<usize>,
    planes: RefCell<Vec<u8>>,
    w: Cell<i32>,
    h: Cell<i32>,
    stride: Cell<usize>,
    depth: Cell<usize>,
    info: Cell<u32>,
    size: Cell<Size>,
    pic: RefCell<Option<Arc<Pic>>>,
}

unsafe fn rep_picture(object: Id) -> Option<Arc<Pic>> {
    let rep = try_ivars::<Rep>(object)?;
    if let Some(p) = rep.pic.borrow().clone() {
        return Some(p);
    }
    if rep.data.get() == 0 {
        return None;
    }
    Some(Arc::new(cg::from_memory(
        rep.data.get(),
        rep.w.get(),
        rep.h.get(),
        rep.depth.get(),
        rep.stride.get(),
        rep.info.get(),
    )))
}

unsafe fn rep(picture: Pic) -> Id {
    let object = create(class("NSBitmapImageRep"));
    let rep = ivars::<Rep>(object);
    rep.w.set(picture.w);
    rep.h.set(picture.h);
    rep.size.set(Size {
        w: picture.w as f64,
        h: picture.h as f64,
    });
    *rep.pic.borrow_mut() = Some(Arc::new(picture));
    objc_autorelease(object)
}

pub unsafe fn picture(object: Id, scale: f64) -> Option<Arc<Pic>> {
    let i = try_ivars::<Image>(object)?;
    let size = i.size.get();
    if i.block.get() != 0 {
        let ctx = cg::context(
            (size.w * scale).ceil() as i32,
            (size.h * scale).ceil() as i32,
            scale,
        );
        if i.flip.get() {
            cg::with(ctx, |state, _| {
                state.matrix = Matrix {
                    d: -1.0,
                    y: size.h,
                    ..Matrix::ONE
                }
                .then(&state.matrix)
            });
        }
        view::drawing(ctx, || {
            crate::call_block!(
                i.block.get(),
                (Rect) -> i8,
                Rect {
                    x: 0.0,
                    y: 0.0,
                    w: size.w,
                    h: size.h
                }
            )
        });
        let c = cg::picture(objc_autorelease(cg::CGBitmapContextCreateImage(ctx)));
        objc_release(ctx);
        return c;
    }
    let reps: Vec<Id> = i.reps.borrow().iter().map(|r| r.get()).collect();
    let mut best: Option<Arc<Pic>> = None;
    for r in reps {
        if let Some(picture) = rep_picture(r) {
            let need = size.w * scale - 0.5;
            best = Some(match best {
                None => picture,
                Some(b) => {
                    let (a, c) = (b.w as f64, picture.w as f64);
                    if a >= need && (c >= need && c < a) || a < need && c > a {
                        picture
                    } else {
                        b
                    }
                }
            });
        }
    }
    best
}

unsafe fn load(bytes: &[u8], scale: f64, object: Id) -> bool {
    let Some(picture) = codec::read(bytes) else {
        return false;
    };
    let i = ivars::<Image>(object);
    let size = Size {
        w: picture.w as f64 / scale,
        h: picture.h as f64 / scale,
    };
    if i.reps.borrow().is_empty() {
        i.size.set(size);
    }
    let r = rep(picture);
    ivars::<Rep>(r).size.set(size);
    i.reps.borrow_mut().push(Own::new(r));
    true
}

unsafe fn load_file(path: &str, object: Id) -> bool {
    let twice = path.rsplit_once('.').map(|(a, b)| format!("{a}@2x.{b}"));
    let one = std::fs::read(path)
        .is_ok_and(|b| load(&b, if path.contains("@2x.") { 2.0 } else { 1.0 }, object));
    let two = twice
        .and_then(|p| std::fs::read(p).ok())
        .is_some_and(|b| load(&b, 2.0, object));
    one || two
}

#[derive(Default)]
pub struct Pointer {
    shape: Cell<u32>,
    image: Own,
    hot: Cell<Point>,
}

thread_local! {
    static STACK: RefCell<Vec<Own>> = const { RefCell::new(vec![]) };
}

const SHAPES: [(&str, u32); 20] = [
    ("arrowCursor", 1),
    ("contextualMenuCursor", 2),
    ("pointingHandCursor", 4),
    ("crosshairCursor", 8),
    ("IBeamCursor", 9),
    ("IBeamCursorForVerticalLayout", 10),
    ("dragLinkCursor", 11),
    ("dragCopyCursor", 12),
    ("operationNotAllowedCursor", 15),
    ("openHandCursor", 16),
    ("closedHandCursor", 17),
    ("disappearingItemCursor", 1),
    ("resizeRightCursor", 18),
    ("resizeUpCursor", 19),
    ("resizeDownCursor", 22),
    ("resizeLeftCursor", 25),
    ("resizeLeftRightCursor", 26),
    ("resizeUpDownCursor", 27),
    ("columnResizeCursor", 30),
    ("rowResizeCursor", 31),
];

unsafe extern "C" fn shape(_: Id, selector: Sel) -> Id {
    static L: OnceLock<Vec<Id>> = OnceLock::new();
    let list = L.get_or_init(|| {
        SHAPES
            .iter()
            .map(|x| {
                let o = create(class("NSCursor"));
                ivars::<Pointer>(o).shape.set(x.1);
                o
            })
            .collect()
    });
    let n = sel_name(selector);
    list[SHAPES.iter().position(|x| x.0 == n).unwrap()]
}

unsafe fn use_cursor(object: Id) {
    let Some(pointer) = try_ivars::<Pointer>(object) else {
        return;
    };
    let i = pointer.image.get();
    let cursor = if i == 0 {
        match pointer.shape.get() {
            0 | 1 => Cursor::Arrow,
            n => Cursor::Shape(n),
        }
    } else {
        let spots = view::SPOTS
            .lock()
            .unwrap()
            .iter()
            .map(|s| s.win)
            .next()
            .map_or(1.0, super::window::real_scale);
        let size = msg!(i, "size", () -> Size);
        match picture(i, spots) {
            Some(picture) => {
                let (w, h) = (
                    (size.w * spots).round().max(1.0) as i32,
                    (size.h * spots).round().max(1.0) as i32,
                );
                let resized = picture.resized(w, h);
                let point = pointer.hot.get();
                Cursor::Image(Arc::new((
                    resized.pixels,
                    (w, h),
                    (
                        size.w.round().max(1.0) as i32,
                        size.h.round().max(1.0) as i32,
                    ),
                    (point.x.round() as i32, point.y.round() as i32),
                )))
            }
            None => Cursor::Arrow,
        }
    };
    STACK.with_borrow_mut(|s| {
        s.pop();
        s.push(Own::new(object));
    });
    ui::with(|u| {
        u.cursor = cursor;
        u.update_cursor();
    });
}

#[derive(Default)]
pub struct Appearance(Own);

pub fn appearance() -> Id {
    static A: OnceLock<[Id; 2]> = OnceLock::new();
    let a = A.get_or_init(|| unsafe {
        ["NSAppearanceNameAqua", "NSAppearanceNameDarkAqua"].map(|name| {
            let o = create(class("NSAppearance"));
            ivars::<Appearance>(o).0.set(cfstr(name));
            o
        })
    });
    a[dark() as usize]
}

#[derive(Default)]
pub struct Graphics(Own, Cell<bool>);

pub fn setup() {
    register();
    let one = |c: &str, name: &'static str, f: usize| {
        add_methods(
            c,
            vec![],
            name.split_whitespace()
                .map(|n| Method {
                    sel: n,
                    enc: "@@:",
                    imp: f,
                })
                .collect(),
        )
    };
    one("NSColor", COLORS, by_name as *const () as usize);
    for (n, _) in SHAPES {
        one("NSCursor", n, shape as *const () as usize);
    }
    image_more();
}

crate::props! { image_more, NSImage, Image {
    n "size" "setSize:" size Size,
    b "isTemplate" "setTemplate:" template bool,
    c "name" "setImageName:" name Id
} }

unsafe fn bundle_file(name: &str) -> Option<String> {
    let object = msg!(class("NSBundle"), "mainBundle", () -> Id);
    if object == 0 {
        return None;
    }
    let d = text(msg!(object, "resourcePath", () -> Id));
    [
        format!("{d}/{name}"),
        format!("{d}/{name}.png"),
        format!("{d}/{name}.jpg"),
        format!("{d}/{name}@2x.png"),
        format!("{d}/{name}.tiff"),
    ]
    .into_iter()
    .find(|p| std::path::Path::new(p).is_file())
}

classes! {
    class NSColor: NSObject [Color] {
        + "colorWithRed:green:blue:alpha:" "@@:dddd"
        fn(me: Id, s: Sel, r: f64, g: f64, b: f64, a: f64) -> Id {
            color([r, g, b, a])
        }

        + "colorWithSRGBRed:green:blue:alpha:" "@@:dddd"
        fn(me: Id, s: Sel, r: f64, g: f64, b: f64, a: f64) -> Id {
            color([r, g, b, a])
        }

        + "colorWithCalibratedRed:green:blue:alpha:" "@@:dddd"
        fn(me: Id, s: Sel, r: f64, g: f64, b: f64, a: f64) -> Id {
            color([r, g, b, a])
        }

        + "colorWithDeviceRed:green:blue:alpha:" "@@:dddd"
        fn(me: Id, s: Sel, r: f64, g: f64, b: f64, a: f64) -> Id {
            color([r, g, b, a])
        }

        + "colorWithDisplayP3Red:green:blue:alpha:" "@@:dddd"
        fn(me: Id, s: Sel, r: f64, g: f64, b: f64, a: f64) -> Id {
            color([r, g, b, a])
        }

        + "colorWithWhite:alpha:" "@@:dd"
        fn(me: Id, s: Sel, w: f64, a: f64) -> Id {
            color([w, w, w, a])
        }

        + "colorWithCalibratedWhite:alpha:" "@@:dd"
        fn(me: Id, s: Sel, w: f64, a: f64) -> Id {
            color([w, w, w, a])
        }

        + "colorWithDeviceWhite:alpha:" "@@:dd"
        fn(me: Id, s: Sel, w: f64, a: f64) -> Id {
            color([w, w, w, a])
        }

        + "colorWithGenericGamma22White:alpha:" "@@:dd"
        fn(me: Id, s: Sel, w: f64, a: f64) -> Id {
            color([w, w, w, a])
        }

        + "colorWithCGColor:" "@@:^{CGColor=}"
        fn(me: Id, s: Sel, c: Id) -> Id {
            cg::value(c).map_or(0, |c| color(c))
        }

        - "CGColor" "^{CGColor=}@:"
        fn(me: Id, s: Sel) -> Id {
            let color = ivars::<Color>(me);
            if color.1.get() == 0 {
                color.1.adopt(cg::color(color.0.get()));
            }
            color.1.get()
        }

        - "colorWithAlphaComponent:" "@@:d"
        fn(me: Id, s: Sel, a: f64) -> Id {
            let c = rgba(me);
            color([c[0], c[1], c[2], a])
        }

        - "colorUsingColorSpace:" "@@:@"
        fn(me: Id, s: Sel, c: Id) -> Id {
            me
        }

        - "colorUsingColorSpaceName:" "@@:@"
        fn(me: Id, s: Sel, c: Id) -> Id {
            me
        }

        - "blendedColorWithFraction:ofColor:" "@@:d@"
        fn(me: Id, s: Sel, f: f64, o: Id) -> Id {
            let (a, b) = (rgba(me), rgba(o));
            color(std::array::from_fn(|i| a[i] * (1.0 - f) + b[i] * f))
        }

        - "redComponent" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            rgba(me)[0]
        }

        - "greenComponent" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            rgba(me)[1]
        }

        - "blueComponent" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            rgba(me)[2]
        }

        - "whiteComponent" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            let c = rgba(me);
            c[0] * 0.299 + c[1] * 0.587 + c[2] * 0.114
        }

        - "alphaComponent" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            rgba(me)[3]
        }

        - "getRed:green:blue:alpha:" "v@:^d^d^d^d"
        fn(me: Id, s: Sel, r: *mut f64, g: *mut f64, b: *mut f64, a: *mut f64) {
            for (p, value) in [r, g, b, a].into_iter().zip(rgba(me)) {
                if !p.is_null() {
                    *p = value;
                }
            }
        }

        - "set" "v@:"
        fn(me: Id, s: Sel) {
            let c = rgba(me);
            view::on_target(|s, _| {
                s.fill = c;
                s.stroke = c;
            })
        }

        - "setFill" "v@:"
        fn(me: Id, s: Sel) {
            let c = rgba(me);
            view::on_target(|s, _| s.fill = c)
        }

        - "setStroke" "v@:"
        fn(me: Id, s: Sel) {
            let c = rgba(me);
            view::on_target(|s, _| s.stroke = c)
        }

        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            me == o || try_ivars::<Color>(o).is_some_and(|c| c.0.get() == rgba(me))
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            rgba(me)
                .iter()
                .fold(0, |a, v| a.wrapping_mul(31) ^ v.to_bits() as usize)
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            objc_retain(me)
        }
    }

    class NSFont: NSObject [Font] {
        + "fontWithName:size:" "@@:@d"
        fn(me: Id, s: Sel, n: Id, z: f64) -> Id {
            let t = text(n);
            let b = t.to_lowercase().contains("bold");
            font(
                t.split('-').next().unwrap_or(&t).trim_start_matches('.'),
                z,
                b,
            )
        }

        + "systemFontOfSize:" "@@:d"
        fn(me: Id, s: Sel, z: f64) -> Id {
            font("sans-serif", z, false)
        }

        + "systemFontOfSize:weight:" "@@:dd"
        fn(me: Id, s: Sel, z: f64, w: f64) -> Id {
            font("sans-serif", z, w > 0.25)
        }

        + "boldSystemFontOfSize:" "@@:d"
        fn(me: Id, s: Sel, z: f64) -> Id {
            font("sans-serif", z, true)
        }

        + "labelFontOfSize:" "@@:d"
        fn(me: Id, s: Sel, z: f64) -> Id {
            font("sans-serif", z, false)
        }

        + "messageFontOfSize:" "@@:d"
        fn(me: Id, s: Sel, z: f64) -> Id {
            font("sans-serif", z, false)
        }

        + "controlContentFontOfSize:" "@@:d"
        fn(me: Id, s: Sel, z: f64) -> Id {
            font("sans-serif", z, false)
        }

        + "titleBarFontOfSize:" "@@:d"
        fn(me: Id, s: Sel, z: f64) -> Id {
            font("sans-serif", z, true)
        }

        + "userFontOfSize:" "@@:d"
        fn(me: Id, s: Sel, z: f64) -> Id {
            font("sans-serif", z, false)
        }

        + "userFixedPitchFontOfSize:" "@@:d"
        fn(me: Id, s: Sel, z: f64) -> Id {
            font("monospace", z, false)
        }

        + "monospacedSystemFontOfSize:weight:" "@@:dd"
        fn(me: Id, s: Sel, z: f64, w: f64) -> Id {
            font("monospace", z, w > 0.25)
        }

        + "monospacedDigitSystemFontOfSize:weight:" "@@:dd"
        fn(me: Id, s: Sel, z: f64, w: f64) -> Id {
            font("sans-serif", z, w > 0.25)
        }

        + "systemFontSize" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            13.0
        }

        + "smallSystemFontSize" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            11.0
        }

        + "labelFontSize" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            10.0
        }

        - "fontName" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let f = font_of(me);
            string(&if f.2 { format!("{}-Bold", f.0) } else { f.0 })
        }

        - "familyName" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&font_of(me).0)
        }

        - "displayName" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let f = font_of(me);
            string(&if f.2 { format!("{} Bold", f.0) } else { f.0 })
        }

        - "pointSize" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            font_of(me).1
        }

        - "ascender" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            let f = font_of(me);
            font::metrics(&f.0, f.2, f.1).0
        }

        - "descender" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            let f = font_of(me);
            -font::metrics(&f.0, f.2, f.1).1
        }

        - "leading" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            0.0
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            objc_retain(me)
        }
    }

    class NSAppearance: NSObject [Appearance] {
        + "appearanceNamed:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            let o = new("NSAppearance");
            ivars::<Appearance>(o).0.set(n);
            o
        }

        + "currentAppearance" "@@:"
        fn(me: Id, s: Sel) -> Id {
            appearance()
        }

        + "currentDrawingAppearance" "@@:"
        fn(me: Id, s: Sel) -> Id {
            appearance()
        }

        + "setCurrentAppearance:" "v@:@"
        fn(me: Id, s: Sel, a: Id) {}

        - "name" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Appearance>(me).0.get()
        }

        - "bestMatchFromAppearancesWithNames:" "@@:@"
        fn(me: Id, s: Sel, l: Id) -> Id {
            let n = ivars::<Appearance>(me).0.get();
            let list = each(l);
            list.iter()
                .copied()
                .find(|x| same(*x, n))
                .or(list.first().copied().filter(|_| text(n).contains("Aqua")))
                .unwrap_or(0)
        }

        - "performAsCurrentDrawingAppearance:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            crate::call_block!(b, () -> ())
        }
    }

    class NSImageRep: NSObject [()] {}

    class NSBitmapImageRep: NSImageRep [Rep] {
        - "initWithBitmapDataPlanes:pixelsWide:pixelsHigh:bitsPerSample:samplesPerPixel:hasAlpha:isPlanar:colorSpaceName:bitmapFormat:bytesPerRow:bitsPerPixel:" "@@:^*qqqqcc@Qqq"
        fn(
            me: Id,
            s: Sel,
            planes: *const usize,
            w: isize,
            h: isize,
            bits: isize,
            parts: isize,
            alpha: i8,
            planar: i8,
            space: Id,
            format: usize,
            stride: isize,
            depth: isize,
        ) -> Id {
            let depth = if depth == 0 { bits * parts } else { depth };
            if w <= 0
                || h <= 0
                || w > 1 << 14
                || h > 1 << 14
                || bits != 8
                || planar != 0
                || !matches!((parts, depth), (3, 24) | (3, 32) | (4, 32) | (1, 8))
            {
                crate::partly!(
                    "NSBitmapImageRep: only 8 bits per color in one piece are supported"
                );
                objc_release(me);
                return 0;
            }
            let rep = ivars::<Rep>(me);
            let stride = if stride > 0 { stride } else { w * depth / 8 } as usize;
            if stride < (w * depth / 8) as usize {
                objc_release(me);
                return 0;
            }
            rep.w.set(w as i32);
            rep.h.set(h as i32);
            rep.stride.set(stride);
            rep.depth.set(depth as usize);
            rep.size.set(Size {
                w: w as f64,
                h: h as f64,
            });
            let (first, plain) = (format & 1 != 0, format & 2 != 0);
            rep.info.set(if parts < 4 || alpha == 0 {
                if depth == 32 {
                    5
                } else {
                    0
                }
            } else {
                match (first, plain) {
                    (true, true) => 4,
                    (true, false) => 2,
                    (false, true) => 3,
                    (false, false) => 1,
                }
            });
            if planes.is_null() || *planes == 0 {
                let v = vec![0u8; stride * h as usize];
                rep.data.set(v.as_ptr() as usize);
                *rep.planes.borrow_mut() = v;
            } else {
                rep.data.set(*planes);
            }
            me
        }

        - "initWithBitmapDataPlanes:pixelsWide:pixelsHigh:bitsPerSample:samplesPerPixel:hasAlpha:isPlanar:colorSpaceName:bytesPerRow:bitsPerPixel:" "@@:^*qqqqcc@qq"
        fn(
            me: Id,
            s: Sel,
            planes: *const usize,
            w: isize,
            h: isize,
            bits: isize,
            parts: isize,
            alpha: i8,
            planar: i8,
            space: Id,
            stride: isize,
            depth: isize,
        ) -> Id {
            msg!(
                me,
                "initWithBitmapDataPlanes:pixelsWide:pixelsHigh:bitsPerSample:samplesPerPixel:hasAlpha:isPlanar:colorSpaceName:bitmapFormat:bytesPerRow:bitsPerPixel:",
                (*const usize, isize, isize, isize, isize, i32, i32, Id, usize, isize, isize) -> Id,
                planes,
                w,
                h,
                bits,
                parts,
                alpha as i32,
                planar as i32,
                space,
                0,
                stride,
                depth
            )
        }

        - "initWithCGImage:" "@@:^{CGImage=}"
        fn(me: Id, s: Sel, i: Id) -> Id {
            let Some(picture) = cg::picture(i) else {
                objc_release(me);
                return 0;
            };
            let rep = ivars::<Rep>(me);
            rep.w.set(picture.w);
            rep.h.set(picture.h);
            rep.size.set(Size {
                w: picture.w as f64,
                h: picture.h as f64,
            });
            *rep.pic.borrow_mut() = Some(picture);
            me
        }

        - "initWithData:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            let Some(picture) = codec::read(foundation::bytes(d)) else {
                objc_release(me);
                return 0;
            };
            let i = objc_autorelease(cg::image(picture));
            msg!(me, "initWithCGImage:", (Id) -> Id, i)
        }

        + "imageRepWithData:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            objc_autorelease(msg!(
                msg!(me, "alloc", () -> Id),
                "initWithData:",
                (Id) -> Id,
                d
            ))
        }

        - "bitmapData" "*@:"
        fn(me: Id, s: Sel) -> usize {
            let rep = ivars::<Rep>(me);
            if rep.data.get() == 0 {
                if let Some(picture) = rep.pic.take() {
                    let pixels: Vec<u8> = picture
                        .pixels
                        .iter()
                        .flat_map(|v| [(v >> 16) as u8, (v >> 8) as u8, *v as u8, (v >> 24) as u8])
                        .collect();
                    rep.data.set(pixels.as_ptr() as usize);
                    *rep.planes.borrow_mut() = pixels;
                    rep.stride.set(picture.w as usize * 4);
                    rep.depth.set(32);
                    rep.info.set(1);
                }
            }
            rep.data.get()
        }

        - "bytesPerRow" "q@:"
        fn(me: Id, s: Sel) -> isize {
            let rep = ivars::<Rep>(me);
            if rep.data.get() == 0 {
                rep.w.get() as isize * 4
            } else {
                rep.stride.get() as isize
            }
        }

        - "bitsPerPixel" "q@:"
        fn(me: Id, s: Sel) -> isize {
            let rep = ivars::<Rep>(me);
            if rep.data.get() == 0 {
                32
            } else {
                rep.depth.get() as isize
            }
        }

        - "samplesPerPixel" "q@:"
        fn(me: Id, s: Sel) -> isize {
            let rep = ivars::<Rep>(me);
            if rep.data.get() == 0 {
                4
            } else {
                rep.depth.get() as isize / 8
            }
        }

        - "pixelsWide" "q@:"
        fn(me: Id, s: Sel) -> isize {
            ivars::<Rep>(me).w.get() as isize
        }

        - "pixelsHigh" "q@:"
        fn(me: Id, s: Sel) -> isize {
            ivars::<Rep>(me).h.get() as isize
        }

        - "size" "{CGSize=dd}@:"
        fn(me: Id, s: Sel) -> Size {
            ivars::<Rep>(me).size.get()
        }

        - "setSize:" "v@:{CGSize=dd}"
        fn(me: Id, s: Sel, z: Size) {
            ivars::<Rep>(me).size.set(z)
        }

        - "hasAlpha" "c@:"
        fn(me: Id, s: Sel) -> bool {
            rep_picture(me).is_some_and(|p| !p.opaque)
        }

        - "CGImage" "^{CGImage=}@:"
        fn(me: Id, s: Sel) -> Id {
            rep_picture(me).map_or(0, |p| objc_autorelease(cg::image((*p).clone())))
        }

        - "representationUsingType:properties:" "@@:Q@"
        fn(me: Id, s: Sel, k: usize, o: Id) -> Id {
            let Some(picture) = rep_picture(me) else { return 0 };
            match k {
                4 => foundation::data(&codec::to_png(&picture)),
                3 => codec::to_jpeg(&picture, 0.8, [1.0; 3]).map_or(0, |b| foundation::data(&b)),
                _ => {
                    crate::partly!("NSBitmapImageRep saves PNG and JPEG only");
                    0
                }
            }
        }
    }

    class NSImage: NSObject [Image] {
        + "imageNamed:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            static L: std::sync::Mutex<Vec<(String, Id)>> = std::sync::Mutex::new(Vec::new());
            let t = text(n);
            if let Some(x) = L.lock().unwrap().iter().find(|x| x.0 == t) {
                return x.1;
            }
            let Some(f) = bundle_file(&t) else { return 0 };
            let object = create(class("NSImage"));
            if !load_file(&f, object) {
                objc_release(object);
                return 0;
            }
            ivars::<Image>(object).name.set(n);
            ivars::<Image>(object).template.set(t.ends_with("Template"));
            L.lock().unwrap().push((t, object));
            object
        }

        + "imageWithSystemSymbolName:accessibilityDescription:" "@@:@@"
        fn(me: Id, s: Sel, n: Id, d: Id) -> Id {
            crate::partly!("NSImage: Apple's symbol pictures are not available");
            0
        }

        + "imageWithSize:flipped:drawingHandler:" "@@:{CGSize=dd}c@?"
        fn(me: Id, s: Sel, z: Size, flip: i8, b: Id) -> Id {
            let o = new("NSImage");
            let i = ivars::<Image>(o);
            i.size.set(z);
            i.flip.set(flip != 0);
            i.block.adopt(msg!(b, "copy", () -> Id));
            o
        }

        - "initWithSize:" "@@:{CGSize=dd}"
        fn(me: Id, s: Sel, z: Size) -> Id {
            ivars::<Image>(me).size.set(z);
            me
        }

        - "initWithContentsOfFile:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            if load_file(&text(p), me) {
                me
            } else {
                objc_release(me);
                0
            }
        }

        - "initByReferencingFile:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            if load_file(&text(p), me) {
                me
            } else {
                objc_release(me);
                0
            }
        }

        - "initWithContentsOfURL:" "@@:@"
        fn(me: Id, s: Sel, u: Id) -> Id {
            if load_file(&text(msg!(u, "path", () -> Id)), me) {
                me
            } else {
                objc_release(me);
                0
            }
        }

        - "initWithData:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            if d != 0 && load(foundation::bytes(d), 1.0, me) {
                me
            } else {
                objc_release(me);
                0
            }
        }

        - "initWithCGImage:size:" "@@:^{CGImage=}{CGSize=dd}"
        fn(me: Id, s: Sel, i: Id, z: Size) -> Id {
            let Some(picture) = cg::picture(i) else {
                objc_release(me);
                return 0;
            };
            let image = ivars::<Image>(me);
            image.size.set(if z.w <= 0.0 {
                Size {
                    w: picture.w as f64,
                    h: picture.h as f64,
                }
            } else {
                z
            });
            let object = msg!(
                msg!(class("NSBitmapImageRep"), "alloc", () -> Id),
                "initWithCGImage:",
                (Id) -> Id,
                i
            );
            image.reps.borrow_mut().push(Own::new(objc_autorelease(object)));
            me
        }

        - "isValid" "c@:"
        fn(me: Id, s: Sel) -> bool {
            let i = ivars::<Image>(me);
            i.block.get() != 0 || !i.reps.borrow().is_empty()
        }

        - "addRepresentation:" "v@:@"
        fn(me: Id, s: Sel, r: Id) {
            if r == 0 {
                return;
            }
            let i = ivars::<Image>(me);
            if i.size.get().w <= 0.0 {
                i.size.set(msg!(r, "size", () -> Size));
            }
            i.reps.borrow_mut().push(Own::new(r));
        }

        - "removeRepresentation:" "v@:@"
        fn(me: Id, s: Sel, r: Id) {
            ivars::<Image>(me).reps.borrow_mut().retain(|x| x.get() != r);
        }

        - "representations" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let reps: Vec<Id> = ivars::<Image>(me)
                .reps
                .borrow()
                .iter()
                .map(|r| r.get())
                .collect();
            list_of(&reps)
        }

        - "setName:" "c@:@"
        fn(me: Id, s: Sel, n: Id) -> bool {
            ivars::<Image>(me).name.set(n);
            true
        }

        - "CGImageForProposedRect:context:hints:" "^{CGImage=}@:^{CGRect={CGPoint=dd}{CGSize=dd}}@@"
        fn(me: Id, s: Sel, r: usize, c: Id, h: Id) -> Id {
            picture(me, 1.0).map_or(0, |p| objc_autorelease(cg::image((*p).clone())))
        }

        - "TIFFRepresentation" "@@:"
        fn(me: Id, s: Sel) -> Id {
            crate::partly!("NSImage: TIFF data is replaced by PNG data");
            picture(me, 1.0).map_or(0, |p| foundation::data(&codec::to_png(&p)))
        }

        - "drawInRect:" "v@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) {
            draw_image(me, r, 1.0)
        }

        - "drawInRect:fromRect:operation:fraction:" "v@:{CGRect={CGPoint=dd}{CGSize=dd}}{CGRect={CGPoint=dd}{CGSize=dd}}Qd"
        fn(me: Id, s: Sel, r: Rect, from: Rect, op: usize, f: f64) {
            if from.w > 0.0 && from.size() != ivars::<Image>(me).size.get() {
                crate::partly!("NSImage: drawing a part of a picture draws all of it");
            }
            draw_image(me, r, f)
        }

        - "drawAtPoint:fromRect:operation:fraction:" "v@:{CGPoint=dd}{CGRect={CGPoint=dd}{CGSize=dd}}Qd"
        fn(me: Id, s: Sel, p: Point, from: Rect, op: usize, f: f64) {
            let size = ivars::<Image>(me).size.get();
            draw_image(
                me,
                Rect {
                    x: p.x,
                    y: p.y,
                    w: size.w,
                    h: size.h,
                },
                f,
            )
        }

        - "lockFocus" "v@:"
        fn(me: Id, s: Sel) {
            let i = ivars::<Image>(me);
            let z = i.size.get();
            let c = cg::context(z.w.ceil().max(1.0) as i32, z.h.ceil().max(1.0) as i32, 1.0);
            FOCUS.with_borrow_mut(|f| f.push(c));
        }

        - "unlockFocus" "v@:"
        fn(me: Id, s: Sel) {
            if let Some(object) = FOCUS.with_borrow_mut(|f| f.pop()) {
                let i = objc_autorelease(cg::CGBitmapContextCreateImage(object));
                objc_release(object);
                if let Some(picture) = cg::picture(i) {
                    ivars::<Image>(me)
                        .reps
                        .borrow_mut()
                        .push(Own::new(rep((*picture).clone())));
                }
            }
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            let o = create(class("NSImage"));
            let (image, b) = (ivars::<Image>(me), ivars::<Image>(o));
            b.size.set(image.size.get());
            *b.reps.borrow_mut() = image.reps.borrow().clone();
            b.block.set(image.block.get());
            b.flip.set(image.flip.get());
            b.template.set(image.template.get());
            o
        }
    }

    class NSCursor: NSObject [Pointer] {
        + "currentCursor" "@@:"
        fn(me: Id, s: Sel) -> Id {
            STACK
                .with_borrow(|s| s.last().map(|x| x.get()))
                .unwrap_or_else(|| msg!(me, "arrowCursor", () -> Id))
        }

        + "currentSystemCursor" "@@:"
        fn(me: Id, s: Sel) -> Id {
            msg!(me, "currentCursor", () -> Id)
        }

        + "hide" "v@:"
        fn(me: Id, s: Sel) {
            ui::with(|u| {
                u.hides += 1;
                u.update_cursor()
            })
        }

        + "unhide" "v@:"
        fn(me: Id, s: Sel) {
            ui::with(|u| {
                u.hides = (u.hides - 1).max(0);
                u.update_cursor()
            })
        }

        + "setHiddenUntilMouseMoves:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {}

        + "pop" "v@:"
        fn(me: Id, s: Sel) {
            let old = STACK.with_borrow_mut(|objects| {
                if objects.len() > 1 {
                    objects.pop();
                }
                objects.last().map(|x| x.clone())
            });
            if let Some(o) = old {
                use_cursor(o.get());
            }
        }

        - "initWithImage:hotSpot:" "@@:@{CGPoint=dd}"
        fn(me: Id, s: Sel, i: Id, p: Point) -> Id {
            let pointer = ivars::<Pointer>(me);
            pointer.image.set(i);
            pointer.hot.set(p);
            me
        }

        - "image" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Pointer>(me).image.get()
        }

        - "hotSpot" "{CGPoint=dd}@:"
        fn(me: Id, s: Sel) -> Point {
            ivars::<Pointer>(me).hot.get()
        }

        - "set" "v@:"
        fn(me: Id, s: Sel) {
            use_cursor(me)
        }

        - "push" "v@:"
        fn(me: Id, s: Sel) {
            STACK.with_borrow_mut(|s| {
                let l = s.last().cloned().unwrap_or_default();
                s.push(l);
            });
            use_cursor(me)
        }

        - "pop" "v@:"
        fn(me: Id, s: Sel) {
            msg!(class("NSCursor"), "pop", () -> ())
        }
    }

    class NSGraphicsContext: NSObject [Graphics] {
        + "currentContext" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let target = view::target();
            if target == 0 {
                return 0;
            }
            let o = new("NSGraphicsContext");
            ivars::<Graphics>(o).0.set(target);
            o
        }

        + "graphicsContextWithCGContext:flipped:" "@@:^{CGContext=}c"
        fn(me: Id, s: Sel, c: Id, f: i8) -> Id {
            let o = new("NSGraphicsContext");
            ivars::<Graphics>(o).0.set(c);
            ivars::<Graphics>(o).1.set(f != 0);
            o
        }

        + "setCurrentContext:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            let context = if o == 0 { 0 } else { ivars::<Graphics>(o).0.get() };
            view::choose_target(Some(context));
        }

        + "saveGraphicsState" "v@:"
        fn(me: Id, s: Sel) {
            view::keep_target();
            cg::CGContextSaveGState(view::target())
        }

        + "restoreGraphicsState" "v@:"
        fn(me: Id, s: Sel) {
            view::kept_target();
            cg::CGContextRestoreGState(view::target())
        }

        - "saveGraphicsState" "v@:"
        fn(me: Id, s: Sel) {
            cg::CGContextSaveGState(ivars::<Graphics>(me).0.get())
        }

        - "restoreGraphicsState" "v@:"
        fn(me: Id, s: Sel) {
            cg::CGContextRestoreGState(ivars::<Graphics>(me).0.get())
        }

        - "CGContext" "^{CGContext=}@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Graphics>(me).0.get()
        }

        - "graphicsPort" "^v@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Graphics>(me).0.get()
        }

        - "isFlipped" "c@:"
        fn(me: Id, s: Sel) -> bool {
            ivars::<Graphics>(me).1.get()
        }

        - "setImageInterpolation:" "v@:Q"
        fn(me: Id, s: Sel, k: usize) {}

        - "setShouldAntialias:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {}

        - "setCompositingOperation:" "v@:Q"
        fn(me: Id, s: Sel, k: usize) {}
    }
}

thread_local! {
    static FOCUS: RefCell<Vec<Id>> = const { RefCell::new(vec![]) };
}

pub fn focused() -> Id {
    FOCUS.with_borrow(|f| f.last().copied().unwrap_or(0))
}

pub unsafe fn draw_image(o: Id, r: Rect, alpha: f64) {
    draw(o, r, alpha, None)
}

pub unsafe fn draw_icon(object: Id, rect: Rect, alpha: f64, tint: Id) {
    let ink = try_ivars::<Image>(object)
        .is_some_and(|i| i.template.get())
        .then(|| cg::value(tint).unwrap_or(label()));
    draw(object, rect, alpha, ink)
}

unsafe fn draw(object: Id, rect: Rect, alpha: f64, ink: Option<Rgba>) {
    let mut k = 1.0;
    let mut up = true;
    view::on_target(|s, _| {
        k = s.matrix.scale();
        up = s.matrix.d < 0.0;
    });
    if let Some(p) = picture(object, k) {
        let own = ink.map(|c| {
            p.pixels
                .iter()
                .map(|q| {
                    let a = (q >> 24) as f64 * c[3];
                    let part = |v: f64| (v * a).round() as u32;
                    part(1.0) << 24 | part(c[0]) << 16 | part(c[1]) << 8 | part(c[2])
                })
                .collect::<Vec<u32>>()
        });
        view::on_target(|state, canvas| {
            let mut s = state.clone();
            s.alpha *= alpha;
            s.image(
                canvas,
                own.as_deref().unwrap_or(&p.pixels),
                p.w,
                p.h,
                rect,
                up,
            );
        });
    }
}

mod c {
    use super::*;

    crate::apis_c! {
        fn NSRectFill(rect: Rect) {
            view::on_target(|state, canvas| {
                crate::mac::graphics::draw::State {
                    copy: true,
                    ..state.clone()
                }
                .fill(canvas, &Path::rect(rect))
            })
        }

        fn NSRectFillUsingOperation(rect: Rect, op: usize) {
            view::on_target(|state, canvas| {
                crate::mac::graphics::draw::State {
                    copy: op == 1,
                    ..state.clone()
                }
                .fill(canvas, &Path::rect(rect))
            })
        }

        fn NSFrameRect(rect: Rect) {
            view::on_target(|state, canvas| {
                crate::mac::graphics::draw::State {
                    width: 1.0,
                    ..state.clone()
                }
                .stroke(canvas, &Path::rect(rect.inset(0.5, 0.5)))
            })
        }

        fn NSRectClip(r: Rect) {
            view::on_target(|s, t| s.clip(t, &Path::rect(r)))
        }
    }
}

pub fn list(v: &mut std::collections::HashMap<&'static str, usize>) {
    c::list(v);
}
