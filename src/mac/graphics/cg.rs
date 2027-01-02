use std::sync::Arc;

use super::codec::Pic;
use super::draw::*;
use super::*;
use crate::mac::appkit::base::*;
use crate::util::*;
use crate::{msg, partly};

#[derive(Default)]
pub struct Space(Cell<usize>);

#[derive(Default)]
pub struct Color(pub Cell<Rgba>, Own);

#[derive(Default)]
pub struct Image {
    pub pic: RefCell<Arc<Pic>>,
    space: Own,
}

#[derive(Default)]
pub struct Provider(Own);

#[derive(Default)]
pub struct Context {
    mem: RefCell<Vec<u32>>,
    to: Cell<(usize, i32, i32, usize, [u8; 4], usize)>,
    pub state: RefCell<State>,
    old: RefCell<Vec<State>>,
    path: RefCell<Path>,
    info: Cell<(usize, usize, u32)>,
    space: Own,
}

crate::classes! {
    class __NSCFColorSpace: NSObject [Space] {}

    class __NSCFColor: NSObject [Color] {
        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            me == o || try_ivars::<Color>(o).is_some_and(|c| c.0.get() == ivars::<Color>(me).0.get())
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            ivars::<Color>(me)
                .0
                .get()
                .iter()
                .fold(0, |a, v| a.wrapping_mul(31) ^ v.to_bits() as usize)
        }
    }

    class __NSCFImage: NSObject [Image] {}

    class __NSCFDataProvider: NSObject [Provider] {}

    class __NSCFContext: NSObject [Context] {}

    class __NSCFTextRun: NSObject [()] {}
}

pub fn space(parts: usize) -> Id {
    static S: std::sync::OnceLock<[Id; 3]> = std::sync::OnceLock::new();
    let s = S.get_or_init(|| unsafe {
        [1, 3, 4].map(|n| {
            let o = create(class("__NSCFColorSpace"));
            ivars::<Space>(o).0.set(n);
            o
        })
    });
    s[match parts {
        1 => 0,
        4 => 2,
        _ => 1,
    }]
}

unsafe fn parts(s: Id) -> usize {
    try_ivars::<Space>(s).map_or(3, |s| s.0.get())
}

unsafe fn rgba(space: usize, c: *const f64) -> Rgba {
    let v = |i| *c.add(i);
    match space {
        1 => [v(0), v(0), v(0), v(1)],
        4 => {
            let k = 1.0 - v(3);
            [(1.0 - v(0)) * k, (1.0 - v(1)) * k, (1.0 - v(2)) * k, v(4)]
        }
        _ => [v(0), v(1), v(2), v(3)],
    }
}

pub unsafe fn color(rgba: Rgba) -> Id {
    let o = create(class("__NSCFColor"));
    ivars::<Color>(o).0.set(rgba);
    ivars::<Color>(o).1.set(space(3));
    o
}

pub unsafe fn value(object: Id) -> Option<Rgba> {
    if let Some(c) = try_ivars::<Color>(object) {
        return Some(c.0.get());
    }
    if responds(object, "CGColor") {
        return try_ivars::<Color>(msg!(object, "CGColor", () -> Id)).map(|c| c.0.get());
    }
    None
}

pub unsafe fn image(picture: impl Into<Arc<Pic>>) -> Id {
    let o = create(class("__NSCFImage"));
    *ivars::<Image>(o).pic.borrow_mut() = picture.into();
    o
}

pub unsafe fn picture(o: Id) -> Option<Arc<Pic>> {
    try_ivars::<Image>(o).map(|i| i.pic.borrow().clone())
}

unsafe fn data(p: *const u8, count: usize) -> Id {
    msg!(
        class("NSData"),
        "dataWithBytes:length:",
        (*const u8, usize) -> Id,
        p,
        count
    )
}

