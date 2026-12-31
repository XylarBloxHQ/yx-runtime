use super::base::*;
use super::{ui, view, window};
use crate::mac::graphics::cg;
use crate::mac::graphics::draw::Path;
use crate::{partly, props};

pub struct Layer {
    pub bounds: Cell<Rect>,
    pub place: Cell<Point>,
    anchor: Cell<Point>,
    depth: Cell<f64>,
    contents: Own,
    back: Own,
    edge: Own,
    edge_width: Cell<f64>,
    corner: Cell<f64>,
    pub scale: Cell<f64>,
    hidden: Cell<bool>,
    opaque: Cell<bool>,
    alpha: Cell<f32>,
    clips: Cell<bool>,
    subs: RefCell<Vec<Id>>,
    up: Cell<Id>,
    delegate: Weak,
    gravity: Own,
    name: Own,
    mask: Cell<u32>,
    actions: Own,
    shadow: Cell<f32>,
    async_: Cell<bool>,
    turned: Cell<bool>,
    turn: Cell<[f64; 16]>,
}

const STRAIGHT: [f64; 16] = {
    let mut m = [0.0; 16];
    m[0] = 1.0;
    m[5] = 1.0;
    m[10] = 1.0;
    m[15] = 1.0;
    m
};

impl Default for Layer {
    fn default() -> Layer {
        Layer {
            bounds: Default::default(),
            place: Default::default(),
            anchor: Cell::new(Point { x: 0.5, y: 0.5 }),
            depth: Default::default(),
            contents: Own::default(),
            back: Own::default(),
            edge: Own::default(),
            edge_width: Default::default(),
            corner: Default::default(),
            scale: Cell::new(1.0),
            hidden: Default::default(),
            opaque: Default::default(),
            alpha: Cell::new(1.0),
            clips: Default::default(),
            subs: Default::default(),
            up: Default::default(),
            delegate: Weak::default(),
            gravity: Own::default(),
            name: Own::default(),
            mask: Default::default(),
            actions: Own::default(),
            shadow: Default::default(),
            async_: Default::default(),
            turned: Default::default(),
            turn: Cell::new(STRAIGHT),
        }
    }
}

fn layer_of(o: Id) -> &'static Layer {
    unsafe { ivars::<Layer>(o) }
}

pub fn frame(object: Id) -> Rect {
    let layer = layer_of(object);
    let (rect, point, a) = (layer.bounds.get(), layer.place.get(), layer.anchor.get());
    Rect {
        x: point.x - rect.w * a.x,
        y: point.y - rect.h * a.y,
        w: rect.w,
        h: rect.h,
    }
}

pub unsafe fn fit(object: Id, rect: Rect) {
    if frame(object) != rect {
        msg!(object, "setFrame:", (Rect) -> (), rect);
    }
}

pub unsafe fn set_scale(object: Id, k: f64) {
    if layer_of(object).scale.get() != k {
        msg!(object, "setContentsScale:", (f64) -> (), k);
    }
}

pub fn adopt(up: Id, object: Id) {
    if object != 0 {
        layer_of(object).up.set(up);
    }
}

pub fn part(object: Id) {
    if object != 0 {
        layer_of(object).up.set(0);
    }
}

pub unsafe fn draws(object: Id) -> bool {
    if object == 0 {
        return false;
    }
    let layer = layer_of(object);
    !layer.hidden.get()
        && (layer.contents.get() != 0
            || cg::value(layer.back.get()).is_some_and(|c| c[3] > 0.0)
            || layer.edge_width.get() > 0.0 && layer.edge.get() != 0
            || layer.subs.borrow().iter().any(|s| draws(*s)))
}

