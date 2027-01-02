use crate::order::*;
use std::sync::atomic::AtomicIsize;
use std::sync::Mutex;

use super::base::*;
use super::event::{self, EventData};
use super::screen::render_scale;
use super::view::{self, view_of, Area};
use super::{app, layout, text, ui};
use crate::mac::graphics::cg;
use crate::props;

pub struct Window {
    frame: Cell<Rect>,
    style: Cell<usize>,
    title: Own,
    content: Own,
    delegate: Weak,
    pub first: Cell<Id>,
    pub key: Cell<bool>,
    pub main: Cell<bool>,
    pub visible: Cell<bool>,
    number: Cell<isize>,
    back: Own,
    opaque: Cell<bool>,
    alpha: Cell<f64>,
    shadow: Cell<bool>,
    moves: Cell<bool>,
    kept: Cell<bool>,
    level: Cell<i64>,
    behavior: Cell<usize>,
    min: Cell<Size>,
    max: Cell<Size>,
    parent: Cell<Id>,
    kids: RefCell<Vec<Id>>,
    pub sheet: Cell<Id>,
    pub above: Cell<Id>,
    done: Own,
    down: [Own; 3],
    pub hover: RefCell<Vec<Id>>,
    inside: Cell<bool>,
    geo: Cell<bool>,
    stale: RefCell<Vec<Own>>,
    dirty: Cell<bool>,
    factor: Cell<f64>,
    full: Cell<bool>,
    told: Cell<bool>,
    pub mini: Cell<bool>,
    hidden: Cell<bool>,
    max_on: Cell<bool>,
    flat: Cell<bool>,
    title_hidden: Cell<i64>,
    fixed: Cell<bool>,
    by_back: Cell<bool>,
    deaf: Cell<bool>,
    editor: Own,
    buttons: [Own; 3],
    look: Own,
    name: Own,
    anim: Cell<i64>,
    restorable: Cell<bool>,
    tabbing: Cell<i64>,
    menu_out: Cell<bool>,
    controller: Own,
    rect_cursor: Cell<Id>,
    sharing: Cell<usize>,
    default: Own,
    initial: Own,
    note: Cell<bool>,
}

impl Default for Window {
    fn default() -> Window {
        Window {
            opaque: Cell::new(true),
            alpha: Cell::new(1.0),
            shadow: Cell::new(true),
            max: Cell::new(Size { w: 1e7, h: 1e7 }),
            number: Cell::new(NUMBER.fetch_add(1, Relaxed)),
            sharing: Cell::new(1),
            frame: zero(),
            style: zero(),
            title: zero(),
            content: zero(),
            delegate: zero(),
            first: zero(),
            key: zero(),
            main: zero(),
            visible: zero(),
            back: zero(),
            moves: zero(),
            kept: zero(),
            level: zero(),
            behavior: zero(),
            min: zero(),
            parent: zero(),
            kids: zero(),
            sheet: zero(),
            above: zero(),
            done: zero(),
            down: zero(),
            hover: zero(),
            inside: zero(),
            geo: zero(),
            stale: zero(),
            dirty: zero(),
            factor: Default::default(),
            full: zero(),
            told: zero(),
            mini: zero(),
            hidden: zero(),
            max_on: zero(),
            flat: zero(),
            title_hidden: zero(),
            fixed: zero(),
            by_back: zero(),
            deaf: zero(),
            editor: zero(),
            buttons: zero(),
            look: zero(),
            name: zero(),
            anim: zero(),
            restorable: zero(),
            tabbing: zero(),
            menu_out: zero(),
            controller: zero(),
            rect_cursor: zero(),
            default: zero(),
            initial: zero(),
            note: zero(),
        }
    }
}

fn zero<T: Default>() -> T {
    T::default()
}

static NUMBER: AtomicIsize = AtomicIsize::new(1);

static ALL: Mutex<Vec<Id>> = Mutex::new(Vec::new());

pub fn all() -> Vec<Id> {
    ALL.lock().unwrap().clone()
}

pub fn for_updates() -> Vec<Id> {
    let windows = ALL.lock().unwrap();
    if let &[object] = windows.as_slice() {
        let w = window_of(object);
        if !w.visible.get() || (!w.geo.get() && !w.dirty.get() && w.stale.borrow().is_empty()) {
            return vec![];
        }
    }
    windows.clone()
}

pub fn exists(o: Id) -> bool {
    ALL.lock().unwrap().contains(&o)
}

pub fn window_of(o: Id) -> &'static Window {
    unsafe { ivars::<Window>(o) }
}

const FULL: usize = 1 << 14;

pub fn content(o: Id) -> Id {
    window_of(o).content.get()
}

pub fn frame(o: Id) -> Rect {
    window_of(o).frame.get()
}

pub fn height(o: Id) -> f64 {
    frame(o).h
}

pub fn delegate(o: Id) -> Id {
    window_of(o).delegate.get()
}

fn screen_scale() -> f64 {
    if !ui::start() {
        return 1.0;
    }
    ui::with(|u| u.outputs.first().map_or(1.0, |o| o.factor()))
}

pub fn main_scale() -> f64 {
    screen_scale() * render_scale()
}

pub fn real_scale(window: Id) -> f64 {
    ui::with(|u| u.win(window).map(|w| w.area.scale())).unwrap_or_else(screen_scale)
}

pub fn scale(window: Id) -> f64 {
    grid(window).map_or_else(main_scale, |grid| grid.factor)
}

#[derive(Debug, PartialEq)]
struct Grid {
    factor: f64,
    points: Size,
}

impl Grid {
    fn smaller(points: Size, pixels: (u32, u32), scale: f64) -> Grid {
        let both = |side: u32| {
            let part = side as f64 * scale;
            [part.floor(), part.ceil()].map(|side| (side as u32).max(1))
        };
        let (wide, high) = (both(pixels.0), both(pixels.1));
        let grids =
            [(0, 0), (1, 1), (0, 1), (1, 0)].map(|(w, h)| Grid::new(points, (wide[w], high[h])));
        let cost = |grid: &Grid| {
            let stretched = (grid.points.w - points.w).abs() + (grid.points.h - points.h).abs();
            stretched + if grid.leaves_an_edge() { 100.0 } else { 0.0 }
        };
        let best = grids.into_iter().min_by(|a, b| cost(a).total_cmp(&cost(b)));
        best.unwrap()
    }

    fn leaves_an_edge(&self) -> bool {
        let side = |points: f64| points.fract() * self.factor > 0.45;
        side(self.points.w) || side(self.points.h)
    }

    fn new(points: Size, (wide, high): (u32, u32)) -> Grid {
        const HAIR: f64 = 0.01;
        let factors = (wide as f64 / points.w, high as f64 / points.h);
        let least = factors.0.min(factors.1);
        let near = least as f32;
        if factors.0 == factors.1 && near as f64 == least {
            return Grid {
                factor: least,
                points,
            };
        }
        let factor = if near as f64 > least {
            near.next_down()
        } else {
            near
        } as f64;
        let side = |pixels: u32| (pixels as f64 + HAIR) / factor;
        Grid {
            factor,
            points: Size {
                w: side(wide),
                h: side(high),
            },
        }
    }
}