fn layout(info: u32, bits: usize) -> ([u8; 4], bool, bool) {
    if bits <= 8 {
        return if info & 31 == 7 {
            ([4, 4, 4, 0], false, true)
        } else {
            ([0, 0, 0, 4], false, false)
        };
    }
    let (alpha, mult, first) = match info & 31 {
        1 => (true, true, false),
        2 => (true, true, true),
        3 => (true, false, false),
        4 => (true, false, true),
        6 => (false, false, true),
        _ => (false, false, false),
    };
    if bits == 24 {
        return ([0, 1, 2, 4], false, false);
    }
    let o = if first { [1, 2, 3, 0] } else { [0, 1, 2, 3] };
    let o = if info & 0x7000 == 0x2000 {
        o.map(|v| 3 - v)
    } else {
        o
    };
    (
        [o[0], o[1], o[2], if alpha { o[3] } else { 4 }],
        mult,
        alpha,
    )
}

pub unsafe fn from_memory(b: usize, w: i32, h: i32, bits: usize, stride: usize, info: u32) -> Pic {
    let (o, mult, alpha) = layout(info, bits);
    let n = (bits / 8).max(1);
    let mut picture = Pic {
        opaque: !alpha,
        ..Pic::new(w, h)
    };
    for y in 0..h as usize {
        for x in 0..w as usize {
            let q = b + y * stride + x * n;
            let v = |index: usize| {
                if o[index] == 4 {
                    if index == 3 {
                        255
                    } else {
                        0
                    }
                } else {
                    read_at::<u8>(q + o[index] as usize) as u32
                }
            };
            let a = v(3);
            let m = |c: u32| {
                if mult || a == 255 {
                    c
                } else {
                    (c * a + 127) / 255
                }
            };
            picture.pixels[y * w as usize + x] = a << 24 | m(v(0)) << 16 | m(v(1)) << 8 | m(v(2));
        }
    }
    picture
}

impl Context {
    fn canvas(&self) -> Canvas {
        let (pointer, w, h, stride, order, size) = self.to.get();
        Canvas {
            pixels: pointer as *mut u8,
            w,
            h,
            stride,
            order,
            size,
        }
    }
}

pub unsafe fn context(w: i32, h: i32, scale: f64) -> Id {
    let o = create(class("__NSCFContext"));
    let context = ivars::<Context>(o);
    *context.mem.borrow_mut() = vec![0; (w * h) as usize];
    let mem = context.mem.borrow_mut().as_mut_ptr() as usize;
    context.to.set((mem, w, h, w as usize * 4, [2, 1, 0, 3], 4));
    context.state.borrow_mut().matrix = Matrix {
        a: scale,
        b: 0.0,
        c: 0.0,
        d: -scale,
        x: 0.0,
        y: h as f64,
    };
    context.info.set((8, 32, 0x2002));
    context.space.set(space(3));
    o
}

pub unsafe fn pixels(o: Id) -> Vec<u32> {
    std::mem::take(&mut *ivars::<Context>(o).mem.borrow_mut())
}

pub unsafe fn with<T>(object: Id, f: impl FnOnce(&mut State, &Canvas) -> T) -> Option<T> {
    let context = try_ivars::<Context>(object)?;
    let canvas = context.canvas();
    if canvas.w <= 0 || canvas.h <= 0 || canvas.pixels.is_null() {
        return None;
    }
    Some(f(&mut context.state.borrow_mut(), &canvas))
}

unsafe fn path(object: Id, f: impl FnOnce(&mut Path)) {
    if let Some(c) = try_ivars::<Context>(object) {
        f(&mut c.path.borrow_mut());
    }
}

unsafe fn paint(object: Id, fill: bool, line: bool, even: bool) {
    let Some(context) = try_ivars::<Context>(object) else {
        return;
    };
    let path = std::mem::take(&mut *context.path.borrow_mut());
    with(object, |state, canvas| {
        let old = std::mem::replace(&mut state.even, even);
        if fill {
            state.fill(canvas, &path);
        }
        if line {
            state.stroke(canvas, &path);
        }
        state.even = old;
    });
}

fn around(rect: Rect, b: Rect) -> Rect {
    let (x, y) = (rect.x.min(b.x), rect.y.min(b.y));
    Rect {
        x,
        y,
        w: (rect.x + rect.w).max(b.x + b.w) - x,
        h: (rect.y + rect.h).max(b.y + b.h) - y,
    }
}

