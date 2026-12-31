use super::base::*;
use super::view::{self, view_of};
use super::{app, event, layout, look, window};
use crate::mac::foundation;
use crate::mac::graphics::draw::{Path, Step};
use crate::mac::graphics::{cg, font};
use crate::props;

#[derive(Default)]
pub struct Control {
    pub target: Weak,
    pub action: Cell<Sel>,
    off: Cell<bool>,
    font: Own,
    align: Cell<i64>,
    text: RefCell<String>,
    lines: Cell<i64>,
    cut: Cell<i64>,
    one: Cell<bool>,
    now: Cell<bool>,
}

fn control_of(o: Id) -> &'static Control {
    unsafe { ivars::<Control>(o) }
}

pub fn title(o: Id) -> String {
    control_of(o).text.borrow().clone()
}

unsafe fn fire(object: Id) -> bool {
    let control = control_of(object);
    control.action.get() != 0
        && msg!(
            object,
            "sendAction:to:",
            (Sel, Id) -> i8,
            control.action.get(),
            control.target.get()
        ) != 0
}

unsafe fn plain(object: Id) -> String {
    if is_kind(object, "NSAttributedString") {
        text(msg!(object, "string", () -> Id))
    } else if object == 0 || is_kind(object, "NSString") {
        text(object)
    } else {
        text(msg!(object, "description", () -> Id))
    }
}

pub unsafe fn split(text: &str, f: Id, w: f64, wrap: bool) -> Vec<String> {
    let (name, z, b) = look::font_of(f);
    let mut lines = vec![];
    for path in text.split('\n') {
        if wrap && w > 1.0 && font::width(&name, b, z, path) > w {
            lines.extend(font::wrap(&name, b, z, path, w));
        } else {
            lines.push(path.to_string());
        }
    }
    lines
}

pub unsafe fn line(f: Id) -> (f64, f64) {
    let (n, z, b) = look::font_of(f);
    let m = font::metrics(&n, b, z);
    (m.0, m.2.max(m.0 + m.1).ceil())
}

pub unsafe fn text_size(text: &str, f: Id, most: f64) -> Size {
    let (name, z, b) = look::font_of(f);
    let parts = split(text, f, most, most > 1.0);
    Size {
        w: parts
            .iter()
            .map(|l| font::width(&name, b, z, l))
            .fold(0.0, f64::max)
            .ceil(),
        h: (parts.len() as f64 * line(f).1).ceil(),
    }
}

unsafe fn draw_text(
    text: &str,
    rect: Rect,
    f: Id,
    ink: [f64; 4],
    align: i64,
    wrap: bool,
    middle: bool,
) {
    let (name, z, b) = look::font_of(f);
    let (up, h) = line(f);
    let parts = split(text, f, rect.w, wrap);
    let mut y = if middle {
        rect.y + ((rect.h - h * parts.len() as f64) / 2.0).max(0.0).round()
    } else {
        rect.y
    };
    let old = view::on_state(|state, to| {
        let o = state.clone();
        state.clip(to, &Path::rect(rect));
        o
    });
    for line in parts {
        let x = match align {
            1 => ((rect.w - font::width(&name, b, z, &line)) / 2.0).max(0.0),
            2 => (rect.w - font::width(&name, b, z, &line)).max(0.0),
            _ => 0.0,
        };
        look::write(&line, rect.x + x, y + up, f, ink);
        y += h;
    }
    if let Some(o) = old {
        view::on_target(|s, _| *s = o);
    }
}

unsafe fn shape(path: &Path, fill: Option<[f64; 4]>, edge: Option<([f64; 4], f64)>) {
    view::on_target(|state, canvas| {
        let mut s = state.clone();
        if let Some(c) = fill {
            s.fill = c;
            s.fill(canvas, path);
        }
        if let Some((c, w)) = edge {
            s.stroke = c;
            s.width = w;
            s.stroke(canvas, path);
        }
    });
}

fn gray(a: f64) -> [f64; 4] {
    let c = look::label();
    [c[0], c[1], c[2], a]
}

const BLUE: [f64; 4] = [0.0, 0.42, 0.93, 1.0];

unsafe fn resized(o: Id) {
    msg!(o, "invalidateIntrinsicContentSize", () -> ());
    view::dirty(o);
}

#[derive(Default)]
pub struct Button {
    kind: Cell<i64>,
    flat: Cell<bool>,
    bezel: Cell<i64>,
    state: Cell<i64>,
    down: Cell<bool>,
    image: Own,
    other: Own,
    tint: Own,
    back: Own,
    place: Cell<i64>,
    scaling: Cell<i64>,
    key: RefCell<String>,
    mods: Cell<usize>,
    ink: Own,
    alternate: Own,
    mixed: Cell<bool>,
    clear: Cell<bool>,
}

fn button_of(o: Id) -> &'static Button {
    unsafe { ivars::<Button>(o) }
}

fn is_box(k: i64) -> bool {
    k == 3 || k == 4
}

unsafe fn click(object: Id) {
    if control_of(object).off.get() {
        return;
    }
    let button = button_of(object);
    match button.kind.get() {
        1..=3 | 6 => button.state.set((button.state.get() == 0) as i64),
        4 => {
            button.state.set(1);
            let up = view_of(object).up.get();
            if up != 0 {
                for s in view_of(up).subs.borrow().clone() {
                    if s != object
                        && is_kind(s, "NSButton")
                        && button_of(s).kind.get() == 4
                        && control_of(s).action.get() == control_of(object).action.get()
                    {
                        button_of(s).state.set(0);
                        view::dirty(s);
                    }
                }
            }
        }
        _ => {}
    }
    view::dirty(object);
    objc_retain(object);
    fire(object);
    objc_autorelease(object);
}

unsafe fn button_size(object: Id) -> Size {
    let button = button_of(object);
    let text = title(object);
    let i = button.image.get();
    let mut size = if text.is_empty() || button.place.get() == 1 {
        Size::default()
    } else {
        text_size(&text, control_of(object).font.get(), 0.0)
    };
    if is_box(button.kind.get()) {
        size.w += 20.0;
        size.h = size.h.max(16.0);
    } else if i != 0 {
        let s = msg!(i, "size", () -> Size);
        if size.w == 0.0 {
            size = s;
        } else {
            size = Size {
                w: size.w + s.w + 6.0,
                h: size.h.max(s.h),
            };
        }
    }
    if !button.flat.get() && !is_box(button.kind.get()) {
        size.w += 28.0;
        size.h = (size.h + 8.0).max(24.0);
    }
    size
}