fn grid(window: Id) -> Option<Grid> {
    let (points, pixels) = ui::with(|ui| {
        let win = ui.win(window)?;
        Some(((win.w.max(1), win.h.max(1)), win.area.size()))
    })?;
    let points = Size {
        w: points.0 as f64,
        h: points.1 as f64,
    };
    Some(Grid::smaller(points, pixels, render_scale()))
}

pub unsafe fn fit_content(window: Id) {
    let content = content(window);
    if content == 0 {
        return;
    }
    let own = window_of(window);
    let grid = grid(window).unwrap_or_else(|| Grid {
        factor: own.factor.get(),
        points: own.frame.get().size(),
    });
    let frame = Rect {
        x: 0.0,
        y: 0.0,
        w: grid.points.w,
        h: grid.points.h,
    };
    if msg!(content, "frame", () -> Rect) != frame {
        msg!(content, "setFrame:", (Rect) -> (), frame);
        view::place(window);
    }
    if own.factor.get() != grid.factor {
        rescaled(window);
    }
}

pub unsafe fn back(object: Id) -> [f64; 4] {
    cg::value(window_of(object).back.get()).unwrap_or(if super::look::dark() {
        [0.12, 0.12, 0.12, 1.0]
    } else {
        [0.93, 0.93, 0.93, 1.0]
    })
}

pub fn touch(o: Id) {
    window_of(o).geo.set(true);
}

pub fn dirty(o: Id) {
    window_of(o).dirty.set(true);
}

pub fn is_dirty(o: Id) -> bool {
    window_of(o).dirty.get()
}

pub unsafe fn forget(object: Id, view: Id) {
    let window = window_of(object);
    if window.first.get() == view {
        window.first.set(0);
        text::entry(object);
    }
    for owned in &window.down {
        if owned.get() == view {
            owned.set(0);
        }
    }
    let areas = view_of(view).areas.borrow().clone();
    window.hover.borrow_mut().retain(|a| !areas.contains(a));
    if window.rect_cursor.get() != 0 {
        window.rect_cursor.set(0);
    }
}

pub unsafe fn leave_area(o: Id, a: Id) {
    window_of(o).hover.borrow_mut().retain(|x| *x != a);
}

pub unsafe fn news(object: Id, what: &str) {
    let name = format!("NSWindow{what}Notification");
    let d = delegate(object);
    let text = format!("window{what}:");
    if responds(d, &text) {
        let n = msg!(
            class("NSNotification"),
            "notificationWithName:object:",
            (Id, Id) -> Id,
            cfstr(&name),
            object
        );
        tell(d, sel(&text), n);
    }
    post(&name, object);
}

unsafe fn apply(object: Id, new: Rect) {
    let window = window_of(object);
    let old = window.frame.replace(new);
    if old.size() != new.size() {
        fit_content(object);
        touch(object);
        dirty(object);
        if window.visible.get() {
            news(object, "DidResize");
        }
    }
    if old.origin() != new.origin() && window.visible.get() {
        news(object, "DidMove");
    }
}

fn screen_height() -> f64 {
    ui::with(|u| u.outputs.first().map_or(1080.0, |o| o.h as f64))
}

pub unsafe fn sync(object: Id) {
    let h = screen_height();
    if let Some(rect) = ui::with(|ui| {
        ui.win(object).map(|w| Rect {
            x: w.x as f64,
            y: h - (w.y + w.h) as f64,
            w: w.w as f64,
            h: w.h as f64,
        })
    }) {
        apply(object, rect);
    }
}

pub unsafe fn state(object: Id, full: bool, max: bool, hidden: bool) {
    let window = window_of(object);
    let was = window.full.get();
    if full != was {
        if !window.told.replace(false) {
            news(
                object,
                if full {
                    "WillEnterFullScreen"
                } else {
                    "WillExitFullScreen"
                },
            );
        }
        window.full.set(full);
    }
    window.max_on.set(max);
    sync(object);
    if full != was {
        news(
            object,
            if full {
                "DidEnterFullScreen"
            } else {
                "DidExitFullScreen"
            },
        );
    }
    if window.hidden.replace(hidden) != hidden {
        news(object, "DidChangeOcclusionState");
    }
    if !hidden {
        woken(object);
    }
}

pub unsafe fn woken(object: Id) {
    if window_of(object).mini.replace(false) {
        news(object, "DidDeminiaturize");
    }
}

pub unsafe fn rescaled(object: Id) {
    window_of(object).factor.set(scale(object));
    unsafe fn all(o: Id, list: &mut Vec<Id>) {
        list.push(o);
        for s in view_of(o).subs.borrow().iter() {
            all(*s, list);
        }
    }
    let mut list = vec![];
    if content(object) != 0 {
        all(content(object), &mut list);
    }
    for x in list {
        let y = view_of(x).layer.get();
        if y != 0 && !is_kind(y, "CAMetalLayer") {
            super::layer::set_scale(y, real_scale(object));
        }
        msg!(x, "viewDidChangeBackingProperties", () -> ());
    }
    news(object, "DidChangeBackingProperties");
    dirty(object);
}

pub unsafe fn show(object: Id) {
    let window = window_of(object);
    if window.visible.get() {
        return;
    }
    {
        let mut a = ALL.lock().unwrap();
        a.retain(|x| *x != object);
        a.insert(0, object);
    }
    window.visible.set(true);
    objc_retain(object);
    let frame = window.frame.get();
    let whole = |size: Size| {
        (
            if size.w < 1e5 { size.w as i32 } else { 0 },
            if size.h < 1e5 { size.h as i32 } else { 0 },
        )
    };
    let (min, max) = if window.style.get() & 8 == 0 && window.style.get() & 1 != 0 {
        let z = whole(frame.size());
        (z, z)
    } else {
        (whole(window.min.get()), whole(window.max.get()))
    };
    let up = if window.above.get() != 0 {
        window.above.get()
    } else {
        window.parent.get()
    };
    let title = text(window.title.get());
    let title = if title.is_empty() { app::name() } else { title };
    if ui::start() {
        super::wl::collect_from_now_on();
    }
    if ui::open(ui::Wish {
        key: object,
        title: &title,
        w: frame.w.max(1.0) as i32,
        h: frame.h.max(1.0) as i32,
        min,
        max,
        parent: up,
        full: window.told.get(),
        borderless: window.style.get() & 1 == 0,
    }) {
        let h = screen_height();
        ui::with(|ui| {
            let outputs = ui.outputs.first().cloned().unwrap_or_default();
            if let Some(w) = ui.win(object) {
                if !w.full && !w.max {
                    w.x = (frame.x as i32)
                        .min(outputs.x + outputs.w - w.w)
                        .max(outputs.x);
                    w.y = ((h - frame.y - frame.h) as i32)
                        .min(outputs.y + outputs.h - w.h)
                        .max(outputs.y);
                }
            }
            ui.set_icon(object, "applications-games");
        });
        sync(object);
    } else if up == 0 || !exists(up) {
        app::focus(object);
    }
    window.geo.set(true);
    window.dirty.set(true);
    view::place(object);
    settle(object);
    if content(object) != 0 && window.first.get() == 0 && window.initial.get() != 0 {
        msg!(object, "makeFirstResponder:", (Id) -> i8, window.initial.get());
    }
    news(object, "DidChangeOcclusionState");
    news(object, "DidChangeScreen");
}

