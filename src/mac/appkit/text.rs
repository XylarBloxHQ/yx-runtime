use super::base::*;
use super::view::{self, view_of};
use super::{event, keys, look, ui, window};
use crate::mac::foundation::{Range, NONE, NOT_FOUND};
use crate::mac::graphics::draw::Path;
use crate::mac::graphics::{cg, font};
use crate::props;
use crate::util::wide;

#[derive(Default)]
pub struct Text {
    units: RefCell<Vec<u16>>,
    sel: Cell<(usize, usize)>,
    head: Cell<usize>,
    mark: Cell<(usize, usize)>,
    marked: Cell<bool>,
    pub field: Cell<bool>,
    locked: Cell<bool>,
    fixed: Cell<bool>,
    rich: Cell<bool>,
    clear: Cell<bool>,
    delegate: Weak,
    font: Own,
    color: Own,
    back: Own,
    align: Cell<i64>,
    inset: Cell<Size>,
    undo: Cell<bool>,
    pub secret: Cell<bool>,
    attributes: Own,
    caret: Own,
    storage: Own,
}

fn editor_of(o: Id) -> &'static Text {
    unsafe { ivars::<Text>(o) }
}

fn len(o: Id) -> usize {
    editor_of(o).units.borrow().len()
}

fn range(a: (usize, usize)) -> Range {
    Range {
        at: a.0,
        length: a.1,
    }
}

pub fn plain(o: Id) -> String {
    String::from_utf16_lossy(&editor_of(o).units.borrow())
}

pub unsafe fn delegate(o: Id) -> Id {
    editor_of(o).delegate.get()
}

unsafe fn typing(win: Id) -> Id {
    if win == 0 || !window::exists(win) {
        return 0;
    }
    let first = window::window_of(win).first.get();
    if is_kind(first, "NSTextView") && !editor_of(first).locked.get() {
        first
    } else {
        0
    }
}

pub unsafe fn entry(win: Id) {
    if !super::wl::is_loaded() {
        return;
    }
    let f = typing(if win == super::app::key() {
        win
    } else {
        super::app::key()
    });
    if f == 0 {
        ui::with(|u| u.text_entry(false, (0, 0, 0, 0)));
        return;
    }
    let moved = view::moved(caret(f), &view::to_window(f));
    let h = window::height(view_of(f).win.get());
    ui::with(|ui| {
        ui.text_entry(
            true,
            (
                moved.x as i32,
                (h - moved.y - moved.h) as i32,
                1.max(moved.w as i32),
                moved.h as i32,
            ),
        )
    });
}

pub unsafe fn takes_shortcut(win: Id, flags: usize, plain: &str) -> bool {
    flags & keys::CTRL != 0
        && flags & (keys::CMD | keys::ALT) == 0
        && matches!(plain.to_lowercase().as_str(), "a" | "c" | "v" | "x" | "z")
        && typing(win) != 0
}

pub unsafe fn input(before: u32, after: u32, commit: &str, marked: Option<(String, i32, i32)>) {
    let object = typing(super::app::key());
    if object == 0 {
        return;
    }
    if before + after > 0 {
        let text = plain(object);
        let (a, n) = editor_of(object).sel.get();
        let w: Vec<u16> = wide(&text);
        let line = String::from_utf16_lossy(&w[..a.min(w.len())]);
        let rest = String::from_utf16_lossy(&w[(a + n).min(w.len())..]);
        let l = wide(
            line.get(line.len().saturating_sub(before as usize)..)
                .unwrap_or(""),
        )
        .len();
        let r = wide(rest.get(..after as usize).unwrap_or("")).len();
        if l + r > 0 {
            change(object, (a - l, n + l + r), &[], true);
        }
    }
    if !commit.is_empty() {
        msg!(
            object,
            "insertText:replacementRange:",
            (Id, Range) -> (),
            string(commit),
            NONE
        );
    }
    match marked {
        Some((message, a, b)) => {
            let at = |i: i32| {
                if i < 0 {
                    wide(&message).len()
                } else {
                    wide(message.get(..i as usize).unwrap_or(&message)).len()
                }
            };
            let (a, b) = (at(a), at(b));
            msg!(
                object,
                "setMarkedText:selectedRange:replacementRange:",
                (Id, Range, Range) -> (),
                string(&message),
                Range {
                    at: a,
                    length: b.max(a) - a
                },
                NONE
            );
        }
        None => {
            if editor_of(object).marked.get() && commit.is_empty() {
                msg!(
                    object,
                    "setMarkedText:selectedRange:replacementRange:",
                    (Id, Range, Range) -> (),
                    string(""),
                    Range { at: 0, length: 0 },
                    NONE
                );
            }
        }
    }
}

