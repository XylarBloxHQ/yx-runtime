use std::sync::Mutex;

use super::base::*;
use super::{layer, layout, ui, window};
use crate::mac::graphics::cg;
use crate::mac::graphics::draw::{Path, State};
use crate::{partly, props};

#[derive(Default)]
pub struct Responder {
    pub next: Cell<Id>,
    pub menu: Own,
}

#[derive(Default)]
pub struct View {
    pub frame: Cell<Rect>,
    pub origin: Cell<Point>,
    pub up: Cell<Id>,
    pub subs: RefCell<Vec<Id>>,
    pub win: Cell<Id>,
    pub layer: Own,
    pub hidden: Cell<bool>,
    pub mask: Cell<usize>,
    rigid: Cell<bool>,
    pub areas: RefCell<Vec<Id>>,
    pub cursors: RefCell<Vec<(Rect, Own)>>,
    clear: Cell<f64>,
    tag: Cell<isize>,
    name: Own,
    tip: Own,
    pub ruled: Cell<bool>,
    pub hug: Cell<[f32; 2]>,
    pub firm: Cell<[f32; 2]>,
    pub rules: RefCell<Vec<Id>>,
    wants: Cell<bool>,
    posts: Cell<bool>,
    posts_bounds: Cell<bool>,
    policy: Cell<i64>,
    look: Own,
    touches: Cell<usize>,
}

#[derive(Default)]
pub struct Area {
    pub rect: Cell<Rect>,
    pub opts: Cell<usize>,
    pub owner: Weak,
    pub info: Own,
    pub view: Cell<Id>,
}

pub unsafe fn view_of(o: Id) -> &'static View {
    ivars::<View>(o)
}

pub unsafe fn bounds(object: Id) -> Rect {
    let (rect, point) = (view_of(object).frame.get(), view_of(object).origin.get());
    Rect {
        x: point.x,
        y: point.y,
        w: rect.w,
        h: rect.h,
    }
}

unsafe fn flipped(o: Id) -> bool {
    msg!(o, "isFlipped", () -> i8) != 0
}

unsafe fn outward(object: Id) -> Matrix {
    let (rect, point) = (view_of(object).frame.get(), view_of(object).origin.get());
    let up = view_of(object).up.get();
    let same = flipped(object) == (up != 0 && flipped(up));
    if same {
        Matrix::moved(rect.x - point.x, rect.y - point.y)
    } else {
        Matrix {
            d: -1.0,
            x: rect.x - point.x,
            y: rect.y + rect.h + point.y,
            ..Matrix::ONE
        }
    }
}

pub unsafe fn to_window(object: Id) -> Matrix {
    let mut matrix = outward(object);
    let mut up = view_of(object).up.get();
    while up != 0 {
        matrix = matrix.then(&outward(up));
        up = view_of(up).up.get();
    }
    matrix
}

pub unsafe fn between(a: Id, b: Id) -> Matrix {
    let matrix = if a == 0 { Matrix::ONE } else { to_window(a) };
    if b == 0 {
        matrix
    } else {
        matrix.then(&to_window(b).inverse().unwrap())
    }
}

pub fn moved(rect: Rect, matrix: &Matrix) -> Rect {
    let (point, b) = (
        matrix.apply(rect.origin()),
        matrix.apply(Point {
            x: rect.x + rect.w,
            y: rect.y + rect.h,
        }),
    );
    Rect {
        x: point.x.min(b.x),
        y: point.y.min(b.y),
        w: (point.x - b.x).abs(),
        h: (point.y - b.y).abs(),
    }
}

pub unsafe fn scale_of(object: Id) -> f64 {
    let w = view_of(object).win.get();
    if w == 0 {
        window::main_scale()
    } else {
        window::scale(w)
    }
}

pub unsafe fn drawn_size(object: Id) -> (i32, i32) {
    let bounds = msg!(object, "bounds", () -> Rect);
    let scale = scale_of(object);
    let side = |points: f64| ((points * scale) as i32).max(1);
    (side(bounds.w), side(bounds.h))
}

pub unsafe fn is_shown(object: Id) -> bool {
    let mut o = object;
    while o != 0 {
        if view_of(o).hidden.get() {
            return false;
        }
        o = view_of(o).up.get();
    }
    true
}

#[derive(Clone, Copy)]
pub struct Spot {
    pub view: Id,
    pub layer: Id,
    pub win: Id,
    pub at: Rect,
    pub shown: bool,
}

pub static SPOTS: Mutex<Vec<Spot>> = Mutex::new(Vec::new());

pub static CARD: Mutex<Vec<Id>> = Mutex::new(Vec::new());

pub unsafe fn is_card(o: Id) -> bool {
    let l = view_of(o).layer.get();
    is_kind(l, "CAMetalLayer") || is_kind(l, "CAOpenGLLayer") || CARD.lock().unwrap().contains(&o)
}

pub unsafe fn place(win: Id) {
    unsafe fn walk(object: Id, h: f64, win: Id, shown: bool, spots: &mut Vec<Spot>) {
        let shown = shown && !view_of(object).hidden.get();
        let rect = moved(bounds(object), &to_window(object));
        spots.push(Spot {
            view: object,
            layer: view_of(object).layer.get(),
            win,
            at: Rect {
                y: h - rect.y - rect.h,
                ..rect
            },
            shown,
        });
        for s in view_of(object).subs.borrow().iter() {
            walk(*s, h, win, shown, spots);
        }
    }
    let mut spots = vec![];
    let content = window::content(win);
    if content != 0 {
        walk(content, window::height(win), win, true, &mut spots);
    }
    {
        let mut g = SPOTS.lock().unwrap();
        g.retain(|s| s.win != win);
        g.extend(spots.iter().copied());
    }
    ui::with(|ui| {
        if let Some(w) = ui.win(win) {
            for k in w.parts.iter().map(|p| p.key).collect::<Vec<_>>() {
                if let Some(s) = spots.iter().find(|s| s.view == k) {
                    w.place_part(k, points(s.at));
                }
            }
        }
    });
}

pub fn points(rect: Rect) -> (i32, i32, i32, i32) {
    (
        rect.x.round() as i32,
        rect.y.round() as i32,
        rect.w.round() as i32,
        rect.h.round() as i32,
    )
}