pub unsafe fn hide(object: Id) {
    let window = window_of(object);
    if !window.visible.get() {
        return;
    }
    if window.key.get() {
        app::focus(0);
    }
    window.visible.set(false);
    window.hover.borrow_mut().clear();
    window.inside.set(false);
    for k in &window.down {
        k.set(0);
    }
    ui::with(|u| u.close(object));
    window.full.set(false);
    news(object, "DidChangeOcclusionState");
    let sheet = window.sheet.get();
    if sheet != 0 {
        hide(sheet);
    }
    objc_autorelease(object);
}

unsafe fn close(object: Id) {
    let window = window_of(object);
    objc_retain(object);
    news(object, "WillClose");
    let was = window.visible.get();
    if window.above.get() != 0 {
        end_sheet(window.above.get(), object, -1000);
    }
    hide(object);
    {
        let parent = window.parent.replace(0);
        if parent != 0 {
            window_of(parent).kids.borrow_mut().retain(|x| *x != object);
        }
    }
    if !window.kept.get() {
        objc_autorelease(object);
    }
    if was {
        app::closed(object);
    }
    objc_release(object);
}

pub unsafe fn want_close(object: Id) {
    let d = delegate(object);
    let ok = if responds(d, "windowShouldClose:") {
        msg!(d, "windowShouldClose:", (Id) -> i8, object) != 0
    } else if responds(object, "windowShouldClose:") {
        msg!(object, "windowShouldClose:", (Id) -> i8, object) != 0
    } else {
        true
    };
    if ok {
        msg!(object, "close", () -> ());
    }
}

unsafe fn begin_sheet(object: Id, s: Id, done: Id) {
    let window = window_of(s);
    window.above.set(object);
    window.done.adopt(if done != 0 {
        msg!(done, "copy", () -> Id)
    } else {
        0
    });
    window_of(object).sheet.set(s);
    news(object, "WillBeginSheet");
    let (rect, b) = (frame(object), frame(s));
    window.frame.set(Rect {
        x: rect.x + ((rect.w - b.w) / 2.0).round(),
        y: rect.y + ((rect.h - b.h) / 2.0).round(),
        ..b
    });
    show(s);
}

unsafe fn end_sheet(object: Id, s: Id, code: isize) {
    if s == 0 || window_of(s).above.get() != object {
        return;
    }
    let window = window_of(s);
    objc_retain(s);
    window.above.set(0);
    window_of(object).sheet.set(0);
    hide(s);
    news(object, "DidEndSheet");
    let done = window.done.clone();
    window.done.set(0);
    if done.get() != 0 {
        crate::call_block!(done.get(), (isize) -> (), code);
    }
    objc_autorelease(s);
}

unsafe fn full(object: Id) {
    let window = window_of(object);
    let on = !window.full.get();
    if !window.visible.get() {
        window.told.set(!window.told.get());
        return;
    }
    window.told.set(true);
    news(
        object,
        if on {
            "WillEnterFullScreen"
        } else {
            "WillExitFullScreen"
        },
    );
    if ui::with(|u| u.win(object).map(|w| w.fullscreen(on))).is_none() {
        state(object, on, false, false);
    }
    super::wl::flush();
}

pub unsafe fn settle(object: Id) {
    let window = window_of(object);
    let c = content(object);
    if c == 0 {
        window.geo.set(false);
        return;
    }
    if window.geo.replace(false) {
        layout::solve(c);
        view::place(object);
        window.stale.borrow_mut().clear();
        for x in views(object) {
            msg!(x.get(), "updateTrackingAreas", () -> ());
            reset_cursors(x.get());
        }
        window.geo.set(false);

        if window.inside.get() {
            if let Some(point) = mouse(object) {
                let new: Vec<Id> = areas(object, point);
                let mut h = window.hover.borrow_mut();
                for a in new {
                    if !h.contains(&a) {
                        h.push(a);
                    }
                }
            }
            set_cursor(object);
        }
    }
    let stale = window.stale.take();
    if !stale.is_empty() {
        for x in &stale {
            if view_of(x.get()).win.get() == object {
                reset_cursors(x.get());
            }
        }
        set_cursor(object);
    }
    if window.visible.get() && window.dirty.replace(false) && !view::paint(object) {
        window.dirty.set(true);
    }
}

fn views(object: Id) -> Vec<Own> {
    fn all(o: Id, objects: &mut Vec<Own>) {
        objects.push(Own::new(o));
        for s in unsafe { view_of(o) }.subs.borrow().iter() {
            all(*s, objects);
        }
    }
    let mut objects = vec![];
    if content(object) != 0 {
        all(content(object), &mut objects);
    }
    objects
}

unsafe fn reset_cursors(x: Id) {
    view_of(x).cursors.borrow_mut().clear();
    msg!(x, "resetCursorRects", () -> ());
}

pub fn mouse(object: Id) -> Option<Point> {
    ui::with(|u| u.mouse_in(object)).map(|(x, y)| Point {
        x,
        y: height(object) - y,
    })
}

unsafe fn each_view(object: Id, f: &mut dyn FnMut(Id)) {
    if object == 0 || view_of(object).hidden.get() {
        return;
    }
    f(object);
    let subs = view_of(object).subs.borrow().clone();
    for s in subs {
        each_view(s, f);
    }
}

unsafe fn areas(object: Id, point: Point) -> Vec<Id> {
    let mut l = vec![];
    let key = window_of(object).key.get();
    each_view(content(object), &mut |x| {
        let list = view_of(x).areas.borrow();
        if list.is_empty() {
            return;
        }
        let q = view::to_window(x).inverse().unwrap().apply(point);
        for a in list.iter() {
            let area = ivars::<Area>(*a);
            let options = area.opts.get();
            let rect = if options & 0x200 != 0 {
                view::bounds(x)
            } else {
                area.rect.get()
            };
            if rect.has(q)
                && (options & 0x80 != 0
                    || options & 0x40 != 0 && app::active()
                    || options & 0x20 != 0 && key
                    || options & 0x10 != 0 && window_of(object).first.get() == x)
            {
                l.push(*a);
            }
        }
    });
    l
}

unsafe fn area_event(object: Id, a: Id, text: &str, kind: usize, event_data: &EventData) {
    let area = ivars::<Area>(a);
    let owner = area.owner.get();
    let n = event::make(EventData {
        kind,
        area: a,
        win: object,
        ..event_data.clone()
    });
    if owner != 0 && responds(owner, text) {
        objc_retain(owner);
        tell(owner, sel(text), n);
        objc_release(owner);
    }
}

unsafe fn hover(object: Id, point: Option<Point>, event_data: &EventData) {
    let window = window_of(object);
    let new = point.map_or(vec![], |p| areas(object, p));
    let old = window.hover.replace(new.clone());
    if new == old {
        return;
    }
    for a in &old {
        if !new.contains(a) && v_has(object, *a) && ivars::<Area>(*a).opts.get() & 1 != 0 {
            area_event(object, *a, "mouseExited:", 9, event_data);
        }
    }
    for a in &new {
        if !old.contains(a) && v_has(object, *a) {
            let options = ivars::<Area>(*a).opts.get();
            if options & 1 != 0 {
                area_event(object, *a, "mouseEntered:", 8, event_data);
            }
            if options & 4 != 0 && v_has(object, *a) {
                area_event(object, *a, "cursorUpdate:", 17, event_data);
            }
        }
    }
}