unsafe fn draw_button(object: Id) {
    let button = button_of(object);
    let bounds = view::bounds(object);
    let off = control_of(object).off.get();
    let main = &*button.key.borrow() == "\r";
    let mut ink = cg::value(button.ink.get()).unwrap_or(look::label());
    let mut left = 0.0;
    let on = button.state.get() != 0;
    let kind = button.kind.get();
    if is_box(kind) {
        let rect = Rect {
            x: 1.0,
            y: ((bounds.h - 14.0) / 2.0).round(),
            w: 14.0,
            h: 14.0,
        };
        let path = if kind == 4 {
            Path::oval(rect)
        } else {
            Path::rounded(rect, 3.0)
        };
        shape(
            &path,
            Some(if on { BLUE } else { look::field() }),
            Some((gray(0.4), 1.0)),
        );
        if on {
            if kind == 4 {
                shape(&Path::oval(rect.inset(4.0, 4.0)), Some([1.0; 4]), None);
            } else {
                let at = |x: f64, y: f64| Point {
                    x: rect.x + x,
                    y: rect.y + y,
                };
                shape(
                    &Path(vec![
                        Step::Move(at(3.0, 7.0)),
                        Step::Line(at(6.0, 10.0)),
                        Step::Line(at(11.0, 4.0)),
                    ]),
                    None,
                    Some(([1.0; 4], 1.8)),
                );
            }
        }
        left = 20.0;
    } else if !button.flat.get() {
        let rounded = Path::rounded(bounds.inset(0.5, 0.5), 6.0);
        let fill = cg::value(button.back.get()).unwrap_or(if main || on {
            BLUE
        } else {
            cg::value(msg!(class("NSColor"), "controlColor", () -> Id)).unwrap()
        });
        if (main || on) && button.ink.get() == 0 {
            ink = [1.0; 4];
        }
        let k = if button.down.get() { 0.82 } else { 1.0 };
        shape(
            &rounded,
            Some([fill[0] * k, fill[1] * k, fill[2] * k, fill[3]]),
            Some((gray(0.2), 1.0)),
        );
    }
    if off {
        ink[3] *= 0.4;
    }
    let i = if (button.down.get() || on) && button.other.get() != 0 {
        button.other.get()
    } else {
        button.image.get()
    };
    let text = title(object);
    let alone = text.is_empty() || button.place.get() == 1;
    let area = Rect {
        x: left,
        w: bounds.w - left,
        ..bounds
    };
    if i != 0 {
        let size = msg!(i, "size", () -> Size);
        let k = if button.scaling.get() == 2 {
            1.0
        } else {
            (area.w / size.w.max(1.0))
                .min(area.h / size.h.max(1.0))
                .min(if button.scaling.get() == 3 { 1e9 } else { 1.0 })
        };
        let z = Size {
            w: size.w * k,
            h: size.h * k,
        };
        let tw = if alone {
            0.0
        } else {
            text_size(&text, control_of(object).font.get(), 0.0).w + 6.0
        };
        let x = area.x + ((area.w - z.w - tw) / 2.0).max(0.0);
        let rect = Rect {
            x,
            y: (area.h - z.h) / 2.0,
            w: z.w,
            h: z.h,
        };
        look::draw_icon(
            i,
            rect,
            if off {
                0.4
            } else if button.down.get() {
                0.7
            } else {
                1.0
            },
            button.tint.get(),
        );
        if !alone {
            draw_text(
                &text,
                Rect {
                    x: x + z.w + 6.0,
                    ..area
                },
                control_of(object).font.get(),
                ink,
                0,
                false,
                true,
            );
        }
    } else if !text.is_empty() {
        draw_text(
            &text,
            area,
            control_of(object).font.get(),
            ink,
            if left > 0.0 { 0 } else { 1 },
            false,
            true,
        );
    }
}

#[derive(Default)]
pub struct Field {
    ink: Own,
    back: Own,
    bezel: Cell<bool>,
    border: Cell<bool>,
    draws: Cell<bool>,
    edit: Cell<bool>,
    fixed: Cell<bool>,
    hint: RefCell<String>,
    editor: Own,
    delegate: Weak,
    most: Cell<f64>,
    secret: Cell<bool>,
    style: Cell<i64>,
}

fn field_of(o: Id) -> &'static Field {
    unsafe { ivars::<Field>(o) }
}

unsafe fn inside(object: Id) -> Rect {
    let bounds = view::bounds(object);
    if field_of(object).bezel.get() || field_of(object).border.get() {
        bounds.inset(4.0, 3.0)
    } else {
        bounds
    }
}

pub unsafe fn edit(object: Id) -> bool {
    let field = field_of(object);
    let win = view_of(object).win.get();
    if win == 0 || !field.edit.get() || control_of(object).off.get() {
        return false;
    }
    if field.editor.get() == 0 {
        let e = msg!(
            msg!(class("NSTextView"), "alloc", () -> Id),
            "initWithFrame:",
            (Rect) -> Id,
            inside(object)
        );
        field.editor.adopt(e);
        msg!(e, "setFieldEditor:", (i32) -> (), 1);
        msg!(e, "setDrawsBackground:", (i32) -> (), 0);
        msg!(e, "setFont:", (Id) -> (), control_of(object).font.get());
        msg!(e, "setTextColor:", (Id) -> (), field.ink.get());
        msg!(e, "setAutoresizingMask:", (usize) -> (), 18);
        ivars::<super::text::Text>(e).secret.set(field.secret.get());
        msg!(e, "setString:", (Id) -> (), string(&title(object)));
        msg!(object, "addSubview:", (Id) -> (), e);
        msg!(e, "selectAll:", (Id) -> (), 0);
        msg!(e, "setDelegate:", (Id) -> (), object);
        tell_field(object, "BeginEditing");
    }
    msg!(win, "makeFirstResponder:", (Id) -> i8, field.editor.get()) != 0
}

unsafe fn tell_field(object: Id, what: &str) {
    let name = format!("NSControlTextDid{what}Notification");
    let text = format!("controlTextDid{what}:");
    let delegate = field_of(object).delegate.get();
    if responds(delegate, &text) {
        let n = msg!(
            class("NSNotification"),
            "notificationWithName:object:",
            (Id, Id) -> Id,
            cfstr(&name),
            object
        );
        tell(delegate, sel(&text), n);
    }
    post(&name, object);
}

unsafe fn next_field(object: Id, back: bool) {
    let win = view_of(object).win.get();
    if win == 0 {
        return;
    }

    unsafe fn walk(o: Id, list: &mut Vec<Id>) {
        if is_kind(o, "NSTextField")
            && field_of(o).edit.get()
            && !control_of(o).off.get()
            && view::is_shown(o)
        {
            list.push(o);
        }
        for s in view_of(o).subs.borrow().iter() {
            walk(*s, list);
        }
    }
    let mut list = vec![];
    walk(window::content(win), &mut list);
    if let Some(i) = list.iter().position(|x| *x == object) {
        let n = list.len();
        let to = list[if back { i + n - 1 } else { i + 1 } % n];
        msg!(win, "makeFirstResponder:", (Id) -> i8, to);
    }
}

unsafe fn field_size(object: Id) -> Size {
    let field = field_of(object);
    let text = title(object);
    let t = if text.is_empty() {
        field.hint.borrow().clone()
    } else {
        text
    };
    let one = control_of(object).one.get() || field.bezel.get();
    let mut size = text_size(
        &t,
        control_of(object).font.get(),
        if one { 0.0 } else { field.most.get() },
    );
    if field.bezel.get() || field.border.get() {
        size.w += 8.0;
        size.h += 6.0;
    }
    size
}

unsafe fn make_field(key: Id, t: Id) -> Id {
    let object = objc_autorelease(msg!(
        msg!(key, "alloc", () -> Id),
        "initWithFrame:",
        (Rect) -> Id,
        Rect::default()
    ));
    msg!(object, "setStringValue:", (Id) -> (), t);
    object
}

unsafe fn make_label(key: Id, t: Id) -> Id {
    let field = make_field(key, t);
    let d = field_of(field);
    d.edit.set(false);
    d.bezel.set(false);
    d.draws.set(false);
    d.fixed.set(true);
    msg!(field, "sizeToFit", () -> ());
    field
}

#[derive(Default)]
pub struct Framed {
    kind: Cell<usize>,
    fill: Own,
    edge: Own,
    width: Cell<f64>,
    corner: Cell<f64>,
    margin: Cell<Size>,
    clear: Cell<bool>,
    content: Own,
    title: Own,
    place: Cell<usize>,
    line: Cell<usize>,
}

unsafe fn fit_box(object: Id) {
    let framed = ivars::<Framed>(object);
    let i = framed.content.get();
    if i != 0 {
        let margin = framed.margin.get();
        let inset = view::bounds(object)
            .inset(margin.w + framed.width.get(), margin.h + framed.width.get());
        let rect = Rect {
            w: inset.w.max(0.0),
            h: inset.h.max(0.0),
            ..inset
        };
        if view_of(i).frame.get() != rect {
            msg!(i, "setFrame:", (Rect) -> (), rect);
        }
    }
}