unsafe fn changed(object: Id) {
    let w = view_of(object).win.get();
    if w != 0 {
        place(w);
        window::touch(w);
    }
}

pub unsafe fn dirty(object: Id) {
    let w = view_of(object).win.get();
    if w != 0 {
        window::dirty(w);
    }
}

unsafe fn enter(object: Id, win: Id) {
    let view = view_of(object);
    if view.win.get() == win {
        return;
    }
    msg!(object, "viewWillMoveToWindow:", (Id) -> (), win);
    let old = view.win.replace(win);
    if old != 0 {
        window::forget(old, object);
    }
    if win != 0 {
        let layer = view.layer.get();
        if layer != 0 && view.wants.get() {
            layer::set_scale(layer, window::real_scale(win));
        }
    }
    for s in view.subs.borrow().clone() {
        enter(s, win);
    }
    msg!(object, "viewDidMoveToWindow", () -> ());
}

pub unsafe fn join(object: Id, win: Id) {
    enter(object, win);
    if win != 0 {
        place(win);
        window::touch(win);
    }
}

unsafe fn insert(me: Id, object: Id, at: Option<usize>) {
    if object == 0 || object == me {
        return;
    }
    objc_retain(object);
    if view_of(object).up.get() != 0 {
        msg!(object, "removeFromSuperview", () -> ());
    }
    msg!(object, "viewWillMoveToSuperview:", (Id) -> (), me);
    {
        let mut l = view_of(me).subs.borrow_mut();
        let n = l.len();
        l.insert(at.unwrap_or(n).min(n), object);
    }
    view_of(object).up.set(me);
    ivars::<Responder>(object).next.set(me);
    let (a, b) = (view_of(me).layer.get(), view_of(object).layer.get());
    if a != 0 && b == 0 {
        msg!(object, "setWantsLayer:", (i32) -> (), 1);
    } else if a != 0 {
        layer::adopt(a, b);
    }
    enter(object, view_of(me).win.get());
    msg!(object, "viewDidMoveToSuperview", () -> ());
    msg!(me, "didAddSubview:", (Id) -> (), object);
    changed(me);
    dirty(me);
}

unsafe fn resize(object: Id, new: Size) {
    let view = view_of(object);
    let old = view.frame.get();
    if old.size() == new {
        return;
    }
    view.frame.set(Rect {
        w: new.w,
        h: new.h,
        ..old
    });
    let layer = view.layer.get();
    if layer != 0 {
        layer::fit(layer, view.frame.get());
    }
    if !view.rigid.get() {
        msg!(object, "resizeSubviewsWithOldSize:", (Size) -> (), old.size());
    }
    if view.posts.get() {
        post("NSViewFrameDidChangeNotification", object);
    }
    if view.posts_bounds.get() {
        post("NSViewBoundsDidChangeNotification", object);
    }
    changed(object);
    dirty(object);
}

fn stretch(
    p: f64,
    n: f64,
    old: f64,
    new: f64,
    before: bool,
    size: bool,
    after: bool,
) -> (f64, f64) {
    let d = new - old;
    if d == 0.0 || !(before || size || after) {
        return (p, n);
    }
    let part = [
        if before { p.max(0.0) } else { 0.0 },
        if size { n.max(0.0) } else { 0.0 },
        if after { (old - p - n).max(0.0) } else { 0.0 },
    ];
    let sum: f64 = part.iter().sum();
    let k = [before, size, after].iter().filter(|x| **x).count() as f64;
    let share = |i: usize, on: bool| {
        if !on {
            0.0
        } else if sum > 0.0 {
            d * part[i] / sum
        } else {
            d / k
        }
    };
    (p + share(0, before), (n + share(1, size)).max(0.0))
}

thread_local! {
    static NOW: RefCell<Vec<Id>> = const { RefCell::new(vec![]) };
}

thread_local! {
    static CHOSEN: Cell<Option<Id>> = const { Cell::new(None) };
    static KEPT: RefCell<Vec<Option<Id>>> = const { RefCell::new(vec![]) };
}

pub fn choose_target(context: Option<Id>) -> Option<Id> {
    CHOSEN.replace(context)
}

pub fn keep_target() {
    KEPT.with_borrow_mut(|kept| kept.push(CHOSEN.get()));
}

pub fn kept_target() {
    if let Some(context) = KEPT.with_borrow_mut(Vec::pop) {
        CHOSEN.set(context);
    }
}

pub fn target() -> Id {
    if let Some(context) = CHOSEN.get() {
        return context;
    }
    let focused = super::look::focused();
    if focused != 0 {
        focused
    } else {
        NOW.with(|n| n.borrow().last().copied().unwrap_or(0))
    }
}

pub unsafe fn drawing<T>(ctx: Id, f: impl FnOnce() -> T) -> T {
    let chosen = choose_target(None);
    NOW.with(|n| n.borrow_mut().push(ctx));
    let r = f();
    NOW.with(|n| n.borrow_mut().pop());
    choose_target(chosen);
    r
}

unsafe fn own_drawing(o: Id) -> bool {
    method(isa(o), sel("drawRect:")) != method(class("NSView"), sel("drawRect:"))
}

unsafe fn draws(o: Id) -> bool {
    own_drawing(o) || layer::draws(view_of(o).layer.get())
}

unsafe fn draw(object: Id, ctx: Id, skip: Id) {
    let view = view_of(object);
    if view.hidden.get() || view.clear.get() >= 1.0 || is_card(object) {
        return;
    }
    let old = cg::with(ctx, |state, _| {
        let old = state.clone();
        state.alpha *= 1.0 - view.clear.get();
        old
    });
    let Some(old) = old else { return };
    let matrix = outward(object);
    cg::with(ctx, |s, _| s.matrix = matrix.then(&s.matrix));
    let rect = bounds(object);
    let inner = cg::with(ctx, |s, _| s.clone()).unwrap();
    if object != skip {
        let layer = view.layer.get();
        if layer != 0 {
            layer::draw(layer, ctx, rect, flipped(object));
        }
        if own_drawing(object) {
            drawing(ctx, || {
                pooled(|| msg!(object, "drawRect:", (Rect) -> (), rect))
            });
        }
    }
    for s in view.subs.borrow().clone() {
        cg::with(ctx, |s, _| *s = inner.clone());
        draw(s, ctx, 0);
    }
    cg::with(ctx, |s, _| *s = old);
}