unsafe fn v_has(object: Id, a: Id) -> bool {
    window_of(object).hover.borrow().contains(&a) || {
        let mut f = false;
        each_view(content(object), &mut |x| {
            f |= view_of(x).areas.borrow().contains(&a)
        });
        f
    }
}

unsafe fn set_cursor(object: Id) {
    let Some(point) = mouse(object) else { return };
    let mut c = 0;
    each_view(content(object), &mut |x| {
        let cursors = view_of(x).cursors.borrow();
        if cursors.is_empty() {
            return;
        }
        let q = view::to_window(x).inverse().unwrap().apply(point);
        if let Some(r) = cursors.iter().rev().find(|r| r.0.has(q)) {
            c = r.1.get();
        }
    });
    let window = window_of(object);
    if window.rect_cursor.replace(c) != c {
        let c = if c == 0 {
            msg!(class("NSCursor"), "arrowCursor", () -> Id)
        } else {
            c
        };
        msg!(c, "set", () -> ());
    }
}

unsafe fn hit(object: Id, point: Point) -> Id {
    let c = content(object);
    let h = if c == 0 {
        0
    } else {
        msg!(c, "hitTest:", (Point) -> Id, point)
    };
    if h == 0 {
        object
    } else {
        h
    }
}

unsafe fn dispatch(object: Id, n: Id) {
    let event_data = event::data(n);
    let window = window_of(object);
    let first = || {
        let f = window.first.get();
        if f == 0 {
            object
        } else {
            f
        }
    };
    if window.sheet.get() != 0 && matches!(event_data.kind, 1..=4 | 6 | 7 | 10 | 11 | 22 | 25..=27)
    {
        return;
    }
    let to = |r: Id, text: &'static str| {
        if r != 0 {
            objc_retain(r);
            tell(r, sel(text), n);
            objc_release(r);
        }
    };
    match event_data.kind {
        1 | 3 | 25 => {
            let i = match event_data.kind {
                1 => 0,
                3 => 1,
                _ => 2,
            };
            if window.deaf.get() {
                return;
            }
            let h = hit(object, event_data.at);
            if i == 0
                && h != object
                && h != window.first.get()
                && msg!(h, "acceptsFirstResponder", () -> i8) != 0
            {
                msg!(object, "makeFirstResponder:", (Id) -> i8, h);
            }
            if h != object {
                window.down[i].set(h);
            }
            to(h, ["mouseDown:", "rightMouseDown:", "otherMouseDown:"][i])
        }
        2 | 4 | 26 => {
            let i = match event_data.kind {
                2 => 0,
                4 => 1,
                _ => 2,
            };
            let h = window.down[i].clone();
            window.down[i].set(0);
            to(
                if h.get() == 0 {
                    hit(object, event_data.at)
                } else {
                    h.get()
                },
                ["mouseUp:", "rightMouseUp:", "otherMouseUp:"][i],
            );
            hover(
                object,
                window.inside.get().then_some(event_data.at),
                &event_data,
            );
        }
        5..=7 | 27 => {
            if event_data.kind == 5 || app::free() {
                hover(object, Some(event_data.at), &event_data);
                set_cursor(object);
            }
            if event_data.kind != 5 {
                let i = match event_data.kind {
                    6 => 0,
                    7 => 1,
                    _ => 2,
                };
                let h = window.down[i].clone();
                if h.get() != 0 {
                    return to(
                        h.get(),
                        ["mouseDragged:", "rightMouseDragged:", "otherMouseDragged:"][i],
                    );
                }
            }

            let mut told = vec![];
            let hover = window.hover.borrow().clone();
            for a in hover {
                if v_has(object, a) && ivars::<Area>(a).opts.get() & 2 != 0 {
                    let owner = ivars::<Area>(a).owner.get();
                    if owner != 0 && !told.contains(&owner) {
                        told.push(owner);
                        to(owner, "mouseMoved:");
                    }
                }
            }
            if window.moves.get() && !told.contains(&first()) {
                to(first(), "mouseMoved:");
            }
        }
        8 => {
            if event_data.area == 0 {
                window.inside.set(true);
                hover(object, Some(event_data.at), &event_data);
                window.rect_cursor.set(usize::MAX);
                set_cursor(object);
            }
        }
        9 => {
            if event_data.area == 0 {
                window.inside.set(false);
                hover(object, None, &event_data);
            }
        }
        10 => to(first(), "keyDown:"),
        11 => to(first(), "keyUp:"),
        12 => to(first(), "flagsChanged:"),
        22 => to(hit(object, event_data.at), "scrollWheel:"),
        _ => {}
    }
}

pub fn setup() {
    register();
    more();
    panel_more();
}

props! { more, NSWindow, Window {
    b "isOpaque" "setOpaque:" opaque bool,
    n "alphaValue" "setAlphaValue:" alpha f64,
    b "hasShadow" "setHasShadow:" shadow bool,
    b "acceptsMouseMovedEvents" "setAcceptsMouseMovedEvents:" moves bool,
    n "level" "setLevel:" level i64,
    n "collectionBehavior" "setCollectionBehavior:" behavior usize,
    w "delegate" "setDelegate:" delegate Id,
    b "titlebarAppearsTransparent" "setTitlebarAppearsTransparent:" flat bool,
    n "titleVisibility" "setTitleVisibility:" title_hidden i64,
    b "isMovableByWindowBackground" "setMovableByWindowBackground:" by_back bool,
    b "ignoresMouseEvents" "setIgnoresMouseEvents:" deaf bool,
    o "appearance" "setAppearance:" look Id,
    c "identifier" "setIdentifier:" name Id,
    n "animationBehavior" "setAnimationBehavior:" anim i64,
    b "isRestorable" "setRestorable:" restorable bool,
    n "tabbingMode" "setTabbingMode:" tabbing i64,
    b "isExcludedFromWindowsMenu" "setExcludedFromWindowsMenu:" menu_out bool,
    o "windowController" "setWindowController:" controller Id,
    n "sharingType" "setSharingType:" sharing usize,
    o "initialFirstResponder" "setInitialFirstResponder:" initial Id,
    b "isDocumentEdited" "setDocumentEdited:" note bool
} }

props! { panel_more, NSPanel, Panel {
    b "isFloatingPanel" "setFloatingPanel:" floats bool,
    b "becomesKeyOnlyIfNeeded" "setBecomesKeyOnlyIfNeeded:" shy bool,
    b "worksWhenModal" "setWorksWhenModal:" modal bool
} }

#[derive(Default)]
pub struct Panel {
    floats: Cell<bool>,
    shy: Cell<bool>,
    modal: Cell<bool>,
}