#[derive(Default)]
pub struct Stack {
    views: RefCell<Vec<(Id, i64)>>,
    down: Cell<bool>,
    gap: Cell<f64>,
    edges: Cell<Insets>,
    spread: Cell<i64>,
    align: Cell<i64>,
    keep: Cell<bool>,
    gaps: RefCell<Vec<(Id, f64)>>,
}

unsafe fn wanted(object: Id) -> Size {
    let size = msg!(object, "fittingSize", () -> Size);
    let (w, h) = layout::fixed(object);
    Size {
        w: w.unwrap_or(size.w),
        h: h.unwrap_or(size.h),
    }
}

pub unsafe fn stacked(o: Id) -> bool {
    let up = view_of(o).up.get();
    is_kind(up, "NSStackView") && ivars::<Stack>(up).views.borrow().iter().any(|x| x.0 == o)
}

unsafe fn shown(object: Id) -> Vec<(Id, i64)> {
    let stack = ivars::<Stack>(object);
    let mut views = stack.views.borrow().clone();
    views.retain(|x| stack.keep.get() || !view_of(x.0).hidden.get());
    views.sort_by_key(|x| x.1);
    views
}

unsafe fn gap(object: Id, a: Id) -> f64 {
    let d = ivars::<Stack>(object);
    let g = d.gaps.borrow().iter().find(|g| g.0 == a).map(|g| g.1);
    g.unwrap_or(d.gap.get())
}

unsafe fn stack_size(object: Id) -> Size {
    let stack = ivars::<Stack>(object);
    let list = shown(object);
    let edges = stack.edges.get();
    let (mut long, mut wide) = (0.0, 0.0f64);
    for (i, x) in list.iter().enumerate() {
        let size = wanted(x.0);
        let (a, b) = if stack.down.get() {
            (size.h, size.w)
        } else {
            (size.w, size.h)
        };
        long += a + if i + 1 < list.len() {
            gap(object, x.0)
        } else {
            0.0
        };
        wide = wide.max(b);
    }
    if stack.down.get() {
        Size {
            w: wide + edges.left + edges.right,
            h: long + edges.top + edges.bottom,
        }
    } else {
        Size {
            w: long + edges.left + edges.right,
            h: wide + edges.top + edges.bottom,
        }
    }
}

unsafe fn arrange(object: Id) {
    let stack = ivars::<Stack>(object);
    let list = shown(object);
    if list.is_empty() {
        return;
    }
    let edges = stack.edges.get();
    let bounds = view::bounds(object);
    let down = stack.down.get();
    let (from, room, side, wide) = if down {
        (
            edges.top,
            bounds.h - edges.top - edges.bottom,
            edges.left,
            bounds.w - edges.left - edges.right,
        )
    } else {
        (
            edges.left,
            bounds.w - edges.left - edges.right,
            edges.top,
            bounds.h - edges.top - edges.bottom,
        )
    };
    let mut z: Vec<(f64, f64)> = list
        .iter()
        .map(|x| {
            let size = wanted(x.0);
            if down {
                (size.h, size.w)
            } else {
                (size.w, size.h)
            }
        })
        .collect();
    let count = list.len();
    let gaps: f64 = list[..count - 1].iter().map(|x| gap(object, x.0)).sum();
    let sum: f64 = z.iter().map(|z| z.0).sum();
    let free = room - gaps - sum;
    let mut extra = 0.0;
    match stack.spread.get() {
        0 => {
            let i = list
                .iter()
                .position(|x| {
                    let z = msg!(x.0, "intrinsicContentSize", () -> Size);
                    (if down { z.h } else { z.w }) < 0.0
                })
                .unwrap_or(count - 1);
            z[i].0 = (z[i].0 + free).max(0.0);
        }
        1 => z
            .iter_mut()
            .for_each(|z| z.0 = ((room - gaps) / count as f64).max(0.0)),
        2 if sum > 0.0 => z.iter_mut().for_each(|z| z.0 *= (room - gaps) / sum),
        3 | 4 if count > 1 => extra = (free / (count - 1) as f64).max(0.0),
        _ => {}
    }

    let areas = stack.spread.get() < 0;
    let part = |g: i64| -> f64 {
        let q: Vec<usize> = (0..count).filter(|i| list[*i].1 == g).collect();
        q.iter()
            .map(|i| z[*i].0 + gap(object, list[*i].0))
            .sum::<f64>()
            - q.last().map_or(0.0, |i| gap(object, list[*i].0))
    };
    let mut at = from;
    let mut last = 1;
    for i in 0..count {
        let (x, g) = list[i];
        if areas && g != last {
            at = if g == 2 {
                at.max(from + (room - part(2)) / 2.0)
            } else {
                at.max(from + room - part(3))
            };
            last = g;
        }
        let (long, own) = z[i];
        let (p, w) = match stack.align.get() {
            3 | 5 | 1 => (0.0, own.min(wide)),
            4 | 6 | 2 => (wide - own.min(wide), own.min(wide)),
            7 | 8 => (0.0, wide),
            _ => ((wide - own.min(wide)) / 2.0, own.min(wide)),
        };
        let rect = if down {
            Rect {
                x: side + p,
                y: at,
                w,
                h: long,
            }
        } else {
            Rect {
                x: at,
                y: side + p,
                w: long,
                h: w,
            }
        };
        let r = if msg!(object, "isFlipped", () -> i8) != 0 {
            rect
        } else {
            Rect {
                y: bounds.h - rect.y - rect.h,
                ..rect
            }
        };
        let r = Rect {
            x: r.x.round(),
            y: r.y.round(),
            w: r.w.round(),
            h: r.h.round(),
        };
        if view_of(x).frame.get() != r {
            msg!(x, "setFrame:", (Rect) -> (), r);
        }
        at += long + gap(object, x) + extra;
    }
}

unsafe fn insert(object: Id, x: Id, g: i64, at: Option<usize>) {
    if x == 0 {
        return;
    }
    let stack = ivars::<Stack>(object);
    stack.views.borrow_mut().retain(|y| y.0 != x);
    if view_of(x).up.get() != object {
        msg!(object, "addSubview:", (Id) -> (), x);
    }
    let mut views = stack.views.borrow_mut();
    let n = views.len();
    views.insert(at.unwrap_or(n).min(n), (x, g));
    drop(views);
    resized(object);
}

#[derive(Default)]
pub struct Progress {
    round: Cell<bool>,
    sure: Cell<bool>,
    at: Cell<f64>,
    min: Cell<f64>,
    max: Cell<f64>,
    timer: Own,
    turn: Cell<f64>,
    stay: Cell<bool>,
    size: Cell<usize>,
}

unsafe fn animate(object: Id, on: bool) {
    let progress = ivars::<Progress>(object);
    if on == (progress.timer.get() != 0) {
        return;
    }
    if on {
        progress.timer.set(foundation::timer(
            0.04,
            true,
            Box::new(move || {
                if view::is_shown(object) {
                    let d = ivars::<Progress>(object);
                    d.turn.set((d.turn.get() + 0.04) % 1000.0);
                    view::dirty(object);
                }
            }),
        ));
    } else {
        let t = progress.timer.clone();
        progress.timer.set(0);
        msg!(t.get(), "invalidate", () -> ());
    }
    view::dirty(object);
}