pub unsafe fn interpret(me: Id, e: Id) {
    let event_data = event::data(e);
    let has = |b: usize| event_data.flags & b != 0;
    let (shift, word, cmd) = (
        has(keys::SHIFT),
        has(keys::ALT) || has(keys::CTRL),
        has(keys::CMD),
    );
    let go = |a: &str, b: &str, c: &str| {
        Some((
            if cmd {
                c
            } else if word {
                b
            } else {
                a
            }
            .to_string(),
            true,
        ))
    };
    let c = match event_data.code {
        0x7b => go("moveLeft", "moveWordLeft", "moveToBeginningOfLine"),
        0x7c => go("moveRight", "moveWordRight", "moveToEndOfLine"),
        0x7e => go(
            "moveUp",
            "moveToBeginningOfParagraph",
            "moveToBeginningOfDocument",
        ),
        0x7d => go("moveDown", "moveToEndOfParagraph", "moveToEndOfDocument"),
        0x73 => go(
            "moveToBeginningOfLine",
            "moveToBeginningOfDocument",
            "moveToBeginningOfDocument",
        ),
        0x77 => go(
            "moveToEndOfLine",
            "moveToEndOfDocument",
            "moveToEndOfDocument",
        ),
        0x33 => Some((
            if cmd {
                "deleteToBeginningOfLine:"
            } else if word {
                "deleteWordBackward:"
            } else {
                "deleteBackward:"
            }
            .into(),
            false,
        )),
        0x75 => Some((
            if word {
                "deleteWordForward:"
            } else {
                "deleteForward:"
            }
            .into(),
            false,
        )),
        0x24 | 0x4c => Some(("insertNewline:".into(), false)),
        0x30 => Some((
            if shift {
                "insertBacktab:"
            } else {
                "insertTab:"
            }
            .into(),
            false,
        )),
        0x35 => Some(("cancelOperation:".into(), false)),
        0x74 => Some(("pageUp:".into(), false)),
        0x79 => Some(("pageDown:".into(), false)),
        _ => None,
    };
    if let Some((c, moves)) = c {
        let c = if moves {
            format!("{c}{}:", if shift { "AndModifySelection" } else { "" })
        } else {
            c
        };
        msg!(me, "doCommandBySelector:", (Sel) -> (), sel(&c));
        return;
    }
    if cmd
        || event_data.text.is_empty()
        || event_data
            .text
            .chars()
            .any(|c| c.is_control() || ('\u{f700}'..='\u{f8ff}').contains(&c))
    {
        return;
    }
    let s = string(&event_data.text);
    if responds(me, "insertText:replacementRange:") {
        msg!(
            me,
            "insertText:replacementRange:",
            (Id, Range) -> (),
            s,
            NONE
        );
    } else {
        msg!(me, "insertText:", (Id) -> (), s);
    }
}

unsafe fn note(object: Id, name: &str, text: &str) {
    let d = delegate(object);
    if responds(d, text) {
        let n = msg!(
            class("NSNotification"),
            "notificationWithName:object:",
            (Id, Id) -> Id,
            cfstr(name),
            object
        );
        tell(d, sel(text), n);
    }
    post(name, object);
}

unsafe fn select(object: Id, new: (usize, usize)) {
    let editor = editor_of(object);
    let n = len(object);
    let new = (new.0.min(n), new.1.min(n - new.0.min(n)));
    let old = editor.sel.get();
    let delegate = editor.delegate.get();
    let new = if responds(
        delegate,
        "textView:willChangeSelectionFromCharacterRange:toCharacterRange:",
    ) {
        let r = msg!(
            delegate,
            "textView:willChangeSelectionFromCharacterRange:toCharacterRange:",
            (Id, Range, Range) -> Range,
            object,
            range(old),
            range(new)
        );
        let a = r.at.min(n);
        (a, r.length.min(n - a))
    } else {
        new
    };
    if new == old {
        return;
    }
    editor.sel.set(new);
    if editor.head.get() != new.0 && editor.head.get() != new.0 + new.1 {
        editor.head.set(new.0 + new.1);
    }
    view::dirty(object);
    note(
        object,
        "NSTextViewDidChangeSelectionNotification",
        "textViewDidChangeSelection:",
    );
    entry(view_of(object).win.get());
}