pub unsafe fn draw(object: Id, ctx: Id, rect: Rect, down: bool) {
    let layer = layer_of(object);
    if layer.hidden.get() || layer.alpha.get() <= 0.0 {
        return;
    }
    let shape = Path::rounded(rect, layer.corner.get());
    let pic = {
        let contents = layer.contents.get();
        let c = if is_kind(contents, "NSImage") {
            msg!(
                contents,
                "CGImageForProposedRect:context:hints:",
                (usize, Id, Id) -> Id,
                0,
                0,
                0
            )
        } else {
            contents
        };
        cg::picture(c)
    };
    cg::with(ctx, |state, canvas| {
        let mut s = state.clone();
        s.alpha *= layer.alpha.get() as f64;
        if let Some(c) = cg::value(layer.back.get()) {
            s.fill = c;
            s.fill(canvas, &shape);
        }
        if let Some(picture) = pic {
            let (w, h) = (
                picture.w as f64 / layer.scale.get(),
                picture.h as f64 / layer.scale.get(),
            );
            let fit = match text(layer.gravity.get()).as_str() {
                "resizeAspect" => (rect.w / w).min(rect.h / h),
                "resizeAspectFill" => (rect.w / w).max(rect.h / h),
                "center" => 1.0,
                _ => 0.0,
            };
            let r = if fit == 0.0 {
                rect
            } else {
                Rect {
                    x: rect.x + (rect.w - w * fit) / 2.0,
                    y: rect.y + (rect.h - h * fit) / 2.0,
                    w: w * fit,
                    h: h * fit,
                }
            };
            if layer.clips.get() {
                s.clip(canvas, &shape);
            }
            s.image(canvas, &picture.pixels, picture.w, picture.h, r, !down);
        }
        if layer.edge_width.get() > 0.0 {
            if let Some(value) = cg::value(layer.edge.get()) {
                let w = layer.edge_width.get();
                s.stroke = value;
                s.width = w;
                s.stroke(
                    canvas,
                    &Path::rounded(
                        rect.inset(w / 2.0, w / 2.0),
                        (layer.corner.get() - w / 2.0).max(0.0),
                    ),
                );
            }
        }
    });
    for s in layer.subs.borrow().clone() {
        let f = frame(s);
        let i = layer.bounds.get();
        draw(
            s,
            ctx,
            Rect {
                x: rect.x + f.x - i.x,
                y: rect.y + f.y - i.y,
                ..f
            },
            down,
        );
    }
}

unsafe fn dirty(object: Id) {
    let mut top = object;
    while layer_of(top).up.get() != 0 {
        top = layer_of(top).up.get();
    }
    let spots: Vec<Id> = view::SPOTS
        .lock()
        .unwrap()
        .iter()
        .filter(|s| s.layer == object || s.layer == top)
        .map(|s| s.win)
        .collect();
    for w in spots {
        window::dirty(w);
    }
}

unsafe fn insert(me: Id, object: Id, at: Option<usize>) {
    if object == 0 || object == me {
        return;
    }
    objc_retain(object);
    msg!(object, "removeFromSuperlayer", () -> ());
    {
        let mut v = layer_of(me).subs.borrow_mut();
        let n = v.len();
        v.insert(at.unwrap_or(n).min(n), object);
    }
    layer_of(object).up.set(me);
    dirty(me);
}

#[derive(Default)]
pub struct Timing([Cell<f32>; 4]);

pub struct Motion {
    path: Own,
    from: Own,
    to: Own,
    by: Own,
    curve: Own,
    fill: Own,
    values: Own,
    times: Own,
    parts: Own,
    delegate: Own,
    time: Cell<f64>,
    begin: Cell<f64>,
    offset: Cell<f64>,
    speed: Cell<f64>,
    repeats: Cell<f32>,
    back: Cell<bool>,
    stays: Cell<bool>,
}

impl Default for Motion {
    fn default() -> Motion {
        let o = Own::default;
        let c = Cell::new;
        Motion {
            path: o(),
            from: o(),
            to: o(),
            by: o(),
            curve: o(),
            fill: o(),
            values: o(),
            times: o(),
            parts: o(),
            delegate: o(),
            time: c(0.0),
            begin: c(0.0),
            offset: c(0.0),
            speed: c(1.0),
            repeats: Cell::new(0.0),
            back: Cell::new(false),
            stays: Cell::new(true),
        }
    }
}

props! { motions, CAAnimation, Motion {
    c "keyPath" "setKeyPath:" path Id,
    o "fromValue" "setFromValue:" from Id,
    o "toValue" "setToValue:" to Id,
    o "byValue" "setByValue:" by Id,
    o "timingFunction" "setTimingFunction:" curve Id,
    c "fillMode" "setFillMode:" fill Id,
    c "values" "setValues:" values Id,
    c "keyTimes" "setKeyTimes:" times Id,
    c "animations" "setAnimations:" parts Id,
    o "delegate" "setDelegate:" delegate Id,
    n "duration" "setDuration:" time f64,
    n "beginTime" "setBeginTime:" begin f64,
    n "timeOffset" "setTimeOffset:" offset f64,
    n "speed" "setSpeed:" speed f64,
    n "repeatCount" "setRepeatCount:" repeats f32,
    b "autoreverses" "setAutoreverses:" back bool,
    b "isRemovedOnCompletion" "setRemovedOnCompletion:" stays bool
} }