unsafe fn draw_progress(object: Id) {
    let progress = ivars::<Progress>(object);
    let bounds = view::bounds(object);
    let part = ((progress.at.get() - progress.min.get())
        / (progress.max.get() - progress.min.get()).max(1e-9))
    .clamp(0.0, 1.0);
    if progress.round.get() {
        let k = bounds.w.min(bounds.h) / 2.0;
        let (x, y) = (bounds.w / 2.0, bounds.h / 2.0);
        if progress.timer.get() == 0 && !progress.stay.get() {
            return;
        }
        for i in 0..12 {
            let a = i as f64 / 12.0 * std::f64::consts::TAU;
            let age = (i as f64 / 12.0 - progress.turn.get()).rem_euclid(1.0);
            let at = |q: f64| Point {
                x: x + a.sin() * k * q,
                y: y - a.cos() * k * q,
            };
            shape(
                &Path(vec![Step::Move(at(0.5)), Step::Line(at(0.92))]),
                None,
                Some((gray(0.15 + 0.6 * age), k * 0.16)),
            );
        }
        return;
    }
    let h = 6.0f64.min(bounds.h);
    let rect = Rect {
        x: 0.0,
        y: ((bounds.h - h) / 2.0).round(),
        w: bounds.w,
        h,
    };
    shape(&Path::rounded(rect, h / 2.0), Some(gray(0.15)), None);
    let q = if progress.sure.get() {
        Rect {
            w: rect.w * part,
            ..rect
        }
    } else {
        if progress.timer.get() == 0 {
            return;
        }
        let w = rect.w * 0.3;
        Rect {
            x: (rect.w - w) * (0.5 - 0.5 * (progress.turn.get() * 3.0).cos()),
            w,
            ..rect
        }
    };
    if q.w > 0.0 {
        shape(
            &Path::rounded(q, (h / 2.0).min(q.w / 2.0)),
            Some(BLUE),
            None,
        );
    }
}

#[derive(Default)]
pub struct Moving {
    time: Cell<f64>,
    curve: Own,
    done: Own,
    implicit: Cell<bool>,
}

fn moving() -> Id {
    static M: std::sync::OnceLock<Id> = std::sync::OnceLock::new();
    *M.get_or_init(|| unsafe {
        let o = create(class("NSAnimationContext"));
        ivars::<Moving>(o).time.set(0.25);
        o
    })
}

unsafe fn group(b: Id, done: Id) {
    let d = ivars::<Moving>(moving());
    let old = (d.time.replace(0.25), d.done.clone());
    d.done.set(0);
    if b != 0 {
        crate::call_block!(b, (Id) -> (), moving());
    }
    let time = d.time.replace(old.0);
    let own = d.done.clone();
    d.done.set(old.1.get());
    for object in [done, own.get()] {
        if object != 0 {
            let owned = Own::new(objc_autorelease(msg!(object, "copy", () -> Id)));
            foundation::timer(
                time.max(0.0),
                false,
                Box::new(move || crate::call_block!(owned.get(), () -> ())),
            );
        }
    }
}

pub fn setup() {
    register();
    buttons();
    fields();
    boxes();
    times();
}

props! { buttons, NSButton, Button {
    o "bezelColor" "setBezelColor:" back Id,
    n "bezelStyle" "setBezelStyle:" bezel i64,
    n "imageScaling" "setImageScaling:" scaling i64,
    n "keyEquivalentModifierMask" "setKeyEquivalentModifierMask:" mods usize,
    b "allowsMixedState" "setAllowsMixedState:" mixed bool,
    b "isTransparent" "setTransparent:" clear bool,
    n "imagePosition" "setImagePosition:" place i64
} }

props! { fields, NSTextField, Field {
    o "textColor" "setTextColor:" ink Id,
    o "backgroundColor" "setBackgroundColor:" back Id,
    w "delegate" "setDelegate:" delegate Id,
    b "isBordered" "setBordered:" border bool,
    b "drawsBackground" "setDrawsBackground:" draws bool,
    b "isEditable" "setEditable:" edit bool,
    n "preferredMaxLayoutWidth" "setPreferredMaxLayoutWidth:" most f64,
    n "bezelStyle" "setBezelStyle:" style i64
} }

props! { boxes, NSBox, Framed {
    n "boxType" "setBoxType:" kind usize,
    n "borderType" "setBorderType:" line usize,
    o "fillColor" "setFillColor:" fill Id,
    o "borderColor" "setBorderColor:" edge Id,
    n "borderWidth" "setBorderWidth:" width f64,
    n "cornerRadius" "setCornerRadius:" corner f64,
    b "isTransparent" "setTransparent:" clear bool,
    c "title" "setTitle:" title Id,
    n "titlePosition" "setTitlePosition:" place usize
} }

props! { times, NSAnimationContext, Moving {
    n "duration" "setDuration:" time f64,
    o "timingFunction" "setTimingFunction:" curve Id,
    c "completionHandler" "setCompletionHandler:" done Id,
    b "allowsImplicitAnimation" "setAllowsImplicitAnimation:" implicit bool
} }