pub unsafe fn paint(win: Id) -> bool {
    let content = window::content(win);
    if content == 0 {
        return true;
    }
    let Some((size, scale, taken)) = ui::with(|u| {
        u.win(win)
            .map(|w| (w.area.size(), w.area.scale(), w.taken()))
    }) else {
        return true;
    };
    let back = window::back(win);
    let spots: Vec<Spot> = SPOTS
        .lock()
        .unwrap()
        .iter()
        .filter(|s| s.win == win && s.shown)
        .copied()
        .collect();
    let whole = window::frame(win).size();
    let full = spots
        .iter()
        .any(|s| is_card(s.view) && s.at.w >= whole.w && s.at.h >= whole.h);
    let mut over: Option<Rect> = None;
    for spot in &spots {
        if !is_card(spot.view)
            && draws(spot.view)
            && spot.at.w > 0.0
            && spot.at.h > 0.0
            && !(spot.view == content && !own_drawing(content))
        {
            let r = spot.at;
            over = Some(over.map_or(r, |o| cg::CGRectUnion(o, r)));
        }
    }
    let mut ok = true;
    if !taken {
        if full {
            let q = |v: f64| (v * 255.0).round() as u32;
            ok = ui::show(
                win,
                &[0xff00_0000 | q(back[0]) << 16 | q(back[1]) << 8 | q(back[2])],
                1,
                1,
            );
        } else {
            let (w, h) = (size.0 as i32, size.1 as i32);
            let ctx = cg::context(w, h, scale);
            cg::with(ctx, |state, canvas| {
                let old = state.fill;
                state.fill = back;
                state.fill(
                    canvas,
                    &Path::rect(Rect {
                        x: 0.0,
                        y: 0.0,
                        w: whole.w + 1.0,
                        h: whole.h + 1.0,
                    }),
                );
                state.fill = old;
            });
            draw(content, ctx, 0);
            let p = cg::pixels(ctx);
            objc_release(ctx);
            ok = ui::show(win, &p, w, h);
        }
    }

    let key = win + 1;
    match over.filter(|_| taken || full) {
        Some(rect) => {
            let (x, y) = (rect.x.floor().max(0.0), rect.y.floor().max(0.0));
            let r = Rect {
                x,
                y,
                w: (rect.x + rect.w).ceil().min(whole.w) - x,
                h: (rect.y + rect.h).ceil().min(whole.h) - y,
            };
            let Some(area) = ui::with(|u| u.part(win, key, points(r), false)) else {
                return ok;
            };
            let (w, h) = area.size();
            let ctx = cg::context(w as i32, h as i32, scale);
            cg::with(ctx, |s, _| {
                s.matrix = Matrix::moved(-r.x, -(whole.h - r.y - r.h)).then(&s.matrix)
            });
            draw(content, ctx, content);
            let p = cg::pixels(ctx);
            objc_release(ctx);
            ok &= ui::show_part(win, key, &p, w as i32, h as i32);
        }
        None => ui::with(|u| u.end_part(win, key)),
    }
    ok
}

unsafe extern "C" fn pass_on(me: Id, selector: Sel, e: Id) {
    let n = msg!(me, "nextResponder", () -> Id);
    if n != 0 {
        tell(n, selector, e);
    }
}

unsafe extern "C" fn nothing(_: Id, _: Sel, _: Id) {}

pub fn register() {
    classes();
    many(
        "NSResponder",
        "v@:@",
        pass_on as *const () as usize,
        "mouseDown: mouseUp: mouseDragged: mouseMoved: mouseEntered: mouseExited: rightMouseDown: \
         rightMouseUp: rightMouseDragged: otherMouseDown: otherMouseUp: otherMouseDragged: \
         scrollWheel: keyDown: keyUp: flagsChanged: cursorUpdate: magnifyWithEvent: \
         rotateWithEvent: swipeWithEvent: smartMagnifyWithEvent: pressureChangeWithEvent: \
         touchesBeganWithEvent: touchesMovedWithEvent: touchesEndedWithEvent: \
         touchesCancelledWithEvent: beginGestureWithEvent: endGestureWithEvent: helpRequested: \
         tabletPoint: tabletProximity:",
    );
    many(
        "NSView",
        "v@:@",
        nothing as *const () as usize,
        "viewWillMoveToWindow: viewWillMoveToSuperview: didAddSubview: willRemoveSubview: \
         viewDidMoveToWindow viewDidMoveToSuperview viewDidHide viewDidUnhide \
         viewDidChangeBackingProperties viewDidChangeEffectiveAppearance viewWillDraw \
         viewWillStartLiveResize viewDidEndLiveResize updateLayer resetCursorRects layout \
         updateConstraints prepareForReuse viewWillLayout",
    );
    view_props();
    area_props();
}

props! { view_props, NSView, View {
    o "toolTip" "setToolTip:" tip Id,
    c "identifier" "setIdentifier:" name Id,
    n "layerContentsRedrawPolicy" "setLayerContentsRedrawPolicy:" policy i64,
    b "postsFrameChangedNotifications" "setPostsFrameChangedNotifications:" posts bool,
    b "postsBoundsChangedNotifications" "setPostsBoundsChangedNotifications:" posts_bounds bool,
    n "autoresizingMask" "setAutoresizingMask:" mask usize,
    n "allowedTouchTypes" "setAllowedTouchTypes:" touches usize
} }

props! { area_props, NSTrackingArea, Area { o "userInfo" "setUserInfo:" info Id } }

mod inner {
    use super::*;