classes! {
    class CALayer: NSObject [Layer] {
        + "layer" "@@:"
        fn(me: Id, s: Sel) -> Id {
            objc_autorelease(msg!(msg!(me, "alloc", () -> Id), "init", () -> Id))
        }

        - "dealloc" "v@:"
        fn(me: Id, s: Sel) {
            for s in layer_of(me).subs.take() {
                layer_of(s).up.set(0);
                objc_release(s);
            }
            parent!("CALayer", me, "dealloc", () -> ())
        }

        - "bounds" "{CGRect={CGPoint=dd}{CGSize=dd}}@:"
        fn(me: Id, s: Sel) -> Rect {
            layer_of(me).bounds.get()
        }

        - "setBounds:" "v@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) {
            layer_of(me).bounds.set(r);
            dirty(me);
        }

        - "frame" "{CGRect={CGPoint=dd}{CGSize=dd}}@:"
        fn(me: Id, s: Sel) -> Rect {
            frame(me)
        }

        - "setFrame:" "v@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) {
            let layer = layer_of(me);
            let (point, rect) = (layer.anchor.get(), layer.bounds.get());
            layer.place.set(Point {
                x: r.x + r.w * point.x,
                y: r.y + r.h * point.y,
            });
            msg!(
                me,
                "setBounds:",
                (Rect) -> (),
                Rect {
                    w: r.w,
                    h: r.h,
                    ..rect
                }
            );
        }

        - "backgroundColor" "^{CGColor=}@:"
        fn(me: Id, s: Sel) -> Id {
            layer_of(me).back.get()
        }

        - "setBackgroundColor:" "v@:^{CGColor=}"
        fn(me: Id, s: Sel, c: Id) {
            layer_of(me).back.set(c);
            dirty(me);
        }

        - "borderColor" "^{CGColor=}@:"
        fn(me: Id, s: Sel) -> Id {
            layer_of(me).edge.get()
        }

        - "setBorderColor:" "v@:^{CGColor=}"
        fn(me: Id, s: Sel, c: Id) {
            layer_of(me).edge.set(c);
            dirty(me);
        }

        - "contents" "@@:"
        fn(me: Id, s: Sel) -> Id {
            layer_of(me).contents.get()
        }

        - "setContents:" "v@:@"
        fn(me: Id, s: Sel, c: Id) {
            layer_of(me).contents.set(c);
            dirty(me);
        }

        - "isHidden" "c@:"
        fn(me: Id, s: Sel) -> bool {
            layer_of(me).hidden.get()
        }

        - "setHidden:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            layer_of(me).hidden.set(on != 0);
            dirty(me);
        }

        - "superlayer" "@@:"
        fn(me: Id, s: Sel) -> Id {
            layer_of(me).up.get()
        }

        - "sublayers" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let subs = layer_of(me).subs.borrow().clone();
            if subs.is_empty() {
                0
            } else {
                list_of(&subs)
            }
        }

        - "addSublayer:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            insert(me, o, None)
        }

        - "insertSublayer:atIndex:" "v@:@I"
        fn(me: Id, s: Sel, o: Id, i: u32) {
            insert(me, o, Some(i as usize))
        }

        - "removeFromSuperlayer" "v@:"
        fn(me: Id, s: Sel) {
            let up = layer_of(me).up.replace(0);
            if up == 0 {
                return;
            }
            dirty(up);
            let had = {
                let mut subs = layer_of(up).subs.borrow_mut();
                let n = subs.len();
                subs.retain(|x| *x != me);
                n != subs.len()
            };
            if had {
                objc_autorelease(me);
            }
        }

        - "transform" "{CATransform3D=dddddddddddddddd}@:"
        fn(me: Id, s: Sel) -> Matrix4 {
            Matrix4(layer_of(me).turn.get())
        }

        - "setTransform:" "v@:{CATransform3D=dddddddddddddddd}"
        fn(me: Id, s: Sel, m: Matrix4) {
            if m.0 != STRAIGHT {
                partly!("CALayer: transforms are kept but not drawn");
            }
            layer_of(me).turn.set(m.0);
        }

        - "setNeedsDisplay" "v@:"
        fn(me: Id, s: Sel) {
            let delegate = layer_of(me).delegate.get();
            if responds(delegate, "displayLayer:") {
                msg!(delegate, "displayLayer:", (Id) -> (), me);
            }
            dirty(me);
        }

        - "setNeedsDisplayInRect:" "v@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) {
            dirty(me)
        }

        - "display" "v@:"
        fn(me: Id, s: Sel) {
            dirty(me)
        }

        - "displayIfNeeded" "v@:"
        fn(me: Id, s: Sel) {}

        - "setNeedsLayout" "v@:"
        fn(me: Id, s: Sel) {}

        - "layoutIfNeeded" "v@:"
        fn(me: Id, s: Sel) {}

        - "addAnimation:forKey:" "v@:@@"
        fn(me: Id, s: Sel, a: Id, k: Id) {
            partly!("CALayer: animations are not shown, only their result");
        }

        - "removeAllAnimations" "v@:"
        fn(me: Id, s: Sel) {}

        - "removeAnimationForKey:" "v@:@"
        fn(me: Id, s: Sel, k: Id) {}

        - "animationForKey:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            0
        }

        - "presentationLayer" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        - "modelLayer" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }
    }

    class CAAnimation: NSObject [Motion] {
        + "animation" "@@:"
        fn(me: Id, s: Sel) -> Id {
            objc_autorelease(msg!(msg!(me, "alloc", () -> Id), "init", () -> Id))
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            let o = msg!(msg!(isa(me), "alloc", () -> Id), "init", () -> Id);
            let (motion, b) = (ivars::<Motion>(me), ivars::<Motion>(o));
            for (x, y) in [
                (&motion.path, &b.path),
                (&motion.from, &b.from),
                (&motion.to, &b.to),
                (&motion.by, &b.by),
                (&motion.curve, &b.curve),
                (&motion.fill, &b.fill),
                (&motion.values, &b.values),
                (&motion.times, &b.times),
                (&motion.parts, &b.parts),
                (&motion.delegate, &b.delegate),
            ] {
                y.set(x.get());
            }
            for (x, y) in [
                (&motion.time, &b.time),
                (&motion.begin, &b.begin),
                (&motion.offset, &b.offset),
                (&motion.speed, &b.speed),
            ] {
                y.set(x.get());
            }
            b.repeats.set(motion.repeats.get());
            b.back.set(motion.back.get());
            b.stays.set(motion.stays.get());
            o
        }
    }

    class CAPropertyAnimation: CAAnimation [()] {
        + "animationWithKeyPath:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            let o = objc_autorelease(msg!(msg!(me, "alloc", () -> Id), "init", () -> Id));
            ivars::<Motion>(o).path.set(k);
            o
        }
    }

    class CABasicAnimation: CAPropertyAnimation [()] {}

    class CAKeyframeAnimation: CAPropertyAnimation [()] {}

    class CAAnimationGroup: CAAnimation [()] {}

    class CAMediaTimingFunction: NSObject [Timing] {
        + "functionWithName:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            let c = match text(n).as_str() {
                "linear" => [0.0, 0.0, 1.0, 1.0],
                "easeIn" => [0.42, 0.0, 1.0, 1.0],
                "easeOut" => [0.0, 0.0, 0.58, 1.0],
                "easeInEaseOut" => [0.42, 0.0, 0.58, 1.0],
                _ => [0.25, 0.1, 0.25, 1.0],
            };
            let o = new("CAMediaTimingFunction");
            for (k, v) in c.iter().enumerate() {
                ivars::<Timing>(o).0[k].set(*v);
            }
            o
        }

        + "functionWithControlPoints::::" "@@:ffff"
        fn(me: Id, s: Sel, a: f32, b: f32, c: f32, d: f32) -> Id {
            let o = new("CAMediaTimingFunction");
            for (k, v) in [a, b, c, d].iter().enumerate() {
                ivars::<Timing>(o).0[k].set(*v);
            }
            o
        }

        - "getControlPointAtIndex:values:" "v@:Q^f"
        fn(me: Id, s: Sel, i: usize, p: *mut f32) {
            let t = &ivars::<Timing>(me).0;
            let (x, y) = match i {
                1 => (t[0].get(), t[1].get()),
                2 => (t[2].get(), t[3].get()),
                3 => (1.0, 1.0),
                _ => (0.0, 0.0),
            };
            *p = x;
            *p.add(1) = y;
        }
    }

    class CATransaction: NSObject [()] {
        + "begin" "v@:"
        fn(me: Id, s: Sel) {}

        + "commit" "v@:"
        fn(me: Id, s: Sel) {
            done()
        }

        + "flush" "v@:"
        fn(me: Id, s: Sel) {}

        + "setDisableActions:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {}

        + "setAnimationDuration:" "v@:d"
        fn(me: Id, s: Sel, t: f64) {}

        + "setAnimationTimingFunction:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {}

        + "setCompletionBlock:" "v@:@?"
        fn(me: Id, s: Sel, object: Id) {
            DONE.with(|d| {
                d.borrow_mut()
                    .push(Own::new(objc_autorelease(msg!(object, "copy", () -> Id))))
            });
        }

        + "setValue:forKey:" "v@:@@"
        fn(me: Id, s: Sel, v: Id, k: Id) {}
    }
}