unsafe fn change(object: Id, r: (usize, usize), new: &[u16], ask: bool) -> bool {
    let editor = editor_of(object);
    let n = len(object);
    let a = r.0.min(n);
    let r = (a, r.1.min(n - a));
    let delegate = editor.delegate.get();
    if ask
        && responds(
            delegate,
            "textView:shouldChangeTextInRange:replacementString:",
        )
        && msg!(
            delegate,
            "textView:shouldChangeTextInRange:replacementString:",
            (Id, Range, Id) -> i8,
            object,
            range(r),
            string(&String::from_utf16_lossy(new))
        ) == 0
    {
        return false;
    }
    editor
        .units
        .borrow_mut()
        .splice(r.0..r.0 + r.1, new.iter().copied());
    view::dirty(object);
    let end = r.0 + new.len();
    editor.head.set(end);
    let old = editor.sel.replace((end, 0));
    if ask {
        note(object, "NSTextDidChangeNotification", "textDidChange:");
    }
    if old != (end, 0) {
        note(
            object,
            "NSTextViewDidChangeSelectionNotification",
            "textViewDidChangeSelection:",
        );
        entry(view_of(object).win.get());
    }
    true
}

fn is_word(c: u16) -> bool {
    char::from_u32(c as u32).is_none_or(|c| c.is_alphanumeric() || c == '_')
}

fn target(object: Id, from: usize, how: &str) -> usize {
    let units = editor_of(object).units.borrow();
    let count = units.len();
    let nl = |c: u16| c == 10;
    let low = |i: usize| i < count && (0xdc00..0xe000).contains(&units[i]);
    match how {
        "Left" => {
            let i = from.saturating_sub(1);
            if low(i) {
                i.saturating_sub(1)
            } else {
                i
            }
        }
        "Right" => {
            let i = (from + 1).min(count);
            if low(i) {
                i + 1
            } else {
                i
            }
        }
        "WordLeft" => {
            let mut i = from;
            while i > 0 && !is_word(units[i - 1]) {
                i -= 1;
            }
            while i > 0 && is_word(units[i - 1]) {
                i -= 1;
            }
            i
        }
        "WordRight" => {
            let mut i = from;
            while i < count && !is_word(units[i]) {
                i += 1;
            }
            while i < count && is_word(units[i]) {
                i += 1;
            }
            i
        }
        "ToBeginningOfLine" | "ToBeginningOfParagraph" => {
            (0..from).rev().find(|i| nl(units[*i])).map_or(0, |i| i + 1)
        }
        "ToEndOfLine" | "ToEndOfParagraph" => {
            (from..count).find(|i| nl(units[*i])).unwrap_or(count)
        }
        "ToBeginningOfDocument" => 0,
        "ToEndOfDocument" => count,
        "Up" | "Down" => {
            let start = |p: usize| (0..p).rev().find(|i| nl(units[*i])).map_or(0, |i| i + 1);
            let end = |p: usize| (p..count).find(|i| nl(units[*i])).unwrap_or(count);
            let a = start(from);
            let col = from - a;
            if how == "Up" {
                if a == 0 {
                    0
                } else {
                    let b = start(a - 1);
                    (b + col).min(a - 1)
                }
            } else {
                let e = end(from);
                if e == count {
                    count
                } else {
                    (e + 1 + col).min(end(e + 1))
                }
            }
        }
        _ => from,
    }
}

unsafe extern "C" fn movement(me: Id, selector: Sel, _: Id) {
    let name = sel_name(selector);
    let rest = name.trim_start_matches("move").trim_end_matches(':');
    let (how, grow) = rest
        .strip_suffix("AndModifySelection")
        .map_or((rest, false), |n| (n, true));
    let editor = editor_of(me);
    let (a, k) = editor.sel.get();
    let head = editor.head.get().clamp(a, a + k);
    if grow {
        let tail = if head == a { a + k } else { a };
        let to = target(me, head, how);
        editor.head.set(to);
        select(me, (tail.min(to), tail.max(to) - tail.min(to)));
        editor.head.set(to);
    } else {
        let to = if k > 0 && how == "Left" {
            a
        } else if k > 0 && how == "Right" {
            a + k
        } else {
            target(me, head, how)
        };
        select(me, (to, 0));
        editor.head.set(to);
    }
}