const NULL: Rect = Rect {
    x: f64::INFINITY,
    y: f64::INFINITY,
    w: 0.0,
    h: 0.0,
};

fn common(rect: Rect, b: Rect) -> Rect {
    let (a, b) = (straight(rect), straight(b));
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let (w, h) = (
        (a.x + a.w).min(b.x + b.w) - x,
        (a.y + a.h).min(b.y + b.h) - y,
    );
    if w < 0.0 || h < 0.0 {
        NULL
    } else {
        Rect { x, y, w, h }
    }
}

fn straight(rect: Rect) -> Rect {
    Rect {
        x: rect.x + rect.w.min(0.0),
        y: rect.y + rect.h.min(0.0),
        w: rect.w.abs(),
        h: rect.h.abs(),
    }
}

crate::apis_c! {
    fn CGColorSpaceCreateDeviceRGB() -> Id {
        objc_retain(space(3))
    }

    fn CGColorSpaceCreateDeviceGray() -> Id {
        objc_retain(space(1))
    }

    fn CGColorSpaceCreateDeviceCMYK() -> Id {
        objc_retain(space(4))
    }

    fn CGColorSpaceCreateWithName(n: Id) -> Id {
        objc_retain(space(if text(n).contains("Gray") { 1 } else { 3 }))
    }

    fn CGColorSpaceRetain(o: Id) -> Id {
        objc_retain(o)
    }

    fn CGColorSpaceRelease(o: Id) {
        objc_release(o)
    }

    fn CGColorSpaceGetNumberOfComponents(o: Id) -> usize {
        parts(o)
    }

    fn CGColorSpaceGetModel(o: Id) -> i32 {
        match parts(o) {
            1 => 0,
            4 => 2,
            _ => 1,
        }
    }

    fn CGColorCreate(s: Id, c: *const f64) -> Id {
        let o = color(rgba(parts(s), c));
        ivars::<Color>(o).1.set(s);
        o
    }

    fn CGColorCreateGenericRGB(r: f64, g: f64, b: f64, a: f64) -> Id {
        color([r, g, b, a])
    }

    fn CGColorCreateSRGB(r: f64, g: f64, b: f64, a: f64) -> Id {
        color([r, g, b, a])
    }

    fn CGColorCreateGenericGray(v: f64, a: f64) -> Id {
        color([v, v, v, a])
    }

    fn CGColorCreateCopyWithAlpha(o: Id, a: f64) -> Id {
        let mut c = value(o).unwrap_or_default();
        c[3] = a;
        color(c)
    }

    fn CGColorRetain(o: Id) -> Id {
        objc_retain(o)
    }

    fn CGColorRelease(o: Id) {
        objc_release(o)
    }

    fn CGColorGetTypeID() -> usize {
        type_id("__NSCFColor")
    }

    fn CGColorGetAlpha(o: Id) -> f64 {
        value(o).map_or(0.0, |c| c[3])
    }

    fn CGColorGetNumberOfComponents(o: Id) -> usize {
        if o == 0 {
            0
        } else {
            4
        }
    }

    fn CGColorGetComponents(o: Id) -> usize {
        try_ivars::<Color>(o).map_or(0, |c| c.0.as_ptr() as usize)
    }

    fn CGColorGetColorSpace(o: Id) -> Id {
        if o == 0 {
            0
        } else {
            space(3)
        }
    }

    fn CGColorEqualToColor(a: Id, b: Id) -> bool {
        a == b || value(a).is_some() && value(a) == value(b)
    }

    fn CGColorGetConstantColor(n: Id) -> Id {
        static C: std::sync::OnceLock<[Id; 3]> = std::sync::OnceLock::new();
        let c = C.get_or_init(|| [[1.0; 4], [0.0, 0.0, 0.0, 1.0], [0.0; 4]].map(|c| color(c)));
        match text(n).as_str() {
            "kCGColorWhite" => c[0],
            "kCGColorBlack" => c[1],
            "kCGColorClear" => c[2],
            _ => 0,
        }
    }

    fn CGDataProviderCreateWithCFData(d: Id) -> Id {
        if d == 0 {
            return 0;
        }
        let o = create(class("__NSCFDataProvider"));
        ivars::<Provider>(o).0.set(d);
        o
    }

    fn CGDataProviderCreateWithData(ctx: usize, p: *const u8, n: usize, done: usize) -> Id {
        let o = create(class("__NSCFDataProvider"));
        ivars::<Provider>(o).0.set(data(p, n));
        if done != 0 {
            std::mem::transmute::<usize, unsafe extern "C" fn(usize, *const u8, usize)>(done)(
                ctx, p, n,
            );
        }
        o
    }

    fn CGDataProviderCopyData(o: Id) -> Id {
        try_ivars::<Provider>(o).map_or(0, |p| objc_retain(p.0.get()))
    }

    fn CGDataProviderRetain(o: Id) -> Id {
        objc_retain(o)
    }

    fn CGDataProviderRelease(o: Id) {
        objc_release(o)
    }

    fn CGImageCreate(
        w: usize,
        h: usize,
        bits: usize,
        depth: usize,
        stride: usize,
        s: Id,
        info: u32,
        from: Id,
        decode: usize,
        smooth: bool,
        intent: i32,
    ) -> Id {
        let Some(object) = try_ivars::<Provider>(from).map(|p| p.0.get()) else {
            return 0;
        };
        let (b, n) = (
            msg!(object, "bytes", () -> usize),
            msg!(object, "length", () -> usize),
        );
        if bits != 8
            || !matches!(depth, 8 | 24 | 32)
            || w == 0
            || h == 0
            || w > 1 << 15
            || h > 1 << 15
            || stride < w * depth / 8
            || n < stride * (h - 1) + w * depth / 8
        {
            partly!(
                "CGImageCreate knows 8 bits per color only (asked for {w}x{h}, {bits}/{depth} \
                 bits)"
            );
            return 0;
        }
        let o = image(from_memory(b, w as i32, h as i32, depth, stride, info));
        ivars::<Image>(o).space.set(s);
        o
    }

    fn CGImageCreateWithPNGDataProvider(from: Id, decode: usize, smooth: bool, intent: i32) -> Id {
        let object = try_ivars::<Provider>(from).map_or(0, |p| p.0.get());
        if object == 0 {
            return 0;
        }
        codec::png(std::slice::from_raw_parts(
            msg!(object, "bytes", () -> *const u8),
            msg!(object, "length", () -> usize),
        ))
        .map_or(0, |p| image(p))
    }

    fn CGImageCreateWithImageInRect(o: Id, r: Rect) -> Id {
        let Some(p) = picture(o) else { return 0 };
        let rect = common(
            r,
            Rect {
                x: 0.0,
                y: 0.0,
                w: p.w as f64,
                h: p.h as f64,
            },
        );
        let (x, y, w, h) = (rect.x as i32, rect.y as i32, rect.w as i32, rect.h as i32);
        if w <= 0 || h <= 0 {
            return 0;
        }
        let mut picture = Pic {
            opaque: p.opaque,
            ..Pic::new(w, h)
        };
        for k in 0..h {
            let s = ((y + k) * p.w + x) as usize;
            picture.pixels[(k * w) as usize..((k + 1) * w) as usize]
                .copy_from_slice(&p.pixels[s..s + w as usize]);
        }
        image(picture)
    }

    fn CGImageRetain(o: Id) -> Id {
        objc_retain(o)
    }

    fn CGImageRelease(o: Id) {
        objc_release(o)
    }

    fn CGImageGetTypeID() -> usize {
        type_id("__NSCFImage")
    }

    fn CGImageGetWidth(o: Id) -> usize {
        picture(o).map_or(0, |p| p.w as usize)
    }

    fn CGImageGetHeight(o: Id) -> usize {
        picture(o).map_or(0, |p| p.h as usize)
    }

    fn CGImageGetBitsPerComponent(o: Id) -> usize {
        8
    }

    fn CGImageGetBitsPerPixel(o: Id) -> usize {
        32
    }

    fn CGImageGetBytesPerRow(o: Id) -> usize {
        picture(o).map_or(0, |p| p.w as usize * 4)
    }

    fn CGImageGetAlphaInfo(o: Id) -> u32 {
        picture(o).map_or(0, |p| if p.opaque { 6 } else { 2 })
    }

    fn CGImageGetBitmapInfo(o: Id) -> u32 {
        CGImageGetAlphaInfo(o) | 0x2000
    }

    fn CGImageGetColorSpace(o: Id) -> Id {
        try_ivars::<Image>(o).map_or(0, |i| {
            if i.space.get() != 0 {
                i.space.get()
            } else {
                space(3)
            }
        })
    }

    fn CGImageGetDataProvider(o: Id) -> Id {
        let Some(p) = picture(o) else { return 0 };
        let d = CGDataProviderCreateWithCFData(data(p.pixels.as_ptr() as *const u8, p.pixels.len() * 4));
        objc_autorelease(d)
    }

    fn CGBitmapContextCreate(
        p: usize,
        w: usize,
        h: usize,
        bits: usize,
        stride: usize,
        s: Id,
        info: u32,
    ) -> Id {
        let depth = if parts(s) == 1 || info & 31 == 7 {
            8
        } else {
            32
        };
        if bits != 8
            || w == 0
            || h == 0
            || w > 1 << 15
            || h > 1 << 15
            || stride != 0 && stride < w * depth / 8
            || matches!(info & 31, 3 | 4)
        {
            partly!(
                "CGBitmapContextCreate cannot draw on this kind of memory ({bits} bits, info \
                 {info:#x})"
            );
            return 0;
        }
        let (o, _, _) = layout(info, depth);
        let c = context(1, 1, 1.0);
        let context = ivars::<Context>(c);
        let stride = if stride == 0 { w * depth / 8 } else { stride };
        let p = if p != 0 {
            p
        } else {
            let mut m = context.mem.borrow_mut();
            *m = vec![0; (stride * h).div_ceil(4)];
            m.as_mut_ptr() as usize
        };
        context.to.set((p, w as i32, h as i32, stride, o, depth / 8));
        context.info.set((8, depth, info));
        context.space.set(s);
        context.state.borrow_mut().matrix = Matrix {
            d: -1.0,
            y: h as f64,
            ..Matrix::ONE
        };
        c
    }

    fn CGBitmapContextCreateWithData(
        p: usize,
        w: usize,
        h: usize,
        bits: usize,
        stride: usize,
        s: Id,
        info: u32,
        done: usize,
        ctx: usize,
    ) -> Id {
        CGBitmapContextCreate(p, w, h, bits, stride, s, info)
    }

    fn CGBitmapContextCreateImage(o: Id) -> Id {
        let Some(context) = try_ivars::<Context>(o) else {
            return 0;
        };
        let (p, w, h, stride, _, _) = context.to.get();
        let (_, depth, info) = context.info.get();
        image(from_memory(p, w, h, depth, stride, info))
    }

    fn CGBitmapContextGetData(o: Id) -> usize {
        try_ivars::<Context>(o).map_or(0, |c| c.to.get().0)
    }

    fn CGBitmapContextGetWidth(o: Id) -> usize {
        try_ivars::<Context>(o).map_or(0, |c| c.to.get().1 as usize)
    }

    fn CGBitmapContextGetHeight(o: Id) -> usize {
        try_ivars::<Context>(o).map_or(0, |c| c.to.get().2 as usize)
    }

    fn CGBitmapContextGetBytesPerRow(o: Id) -> usize {
        try_ivars::<Context>(o).map_or(0, |c| c.to.get().3)
    }

    fn CGBitmapContextGetBitsPerPixel(o: Id) -> usize {
        try_ivars::<Context>(o).map_or(0, |c| c.info.get().1)
    }

    fn CGBitmapContextGetBitmapInfo(o: Id) -> u32 {
        try_ivars::<Context>(o).map_or(0, |c| c.info.get().2)
    }

    fn CGBitmapContextGetColorSpace(o: Id) -> Id {
        try_ivars::<Context>(o).map_or(0, |c| c.space.get())
    }

    fn CGContextRetain(o: Id) -> Id {
        objc_retain(o)
    }

    fn CGContextRelease(o: Id) {
        objc_release(o)
    }

    fn CGContextFlush(o: Id) {}

    fn CGContextSaveGState(o: Id) {
        if let Some(c) = try_ivars::<Context>(o) {
            let s = c.state.borrow().clone();
            c.old.borrow_mut().push(s);
        }
    }

    fn CGContextRestoreGState(o: Id) {
        if let Some(context) = try_ivars::<Context>(o) {
            if let Some(s) = context.old.borrow_mut().pop() {
                *context.state.borrow_mut() = s;
            }
        }
    }

    fn CGContextConcatCTM(o: Id, m: Matrix) {
        with(o, |s, _| s.matrix = m.then(&s.matrix));
    }

    fn CGContextTranslateCTM(o: Id, x: f64, y: f64) {
        with(o, |s, _| s.matrix = Matrix::moved(x, y).then(&s.matrix));
    }

    fn CGContextScaleCTM(o: Id, x: f64, y: f64) {
        with(o, |s, _| s.matrix = Matrix::scaled(x, y).then(&s.matrix));
    }

    fn CGContextRotateCTM(o: Id, a: f64) {
        with(o, |s, _| s.matrix = CGAffineTransformMakeRotation(a).then(&s.matrix));
    }

    fn CGContextGetCTM(o: Id) -> Matrix {
        with(o, |state, canvas| {
            state.matrix.then(&Matrix {
                d: -1.0,
                y: canvas.h as f64,
                ..Matrix::ONE
            })
        })
        .unwrap_or(Matrix::ONE)
    }

    fn CGContextSetAlpha(o: Id, a: f64) {
        with(o, |s, _| s.alpha = a);
    }

    fn CGContextSetBlendMode(o: Id, m: i32) {
        if m != 0 && m != 17 {
            partly!("drawing: blend mode {m} is treated as normal");
        }
        with(o, |s, _| s.copy = m == 17);
    }

    fn CGContextSetInterpolationQuality(o: Id, q: i32) {}

    fn CGContextSetShouldAntialias(o: Id, on: bool) {}

    fn CGContextSetLineWidth(o: Id, w: f64) {
        with(o, |s, _| s.width = w);
    }

    fn CGContextSetFillColorSpace(o: Id, c: Id) {}

    fn CGContextSetStrokeColorSpace(o: Id, c: Id) {}

    fn CGContextSetRGBFillColor(o: Id, r: f64, g: f64, b: f64, a: f64) {
        with(o, |s, _| s.fill = [r, g, b, a]);
    }

    fn CGContextSetRGBStrokeColor(o: Id, r: f64, g: f64, b: f64, a: f64) {
        with(o, |s, _| s.stroke = [r, g, b, a]);
    }

    fn CGContextSetGrayFillColor(o: Id, v: f64, a: f64) {
        with(o, |s, _| s.fill = [v, v, v, a]);
    }

    fn CGContextSetGrayStrokeColor(o: Id, v: f64, a: f64) {
        with(o, |s, _| s.stroke = [v, v, v, a]);
    }

    fn CGContextSetFillColorWithColor(o: Id, c: Id) {
        if let Some(c) = value(c) {
            with(o, |s, _| s.fill = c);
        }
    }

    fn CGContextSetStrokeColorWithColor(o: Id, c: Id) {
        if let Some(c) = value(c) {
            with(o, |s, _| s.stroke = c);
        }
    }

    fn CGContextFillRect(o: Id, r: Rect) {
        with(o, |s, t| s.fill(t, &Path::rect(r)));
    }

    fn CGContextFillRects(o: Id, r: *const Rect, n: usize) {
        for i in 0..n {
            CGContextFillRect(o, *r.add(i));
        }
    }

    fn CGContextClearRect(o: Id, rect: Rect) {
        with(o, |state, canvas| {
            State {
                copy: true,
                fill: [0.0; 4],
                ..state.clone()
            }
            .fill(canvas, &Path::rect(rect))
        });
    }

    fn CGContextStrokeRect(o: Id, r: Rect) {
        with(o, |s, t| s.stroke(t, &Path::rect(r)));
    }

    fn CGContextStrokeRectWithWidth(o: Id, rect: Rect, w: f64) {
        with(o, |state, canvas| {
            State {
                width: w,
                ..state.clone()
            }
            .stroke(canvas, &Path::rect(rect))
        });
    }

    fn CGContextFillEllipseInRect(o: Id, r: Rect) {
        with(o, |s, t| s.fill(t, &Path::oval(r)));
    }

    fn CGContextStrokeEllipseInRect(o: Id, r: Rect) {
        with(o, |s, t| s.stroke(t, &Path::oval(r)));
    }

    fn CGContextBeginPath(o: Id) {
        path(o, |p| p.0.clear())
    }

    fn CGContextMoveToPoint(o: Id, x: f64, y: f64) {
        path(o, |p| p.0.push(Step::Move(Point { x, y })))
    }

    fn CGContextAddLineToPoint(o: Id, x: f64, y: f64) {
        path(o, |p| p.0.push(Step::Line(Point { x, y })))
    }

    fn CGContextAddCurveToPoint(o: Id, a: f64, b: f64, c: f64, d: f64, x: f64, y: f64) {
        path(o, |path| {
            path.0.push(Step::Curve(
                Point { x: a, y: b },
                Point { x: c, y: d },
                Point { x, y },
            ))
        })
    }

    fn CGContextAddRect(o: Id, r: Rect) {
        path(o, |p| p.0.extend(Path::rect(r).0))
    }

    fn CGContextAddEllipseInRect(o: Id, r: Rect) {
        path(o, |p| p.0.extend(Path::oval(r).0))
    }

    fn CGContextClosePath(o: Id) {
        path(o, |p| p.0.push(Step::Close))
    }

    fn CGContextFillPath(o: Id) {
        paint(o, true, false, false)
    }

    fn CGContextEOFillPath(o: Id) {
        paint(o, true, false, true)
    }

    fn CGContextStrokePath(o: Id) {
        paint(o, false, true, false)
    }

    fn CGContextDrawPath(o: Id, mode: i32) {
        paint(o, mode != 2, mode >= 2, mode == 1 || mode == 4)
    }

    fn CGContextClip(o: Id) {
        if let Some(c) = try_ivars::<Context>(o) {
            let p = std::mem::take(&mut *c.path.borrow_mut());
            with(o, |s, t| s.clip(t, &p));
        }
    }

    fn CGContextClipToRect(o: Id, r: Rect) {
        with(o, |s, t| s.clip(t, &Path::rect(r)));
    }

    fn CGContextDrawImage(o: Id, rect: Rect, i: Id) {
        if let Some(p) = picture(i) {
            with(o, |s, t| s.image(t, &p.pixels, p.w, p.h, rect, true));
        }
    }

    fn CGRectGetMinX(r: Rect) -> f64 {
        straight(r).x
    }

    fn CGRectGetMinY(r: Rect) -> f64 {
        straight(r).y
    }

    fn CGRectGetMidX(r: Rect) -> f64 {
        r.x + r.w / 2.0
    }

    fn CGRectGetMidY(r: Rect) -> f64 {
        r.y + r.h / 2.0
    }

    fn CGRectGetMaxX(r: Rect) -> f64 {
        let r = straight(r);
        r.x + r.w
    }

    fn CGRectGetMaxY(r: Rect) -> f64 {
        let r = straight(r);
        r.y + r.h
    }

    fn CGRectGetWidth(r: Rect) -> f64 {
        r.w.abs()
    }

    fn CGRectGetHeight(r: Rect) -> f64 {
        r.h.abs()
    }

    fn CGRectStandardize(r: Rect) -> Rect {
        straight(r)
    }

    fn CGRectIsNull(r: Rect) -> bool {
        r.x == f64::INFINITY || r.y == f64::INFINITY
    }

    fn CGRectIsEmpty(r: Rect) -> bool {
        r.w == 0.0 || r.h == 0.0 || r.x == f64::INFINITY
    }

    fn CGRectIsInfinite(r: Rect) -> bool {
        r.w >= f64::MAX
    }

    fn CGRectEqualToRect(a: Rect, b: Rect) -> bool {
        straight(a) == straight(b)
    }

    fn CGPointEqualToPoint(a: Point, b: Point) -> bool {
        a == b
    }

    fn CGSizeEqualToSize(a: Size, b: Size) -> bool {
        a == b
    }

    fn CGRectInset(r: Rect, x: f64, y: f64) -> Rect {
        let inset = straight(r).inset(x, y);
        if inset.w < 0.0 || inset.h < 0.0 {
            NULL
        } else {
            inset
        }
    }

    fn CGRectOffset(r: Rect, x: f64, y: f64) -> Rect {
        let rect = straight(r);
        Rect {
            x: rect.x + x,
            y: rect.y + y,
            ..rect
        }
    }

    fn CGRectIntegral(r: Rect) -> Rect {
        if CGRectIsNull(r) {
            return r;
        }
        let rect = straight(r);
        let (x, y) = (rect.x.floor(), rect.y.floor());
        Rect {
            x,
            y,
            w: (rect.x + rect.w).ceil() - x,
            h: (rect.y + rect.h).ceil() - y,
        }
    }

    fn CGRectUnion(a: Rect, b: Rect) -> Rect {
        if CGRectIsNull(a) {
            b
        } else if CGRectIsNull(b) {
            a
        } else {
            around(straight(a), straight(b))
        }
    }

    fn CGRectIntersection(a: Rect, b: Rect) -> Rect {
        common(a, b)
    }

    fn CGRectIntersectsRect(a: Rect, b: Rect) -> bool {
        let r = common(a, b);
        r.w > 0.0 && r.h > 0.0
    }

    fn CGRectContainsPoint(r: Rect, p: Point) -> bool {
        straight(r).has(p)
    }

    fn CGRectContainsRect(a: Rect, b: Rect) -> bool {
        around(straight(a), straight(b)) == straight(a)
    }

    fn CGAffineTransformMakeScale(x: f64, y: f64) -> Matrix {
        Matrix::scaled(x, y)
    }

    fn CGAffineTransformMakeTranslation(x: f64, y: f64) -> Matrix {
        Matrix::moved(x, y)
    }

    fn CGAffineTransformMakeRotation(a: f64) -> Matrix {
        let (s, c) = a.sin_cos();
        Matrix {
            a: c,
            b: s,
            c: -s,
            d: c,
            x: 0.0,
            y: 0.0,
        }
    }

    fn CGAffineTransformConcat(a: Matrix, b: Matrix) -> Matrix {
        a.then(&b)
    }

    fn CGAffineTransformScale(m: Matrix, x: f64, y: f64) -> Matrix {
        Matrix::scaled(x, y).then(&m)
    }

    fn CGAffineTransformTranslate(m: Matrix, x: f64, y: f64) -> Matrix {
        Matrix::moved(x, y).then(&m)
    }

    fn CGAffineTransformInvert(m: Matrix) -> Matrix {
        m.inverse().unwrap_or(m)
    }

    fn CGAffineTransformIsIdentity(m: Matrix) -> bool {
        m == Matrix::ONE
    }

    fn CGPointApplyAffineTransform(p: Point, m: Matrix) -> Point {
        m.apply(p)
    }

    fn CTFontGetTypeID() -> usize {
        type_id("NSFont")
    }

    fn CTRunGetTypeID() -> usize {
        type_id("__NSCFTextRun")
    }
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    let leak = |n: usize| Box::leak(vec![0f64; n].into_boxed_slice()).as_ptr() as usize;
    map.insert("CGPointZero", leak(2));
    map.insert("CGSizeZero", leak(2));
    map.insert("CGRectZero", leak(4));
    map.insert("CGRectNull", Box::leak(Box::new(NULL)) as *const _ as usize);
    map.insert(
        "CGAffineTransformIdentity",
        Box::leak(Box::new(Matrix::ONE)) as *const _ as usize,
    );
    string_constants(
        map,
        "kCGColorWhite kCGColorBlack kCGColorClear kCGColorSpaceSRGB kCGColorSpaceDisplayP3 \
         kCGColorSpaceExtendedSRGB kCGColorSpaceExtendedLinearSRGB kCGColorSpaceLinearSRGB \
         kCGColorSpaceGenericRGB kCGColorSpaceGenericGrayGamma2_2=kCGColorSpaceGenericGrayGamma2_2",
    );
}