thread_local! {
    static DONE: RefCell<Vec<Own>> = const { RefCell::new(vec![]) };
}

unsafe fn done() {
    for owned in DONE.with(|d| d.take()) {
        if owned.get() != 0 {
            crate::call_block!(owned.get(), () -> ());
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Matrix4([f64; 16]);

props! { layer_props, CALayer, Layer {
    n "position" "setPosition:" place Point,
    n "anchorPoint" "setAnchorPoint:" anchor Point,
    n "zPosition" "setZPosition:" depth f64,
    n "contentsScale" "setContentsScale:" scale f64,
    n "opacity" "setOpacity:" alpha f32,
    b "isOpaque" "setOpaque:" opaque bool,
    b "masksToBounds" "setMasksToBounds:" clips bool,
    n "cornerRadius" "setCornerRadius:" corner f64,
    n "borderWidth" "setBorderWidth:" edge_width f64,
    w "delegate" "setDelegate:" delegate Id,
    c "contentsGravity" "setContentsGravity:" gravity Id,
    c "name" "setName:" name Id,
    n "autoresizingMask" "setAutoresizingMask:" mask u32,
    c "actions" "setActions:" actions Id,
    n "shadowOpacity" "setShadowOpacity:" shadow f32,
    b "drawsAsynchronously" "setDrawsAsynchronously:" async_ bool,
    b "isGeometryFlipped" "setGeometryFlipped:" turned bool
} }

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Rates {
    pub min: f32,
    pub max: f32,
    pub best: f32,
}

mod c {
    use super::*;

    crate::apis_c! {
        fn CACurrentMediaTime() -> f64 {
            ui::now()
        }

        fn CAFrameRateRangeMake(min: f32, max: f32, best: f32) -> Rates {
            Rates { min, max, best }
        }

        fn CATransform3DMakeScale(x: f64, y: f64, z: f64) -> Matrix4 {
            let mut m = STRAIGHT;
            m[0] = x;
            m[5] = y;
            m[10] = z;
            Matrix4(m)
        }

        fn CATransform3DMakeTranslation(x: f64, y: f64, z: f64) -> Matrix4 {
            let mut m = STRAIGHT;
            m[12] = x;
            m[13] = y;
            m[14] = z;
            Matrix4(m)
        }
    }
}

pub fn list(map: &mut std::collections::HashMap<&'static str, usize>) {
    c::list(map);
    map.insert("CATransform3DIdentity", STRAIGHT.as_ptr() as usize);
    map.insert(
        "CAFrameRateRangeDefault",
        Box::leak(Box::new([0f32; 3])).as_ptr() as usize,
    );
    string_constants(
        map,
        "kCAMediaTimingFunctionLinear=linear kCAMediaTimingFunctionEaseIn=easeIn \
         kCAMediaTimingFunctionEaseOut=easeOut kCAMediaTimingFunctionEaseInEaseOut=easeInEaseOut \
         kCAMediaTimingFunctionDefault=default kCAGravityResize=resize \
         kCAGravityResizeAspect=resizeAspect kCAGravityResizeAspectFill=resizeAspectFill \
         kCAGravityCenter=center kCAGravityTopLeft=topLeft \
         kCATransactionDisableActions=disableActions \
         kCATransactionAnimationDuration=animationDuration kCAFillModeForwards=forwards \
         kCAFillModeBackwards=backwards kCAFillModeBoth=both kCAFillModeRemoved=removed \
         kCAFilterNearest=nearest kCAFilterLinear=linear",
    );
}

pub fn setup() {
    register();
    layer_props();
    motions();
}