unsafe extern "C" fn erase(me: Id, selector: Sel, _: Id) {
    let editor = editor_of(me);
    if editor.locked.get() {
        return;
    }
    let (a, k) = editor.sel.get();
    let to = match sel_name(selector).as_str() {
        "deleteBackward:" => "Left",
        "deleteForward:" => "Right",
        "deleteWordBackward:" => "WordLeft",
        "deleteWordForward:" => "WordRight",
        "deleteToBeginningOfLine:" => "ToBeginningOfLine",
        _ => "ToEndOfLine",
    };
    let (a, k) = if k > 0 {
        (a, k)
    } else {
        let b = target(me, a, to);
        (a.min(b), a.max(b) - a.min(b))
    };
    if k > 0 {
        change(me, (a, k), &[], true);
    }
}

struct Line {
    from: usize,
    text: String,
}

unsafe fn lines(object: Id) -> Vec<Line> {
    let font = look::font_of(editor_of(object).font.get());
    let text = plain(object);
    let s = if editor_of(object).secret.get() {
        "•".repeat(text.chars().count())
    } else {
        text
    };
    let w = view_of(object).frame.get().w - 4.0;
    let mut at = 0;
    let mut lines = vec![];
    for path in s.split('\n') {
        if editor_of(object).field.get()
            || font::width(&font.0, font.2, font.1, path) <= w
            || w < 20.0
        {
            lines.push(Line {
                from: at,
                text: path.into(),
            });
        } else {
            let mut a = at;
            for q in font::wrap(&font.0, font.2, font.1, path, w) {
                let n = wide(&q).len();
                lines.push(Line { from: a, text: q });
                a += n + 1;
            }
        }
        at += wide(path).len() + 1;
    }
    lines
}

unsafe fn height_of(object: Id) -> (f64, f64) {
    let f = look::font_of(editor_of(object).font.get());
    let m = font::metrics(&f.0, f.2, f.1);
    (m.0, m.2.max(m.0 + m.1).ceil())
}

unsafe fn place(object: Id, i: usize) -> Point {
    let font = look::font_of(editor_of(object).font.get());
    let (_, h) = height_of(object);
    let list = lines(object);
    let index = list.iter().rposition(|x| x.from <= i).unwrap_or(0);
    let text: String = String::from_utf16_lossy(
        &wide(&list[index].text)
            .into_iter()
            .take(i - list[index].from)
            .collect::<Vec<_>>(),
    );
    Point {
        x: 2.0 + font::width(&font.0, font.2, font.1, &text),
        y: index as f64 * h,
    }
}

unsafe fn caret(object: Id) -> Rect {
    let (a, n) = editor_of(object).sel.get();
    let point = place(object, a + n);
    let h = height_of(object).1;
    Rect {
        x: point.x,
        y: point.y,
        w: 1.0,
        h,
    }
}

unsafe fn index_at(object: Id, point: Point) -> usize {
    let font = look::font_of(editor_of(object).font.get());
    let list = lines(object);
    let index = ((point.y / height_of(object).1).max(0.0) as usize).min(list.len() - 1);
    let x = point.x - 2.0;
    let mut last = 0.0;
    let mut n = 0;
    for (a, letter) in font::advances(&font.0, font.2, font.1, &list[index].text)
        .into_iter()
        .zip(list[index].text.chars())
    {
        if x < (a + last) / 2.0 {
            break;
        }
        last = a;
        n += letter.len_utf16();
    }
    list[index].from + n
}