    crate::classes! {
        class NSResponder: NSObject [Responder] {
            - "nextResponder" "@@:"
            fn(me: Id, s: Sel) -> Id {
                ivars::<Responder>(me).next.get()
            }

            - "setNextResponder:" "v@:@"
            fn(me: Id, s: Sel, n: Id) {
                ivars::<Responder>(me).next.set(n)
            }

            - "menu" "@@:"
            fn(me: Id, s: Sel) -> Id {
                ivars::<Responder>(me).menu.get()
            }

            - "setMenu:" "v@:@"
            fn(me: Id, s: Sel, m: Id) {
                ivars::<Responder>(me).menu.set(m)
            }

            - "acceptsFirstResponder" "c@:"
            fn(me: Id, s: Sel) -> bool {
                false
            }

            - "becomeFirstResponder" "c@:"
            fn(me: Id, s: Sel) -> bool {
                true
            }

            - "resignFirstResponder" "c@:"
            fn(me: Id, s: Sel) -> bool {
                true
            }

            - "performKeyEquivalent:" "c@:@"
            fn(me: Id, s: Sel, e: Id) -> bool {
                false
            }

            - "validateProposedFirstResponder:forEvent:" "c@:@@"
            fn(me: Id, s: Sel, r: Id, e: Id) -> bool {
                true
            }

            - "undoManager" "@@:"
            fn(me: Id, s: Sel) -> Id {
                0
            }

            - "tryToPerform:with:" "c@::@"
            fn(me: Id, s: Sel, a: Sel, o: Id) -> bool {
                let mut object = me;
                while object != 0 {
                    if responds(object, &sel_name(a)) {
                        tell(object, a, o);
                        return true;
                    }
                    object = msg!(object, "nextResponder", () -> Id);
                }
                false
            }

            - "doCommandBySelector:" "v@::"
            fn(me: Id, s: Sel, a: Sel) {
                let mut object = me;
                while object != 0 {
                    if responds(object, &sel_name(a)) {
                        tell(object, a, me);
                        return;
                    }
                    object = msg!(object, "nextResponder", () -> Id);
                }
            }

            - "supplementalTargetForAction:sender:" "@@::@"
            fn(me: Id, s: Sel, a: Sel, o: Id) -> Id {
                0
            }

            - "interpretKeyEvents:" "v@:@"
            fn(me: Id, s: Sel, l: Id) {
                for e in each(l) {
                    super::super::text::interpret(me, e);
                }
            }

            - "insertText:" "v@:@"
            fn(me: Id, s: Sel, t: Id) {
                let n = msg!(me, "nextResponder", () -> Id);
                if n != 0 {
                    tell(n, s, t);
                }
            }

            - "encodeWithCoder:" "v@:@"
            fn(me: Id, s: Sel, c: Id) {
                partly!("views cannot be saved to a file");
            }
        }

        class NSTrackingArea: NSObject [Area] {
            - "initWithRect:options:owner:userInfo:" "@@:{CGRect={CGPoint=dd}{CGSize=dd}}Q@@"
            fn(me: Id, s: Sel, r: Rect, o: usize, owner: Id, info: Id) -> Id {
                let area = ivars::<Area>(me);
                area.rect.set(r);
                area.opts.set(o);
                area.owner.set(owner);
                area.info.set(info);
                me
            }

            - "rect" "{CGRect={CGPoint=dd}{CGSize=dd}}@:"
            fn(me: Id, s: Sel) -> Rect {
                ivars::<Area>(me).rect.get()
            }

            - "options" "Q@:"
            fn(me: Id, s: Sel) -> usize {
                ivars::<Area>(me).opts.get()
            }

            - "owner" "@@:"
            fn(me: Id, s: Sel) -> Id {
                ivars::<Area>(me).owner.get()
            }

            - "copyWithZone:" "@@:^v"
            fn(me: Id, s: Sel, z: usize) -> Id {
                objc_retain(me)
            }
        }

        class NSView: NSResponder [View] {
            - "init" "@@:"
            fn(me: Id, s: Sel) -> Id {
                msg!(me, "initWithFrame:", (Rect) -> Id, Rect::default())
            }

            - "initWithFrame:" "@@:{CGRect={CGPoint=dd}{CGSize=dd}}"
            fn(me: Id, s: Sel, r: Rect) -> Id {
                let view = view_of(me);
                view.frame.set(r);
                view.hug.set([250.0; 2]);
                view.firm.set([750.0; 2]);
                me
            }

            - "initWithCoder:" "@@:@"
            fn(me: Id, s: Sel, c: Id) -> Id {
                msg!(me, "initWithFrame:", (Rect) -> Id, Rect::default())
            }

            - "dealloc" "v@:"
            fn(me: Id, s: Sel) {
                let view = view_of(me);
                CARD.lock().unwrap().retain(|c| *c != me);
                SPOTS.lock().unwrap().retain(|s| s.view != me);
                for object in view.subs.take() {
                    view_of(object).up.set(0);
                    ivars::<Responder>(object).next.set(0);
                    enter(object, 0);
                    objc_release(object);
                }
                for a in view.areas.take() {
                    ivars::<Area>(a).view.set(0);
                    objc_release(a);
                }
                layout::drop_all(me);
                parent!("NSView", me, "dealloc", () -> ())
            }

            - "frame" "{CGRect={CGPoint=dd}{CGSize=dd}}@:"
            fn(me: Id, s: Sel) -> Rect {
                view_of(me).frame.get()
            }

            - "setFrame:" "v@:{CGRect={CGPoint=dd}{CGSize=dd}}"
            fn(me: Id, s: Sel, r: Rect) {
                let frame = view_of(me).frame.get();
                if frame.origin() != r.origin() {
                    msg!(me, "setFrameOrigin:", (Point) -> (), r.origin());
                }
                if frame.size() != r.size() {
                    msg!(me, "setFrameSize:", (Size) -> (), r.size());
                }
            }

            - "setFrameOrigin:" "v@:{CGPoint=dd}"
            fn(me: Id, s: Sel, p: Point) {
                let view = view_of(me);
                let frame = view.frame.get();
                if frame.origin() == p {
                    return;
                }
                view.frame.set(Rect {
                    x: p.x,
                    y: p.y,
                    ..frame
                });
                let layer = view.layer.get();
                if layer != 0 {
                    layer::fit(layer, view.frame.get());
                }
                if view.posts.get() {
                    post("NSViewFrameDidChangeNotification", me);
                }
                changed(me);
                dirty(me);
            }

            - "setFrameSize:" "v@:{CGSize=dd}"
            fn(me: Id, s: Sel, n: Size) {
                resize(me, n)
            }

            - "bounds" "{CGRect={CGPoint=dd}{CGSize=dd}}@:"
            fn(me: Id, s: Sel) -> Rect {
                bounds(me)
            }

            - "setBounds:" "v@:{CGRect={CGPoint=dd}{CGSize=dd}}"
            fn(me: Id, s: Sel, r: Rect) {
                if r.size() != bounds(me).size() {
                    partly!("NSView: bounds with another scale than the frame are not supported");
                }
                view_of(me).origin.set(r.origin());
                changed(me);
                dirty(me);
            }

            - "setBoundsOrigin:" "v@:{CGPoint=dd}"
            fn(me: Id, s: Sel, p: Point) {
                view_of(me).origin.set(p);
                changed(me);
                dirty(me);
            }

            - "visibleRect" "{CGRect={CGPoint=dd}{CGSize=dd}}@:"
            fn(me: Id, s: Sel) -> Rect {
                if is_shown(me) {
                    bounds(me)
                } else {
                    Rect::default()
                }
            }

            - "isFlipped" "c@:"
            fn(me: Id, s: Sel) -> bool {
                false
            }

            - "isOpaque" "c@:"
            fn(me: Id, s: Sel) -> bool {
                false
            }

            - "acceptsFirstMouse:" "c@:@"
            fn(me: Id, s: Sel, e: Id) -> bool {
                false
            }

            - "mouseDownCanMoveWindow" "c@:"
            fn(me: Id, s: Sel) -> bool {
                false
            }

            - "window" "@@:"
            fn(me: Id, s: Sel) -> Id {
                view_of(me).win.get()
            }

            - "superview" "@@:"
            fn(me: Id, s: Sel) -> Id {
                view_of(me).up.get()
            }

            - "subviews" "@@:"
            fn(me: Id, s: Sel) -> Id {
                let l = view_of(me).subs.borrow().clone();
                list_of(&l)
            }

            - "setSubviews:" "v@:@"
            fn(me: Id, s: Sel, l: Id) {
                let new = each(l);
                for object in view_of(me).subs.borrow().clone() {
                    if !new.contains(&object) {
                        msg!(object, "removeFromSuperview", () -> ());
                    }
                }
                for n in new {
                    insert(me, n, None);
                }
            }

            - "addSubview:" "v@:@"
            fn(me: Id, s: Sel, o: Id) {
                insert(me, o, None)
            }

            - "addSubview:positioned:relativeTo:" "v@:@q@"
            fn(me: Id, s: Sel, o: Id, how: i64, to: Id) {
                if view_of(o).up.get() == me {
                    msg!(o, "removeFromSuperviewWithoutNeedingDisplay", () -> ());
                }
                let at = {
                    let subs = view_of(me).subs.borrow();
                    let i = subs.iter().position(|x| *x == to);
                    if how < 0 {
                        Some(i.unwrap_or(0))
                    } else {
                        i.map(|i| i + 1)
                    }
                };
                insert(me, o, at)
            }

            - "replaceSubview:with:" "v@:@@"
            fn(me: Id, s: Sel, object: Id, b: Id) {
                let i = view_of(me).subs.borrow().iter().position(|x| *x == object);
                objc_retain(b);
                msg!(object, "removeFromSuperview", () -> ());
                insert(me, b, i);
                objc_release(b);
            }

            - "removeFromSuperview" "v@:"
            fn(me: Id, s: Sel) {
                let up = view_of(me).up.get();
                if up == 0 {
                    return;
                }
                dirty(me);
                msg!(me, "viewWillMoveToSuperview:", (Id) -> (), 0);
                msg!(up, "willRemoveSubview:", (Id) -> (), me);
                layout::leave(me);
                view_of(up).subs.borrow_mut().retain(|x| *x != me);
                view_of(me).up.set(0);
                ivars::<Responder>(me).next.set(0);
                layer::part(view_of(me).layer.get());
                enter(me, 0);
                msg!(me, "viewDidMoveToSuperview", () -> ());
                changed(up);
                objc_autorelease(me);
            }

            - "removeFromSuperviewWithoutNeedingDisplay" "v@:"
            fn(me: Id, s: Sel) {
                msg!(me, "removeFromSuperview", () -> ())
            }

            - "isDescendantOf:" "c@:@"
            fn(me: Id, s: Sel, o: Id) -> bool {
                let mut v = me;
                while v != 0 {
                    if v == o {
                        return true;
                    }
                    v = super::view_of(v).up.get();
                }
                false
            }

            - "isHidden" "c@:"
            fn(me: Id, s: Sel) -> bool {
                view_of(me).hidden.get()
            }

            - "setHidden:" "v@:c"
            fn(me: Id, s: Sel, on: i8) {
                if view_of(me).hidden.replace(on != 0) != (on != 0) {
                    let layer = view_of(me).layer.get();
                    if layer != 0 {
                        msg!(layer, "setHidden:", (i32) -> (), on as i32);
                    }
                    if on != 0 {
                        msg!(me, "viewDidHide", () -> ())
                    } else {
                        msg!(me, "viewDidUnhide", () -> ())
                    }
                    changed(me);
                    dirty(me);
                }
            }

            - "isHiddenOrHasHiddenAncestor" "c@:"
            fn(me: Id, s: Sel) -> bool {
                !is_shown(me)
            }

            - "alphaValue" "d@:"
            fn(me: Id, s: Sel) -> f64 {
                1.0 - view_of(me).clear.get()
            }

            - "setAlphaValue:" "v@:d"
            fn(me: Id, s: Sel, a: f64) {
                view_of(me).clear.set(1.0 - a.clamp(0.0, 1.0));
                dirty(me);
            }

            - "tag" "q@:"
            fn(me: Id, s: Sel) -> isize {
                view_of(me).tag.get()
            }

            - "setTag:" "v@:q"
            fn(me: Id, s: Sel, t: isize) {
                view_of(me).tag.set(t)
            }

            - "viewWithTag:" "@@:q"
            fn(me: Id, s: Sel, t: isize) -> Id {
                if msg!(me, "tag", () -> isize) == t {
                    return me;
                }
                let subs = view_of(me).subs.borrow().clone();
                for object in subs {
                    let r = msg!(object, "viewWithTag:", (isize) -> Id, t);
                    if r != 0 {
                        return r;
                    }
                }
                0
            }

            - "autoresizesSubviews" "c@:"
            fn(me: Id, s: Sel) -> bool {
                !view_of(me).rigid.get()
            }

            - "setAutoresizesSubviews:" "v@:c"
            fn(me: Id, s: Sel, on: i8) {
                view_of(me).rigid.set(on == 0)
            }

            - "resizeSubviewsWithOldSize:" "v@:{CGSize=dd}"
            fn(me: Id, s: Sel, old: Size) {
                for object in view_of(me).subs.borrow().clone() {
                    if !view_of(object).ruled.get() {
                        msg!(object, "resizeWithOldSuperviewSize:", (Size) -> (), old);
                    }
                }
            }

            - "resizeWithOldSuperviewSize:" "v@:{CGSize=dd}"
            fn(me: Id, s: Sel, old: Size) {
                let view = view_of(me);
                let (rect, mask) = (view.frame.get(), view.mask.get());
                let new = bounds(view.up.get()).size();
                let (x, w) = stretch(rect.x, rect.w, old.w, new.w, mask & 1 != 0, mask & 2 != 0, mask & 4 != 0);
                let (y, h) = stretch(rect.y, rect.h, old.h, new.h, mask & 8 != 0, mask & 16 != 0, mask & 32 != 0);
                let r = Rect { x, y, w, h };
                if r != rect {
                    msg!(me, "setFrame:", (Rect) -> (), r);
                }
            }

            - "convertPoint:fromView:" "{CGPoint=dd}@:{CGPoint=dd}@"
            fn(me: Id, s: Sel, p: Point, o: Id) -> Point {
                between(o, me).apply(p)
            }

            - "convertPoint:toView:" "{CGPoint=dd}@:{CGPoint=dd}@"
            fn(me: Id, s: Sel, p: Point, o: Id) -> Point {
                between(me, o).apply(p)
            }

            - "convertRect:fromView:" "{CGRect={CGPoint=dd}{CGSize=dd}}@:{CGRect={CGPoint=dd}{CGSize=dd}}@"
            fn(me: Id, s: Sel, r: Rect, o: Id) -> Rect {
                moved(r, &between(o, me))
            }

            - "convertRect:toView:" "{CGRect={CGPoint=dd}{CGSize=dd}}@:{CGRect={CGPoint=dd}{CGSize=dd}}@"
            fn(me: Id, s: Sel, r: Rect, o: Id) -> Rect {
                moved(r, &between(me, o))
            }

            - "convertSize:fromView:" "{CGSize=dd}@:{CGSize=dd}@"
            fn(me: Id, s: Sel, r: Size, o: Id) -> Size {
                r
            }

            - "convertSize:toView:" "{CGSize=dd}@:{CGSize=dd}@"
            fn(me: Id, s: Sel, r: Size, o: Id) -> Size {
                r
            }

            - "convertRectToBacking:" "{CGRect={CGPoint=dd}{CGSize=dd}}@:{CGRect={CGPoint=dd}{CGSize=dd}}"
            fn(me: Id, s: Sel, r: Rect) -> Rect {
                let scale = scale_of(me);
                Rect {
                    x: r.x * scale,
                    y: r.y * scale,
                    w: whole(r.w * scale),
                    h: whole(r.h * scale),
                }
            }

            - "convertRectFromBacking:" "{CGRect={CGPoint=dd}{CGSize=dd}}@:{CGRect={CGPoint=dd}{CGSize=dd}}"
            fn(me: Id, s: Sel, r: Rect) -> Rect {
                let scale = scale_of(me);
                Rect {
                    x: r.x / scale,
                    y: r.y / scale,
                    w: r.w / scale,
                    h: r.h / scale,
                }
            }

            - "convertSizeToBacking:" "{CGSize=dd}@:{CGSize=dd}"
            fn(me: Id, s: Sel, z: Size) -> Size {
                let scale = scale_of(me);
                Size {
                    w: z.w * scale,
                    h: z.h * scale,
                }
            }

            - "convertSizeFromBacking:" "{CGSize=dd}@:{CGSize=dd}"
            fn(me: Id, s: Sel, z: Size) -> Size {
                let scale = scale_of(me);
                Size {
                    w: z.w / scale,
                    h: z.h / scale,
                }
            }

            - "convertPointToBacking:" "{CGPoint=dd}@:{CGPoint=dd}"
            fn(me: Id, s: Sel, p: Point) -> Point {
                let scale = scale_of(me);
                Point {
                    x: p.x * scale,
                    y: p.y * scale,
                }
            }

            - "convertPointFromBacking:" "{CGPoint=dd}@:{CGPoint=dd}"
            fn(me: Id, s: Sel, p: Point) -> Point {
                let scale = scale_of(me);
                Point {
                    x: p.x / scale,
                    y: p.y / scale,
                }
            }

            - "backingAlignedRect:options:" "{CGRect={CGPoint=dd}{CGSize=dd}}@:{CGRect={CGPoint=dd}{CGSize=dd}}Q"
            fn(me: Id, s: Sel, r: Rect, o: usize) -> Rect {
                let scale = scale_of(me);
                Rect {
                    x: (r.x * scale).round() / scale,
                    y: (r.y * scale).round() / scale,
                    w: (r.w * scale).round() / scale,
                    h: (r.h * scale).round() / scale,
                }
            }

            - "hitTest:" "@@:{CGPoint=dd}"
            fn(me: Id, s: Sel, p: Point) -> Id {
                if view_of(me).hidden.get() {
                    return 0;
                }
                let point = outward(me).inverse().unwrap().apply(p);
                if !bounds(me).has(point) {
                    return 0;
                }
                let subs = view_of(me).subs.borrow().clone();
                for object in subs.into_iter().rev() {
                    let r = msg!(object, "hitTest:", (Point) -> Id, point);
                    if r != 0 {
                        return r;
                    }
                }
                me
            }

            - "mouse:inRect:" "c@:{CGPoint=dd}{CGRect={CGPoint=dd}{CGSize=dd}}"
            fn(me: Id, s: Sel, p: Point, r: Rect) -> bool {
                r.has(p)
            }

            - "performKeyEquivalent:" "c@:@"
            fn(me: Id, s: Sel, e: Id) -> bool {
                let l = view_of(me).subs.borrow().clone();
                l.into_iter()
                    .any(|o| msg!(o, "performKeyEquivalent:", (Id) -> i8, e) != 0)
            }

            - "layer" "@@:"
            fn(me: Id, s: Sel) -> Id {
                view_of(me).layer.get()
            }

            - "setLayer:" "v@:@"
            fn(me: Id, s: Sel, l: Id) {
                let view = view_of(me);
                let old = view.layer.get();
                if old == l {
                    return;
                }
                layer::part(old);
                view.layer.set(l);
                if l != 0 {
                    layer::fit(l, view.frame.get());
                    let up = view.up.get();
                    if up != 0 {
                        layer::adopt(view_of(up).layer.get(), l);
                    }
                }
                changed(me);
                dirty(me);
            }

            - "wantsLayer" "c@:"
            fn(me: Id, s: Sel) -> bool {
                view_of(me).wants.get() || view_of(me).layer.get() != 0
            }

            - "setWantsLayer:" "v@:c"
            fn(me: Id, s: Sel, on: i8) {
                let view = view_of(me);
                if on != 0 && view.layer.get() == 0 {
                    view.wants.set(true);
                    let object = msg!(me, "makeBackingLayer", () -> Id);
                    msg!(me, "setLayer:", (Id) -> (), object);
                    if responds(me, "displayLayer:") {
                        msg!(object, "setDelegate:", (Id) -> (), me);
                    }
                    if view.win.get() != 0 {
                        layer::set_scale(object, scale_of(me));
                    }
                } else if on == 0 && view.wants.replace(false) {
                    msg!(me, "setLayer:", (Id) -> (), 0);
                }
            }

            - "makeBackingLayer" "@@:"
            fn(me: Id, s: Sel) -> Id {
                new("CALayer")
            }

            - "wantsUpdateLayer" "c@:"
            fn(me: Id, s: Sel) -> bool {
                false
            }

            - "layerContentsPlacement" "q@:"
            fn(me: Id, s: Sel) -> i64 {
                0
            }

            - "setLayerContentsPlacement:" "v@:q"
            fn(me: Id, s: Sel, n: i64) {}

            - "drawRect:" "v@:{CGRect={CGPoint=dd}{CGSize=dd}}"
            fn(me: Id, s: Sel, r: Rect) {}

            - "needsDisplay" "c@:"
            fn(me: Id, s: Sel) -> bool {
                let w = view_of(me).win.get();
                w != 0 && window::is_dirty(w)
            }

            - "setNeedsDisplay:" "v@:c"
            fn(me: Id, s: Sel, on: i8) {
                if on != 0 {
                    dirty(me);
                }
            }

            - "setNeedsDisplayInRect:" "v@:{CGRect={CGPoint=dd}{CGSize=dd}}"
            fn(me: Id, s: Sel, r: Rect) {
                dirty(me)
            }

            - "setNeedsDisplay" "v@:"
            fn(me: Id, s: Sel) {
                dirty(me)
            }

            - "display" "v@:"
            fn(me: Id, s: Sel) {
                let w = view_of(me).win.get();
                if w != 0 {
                    msg!(w, "display", () -> ())
                }
            }

            - "displayIfNeeded" "v@:"
            fn(me: Id, s: Sel) {
                let w = view_of(me).win.get();
                if w != 0 {
                    msg!(w, "displayIfNeeded", () -> ())
                }
            }

            - "needsLayout" "c@:"
            fn(me: Id, s: Sel) -> bool {
                false
            }

            - "setNeedsLayout:" "v@:c"
            fn(me: Id, s: Sel, on: i8) {
                changed(me)
            }

            - "layoutSubtreeIfNeeded" "v@:"
            fn(me: Id, s: Sel) {
                layout::solve(me);
            }

            - "setNeedsUpdateConstraints:" "v@:c"
            fn(me: Id, s: Sel, on: i8) {
                changed(me)
            }

            - "translatesAutoresizingMaskIntoConstraints" "c@:"
            fn(me: Id, s: Sel) -> bool {
                !view_of(me).ruled.get()
            }

            - "setTranslatesAutoresizingMaskIntoConstraints:" "v@:c"
            fn(me: Id, s: Sel, on: i8) {
                view_of(me).ruled.set(on == 0);
                changed(me);
            }

            - "constraints" "@@:"
            fn(me: Id, s: Sel) -> Id {
                let l = view_of(me).rules.borrow().clone();
                list_of(&l)
            }

            - "addConstraint:" "v@:@"
            fn(me: Id, s: Sel, c: Id) {
                layout::add(me, c)
            }

            - "addConstraints:" "v@:@"
            fn(me: Id, s: Sel, l: Id) {
                for c in each(l) {
                    layout::add(me, c);
                }
            }

            - "removeConstraint:" "v@:@"
            fn(me: Id, s: Sel, c: Id) {
                layout::remove(me, c)
            }

            - "removeConstraints:" "v@:@"
            fn(me: Id, s: Sel, l: Id) {
                for c in each(l) {
                    layout::remove(me, c);
                }
            }

            - "intrinsicContentSize" "{CGSize=dd}@:"
            fn(me: Id, s: Sel) -> Size {
                Size { w: -1.0, h: -1.0 }
            }

            - "invalidateIntrinsicContentSize" "v@:"
            fn(me: Id, s: Sel) {
                changed(me)
            }

            - "fittingSize" "{CGSize=dd}@:"
            fn(me: Id, s: Sel) -> Size {
                let size = msg!(me, "intrinsicContentSize", () -> Size);
                let frame = view_of(me).frame.get();
                Size {
                    w: if size.w < 0.0 { frame.w } else { size.w },
                    h: if size.h < 0.0 { frame.h } else { size.h },
                }
            }

            - "safeAreaInsets" "{NSEdgeInsets=dddd}@:"
            fn(me: Id, s: Sel) -> Insets {
                Insets::default()
            }

            - "contentHuggingPriorityForOrientation:" "f@:q"
            fn(me: Id, s: Sel, o: i64) -> f32 {
                view_of(me).hug.get()[(o == 1) as usize]
            }

            - "setContentHuggingPriority:forOrientation:" "v@:fq"
            fn(me: Id, s: Sel, p: f32, o: i64) {
                let mut h = view_of(me).hug.get();
                h[(o == 1) as usize] = p;
                view_of(me).hug.set(h);
                changed(me);
            }

            - "contentCompressionResistancePriorityForOrientation:" "f@:q"
            fn(me: Id, s: Sel, o: i64) -> f32 {
                view_of(me).firm.get()[(o == 1) as usize]
            }

            - "setContentCompressionResistancePriority:forOrientation:" "v@:fq"
            fn(me: Id, s: Sel, p: f32, o: i64) {
                let mut h = view_of(me).firm.get();
                h[(o == 1) as usize] = p;
                view_of(me).firm.set(h);
                changed(me);
            }

            - "addTrackingArea:" "v@:@"
            fn(me: Id, s: Sel, a: Id) {
                if a == 0 || view_of(me).areas.borrow().contains(&a) {
                    return;
                }
                objc_retain(a);
                ivars::<Area>(a).view.set(me);
                view_of(me).areas.borrow_mut().push(a);
            }

            - "removeTrackingArea:" "v@:@"
            fn(me: Id, s: Sel, object: Id) {
                let had = {
                    let mut areas = view_of(me).areas.borrow_mut();
                    let n = areas.len();
                    areas.retain(|x| *x != object);
                    n != areas.len()
                };
                if had {
                    ivars::<Area>(object).view.set(0);
                    let w = view_of(me).win.get();
                    if w != 0 {
                        window::leave_area(w, object);
                    }
                    objc_release(object);
                }
            }

            - "trackingAreas" "@@:"
            fn(me: Id, s: Sel) -> Id {
                let l = view_of(me).areas.borrow().clone();
                list_of(&l)
            }

            - "updateTrackingAreas" "v@:"
            fn(me: Id, s: Sel) {}

            - "addTrackingRect:owner:userData:assumeInside:" "q@:{CGRect={CGPoint=dd}{CGSize=dd}}@^vc"
            fn(me: Id, s: Sel, r: Rect, owner: Id, data: usize, inside: i8) -> usize {
                let object = msg!(class("NSTrackingArea"), "alloc", () -> Id);
                msg!(
                    object,
                    "initWithRect:options:owner:userInfo:",
                    (Rect, usize, Id, Id) -> Id,
                    r,
                    0x81,
                    owner,
                    0
                );
                msg!(me, "addTrackingArea:", (Id) -> (), object);
                objc_release(object);
                object
            }

            - "removeTrackingRect:" "v@:q"
            fn(me: Id, s: Sel, a: usize) {
                if view_of(me).areas.borrow().contains(&a) {
                    msg!(me, "removeTrackingArea:", (Id) -> (), a)
                }
            }

            - "addCursorRect:cursor:" "v@:{CGRect={CGPoint=dd}{CGSize=dd}}@"
            fn(me: Id, s: Sel, r: Rect, c: Id) {
                view_of(me).cursors.borrow_mut().push((r, Own::new(c)));
            }

            - "removeCursorRect:cursor:" "v@:{CGRect={CGPoint=dd}{CGSize=dd}}@"
            fn(me: Id, s: Sel, rect: Rect, c: Id) {
                view_of(me)
                    .cursors
                    .borrow_mut()
                    .retain(|x| x.0 != rect || x.1.get() != c);
            }

            - "discardCursorRects" "v@:"
            fn(me: Id, s: Sel) {
                view_of(me).cursors.borrow_mut().clear();
            }

            - "enterFullScreenMode:withOptions:" "c@:@@"
            fn(me: Id, s: Sel, on: Id, o: Id) -> bool {
                partly!("NSView: enterFullScreenMode: is not supported, windows can go fullscreen");
                false
            }

            - "isInFullScreenMode" "c@:"
            fn(me: Id, s: Sel) -> bool {
                false
            }

            - "inLiveResize" "c@:"
            fn(me: Id, s: Sel) -> bool {
                false
            }

            - "canBecomeKeyView" "c@:"
            fn(me: Id, s: Sel) -> bool {
                msg!(me, "acceptsFirstResponder", () -> i8) != 0 && is_shown(me)
            }

            - "setNextKeyView:" "v@:@"
            fn(me: Id, s: Sel, o: Id) {}

            - "lockFocus" "v@:"
            fn(me: Id, s: Sel) {
                partly!("NSView: lockFocus has no effect, drawing happens in drawRect:");
            }

            - "unlockFocus" "v@:"
            fn(me: Id, s: Sel) {}

            - "effectiveAppearance" "@@:"
            fn(me: Id, s: Sel) -> Id {
                let l = view_of(me).look.get();
                if l != 0 {
                    l
                } else {
                    super::super::look::appearance()
                }
            }

            - "appearance" "@@:"
            fn(me: Id, s: Sel) -> Id {
                view_of(me).look.get()
            }

            - "setAppearance:" "v@:@"
            fn(me: Id, s: Sel, a: Id) {
                view_of(me).look.set(a);
                msg!(me, "viewDidChangeEffectiveAppearance", () -> ());
            }

            - "animator" "@@:"
            fn(me: Id, s: Sel) -> Id {
                me
            }

            - "displayLinkWithTarget:selector:" "@@:@:"
            fn(me: Id, s: Sel, t: Id, a: Sel) -> Id {
                super::super::link::make(t, a, view_of(me).win.get())
            }

            - "focusRingType" "Q@:"
            fn(me: Id, s: Sel) -> usize {
                0
            }

            - "setFocusRingType:" "v@:Q"
            fn(me: Id, s: Sel, t: usize) {}

            - "userInterfaceLayoutDirection" "q@:"
            fn(me: Id, s: Sel) -> i64 {
                0
            }

            - "enclosingScrollView" "@@:"
            fn(me: Id, s: Sel) -> Id {
                0
            }

            - "scrollRectToVisible:" "c@:{CGRect={CGPoint=dd}{CGSize=dd}}"
            fn(me: Id, s: Sel, r: Rect) -> bool {
                false
            }

            - "registerForDraggedTypes:" "v@:@"
            fn(me: Id, s: Sel, l: Id) {
                partly!("NSView: dropping files on a view is not supported");
            }

            - "unregisterDraggedTypes" "v@:"
            fn(me: Id, s: Sel) {}
        }
    }

    fn whole(value: f64) -> f64 {
        let r = value.round();
        if (value - r).abs() < 0.51 {
            r
        } else {
            value
        }
    }
}

fn classes() {
    inner::register()
}

pub unsafe fn on_state<T>(
    f: impl FnOnce(&mut State, &crate::mac::graphics::draw::Canvas) -> T,
) -> Option<T> {
    cg::with(target(), |s, t| f(s, t))
}

pub unsafe fn on_target(f: impl FnOnce(&mut State, &crate::mac::graphics::draw::Canvas)) {
    cg::with(target(), |s, t| f(s, t));
}