classes! {
    class NSWindow: NSResponder [Window] {
        + "contentRectForFrameRect:styleMask:" "{CGRect={CGPoint=dd}{CGSize=dd}}@:{CGRect={CGPoint=dd}{CGSize=dd}}Q"
        fn(me: Id, s: Sel, r: Rect, k: usize) -> Rect {
            r
        }

        + "frameRectForContentRect:styleMask:" "{CGRect={CGPoint=dd}{CGSize=dd}}@:{CGRect={CGPoint=dd}{CGSize=dd}}Q"
        fn(me: Id, s: Sel, r: Rect, k: usize) -> Rect {
            r
        }

        + "minFrameWidthWithTitle:styleMask:" "d@:@Q"
        fn(me: Id, s: Sel, t: Id, k: usize) -> f64 {
            100.0
        }

        + "windowNumberAtPoint:belowWindowWithWindowNumber:" "q@:{CGPoint=dd}q"
        fn(me: Id, s: Sel, p: Point, n: isize) -> isize {
            let o = ui::with(|u| u.over());
            if o != 0 && exists(o) && frame(o).has(p) {
                window_of(o).number.get()
            } else {
                0
            }
        }

        + "windowWithContentViewController:" "@@:@"
        fn(me: Id, s: Sel, c: Id) -> Id {
            let object = msg!(c, "view", () -> Id);
            let rect = Rect {
                x: 0.0,
                y: 0.0,
                ..msg!(object, "frame", () -> Rect)
            };
            let o = objc_autorelease(msg!(
                msg!(me, "alloc", () -> Id),
                "initWithContentRect:styleMask:backing:defer:",
                (Rect, usize, usize, i8) -> Id,
                rect,
                15,
                2,
                0
            ));
            msg!(o, "setContentViewController:", (Id) -> (), c);
            o
        }

        + "setAllowsAutomaticWindowTabbing:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {}

        - "contentRectForFrameRect:" "{CGRect={CGPoint=dd}{CGSize=dd}}@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) -> Rect {
            r
        }

        - "frameRectForContentRect:" "{CGRect={CGPoint=dd}{CGSize=dd}}@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) -> Rect {
            r
        }

        - "init" "@@:"
        fn(me: Id, s: Sel) -> Id {
            msg!(
                me,
                "initWithContentRect:styleMask:backing:defer:",
                (Rect, usize, usize, i32) -> Id,
                Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 100.0,
                    h: 100.0
                },
                0,
                2,
                0
            )
        }

        - "initWithContentRect:styleMask:backing:defer:" "@@:{CGRect={CGPoint=dd}{CGSize=dd}}QQc"
        fn(me: Id, s: Sel, r: Rect, k: usize, b: usize, defer: i8) -> Id {
            let window = window_of(me);
            window.frame.set(r);
            window.style.set(k & !FULL);
            window.told.set(k & FULL != 0);
            ALL.lock().unwrap().push(me);
            let object = msg!(
                msg!(class("NSView"), "alloc", () -> Id),
                "initWithFrame:",
                (Rect) -> Id,
                Rect {
                    x: 0.0,
                    y: 0.0,
                    ..r
                }
            );
            msg!(me, "setContentView:", (Id) -> (), object);
            objc_release(object);
            ivars::<view::Responder>(me).next.set(0);
            me
        }

        - "initWithContentRect:styleMask:backing:defer:screen:" "@@:{CGRect={CGPoint=dd}{CGSize=dd}}QQc@"
        fn(me: Id, s: Sel, r: Rect, k: usize, b: usize, defer: i8, scr: Id) -> Id {
            msg!(
                me,
                "initWithContentRect:styleMask:backing:defer:",
                (Rect, usize, usize, i32) -> Id,
                r,
                k,
                b,
                defer as i32
            )
        }

        - "dealloc" "v@:"
        fn(me: Id, s: Sel) {
            ALL.lock().unwrap().retain(|x| *x != me);
            ui::with(|u| u.close(me));
            view::SPOTS.lock().unwrap().retain(|s| s.win != me);
            let c = content(me);
            if c != 0 {
                ivars::<view::Responder>(c).next.set(0);
                view::join(c, 0);
            }
            parent!("NSWindow", me, "dealloc", () -> ())
        }

        - "frame" "{CGRect={CGPoint=dd}{CGSize=dd}}@:"
        fn(me: Id, s: Sel) -> Rect {
            frame(me)
        }

        - "setFrame:display:" "v@:{CGRect={CGPoint=dd}{CGSize=dd}}c"
        fn(me: Id, s: Sel, r: Rect, on: i8) {
            let h = screen_height();
            let window = window_of(me);
            let rect = Rect {
                w: r.w.max(1.0).round(),
                h: r.h.max(1.0).round(),
                ..r
            };
            let fixed = window.style.get() & 8 == 0 && window.style.get() & 1 != 0;
            let ok = ui::with(|ui| match ui.win(me) {
                Some(w) => {
                    if w.full || w.max {
                        return false;
                    }
                    if fixed {
                        let z = (rect.w as i32, rect.h as i32);
                        w.limits(z, z);
                    }
                    w.x = rect.x as i32;
                    w.y = (h - rect.y - rect.h) as i32;
                    w.resize(rect.w as i32, rect.h as i32);
                    true
                }
                None => true,
            });
            if ok {
                apply(me, rect);
            }
        }

        - "setFrame:display:animate:" "v@:{CGRect={CGPoint=dd}{CGSize=dd}}cc"
        fn(me: Id, s: Sel, r: Rect, on: i8, a: i8) {
            msg!(me, "setFrame:display:", (Rect, i32) -> (), r, on as i32)
        }

        - "setFrameOrigin:" "v@:{CGPoint=dd}"
        fn(me: Id, s: Sel, p: Point) {
            let rect = frame(me);
            msg!(
                me,
                "setFrame:display:",
                (Rect, i32) -> (),
                Rect {
                    x: p.x,
                    y: p.y,
                    ..rect
                },
                1
            )
        }

        - "setFrameTopLeftPoint:" "v@:{CGPoint=dd}"
        fn(me: Id, s: Sel, p: Point) {
            let rect = frame(me);
            msg!(
                me,
                "setFrame:display:",
                (Rect, i32) -> (),
                Rect {
                    x: p.x,
                    y: p.y - rect.h,
                    ..rect
                },
                1
            )
        }

        - "setContentSize:" "v@:{CGSize=dd}"
        fn(me: Id, s: Sel, z: Size) {
            let rect = frame(me);
            msg!(
                me,
                "setFrame:display:",
                (Rect, i32) -> (),
                Rect {
                    x: rect.x,
                    y: rect.y + rect.h - z.h,
                    w: z.w,
                    h: z.h
                },
                1
            )
        }

        - "center" "v@:"
        fn(me: Id, s: Sel) {
            let rect = msg!(msg!(me, "screen", () -> Id), "visibleFrame", () -> Rect);
            let f = frame(me);
            msg!(
                me,
                "setFrameOrigin:",
                (Point) -> (),
                Point {
                    x: (rect.x + (rect.w - f.w) / 2.0).round(),
                    y: (rect.y + (rect.h - f.h) / 2.0).round()
                }
            )
        }

        - "contentLayoutRect" "{CGRect={CGPoint=dd}{CGSize=dd}}@:"
        fn(me: Id, s: Sel) -> Rect {
            Rect {
                x: 0.0,
                y: 0.0,
                ..frame(me)
            }
        }

        - "minSize" "{CGSize=dd}@:"
        fn(me: Id, s: Sel) -> Size {
            window_of(me).min.get()
        }

        - "maxSize" "{CGSize=dd}@:"
        fn(me: Id, s: Sel) -> Size {
            window_of(me).max.get()
        }

        - "contentMinSize" "{CGSize=dd}@:"
        fn(me: Id, s: Sel) -> Size {
            window_of(me).min.get()
        }

        - "contentMaxSize" "{CGSize=dd}@:"
        fn(me: Id, s: Sel) -> Size {
            window_of(me).max.get()
        }

        - "setMinSize:" "v@:{CGSize=dd}"
        fn(me: Id, s: Sel, z: Size) {
            limit(me, z, window_of(me).max.get())
        }

        - "setContentMinSize:" "v@:{CGSize=dd}"
        fn(me: Id, s: Sel, z: Size) {
            limit(me, z, window_of(me).max.get())
        }

        - "setMaxSize:" "v@:{CGSize=dd}"
        fn(me: Id, s: Sel, z: Size) {
            limit(me, window_of(me).min.get(), z)
        }

        - "setContentMaxSize:" "v@:{CGSize=dd}"
        fn(me: Id, s: Sel, z: Size) {
            limit(me, window_of(me).min.get(), z)
        }

        - "setAspectRatio:" "v@:{CGSize=dd}"
        fn(me: Id, s: Sel, z: Size) {
            crate::partly!("NSWindow: the desktop cannot keep an aspect ratio");
        }

        - "setContentAspectRatio:" "v@:{CGSize=dd}"
        fn(me: Id, s: Sel, z: Size) {
            crate::partly!("NSWindow: the desktop cannot keep an aspect ratio");
        }

        - "styleMask" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            window_of(me).style.get() | if window_of(me).full.get() { FULL } else { 0 }
        }

        - "setStyleMask:" "v@:Q"
        fn(me: Id, s: Sel, k: usize) {
            window_of(me).style.set(k & !FULL);
            ui::with(|ui| {
                if let Some(w) = ui.win(me) {
                    w.border(k & 1 != 0)
                }
            });
            if (k & FULL != 0) != window_of(me).full.get() {
                full(me);
            }
        }

        - "title" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let title = window_of(me).title.get();
            if title == 0 {
                cfstr("")
            } else {
                title
            }
        }

        - "setTitle:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            window_of(me).title.adopt(msg!(t, "copy", () -> Id));
            let t = text(t);
            ui::with(|ui| {
                if let Some(w) = ui.win(me) {
                    w.title(&t)
                }
            });
            super::wl::flush();
        }

        - "setSubtitle:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {}

        - "contentView" "@@:"
        fn(me: Id, s: Sel) -> Id {
            content(me)
        }

        - "setContentView:" "v@:@"
        fn(me: Id, s: Sel, c: Id) {
            let window = window_of(me);
            let old = window.content.clone();
            if old.get() == c {
                return;
            }
            if old.get() != 0 {
                view::join(old.get(), 0);
                ivars::<view::Responder>(old.get()).next.set(0);
            }
            window.content.set(c);
            if c != 0 {
                if view_of(c).up.get() != 0 {
                    msg!(c, "removeFromSuperview", () -> ());
                }
                ivars::<view::Responder>(c).next.set(me);
                let rect = frame(me);
                msg!(
                    c,
                    "setFrame:",
                    (Rect) -> (),
                    Rect {
                        x: 0.0,
                        y: 0.0,
                        ..rect
                    }
                );
                view::join(c, me);
            }
            dirty(me);
        }

        - "backgroundColor" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let c = window_of(me).back.get();
            if c == 0 {
                msg!(class("NSColor"), "windowBackgroundColor", () -> Id)
            } else {
                c
            }
        }

        - "setBackgroundColor:" "v@:@"
        fn(me: Id, s: Sel, c: Id) {
            window_of(me).back.set(c);
            dirty(me);
        }

        - "windowNumber" "q@:"
        fn(me: Id, s: Sel) -> isize {
            window_of(me).number.get()
        }

        - "isVisible" "c@:"
        fn(me: Id, s: Sel) -> bool {
            window_of(me).visible.get() && !window_of(me).mini.get()
        }

        - "isKeyWindow" "c@:"
        fn(me: Id, s: Sel) -> bool {
            window_of(me).key.get()
        }

        - "isMainWindow" "c@:"
        fn(me: Id, s: Sel) -> bool {
            window_of(me).main.get()
        }

        - "canBecomeKeyWindow" "c@:"
        fn(me: Id, s: Sel) -> bool {
            window_of(me).style.get() & 1 != 0
        }

        - "canBecomeMainWindow" "c@:"
        fn(me: Id, s: Sel) -> bool {
            window_of(me).style.get() & 1 != 0 && window_of(me).above.get() == 0
        }

        - "makeKeyWindow" "v@:"
        fn(me: Id, s: Sel) {
            if !super::wl::is_loaded() && window_of(me).visible.get() {
                app::focus(me);
            }
        }

        - "makeMainWindow" "v@:"
        fn(me: Id, s: Sel) {}

        - "becomeKeyWindow" "v@:"
        fn(me: Id, s: Sel) {
            news(me, "DidBecomeKey")
        }

        - "resignKeyWindow" "v@:"
        fn(me: Id, s: Sel) {
            news(me, "DidResignKey")
        }

        - "becomeMainWindow" "v@:"
        fn(me: Id, s: Sel) {
            news(me, "DidBecomeMain")
        }

        - "resignMainWindow" "v@:"
        fn(me: Id, s: Sel) {
            news(me, "DidResignMain")
        }

        - "makeKeyAndOrderFront:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            show(me);
            msg!(me, "makeKeyWindow", () -> ());
        }

        - "orderFront:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            show(me)
        }

        - "orderFrontRegardless" "v@:"
        fn(me: Id, s: Sel) {
            show(me)
        }

        - "orderBack:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            show(me)
        }

        - "orderOut:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            hide(me)
        }

        - "orderWindow:relativeTo:" "v@:qq"
        fn(me: Id, s: Sel, how: i64, n: isize) {
            if how == 0 {
                hide(me)
            } else {
                show(me)
            }
        }

        - "close" "v@:"
        fn(me: Id, s: Sel) {
            close(me)
        }

        - "performClose:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            if window_of(me).style.get() & 2 != 0 {
                want_close(me)
            }
        }

        - "isReleasedWhenClosed" "c@:"
        fn(me: Id, s: Sel) -> bool {
            !window_of(me).kept.get()
        }

        - "setReleasedWhenClosed:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            window_of(me).kept.set(on == 0)
        }

        - "miniaturize:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            if window_of(me).mini.get() {
                return;
            }
            news(me, "WillMiniaturize");
            ui::with(|ui| {
                if let Some(w) = ui.win(me) {
                    w.minimise()
                }
            });
            super::wl::flush();
            window_of(me).mini.set(true);
            news(me, "DidMiniaturize");
        }

        - "performMiniaturize:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            msg!(me, "miniaturize:", (Id) -> (), o)
        }

        - "deminiaturize:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            if !window_of(me).visible.get() {
                show(me);
            }
            woken(me);
        }

        - "isMiniaturized" "c@:"
        fn(me: Id, s: Sel) -> bool {
            window_of(me).mini.get()
        }

        - "zoom:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            let on = !window_of(me).max_on.get();
            ui::with(|ui| {
                if let Some(w) = ui.win(me) {
                    w.maximise(on)
                }
            });
            super::wl::flush();
        }

        - "performZoom:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            msg!(me, "zoom:", (Id) -> (), o)
        }

        - "isZoomed" "c@:"
        fn(me: Id, s: Sel) -> bool {
            window_of(me).max_on.get()
        }

        - "toggleFullScreen:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            full(me)
        }

        - "occlusionState" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            if window_of(me).visible.get() && !window_of(me).hidden.get() {
                2
            } else {
                0
            }
        }

        - "isOnActiveSpace" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        - "isMovable" "c@:"
        fn(me: Id, s: Sel) -> bool {
            !window_of(me).fixed.get()
        }

        - "setMovable:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            window_of(me).fixed.set(on == 0)
        }

        - "isResizable" "c@:"
        fn(me: Id, s: Sel) -> bool {
            window_of(me).style.get() & 8 != 0
        }

        - "screen" "@@:"
        fn(me: Id, s: Sel) -> Id {
            super::screen::screen_of(me)
        }

        - "backingScaleFactor" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            scale(me)
        }

        - "convertRectToBacking:" "{CGRect={CGPoint=dd}{CGSize=dd}}@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) -> Rect {
            let k = scale(me);
            Rect {
                x: r.x * k,
                y: r.y * k,
                w: (r.w * k).round(),
                h: (r.h * k).round(),
            }
        }

        - "convertRectFromBacking:" "{CGRect={CGPoint=dd}{CGSize=dd}}@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) -> Rect {
            let k = scale(me);
            Rect {
                x: r.x / k,
                y: r.y / k,
                w: r.w / k,
                h: r.h / k,
            }
        }

        - "convertRectToScreen:" "{CGRect={CGPoint=dd}{CGSize=dd}}@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) -> Rect {
            let rect = frame(me);
            Rect {
                x: r.x + rect.x,
                y: r.y + rect.y,
                ..r
            }
        }

        - "convertRectFromScreen:" "{CGRect={CGPoint=dd}{CGSize=dd}}@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) -> Rect {
            let rect = frame(me);
            Rect {
                x: r.x - rect.x,
                y: r.y - rect.y,
                ..r
            }
        }

        - "convertPointToScreen:" "{CGPoint=dd}@:{CGPoint=dd}"
        fn(me: Id, s: Sel, p: Point) -> Point {
            let rect = frame(me);
            Point {
                x: p.x + rect.x,
                y: p.y + rect.y,
            }
        }

        - "convertPointFromScreen:" "{CGPoint=dd}@:{CGPoint=dd}"
        fn(me: Id, s: Sel, p: Point) -> Point {
            let rect = frame(me);
            Point {
                x: p.x - rect.x,
                y: p.y - rect.y,
            }
        }

        - "mouseLocationOutsideOfEventStream" "{CGPoint=dd}@:"
        fn(me: Id, s: Sel) -> Point {
            let mouse = super::screen::mouse();
            let rect = frame(me);
            Point {
                x: mouse.x - rect.x,
                y: mouse.y - rect.y,
            }
        }

        - "firstResponder" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let first = window_of(me).first.get();
            if first == 0 {
                me
            } else {
                first
            }
        }

        - "makeFirstResponder:" "c@:@"
        fn(me: Id, s: Sel, r: Id) -> bool {
            let window = window_of(me);
            let old = window.first.get();
            let object = if r == me || is_kind(r, "NSView") && view_of(r).win.get() != me {
                0
            } else {
                r
            };
            if object == old {
                return true;
            }
            if old != 0 {
                objc_retain(old);
                let ok = msg!(old, "resignFirstResponder", () -> i8) != 0;
                objc_autorelease(old);
                if !ok {
                    return false;
                }
            }
            window.first.set(0);
            if object == 0 {
                text::entry(me);
                return true;
            }
            if window.first.get() != 0 {
                return true;
            }
            window.first.set(object);
            let ok = msg!(object, "becomeFirstResponder", () -> i8) != 0;
            if !ok && window.first.get() == object {
                window.first.set(0);
            }
            text::entry(me);
            ok
        }

        - "acceptsFirstResponder" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        - "keyDown:" "v@:@"
        fn(me: Id, s: Sel, e: Id) {
            let object = content(me);
            if object == 0 || msg!(object, "performKeyEquivalent:", (Id) -> i8, e) == 0 {
                parent!("NSWindow", me, "keyDown:", (Id) -> (), e);
            }
        }

        - "fieldEditor:forObject:" "@@:c@"
        fn(me: Id, s: Sel, make: i8, o: Id) -> Id {
            let window = window_of(me);
            if window.editor.get() == 0 && make != 0 {
                let e = new("NSTextView");
                msg!(e, "setFieldEditor:", (i32) -> (), 1);
                window.editor.set(e);
            }
            window.editor.get()
        }

        - "endEditingFor:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            let window = window_of(me);
            if window.editor.get() != 0 && window.first.get() == window.editor.get() {
                msg!(me, "makeFirstResponder:", (Id) -> i8, 0);
            }
        }

        - "sendEvent:" "v@:@"
        fn(me: Id, s: Sel, e: Id) {
            dispatch(me, e)
        }

        - "postEvent:atStart:" "v@:@c"
        fn(me: Id, s: Sel, e: Id, first: i8) {
            event::post_object(e, first != 0)
        }

        - "currentEvent" "@@:"
        fn(me: Id, s: Sel) -> Id {
            msg!(app::current(), "currentEvent", () -> Id)
        }

        - "nextEventMatchingMask:" "@@:Q"
        fn(me: Id, s: Sel, m: usize) -> Id {
            msg!(
                app::current(),
                "nextEventMatchingMask:untilDate:inMode:dequeue:",
                (usize, Id, Id, i32) -> Id,
                m,
                msg!(class("NSDate"), "distantFuture", () -> Id),
                cfstr("NSEventTrackingRunLoopMode"),
                1
            )
        }

        - "performKeyEquivalent:" "c@:@"
        fn(me: Id, s: Sel, e: Id) -> bool {
            let c = content(me);
            c != 0 && msg!(c, "performKeyEquivalent:", (Id) -> i8, e) != 0
        }

        - "performWindowDragWithEvent:" "v@:@"
        fn(me: Id, s: Sel, e: Id) {
            window_of(me).down[0].set(0);
            ui::with(|u| u.start_move(me))
        }

        - "invalidateCursorRectsForView:" "v@:@"
        fn(me: Id, s: Sel, object: Id) {
            let mut stale = window_of(me).stale.borrow_mut();
            if object != 0 && !stale.iter().any(|x| x.get() == object) {
                stale.push(Own::new(object));
            }
        }

        - "resetCursorRects" "v@:"
        fn(me: Id, s: Sel) {
            for x in views(me) {
                reset_cursors(x.get());
            }
            set_cursor(me);
        }

        - "enableCursorRects" "v@:"
        fn(me: Id, s: Sel) {}

        - "disableCursorRects" "v@:"
        fn(me: Id, s: Sel) {}

        - "display" "v@:"
        fn(me: Id, s: Sel) {
            window_of(me).dirty.set(true);
            settle(me)
        }

        - "displayIfNeeded" "v@:"
        fn(me: Id, s: Sel) {
            settle(me)
        }

        - "setViewsNeedDisplay:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            if on != 0 {
                dirty(me)
            }
        }

        - "layoutIfNeeded" "v@:"
        fn(me: Id, s: Sel) {
            settle(me)
        }

        - "childWindows" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let l = window_of(me).kids.borrow().clone();
            list_of(&l)
        }

        - "parentWindow" "@@:"
        fn(me: Id, s: Sel) -> Id {
            window_of(me).parent.get()
        }

        - "addChildWindow:ordered:" "v@:@q"
        fn(me: Id, s: Sel, object: Id, how: i64) {
            window_of(object).parent.set(me);
            {
                let mut l = window_of(me).kids.borrow_mut();
                l.retain(|x| *x != object);
                l.push(object);
            }
            if window_of(me).visible.get() {
                show(object);
            }
        }

        - "removeChildWindow:" "v@:@"
        fn(me: Id, s: Sel, object: Id) {
            window_of(me).kids.borrow_mut().retain(|x| *x != object);
            if window_of(object).parent.get() == me {
                window_of(object).parent.set(0);
            }
        }

        - "beginSheet:completionHandler:" "v@:@@?"
        fn(me: Id, s: Sel, o: Id, b: Id) {
            begin_sheet(me, o, b)
        }

        - "beginCriticalSheet:completionHandler:" "v@:@@?"
        fn(me: Id, s: Sel, o: Id, b: Id) {
            begin_sheet(me, o, b)
        }

        - "endSheet:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            end_sheet(me, o, 0)
        }

        - "endSheet:returnCode:" "v@:@q"
        fn(me: Id, s: Sel, o: Id, c: isize) {
            end_sheet(me, o, c)
        }

        - "attachedSheet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            window_of(me).sheet.get()
        }

        - "isSheet" "c@:"
        fn(me: Id, s: Sel) -> bool {
            window_of(me).above.get() != 0
        }

        - "sheetParent" "@@:"
        fn(me: Id, s: Sel) -> Id {
            window_of(me).above.get()
        }

        - "standardWindowButton:" "@@:Q"
        fn(me: Id, s: Sel, k: usize) -> Id {
            let Some(buttons) = window_of(me).buttons.get(k) else {
                return 0;
            };
            if buttons.get() == 0 {
                buttons.set(new("NSButton"));
            }
            buttons.get()
        }

        - "effectiveAppearance" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let l = window_of(me).look.get();
            if l != 0 {
                l
            } else {
                super::look::appearance()
            }
        }

        - "defaultButtonCell" "@@:"
        fn(me: Id, s: Sel) -> Id {
            window_of(me).default.get()
        }

        - "setDefaultButtonCell:" "v@:@"
        fn(me: Id, s: Sel, b: Id) {
            window_of(me).default.set(b)
        }

        - "animator" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        - "setToolbar:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {}

        - "toolbar" "@@:"
        fn(me: Id, s: Sel) -> Id {
            0
        }

        - "setFrameAutosaveName:" "c@:@"
        fn(me: Id, s: Sel, n: Id) -> bool {
            true
        }

        - "setFrameUsingName:" "c@:@"
        fn(me: Id, s: Sel, n: Id) -> bool {
            false
        }

        - "saveFrameUsingName:" "v@:@"
        fn(me: Id, s: Sel, n: Id) {}

        - "displayLinkWithTarget:selector:" "@@:@:"
        fn(me: Id, s: Sel, t: Id, a: Sel) -> Id {
            super::link::make(t, a, me)
        }

        - "deviceDescription" "@@:"
        fn(me: Id, s: Sel) -> Id {
            msg!(super::screen::screen_of(me), "deviceDescription", () -> Id)
        }

        - "setColorSpace:" "v@:@"
        fn(me: Id, s: Sel, c: Id) {}

        - "setDepthLimit:" "v@:i"
        fn(me: Id, s: Sel, n: i32) {}

        - "setAccessibilityLabel:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {}
    }

    class NSPanel: NSWindow [Panel] {}
}