unsafe fn draw(object: Id) {
    let editor = editor_of(object);
    let bounds = view::bounds(object);
    if !editor.clear.get() {
        let value = cg::value(editor.back.get()).unwrap_or(look::field());
        view::on_target(|state, to| {
            let mut s = state.clone();
            s.fill = value;
            s.fill(to, &Path::rect(bounds));
        });
    }
    let font = editor.font.get();
    let ink = cg::value(editor.color.get()).unwrap_or(look::label());
    let (up, h) = height_of(object);
    let (a, n) = editor.sel.get();
    let win = view_of(object).win.get();
    let on = win != 0 && window::window_of(win).first.get() == object;
    let old = view::on_state(|state, to| {
        let old = state.clone();
        state.clip(to, &Path::rect(bounds));
        old
    });
    let mark = editor.mark.get();
    let fnt = look::font_of(font);
    for (i, line) in lines(object).iter().enumerate() {
        let w = wide(&line.text);
        let x = |k: usize| {
            2.0 + font::width(
                &fnt.0,
                fnt.2,
                fnt.1,
                &String::from_utf16_lossy(&w[..(k - line.from).min(w.len())]),
            )
        };
        let y = i as f64 * h;
        let part = |r: (usize, usize)| {
            let (p, q) = (r.0.max(line.from), (r.0 + r.1).min(line.from + w.len()));
            (p < q).then(|| (x(p), x(q)))
        };
        if on {
            if let Some((p, q)) = part((a, n)) {
                let value = cg::value(msg!(
                    class("NSColor"),
                    "selectedTextBackgroundColor",
                    () -> Id
                ))
                .unwrap();
                view::on_target(|state, to| {
                    let mut s = state.clone();
                    s.fill = value;
                    s.fill(
                        to,
                        &Path::rect(Rect {
                            x: p,
                            y,
                            w: q - p,
                            h,
                        }),
                    );
                });
            }
        }
        look::write(&line.text, 2.0, y + up, font, ink);
        if editor.marked.get() {
            if let Some((p, q)) = part(mark) {
                view::on_target(|state, to| {
                    let mut s = state.clone();
                    s.fill = ink;
                    s.fill(
                        to,
                        &Path::rect(Rect {
                            x: p,
                            y: y + h - 2.0,
                            w: q - p,
                            h: 1.0,
                        }),
                    );
                });
            }
        }
    }
    if on && n == 0 && !editor.locked.get() {
        let rect = caret(object);
        view::on_target(|state, to| {
            let mut s = state.clone();
            s.fill = ink;
            s.fill(to, &Path::rect(rect));
        });
    }
    if let Some(old) = old {
        view::on_target(|s, _| *s = old);
    }
}

unsafe fn value(object: Id) -> Id {
    if is_kind(object, "NSAttributedString") {
        msg!(object, "string", () -> Id)
    } else {
        object
    }
}

unsafe fn copy_out(object: Id) -> bool {
    let (a, n) = editor_of(object).sel.get();
    if n == 0 || editor_of(object).secret.get() {
        return false;
    }
    let s = String::from_utf16_lossy(&editor_of(object).units.borrow()[a..a + n]);
    super::desk::copy(&s);
    true
}

pub fn setup() {
    register();
    more();
    many(
        "NSTextView",
        "v@:@",
        movement as *const () as usize,
        "moveLeft: moveRight: moveUp: moveDown: moveWordLeft: moveWordRight: \
         moveToBeginningOfLine: moveToEndOfLine: moveToBeginningOfParagraph: \
         moveToEndOfParagraph: moveToBeginningOfDocument: moveToEndOfDocument: \
         moveLeftAndModifySelection: moveRightAndModifySelection: moveUpAndModifySelection: \
         moveDownAndModifySelection: moveWordLeftAndModifySelection: \
         moveWordRightAndModifySelection: moveToBeginningOfLineAndModifySelection: \
         moveToEndOfLineAndModifySelection: moveToBeginningOfDocumentAndModifySelection: \
         moveToEndOfDocumentAndModifySelection:",
    );
    many(
        "NSTextView",
        "v@:@",
        erase as *const () as usize,
        "deleteBackward: deleteForward: deleteWordBackward: deleteWordForward: \
         deleteToBeginningOfLine: deleteToEndOfLine:",
    );
}

props! { more, NSText, Text {
    w "delegate" "setDelegate:" delegate Id,
    b "isFieldEditor" "setFieldEditor:" field bool,
    b "isRichText" "setRichText:" rich bool,
    o "font" "setFont:" font Id,
    o "textColor" "setTextColor:" color Id,
    o "backgroundColor" "setBackgroundColor:" back Id,
    n "alignment" "setAlignment:" align i64,
    n "textContainerInset" "setTextContainerInset:" inset Size,
    b "allowsUndo" "setAllowsUndo:" undo bool,
    o "insertionPointColor" "setInsertionPointColor:" caret Id,
    o "markedTextAttributes" "setMarkedTextAttributes:" attributes Id
} }