classes! {
    class NSControl: NSView [Control] {
        - "isFlipped" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        - "cell" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        - "controlView" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        - "target" "@@:"
        fn(me: Id, s: Sel) -> Id {
            control_of(me).target.get()
        }

        - "setTarget:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            control_of(me).target.set(t)
        }

        - "action" ":@:"
        fn(me: Id, s: Sel) -> Sel {
            control_of(me).action.get()
        }

        - "setAction:" "v@::"
        fn(me: Id, s: Sel, a: Sel) {
            control_of(me).action.set(a)
        }

        - "sendAction:to:" "c@::@"
        fn(me: Id, s: Sel, a: Sel, t: Id) -> bool {
            if app::current() == 0 {
                return false;
            }
            msg!(
                app::current(),
                "sendAction:to:from:",
                (Sel, Id, Id) -> i8,
                a,
                t,
                me
            ) != 0
        }

        - "isEnabled" "c@:"
        fn(me: Id, s: Sel) -> bool {
            !control_of(me).off.get()
        }

        - "setEnabled:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            control_of(me).off.set(on == 0);
            view::dirty(me);
        }

        - "font" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let font = control_of(me).font.get();
            if font == 0 {
                look::font("sans-serif", 13.0, false)
            } else {
                font
            }
        }

        - "setFont:" "v@:@"
        fn(me: Id, s: Sel, f: Id) {
            control_of(me).font.set(f);
            resized(me);
        }

        - "alignment" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            control_of(me).align.get()
        }

        - "setAlignment:" "v@:q"
        fn(me: Id, s: Sel, a: i64) {
            control_of(me).align.set(a);
            view::dirty(me);
        }

        - "stringValue" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&title(me))
        }

        - "setStringValue:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            *control_of(me).text.borrow_mut() = plain(t);
            resized(me);
        }

        - "attributedStringValue" "@@:"
        fn(me: Id, s: Sel) -> Id {
            objc_autorelease(msg!(
                msg!(class("NSAttributedString"), "alloc", () -> Id),
                "initWithString:",
                (Id) -> Id,
                string(&title(me))
            ))
        }

        - "setAttributedStringValue:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            msg!(me, "setStringValue:", (Id) -> (), string(&plain(t)))
        }

        - "objectValue" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&title(me))
        }

        - "setObjectValue:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            msg!(me, "setStringValue:", (Id) -> (), string(&plain(t)))
        }

        - "intValue" "i@:"
        fn(me: Id, s: Sel) -> i32 {
            title(me).trim().parse::<f64>().unwrap_or(0.0) as i32
        }

        - "integerValue" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            title(me).trim().parse::<f64>().unwrap_or(0.0) as i64
        }

        - "doubleValue" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            title(me).trim().parse().unwrap_or(0.0)
        }

        - "floatValue" "f@:"
        fn(me: Id, s: Sel) -> f32 {
            title(me).trim().parse().unwrap_or(0.0)
        }

        - "setIntValue:" "v@:i"
        fn(me: Id, s: Sel, n: i32) {
            msg!(me, "setStringValue:", (Id) -> (), string(&n.to_string()))
        }

        - "setIntegerValue:" "v@:q"
        fn(me: Id, s: Sel, n: i64) {
            msg!(me, "setStringValue:", (Id) -> (), string(&n.to_string()))
        }

        - "setDoubleValue:" "v@:d"
        fn(me: Id, s: Sel, n: f64) {
            msg!(me, "setStringValue:", (Id) -> (), string(&n.to_string()))
        }

        - "usesSingleLineMode" "c@:"
        fn(me: Id, s: Sel) -> bool {
            control_of(me).one.get()
        }

        - "setUsesSingleLineMode:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            control_of(me).one.set(on != 0)
        }

        - "setWraps:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            control_of(me).one.set(on == 0)
        }

        - "setScrollable:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            if on != 0 {
                control_of(me).one.set(true);
            }
        }

        - "maximumNumberOfLines" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            control_of(me).lines.get()
        }

        - "setMaximumNumberOfLines:" "v@:q"
        fn(me: Id, s: Sel, n: i64) {
            control_of(me).lines.set(n);
            if n == 1 {
                control_of(me).one.set(true);
            }
        }

        - "lineBreakMode" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            control_of(me).cut.get()
        }

        - "setLineBreakMode:" "v@:q"
        fn(me: Id, s: Sel, n: i64) {
            control_of(me).cut.set(n);
            control_of(me).one.set(n >= 2);
        }

        - "isContinuous" "c@:"
        fn(me: Id, s: Sel) -> bool {
            control_of(me).now.get()
        }

        - "setContinuous:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            control_of(me).now.set(on != 0)
        }

        - "setControlSize:" "v@:Q"
        fn(me: Id, s: Sel, n: usize) {}

        - "sizeThatFits:" "{CGSize=dd}@:{CGSize=dd}"
        fn(me: Id, s: Sel, z: Size) -> Size {
            msg!(me, "intrinsicContentSize", () -> Size)
        }

        - "sizeToFit" "v@:"
        fn(me: Id, s: Sel) {
            let size = msg!(me, "intrinsicContentSize", () -> Size);
            if size.w >= 0.0 {
                msg!(me, "setFrameSize:", (Size) -> (), size);
            }
        }

        - "performClick:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            if !control_of(me).off.get() {
                fire(me);
            }
        }
    }

    class NSButton: NSControl [Button] {
        - "image" "@@:"
        fn(me: Id, s: Sel) -> Id {
            button_of(me).image.get()
        }

        - "setImage:" "v@:@"
        fn(me: Id, s: Sel, i: Id) {
            if button_of(me).image.get() != i {
                button_of(me).image.set(i);
                resized(me);
            }
        }

        - "alternateImage" "@@:"
        fn(me: Id, s: Sel) -> Id {
            button_of(me).other.get()
        }

        - "setAlternateImage:" "v@:@"
        fn(me: Id, s: Sel, i: Id) {
            button_of(me).other.set(i);
            view::dirty(me);
        }

        - "contentTintColor" "@@:"
        fn(me: Id, s: Sel) -> Id {
            button_of(me).tint.get()
        }

        - "setContentTintColor:" "v@:@"
        fn(me: Id, s: Sel, k: Id) {
            button_of(me).tint.set(k);
            view::dirty(me);
        }

        + "buttonWithTitle:target:action:" "@@:@@:"
        fn(me: Id, s: Sel, t: Id, o: Id, a: Sel) -> Id {
            let object = objc_autorelease(msg!(
                msg!(me, "alloc", () -> Id),
                "initWithFrame:",
                (Rect) -> Id,
                Rect::default()
            ));
            msg!(object, "setTitle:", (Id) -> (), t);
            control_of(object).target.set(o);
            control_of(object).action.set(a);
            msg!(object, "sizeToFit", () -> ());
            object
        }

        + "buttonWithImage:target:action:" "@@:@@:"
        fn(me: Id, s: Sel, i: Id, o: Id, a: Sel) -> Id {
            let object = objc_autorelease(msg!(
                msg!(me, "alloc", () -> Id),
                "initWithFrame:",
                (Rect) -> Id,
                Rect::default()
            ));
            button_of(object).image.set(i);
            button_of(object).place.set(1);
            control_of(object).target.set(o);
            control_of(object).action.set(a);
            msg!(object, "sizeToFit", () -> ());
            object
        }

        + "buttonWithTitle:image:target:action:" "@@:@@@:"
        fn(me: Id, s: Sel, t: Id, i: Id, o: Id, a: Sel) -> Id {
            let object = msg!(
                me,
                "buttonWithTitle:target:action:",
                (Id, Id, Sel) -> Id,
                t,
                o,
                a
            );
            button_of(object).image.set(i);
            button_of(object).place.set(2);
            msg!(object, "sizeToFit", () -> ());
            object
        }

        + "checkboxWithTitle:target:action:" "@@:@@:"
        fn(me: Id, s: Sel, t: Id, o: Id, a: Sel) -> Id {
            let object = msg!(
                me,
                "buttonWithTitle:target:action:",
                (Id, Id, Sel) -> Id,
                t,
                o,
                a
            );
            button_of(object).kind.set(3);
            msg!(object, "sizeToFit", () -> ());
            object
        }

        + "radioButtonWithTitle:target:action:" "@@:@@:"
        fn(me: Id, s: Sel, t: Id, o: Id, a: Sel) -> Id {
            let object = msg!(
                me,
                "buttonWithTitle:target:action:",
                (Id, Id, Sel) -> Id,
                t,
                o,
                a
            );
            button_of(object).kind.set(4);
            msg!(object, "sizeToFit", () -> ());
            object
        }

        - "title" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&title(me))
        }

        - "setTitle:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            *control_of(me).text.borrow_mut() = plain(t);
            resized(me);
        }

        - "setAttributedTitle:" "v@:@"
        fn(me: Id, s: Sel, object: Id) {
            msg!(me, "setTitle:", (Id) -> (), string(&plain(object)));
            if object != 0
                && msg!(object, "length", () -> usize) > 0
                && responds(object, "attribute:atIndex:effectiveRange:")
            {
                let k = |name: &str| {
                    msg!(
                        object,
                        "attribute:atIndex:effectiveRange:",
                        (Id, usize, usize) -> Id,
                        cfstr(name),
                        0,
                        0
                    )
                };
                let (i, f) = (k("NSColor"), k("NSFont"));
                if i != 0 {
                    button_of(me).ink.set(i);
                }
                if f != 0 {
                    control_of(me).font.set(f);
                }
            }
        }

        - "alternateTitle" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let alternate = button_of(me).alternate.get();
            if alternate == 0 {
                string("")
            } else {
                alternate
            }
        }

        - "setAlternateTitle:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            button_of(me).alternate.set(t)
        }

        - "setButtonType:" "v@:Q"
        fn(me: Id, s: Sel, k: i64) {
            button_of(me).kind.set(k);
            resized(me);
        }

        - "isBordered" "c@:"
        fn(me: Id, s: Sel) -> bool {
            !button_of(me).flat.get()
        }

        - "setBordered:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            button_of(me).flat.set(on == 0);
            resized(me);
        }

        - "state" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            button_of(me).state.get()
        }

        - "setState:" "v@:q"
        fn(me: Id, s: Sel, n: i64) {
            button_of(me).state.set(n);
            view::dirty(me);
        }

        - "intValue" "i@:"
        fn(me: Id, s: Sel) -> i32 {
            button_of(me).state.get() as i32
        }

        - "keyEquivalent" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&button_of(me).key.borrow())
        }

        - "setKeyEquivalent:" "v@:@"
        fn(me: Id, s: Sel, k: Id) {
            *button_of(me).key.borrow_mut() = text(k);
            view::dirty(me);
        }

        - "highlight:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            button_of(me).down.set(on != 0);
            view::dirty(me);
        }

        - "isHighlighted" "c@:"
        fn(me: Id, s: Sel) -> bool {
            button_of(me).down.get()
        }

        - "intrinsicContentSize" "{CGSize=dd}@:"
        fn(me: Id, s: Sel) -> Size {
            button_size(me)
        }

        - "drawRect:" "v@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) {
            if !button_of(me).clear.get() {
                draw_button(me);
            }
        }

        - "acceptsFirstMouse:" "c@:@"
        fn(me: Id, s: Sel, e: Id) -> bool {
            true
        }

        - "mouseDown:" "v@:@"
        fn(me: Id, s: Sel, e: Id) {
            if !control_of(me).off.get() {
                button_of(me).down.set(true);
                view::dirty(me);
            }
        }

        - "mouseDragged:" "v@:@"
        fn(me: Id, s: Sel, e: Id) {
            if control_of(me).off.get() {
                return;
            }
            let on = view::bounds(me).has(view::between(0, me).apply(event::data(e).at));
            if button_of(me).down.replace(on) != on {
                view::dirty(me);
            }
        }

        - "mouseUp:" "v@:@"
        fn(me: Id, s: Sel, e: Id) {
            if button_of(me).down.replace(false) {
                view::dirty(me);
                msg!(me, "performClick:", (Id) -> (), 0);
            }
        }

        - "performClick:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            click(me)
        }

        - "performKeyEquivalent:" "c@:@"
        fn(me: Id, s: Sel, e: Id) -> bool {
            let key = button_of(me).key.borrow().clone();
            if key.is_empty() || control_of(me).off.get() || !view::is_shown(me) {
                return false;
            }
            let event_data = event::data(e);
            const ALL: usize = 0xe << 17;
            if event_data.plain != key && !(key == "\r" && event_data.plain == "\u{3}")
                || event_data.flags & ALL != button_of(me).mods.get() & ALL
            {
                return false;
            }
            msg!(me, "performClick:", (Id) -> (), 0);
            true
        }
    }

    class NSTextField: NSControl [Field] {
        + "labelWithString:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            let o = make_label(me, t);
            control_of(o).one.set(true);
            o
        }

        + "wrappingLabelWithString:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            make_label(me, t)
        }

        + "labelWithAttributedString:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            make_label(me, t)
        }

        + "textFieldWithString:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            let o = make_field(me, t);
            msg!(o, "sizeToFit", () -> ());
            o
        }

        - "initWithFrame:" "@@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) -> Id {
            let o = parent!("NSTextField", me, "initWithFrame:", (Rect) -> Id, r);
            if o != 0 {
                let field = field_of(o);
                field.edit.set(true);
                field.bezel.set(true);
                field.draws.set(true);
            }
            o
        }

        - "isBezeled" "c@:"
        fn(me: Id, s: Sel) -> bool {
            field_of(me).bezel.get()
        }

        - "setBezeled:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            field_of(me).bezel.set(on != 0);
            resized(me);
        }

        - "isSelectable" "c@:"
        fn(me: Id, s: Sel) -> bool {
            !field_of(me).fixed.get()
        }

        - "setSelectable:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            field_of(me).fixed.set(on == 0);
            if on == 0 {
                field_of(me).edit.set(false);
            }
        }

        - "placeholderString" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&field_of(me).hint.borrow())
        }

        - "setPlaceholderString:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            *field_of(me).hint.borrow_mut() = plain(t);
            view::dirty(me);
        }

        - "setPlaceholderAttributedString:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            *field_of(me).hint.borrow_mut() = plain(t);
            view::dirty(me);
        }

        - "setStringValue:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            let path = plain(t);
            let editor = field_of(me).editor.get();
            if editor != 0 && super::text::plain(editor) != path {
                msg!(editor, "setString:", (Id) -> (), string(&path));
            }
            *control_of(me).text.borrow_mut() = path;
            resized(me);
        }

        - "acceptsFirstResponder" "c@:"
        fn(me: Id, s: Sel) -> bool {
            field_of(me).edit.get() && !control_of(me).off.get()
        }

        - "becomeFirstResponder" "c@:"
        fn(me: Id, s: Sel) -> bool {
            edit(me);
            true
        }

        - "currentEditor" "@@:"
        fn(me: Id, s: Sel) -> Id {
            field_of(me).editor.get()
        }

        - "selectText:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            edit(me);
        }

        - "intrinsicContentSize" "{CGSize=dd}@:"
        fn(me: Id, s: Sel) -> Size {
            let size = field_size(me);
            if field_of(me).edit.get() {
                Size { w: -1.0, h: size.h }
            } else {
                size
            }
        }

        - "sizeToFit" "v@:"
        fn(me: Id, s: Sel) {
            msg!(me, "setFrameSize:", (Size) -> (), field_size(me))
        }

        - "fittingSize" "{CGSize=dd}@:"
        fn(me: Id, s: Sel) -> Size {
            let size = field_size(me);
            if field_of(me).edit.get() {
                Size {
                    w: view_of(me).frame.get().w.max(60.0),
                    h: size.h,
                }
            } else {
                size
            }
        }

        - "drawRect:" "v@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) {
            let field = field_of(me);
            let bounds = view::bounds(me);
            let framed = field.bezel.get() || field.border.get();
            if field.draws.get() || framed {
                shape(
                    &Path::rounded(
                        if framed { bounds.inset(0.5, 0.5) } else { bounds },
                        if field.bezel.get() { 4.0 } else { 0.0 },
                    ),
                    field.draws
                        .get()
                        .then(|| cg::value(field.back.get()).unwrap_or(look::field())),
                    framed.then_some((
                        if field.editor.get() != 0 {
                            BLUE
                        } else {
                            gray(0.25)
                        },
                        1.0,
                    )),
                );
            }
            if field.editor.get() != 0 {
                return;
            }
            let text = title(me);
            let mut ink = cg::value(field.ink.get()).unwrap_or(look::label());
            let t = if text.is_empty() {
                ink = gray(0.3);
                field.hint.borrow().clone()
            } else if field.secret.get() {
                "•".repeat(text.chars().count())
            } else {
                text
            };
            if control_of(me).off.get() {
                ink[3] *= 0.4;
            }
            let one = control_of(me).one.get() || field.bezel.get();
            draw_text(
                &t,
                inside(me),
                control_of(me).font.get(),
                ink,
                control_of(me).align.get(),
                !one,
                false,
            );
        }

        - "mouseDown:" "v@:@"
        fn(me: Id, s: Sel, e: Id) {
            if !edit(me) {
                let n = msg!(me, "nextResponder", () -> Id);
                if n != 0 {
                    tell(n, s, e);
                }
            }
        }

        - "textDidChange:" "v@:@"
        fn(me: Id, s: Sel, n: Id) {
            let editor = field_of(me).editor.get();
            if editor != 0 {
                *control_of(me).text.borrow_mut() = super::text::plain(editor);
            }
            tell_field(me, "Change");
        }

        - "textDidEndEditing:" "v@:@"
        fn(me: Id, s: Sel, n: Id) {
            let editor = field_of(me).editor.clone();
            if editor.get() == 0 {
                return;
            }
            *control_of(me).text.borrow_mut() = super::text::plain(editor.get());
            field_of(me).editor.set(0);
            objc_autorelease(objc_retain(editor.get()));
            msg!(editor.get(), "setDelegate:", (Id) -> (), 0);
            msg!(editor.get(), "removeFromSuperview", () -> ());
            view::dirty(me);
            tell_field(me, "EndEditing");
        }

        - "textView:doCommandBySelector:" "c@:@:"
        fn(me: Id, s: Sel, e: Id, a: Sel) -> bool {
            let delegate = field_of(me).delegate.get();
            if responds(delegate, "control:textView:doCommandBySelector:")
                && msg!(
                    delegate,
                    "control:textView:doCommandBySelector:",
                    (Id, Id, Sel) -> i8,
                    me,
                    e,
                    a
                ) != 0
            {
                return true;
            }
            let win = view_of(me).win.get();
            match sel_name(a).as_str() {
                "insertNewline:" => {
                    msg!(win, "makeFirstResponder:", (Id) -> i8, 0);
                    if !fire(me) {
                        press(win, "\r");
                    }
                }
                "insertTab:" => next_field(me, false),
                "insertBacktab:" => next_field(me, true),
                "cancelOperation:" => {
                    press(win, "\u{1b}");
                }
                _ => return false,
            }
            true
        }
    }

    class NSSecureTextField: NSTextField [()] {
        - "initWithFrame:" "@@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) -> Id {
            let o = parent!("NSSecureTextField", me, "initWithFrame:", (Rect) -> Id, r);
            if o != 0 {
                field_of(o).secret.set(true);
            }
            o
        }
    }

    class NSSearchField: NSTextField [()] {
        - "textDidChange:" "v@:@"
        fn(me: Id, s: Sel, n: Id) {
            parent!("NSSearchField", me, "textDidChange:", (Id) -> (), n);
            fire(me);
        }

        - "setSendsSearchStringImmediately:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {}

        - "setSendsWholeSearchString:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {}
    }

    class NSImageView: NSControl [Button] {
        + "imageViewWithImage:" "@@:@"
        fn(me: Id, s: Sel, i: Id) -> Id {
            let object = objc_autorelease(msg!(
                msg!(me, "alloc", () -> Id),
                "initWithFrame:",
                (Rect) -> Id,
                Rect::default()
            ));
            button_of(object).image.set(i);
            msg!(object, "sizeToFit", () -> ());
            object
        }

        - "image" "@@:"
        fn(me: Id, s: Sel) -> Id {
            button_of(me).image.get()
        }

        - "setImage:" "v@:@"
        fn(me: Id, s: Sel, i: Id) {
            button_of(me).image.set(i);
            resized(me);
        }

        - "setImageScaling:" "v@:Q"
        fn(me: Id, s: Sel, k: i64) {
            button_of(me).scaling.set(k);
            view::dirty(me);
        }

        - "setContentTintColor:" "v@:@"
        fn(me: Id, s: Sel, k: Id) {
            button_of(me).tint.set(k);
            view::dirty(me);
        }

        - "intrinsicContentSize" "{CGSize=dd}@:"
        fn(me: Id, s: Sel) -> Size {
            let i = button_of(me).image.get();
            if i == 0 {
                Size { w: -1.0, h: -1.0 }
            } else {
                msg!(i, "size", () -> Size)
            }
        }

        - "drawRect:" "v@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) {
            let i = button_of(me).image.get();
            if i == 0 {
                return;
            }
            let bounds = view::bounds(me);
            let size = msg!(i, "size", () -> Size);
            let k = (bounds.w / size.w.max(1.0)).min(bounds.h / size.h.max(1.0));
            let (w, h) = match button_of(me).scaling.get() {
                1 => (bounds.w, bounds.h),
                2 => (size.w, size.h),
                3 => (size.w * k, size.h * k),
                _ => (size.w * k.min(1.0), size.h * k.min(1.0)),
            };
            look::draw_icon(
                i,
                Rect {
                    x: (bounds.w - w) / 2.0,
                    y: (bounds.h - h) / 2.0,
                    w,
                    h,
                },
                1.0,
                button_of(me).tint.get(),
            );
        }
    }

    class NSBox: NSView [Framed] {
        - "initWithFrame:" "@@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) -> Id {
            let object = parent!("NSBox", me, "initWithFrame:", (Rect) -> Id, r);
            if object != 0 {
                let framed = ivars::<Framed>(object);
                framed.width.set(1.0);
                framed.margin.set(Size { w: 5.0, h: 5.0 });
                let c = msg!(
                    msg!(class("NSView"), "alloc", () -> Id),
                    "initWithFrame:",
                    (Rect) -> Id,
                    Rect::default()
                );
                msg!(object, "setContentView:", (Id) -> (), c);
                objc_release(c);
            }
            object
        }

        - "contentView" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Framed>(me).content.get()
        }

        - "setContentView:" "v@:@"
        fn(me: Id, s: Sel, c: Id) {
            let framed = ivars::<Framed>(me);
            let old = framed.content.clone();
            if old.get() == c {
                return;
            }
            framed.content.set(c);
            if old.get() != 0 {
                msg!(old.get(), "removeFromSuperview", () -> ());
            }
            if c != 0 {
                msg!(me, "addSubview:", (Id) -> (), c);
                fit_box(me);
            }
        }

        - "contentViewMargins" "{CGSize=dd}@:"
        fn(me: Id, s: Sel) -> Size {
            ivars::<Framed>(me).margin.get()
        }

        - "setContentViewMargins:" "v@:{CGSize=dd}"
        fn(me: Id, s: Sel, z: Size) {
            ivars::<Framed>(me).margin.set(z);
            fit_box(me);
        }

        - "setFrameSize:" "v@:{CGSize=dd}"
        fn(me: Id, s: Sel, z: Size) {
            parent!("NSBox", me, "setFrameSize:", (Size) -> (), z);
            fit_box(me);
        }

        - "layout" "v@:"
        fn(me: Id, s: Sel) {
            fit_box(me)
        }

        - "drawRect:" "v@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) {
            let framed = ivars::<Framed>(me);
            if framed.clear.get() {
                return;
            }
            let bounds = view::bounds(me);
            if framed.kind.get() == 2 {
                let rect = if bounds.w > bounds.h {
                    Rect {
                        y: (bounds.h / 2.0).floor(),
                        h: 1.0,
                        ..bounds
                    }
                } else {
                    Rect {
                        x: (bounds.w / 2.0).floor(),
                        w: 1.0,
                        ..bounds
                    }
                };
                shape(&Path::rect(rect), Some(gray(0.15)), None);
                return;
            }
            let own = framed.kind.get() == 4;
            let w = framed.width.get();
            let edge = cg::value(framed.edge.get()).unwrap_or(gray(0.15));
            shape(
                &Path::rounded(
                    bounds.inset(w / 2.0, w / 2.0),
                    if own { framed.corner.get() } else { 5.0 },
                ),
                cg::value(framed.fill.get()).or((!own).then_some(gray(0.04))),
                (w > 0.0).then_some((edge, w)),
            );
        }
    }

    class NSStackView: NSView [Stack] {
        + "stackViewWithViews:" "@@:@"
        fn(me: Id, s: Sel, l: Id) -> Id {
            let o = objc_autorelease(msg!(
                msg!(me, "alloc", () -> Id),
                "initWithFrame:",
                (Rect) -> Id,
                Rect::default()
            ));
            for x in each(l) {
                insert(o, x, 1, None);
            }
            ivars::<Stack>(o).spread.set(0);
            o
        }

        - "initWithFrame:" "@@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) -> Id {
            let o = parent!("NSStackView", me, "initWithFrame:", (Rect) -> Id, r);
            if o != 0 {
                let stack = ivars::<Stack>(o);
                stack.gap.set(8.0);
                stack.spread.set(-1);
                stack.align.set(10);
            }
            o
        }

        - "orientation" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            ivars::<Stack>(me).down.get() as i64
        }

        - "setOrientation:" "v@:q"
        fn(me: Id, s: Sel, n: i64) {
            let stack = ivars::<Stack>(me);
            stack.down.set(n == 1);
            if matches!(stack.align.get(), 9 | 10) {
                stack.align.set(if n == 1 { 9 } else { 10 });
            }
            resized(me);
        }

        - "spacing" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            ivars::<Stack>(me).gap.get()
        }

        - "setSpacing:" "v@:d"
        fn(me: Id, s: Sel, n: f64) {
            ivars::<Stack>(me).gap.set(n);
            resized(me);
        }

        - "setCustomSpacing:afterView:" "v@:d@"
        fn(me: Id, s: Sel, n: f64, object: Id) {
            let stack = ivars::<Stack>(me);
            stack.gaps.borrow_mut().retain(|g| g.0 != object);
            stack.gaps.borrow_mut().push((object, n));
            resized(me);
        }

        - "edgeInsets" "{NSEdgeInsets=dddd}@:"
        fn(me: Id, s: Sel) -> Insets {
            ivars::<Stack>(me).edges.get()
        }

        - "setEdgeInsets:" "v@:{NSEdgeInsets=dddd}"
        fn(me: Id, s: Sel, e: Insets) {
            ivars::<Stack>(me).edges.set(e);
            resized(me);
        }

        - "distribution" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            ivars::<Stack>(me).spread.get()
        }

        - "setDistribution:" "v@:q"
        fn(me: Id, s: Sel, n: i64) {
            ivars::<Stack>(me).spread.set(n);
            resized(me);
        }

        - "alignment" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            ivars::<Stack>(me).align.get()
        }

        - "setAlignment:" "v@:q"
        fn(me: Id, s: Sel, n: i64) {
            ivars::<Stack>(me).align.set(n);
            resized(me);
        }

        - "detachesHiddenViews" "c@:"
        fn(me: Id, s: Sel) -> bool {
            !ivars::<Stack>(me).keep.get()
        }

        - "setDetachesHiddenViews:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            ivars::<Stack>(me).keep.set(on == 0);
            resized(me);
        }

        - "addView:inGravity:" "v@:@q"
        fn(me: Id, s: Sel, o: Id, g: i64) {
            insert(me, o, g, None)
        }

        - "addArrangedSubview:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            insert(me, o, 1, None)
        }

        - "insertArrangedSubview:atIndex:" "v@:@q"
        fn(me: Id, s: Sel, o: Id, i: usize) {
            insert(me, o, 1, Some(i))
        }

        - "removeArrangedSubview:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            ivars::<Stack>(me).views.borrow_mut().retain(|x| x.0 != o);
            resized(me);
        }

        - "removeView:" "v@:@"
        fn(me: Id, s: Sel, object: Id) {
            ivars::<Stack>(me).views.borrow_mut().retain(|x| x.0 != object);
            msg!(object, "removeFromSuperview", () -> ());
            resized(me);
        }

        - "willRemoveSubview:" "v@:@"
        fn(me: Id, s: Sel, object: Id) {
            let stack = ivars::<Stack>(me);
            stack.views.borrow_mut().retain(|x| x.0 != object);
            stack.gaps.borrow_mut().retain(|g| g.0 != object);
            resized(me);
        }

        - "arrangedSubviews" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let l: Vec<Id> = ivars::<Stack>(me).views.borrow().iter().map(|x| x.0).collect();
            list_of(&l)
        }

        - "views" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let l: Vec<Id> = shown(me).iter().map(|x| x.0).collect();
            list_of(&l)
        }

        - "intrinsicContentSize" "{CGSize=dd}@:"
        fn(me: Id, s: Sel) -> Size {
            stack_size(me)
        }

        - "layout" "v@:"
        fn(me: Id, s: Sel) {
            arrange(me)
        }
    }

    class NSProgressIndicator: NSView [Progress] {
        - "initWithFrame:" "@@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) -> Id {
            let o = parent!("NSProgressIndicator", me, "initWithFrame:", (Rect) -> Id, r);
            if o != 0 {
                let d = ivars::<Progress>(o);
                d.max.set(100.0);
                d.stay.set(true);
            }
            o
        }

        - "isFlipped" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        - "setStyle:" "v@:Q"
        fn(me: Id, s: Sel, k: usize) {
            ivars::<Progress>(me).round.set(k == 1);
            resized(me);
        }

        - "style" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            ivars::<Progress>(me).round.get() as usize
        }

        - "isIndeterminate" "c@:"
        fn(me: Id, s: Sel) -> bool {
            !ivars::<Progress>(me).sure.get()
        }

        - "setIndeterminate:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            ivars::<Progress>(me).sure.set(on == 0);
            view::dirty(me);
        }

        - "doubleValue" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            ivars::<Progress>(me).at.get()
        }

        - "setDoubleValue:" "v@:d"
        fn(me: Id, s: Sel, n: f64) {
            ivars::<Progress>(me).at.set(n);
            view::dirty(me);
        }

        - "incrementBy:" "v@:d"
        fn(me: Id, s: Sel, n: f64) {
            let d = ivars::<Progress>(me);
            d.at.set(d.at.get() + n);
            view::dirty(me);
        }

        - "minValue" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            ivars::<Progress>(me).min.get()
        }

        - "setMinValue:" "v@:d"
        fn(me: Id, s: Sel, n: f64) {
            ivars::<Progress>(me).min.set(n);
            view::dirty(me);
        }

        - "maxValue" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            ivars::<Progress>(me).max.get()
        }

        - "setMaxValue:" "v@:d"
        fn(me: Id, s: Sel, n: f64) {
            ivars::<Progress>(me).max.set(n);
            view::dirty(me);
        }

        - "setControlSize:" "v@:Q"
        fn(me: Id, s: Sel, k: usize) {
            ivars::<Progress>(me).size.set(k);
            resized(me);
        }

        - "isDisplayedWhenStopped" "c@:"
        fn(me: Id, s: Sel) -> bool {
            ivars::<Progress>(me).stay.get()
        }

        - "setDisplayedWhenStopped:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            ivars::<Progress>(me).stay.set(on != 0);
            view::dirty(me);
        }

        - "setUsesThreadedAnimation:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {}

        - "startAnimation:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            animate(me, true)
        }

        - "stopAnimation:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            animate(me, false)
        }

        - "sizeToFit" "v@:"
        fn(me: Id, s: Sel) {
            let z = msg!(me, "fittingSize", () -> Size);
            msg!(me, "setFrameSize:", (Size) -> (), z);
        }

        - "intrinsicContentSize" "{CGSize=dd}@:"
        fn(me: Id, s: Sel) -> Size {
            let progress = ivars::<Progress>(me);
            if progress.round.get() {
                let n = if progress.size.get() == 0 { 32.0 } else { 16.0 };
                Size { w: n, h: n }
            } else {
                Size { w: -1.0, h: 20.0 }
            }
        }

        - "drawRect:" "v@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) {
            draw_progress(me)
        }

        - "dealloc" "v@:"
        fn(me: Id, s: Sel) {
            let timer = ivars::<Progress>(me).timer.get();
            if timer != 0 {
                msg!(timer, "invalidate", () -> ());
            }
            parent!("NSProgressIndicator", me, "dealloc", () -> ())
        }
    }

    class NSAnimationContext: NSObject [Moving] {
        + "currentContext" "@@:"
        fn(me: Id, s: Sel) -> Id {
            moving()
        }

        + "runAnimationGroup:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            group(b, 0)
        }

        + "runAnimationGroup:completionHandler:" "v@:@?@?"
        fn(me: Id, s: Sel, b: Id, d: Id) {
            group(b, d)
        }

        + "beginGrouping" "v@:"
        fn(me: Id, s: Sel) {}

        + "endGrouping" "v@:"
        fn(me: Id, s: Sel) {}
    }
}

pub unsafe fn press(win: Id, key: &str) -> bool {
    let e = event::make(event::EventData {
        kind: 10,
        win,
        text: key.into(),
        plain: key.into(),
        ..Default::default()
    });
    let c = window::content(win);
    c != 0 && msg!(c, "performKeyEquivalent:", (Id) -> i8, e) != 0
}