unsafe fn limit(object: Id, min: Size, max: Size) {
    let window = window_of(object);
    window.min.set(min);
    window.max.set(max);
    let q = |v: f64| if v < 1e5 { v.round() as i32 } else { 0 };
    ui::with(|ui| {
        if let Some(w) = ui.win(object) {
            w.limits((q(min.w), q(min.h)), (q(max.w), q(max.h)))
        }
    });
    let rect = frame(object);
    let size = Size {
        w: rect.w.clamp(min.w, max.w.max(min.w)),
        h: rect.h.clamp(min.h, max.h.max(min.h)),
    };
    if size != rect.size() {
        msg!(object, "setContentSize:", (Size) -> (), size);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREENS: [(u32, u32); 8] = [
        (1366, 768),
        (1364, 770),
        (1920, 1080),
        (1920, 1200),
        (2256, 1504),
        (2560, 1440),
        (2880, 1800),
        (3840, 2160),
    ];

    fn points_on(pixels: (u32, u32), desktop: f64) -> Size {
        Size {
            w: (pixels.0 as f64 / desktop).floor(),
            h: (pixels.1 as f64 / desktop).floor(),
        }
    }

    fn drawn(grid: &Grid) -> (u32, u32) {
        let factor = grid.factor as f32 as f64;
        let side = |points: f64| (points * factor) as u32;
        (side(grid.points.w), side(grid.points.h))
    }

    fn uncovered(pixels: u32, factor: f64) -> f64 {
        pixels as f64 - (pixels as f64 / factor).floor() * factor
    }

    #[test]
    fn the_picture_ends_at_the_last_pixel() {
        for screen in SCREENS {
            for desktop in [1.0, 1.25, 1.5, 1.75, 2.0] {
                for percent in [100, 85, 75, 65, 50] {
                    let scale = percent as f64 / 100.0;
                    let points = points_on(screen, desktop);
                    let grid = Grid::smaller(points, screen, scale);
                    let what = format!("{screen:?} {desktop} {percent} {grid:?}");
                    let (wide, high) = drawn(&grid);
                    assert!(
                        (wide as f64 - screen.0 as f64 * scale).abs() < 1.0,
                        "{what}"
                    );
                    assert!(
                        (high as f64 - screen.1 as f64 * scale).abs() < 1.0,
                        "{what}"
                    );
                    assert!((grid.points.w - points.w).abs() < 1.6, "{what}");
                    assert!((grid.points.h - points.h).abs() < 1.6, "{what}");
                    let edge = uncovered(wide, grid.factor).max(uncovered(high, grid.factor));
                    let whole = points.w * desktop == screen.0 as f64
                        && points.h * desktop == screen.1 as f64;
                    assert!(edge <= 0.5 || !whole, "{what}");
                }
            }
        }
    }

    #[test]
    fn whole_factors_change_nothing() {
        let points = Size { w: 801.0, h: 603.0 };
        for factor in [1, 2, 3] {
            let grid = Grid::new(points, (801 * factor, 603 * factor));
            assert_eq!((grid.factor, grid.points), (factor as f64, points));
        }
    }
}