classes! {
    class NSText: NSView [Text] {
        - "isFlipped" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        - "acceptsFirstResponder" "c@:"
        fn(me: Id, s: Sel) -> bool {
            !editor_of(me).fixed.get()
        }

        - "drawRect:" "v@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) {
            draw(me)
        }

        - "string" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&plain(me))
        }

        - "setString:" "v@:@"
        fn(me: Id, s: Sel, x: Id) {
            let editor = editor_of(me);
            *editor.units.borrow_mut() = wide(&text(value(x)));
            let n = len(me);
            editor.marked.set(false);
            editor.mark.set((0, 0));
            let (a, _) = editor.sel.get();
            if editor.sel.replace((a.min(n), 0)) != (a.min(n), 0) {
                editor.head.set(a.min(n));
            }
            view::dirty(me);
        }

        - "replaceCharactersInRange:withString:" "v@:{_NSRange=QQ}@"
        fn(me: Id, s: Sel, r: Range, x: Id) {
            let editor = editor_of(me);
            let n = len(me);
            let a = r.at.min(n);
            let length = r.length.min(n - a);
            let new = wide(&text(x));
            let m = new.len();
            editor.units.borrow_mut().splice(a..a + length, new);
            let (p, q) = editor.sel.get();
            let fix = |i: usize| {
                if i <= a {
                    i
                } else if i >= a + length {
                    i - length + m
                } else {
                    a + m
                }
            };
            let (x, y) = (fix(p), fix(p + q));
            editor.sel.set((x, y - x));
            editor.head.set(y);
            view::dirty(me);
        }

        - "isEditable" "c@:"
        fn(me: Id, s: Sel) -> bool {
            !editor_of(me).locked.get()
        }

        - "setEditable:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            editor_of(me).locked.set(on == 0)
        }

        - "isSelectable" "c@:"
        fn(me: Id, s: Sel) -> bool {
            !editor_of(me).fixed.get()
        }

        - "setSelectable:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            editor_of(me).fixed.set(on == 0);
            if on == 0 {
                editor_of(me).locked.set(true);
            }
        }

        - "drawsBackground" "c@:"
        fn(me: Id, s: Sel) -> bool {
            !editor_of(me).clear.get()
        }

        - "setDrawsBackground:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            editor_of(me).clear.set(on == 0);
            view::dirty(me);
        }

        - "selectedRange" "{_NSRange=QQ}@:"
        fn(me: Id, s: Sel) -> Range {
            range(editor_of(me).sel.get())
        }

        - "setSelectedRange:" "v@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) {
            if r.at != NOT_FOUND {
                select(me, (r.at, r.length));
            }
        }

        - "sizeToFit" "v@:"
        fn(me: Id, s: Sel) {}

        - "scrollRangeToVisible:" "v@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) {}

        - "selectAll:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            let n = len(me);
            select(me, (0, n))
        }

        - "copy:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            copy_out(me);
        }

        - "cut:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            if !editor_of(me).locked.get() && copy_out(me) {
                change(me, editor_of(me).sel.get(), &[], true);
            }
        }

        - "paste:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            if editor_of(me).locked.get() {
                return;
            }
            let Some(pasted) = super::desk::pasted() else {
                return;
            };
            let path = if editor_of(me).field.get() {
                pasted.replace(['\r', '\n'], " ")
            } else {
                pasted.replace("\r\n", "\n")
            };
            msg!(
                me,
                "insertText:replacementRange:",
                (Id, Range) -> (),
                string(&path),
                NONE
            );
        }

        - "delete:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            let selection = editor_of(me).sel.get();
            if selection.1 > 0 && !editor_of(me).locked.get() {
                change(me, selection, &[], true);
            }
        }

        - "undo:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            crate::partly!("text entry: undo is not supported");
        }

        - "didChangeText" "v@:"
        fn(me: Id, s: Sel) {
            note(me, "NSTextDidChangeNotification", "textDidChange:")
        }

        - "becomeFirstResponder" "c@:"
        fn(me: Id, s: Sel) -> bool {
            view::dirty(me);
            true
        }

        - "resignFirstResponder" "c@:"
        fn(me: Id, s: Sel) -> bool {
            let editor = editor_of(me);
            if editor.marked.get() {
                msg!(me, "unmarkText", () -> ());
            }
            view::dirty(me);
            note(me, "NSTextDidEndEditingNotification", "textDidEndEditing:");
            true
        }
    }

    class NSTextView: NSText [()] {
        - "initWithFrame:textContainer:" "@@:{CGRect={CGPoint=dd}{CGSize=dd}}@"
        fn(me: Id, s: Sel, r: Rect, c: Id) -> Id {
            msg!(me, "initWithFrame:", (Rect) -> Id, r)
        }

        - "keyDown:" "v@:@"
        fn(me: Id, s: Sel, e: Id) {
            msg!(me, "interpretKeyEvents:", (Id) -> (), list_of(&[e]))
        }

        - "keyUp:" "v@:@"
        fn(me: Id, s: Sel, e: Id) {
            let n = msg!(me, "nextResponder", () -> Id);
            if n != 0 {
                tell(n, s, e);
            }
        }

        - "performKeyEquivalent:" "c@:@"
        fn(me: Id, s: Sel, e: Id) -> bool {
            if view_of(me).win.get() == 0 || window::window_of(view_of(me).win.get()).first.get() != me {
                return false;
            }
            let event_data = event::data(e);
            if event_data.flags & (keys::CMD | keys::CTRL | keys::ALT) != keys::CMD {
                return false;
            }
            let c = match event_data.plain.to_lowercase().as_str() {
                "a" => "selectAll:",
                "c" => "copy:",
                "v" => "paste:",
                "x" => "cut:",
                _ => return false,
            };
            tell(me, sel(c), 0);
            true
        }

        - "doCommandBySelector:" "v@::"
        fn(me: Id, s: Sel, a: Sel) {
            let object = delegate(me);
            if responds(object, "textView:doCommandBySelector:")
                && msg!(object, "textView:doCommandBySelector:", (Id, Sel) -> i8, me, a) != 0
            {
                return;
            }
            if responds(me, &sel_name(a)) {
                tell(me, a, 0);
            }
        }

        - "insertText:" "v@:@"
        fn(me: Id, s: Sel, x: Id) {
            msg!(
                me,
                "insertText:replacementRange:",
                (Id, Range) -> (),
                x,
                NONE
            )
        }

        - "insertText:replacementRange:" "v@:@{_NSRange=QQ}"
        fn(me: Id, s: Sel, x: Id, r: Range) {
            let editor = editor_of(me);
            if editor.locked.get() {
                return;
            }
            let r = if r.at != NOT_FOUND {
                (r.at, r.length)
            } else if editor.marked.get() {
                editor.mark.get()
            } else {
                editor.sel.get()
            };
            editor.marked.set(false);
            editor.mark.set((0, 0));
            change(me, r, &wide(&text(value(x))), true);
        }

        - "setMarkedText:selectedRange:replacementRange:" "v@:@{_NSRange=QQ}{_NSRange=QQ}"
        fn(me: Id, s: Sel, x: Id, sel: Range, r: Range) {
            let editor = editor_of(me);
            if editor.locked.get() {
                return;
            }
            let r = if r.at != NOT_FOUND {
                (r.at, r.length)
            } else if editor.marked.get() {
                editor.mark.get()
            } else {
                editor.sel.get()
            };
            let w = wide(&text(value(x)));
            let a = r.0.min(len(me));
            editor.marked.set(!w.is_empty());
            editor.mark.set((a, w.len()));
            change(me, r, &w, true);
            if sel.at != NOT_FOUND {
                let p = a + sel.at.min(w.len());
                select(me, (p, sel.length.min(a + w.len() - p)));
            }
        }

        - "unmarkText" "v@:"
        fn(me: Id, s: Sel) {
            let editor = editor_of(me);
            editor.marked.set(false);
            editor.mark.set((0, 0));
            view::dirty(me);
        }

        - "hasMarkedText" "c@:"
        fn(me: Id, s: Sel) -> bool {
            editor_of(me).marked.get()
        }

        - "markedRange" "{_NSRange=QQ}@:"
        fn(me: Id, s: Sel) -> Range {
            if editor_of(me).marked.get() {
                range(editor_of(me).mark.get())
            } else {
                NONE
            }
        }

        - "validAttributesForMarkedText" "@@:"
        fn(me: Id, s: Sel) -> Id {
            list_of(&[])
        }

        - "attributedSubstringForProposedRange:actualRange:" "@@:{_NSRange=QQ}^{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range, real: *mut Range) -> Id {
            let n = len(me);
            if r.at >= n {
                return 0;
            }
            let length = r.length.min(n - r.at);
            if !real.is_null() {
                *real = Range { at: r.at, length: length };
            }
            let text = String::from_utf16_lossy(&editor_of(me).units.borrow()[r.at..r.at + length]);
            objc_autorelease(msg!(
                msg!(class("NSAttributedString"), "alloc", () -> Id),
                "initWithString:",
                (Id) -> Id,
                string(&text)
            ))
        }

        - "firstRectForCharacterRange:actualRange:" "{CGRect={CGPoint=dd}{CGSize=dd}}@:{_NSRange=QQ}^{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range, real: *mut Range) -> Rect {
            if !real.is_null() {
                *real = r;
            }
            let point = place(me, r.at.min(len(me)));
            let rect = Rect {
                x: point.x,
                y: point.y,
                w: 1.0,
                h: height_of(me).1,
            };
            let moved = view::moved(rect, &view::to_window(me));
            let w = view_of(me).win.get();
            if w == 0 {
                moved
            } else {
                msg!(w, "convertRectToScreen:", (Rect) -> Rect, moved)
            }
        }

        - "characterIndexForPoint:" "Q@:{CGPoint=dd}"
        fn(me: Id, s: Sel, p: Point) -> usize {
            let w = view_of(me).win.get();
            if w == 0 {
                return NOT_FOUND;
            }
            let p = msg!(w, "convertPointFromScreen:", (Point) -> Point, p);
            index_at(me, view::between(0, me).apply(p))
        }

        - "insertNewline:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            if editor_of(me).field.get() {
                note(me, "NSTextDidEndEditingNotification", "textDidEndEditing:");
            } else {
                msg!(
                    me,
                    "insertText:replacementRange:",
                    (Id, Range) -> (),
                    cfstr("\n"),
                    NONE
                )
            }
        }

        - "insertTab:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            if !editor_of(me).field.get() {
                msg!(
                    me,
                    "insertText:replacementRange:",
                    (Id, Range) -> (),
                    cfstr("\t"),
                    NONE
                )
            }
        }

        - "insertBacktab:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {}

        - "mouseDown:" "v@:@"
        fn(me: Id, s: Sel, e: Id) {
            let event_data = event::data(e);
            let i = index_at(me, view::between(0, me).apply(event_data.at));
            if event_data.clicks == 2 {
                let a = target(me, (i + 1).min(len(me)), "WordLeft");
                let b = target(me, a, "WordRight");
                select(me, (a, b - a));
            } else if event_data.clicks > 2 {
                select(me, (0, len(me)));
            } else {
                select(me, (i, 0));
                editor_of(me).head.set(i);
            }
        }

        - "mouseDragged:" "v@:@"
        fn(me: Id, s: Sel, e: Id) {
            let i = index_at(me, view::between(0, me).apply(event::data(e).at));
            let editor = editor_of(me);
            let (a, n) = editor.sel.get();
            let tail = if editor.head.get() == a { a + n } else { a };
            editor.head.set(i);
            select(me, (tail.min(i), tail.max(i) - tail.min(i)));
            editor.head.set(i);
        }

        - "mouseUp:" "v@:@"
        fn(me: Id, s: Sel, e: Id) {}

        - "resetCursorRects" "v@:"
        fn(me: Id, s: Sel) {
            if !editor_of(me).fixed.get() {
                msg!(
                    me,
                    "addCursorRect:cursor:",
                    (Rect, Id) -> (),
                    view::bounds(me),
                    msg!(class("NSCursor"), "IBeamCursor", () -> Id)
                );
            }
        }

        - "textStorage" "@@:"
        fn(me: Id, s: Sel) -> Id {
            super::styled::storage(me, &editor_of(me).storage)
        }

        - "layoutManager" "@@:"
        fn(me: Id, s: Sel) -> Id {
            0
        }

        - "textContainer" "@@:"
        fn(me: Id, s: Sel) -> Id {
            0
        }

        - "inputContext" "@@:"
        fn(me: Id, s: Sel) -> Id {
            0
        }

        - "setAutomaticQuoteSubstitutionEnabled:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {}

        - "setAutomaticDashSubstitutionEnabled:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {}

        - "setAutomaticSpellingCorrectionEnabled:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {}

        - "setAutomaticTextReplacementEnabled:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {}

        - "setAutomaticTextCompletionEnabled:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {}

        - "setContinuousSpellCheckingEnabled:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {}

        - "setGrammarCheckingEnabled:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {}

        - "setTypingAttributes:" "v@:@"
        fn(me: Id, s: Sel, a: Id) {}

        - "setSelectedTextAttributes:" "v@:@"
        fn(me: Id, s: Sel, a: Id) {}
    }
}
