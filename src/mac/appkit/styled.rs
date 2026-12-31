use super::base::*;
use super::{control, look, text, view};
use crate::mac::foundation::{raise, Range};
use crate::mac::graphics::draw::Rgba;
use crate::partly;
use crate::util::{wide, write_at};

type Runs = Vec<(usize, Own)>;

#[derive(Default)]
pub struct Styled {
    units: RefCell<Vec<u16>>,
    runs: RefCell<Runs>,
}

#[derive(Default)]
pub struct Shown(Weak, Cell<bool>);

fn styled_of(o: Id) -> &'static Styled {
    unsafe { ivars::<Styled>(o) }
}

fn len(o: Id) -> usize {
    styled_of(o).units.borrow().len()
}

unsafe fn empty() -> Id {
    msg!(class("NSDictionary"), "dictionary", () -> Id)
}

unsafe fn letters(object: Id) -> String {
    if is_kind(object, "NSAttributedString") {
        super::base::text(msg!(object, "string", () -> Id))
    } else {
        super::base::text(object)
    }
}

fn cut(runs: &mut Runs, at: usize) -> usize {
    let mut a = 0;
    for i in 0..runs.len() {
        if a == at {
            return i;
        }
        let n = runs[i].0;
        if at < a + n {
            let owned = runs[i].1.clone();
            runs[i].0 = at - a;
            runs.insert(i + 1, (a + n - at, owned));
            return i + 1;
        }
        a += n;
    }
    runs.len()
}

unsafe fn check(object: Id, selector: Sel, at: usize, count: usize) {
    let l = len(object);
    if at > l || count > l - at {
        raise(
            "NSRangeException",
            &format!(
                "*** -[{} {}]: Out of bounds",
                runtime_of(isa(object)).name,
                sel_name(selector)
            ),
        );
    }
}

unsafe fn piece(object: Id, at: usize, count: usize) -> (Vec<u16>, Runs) {
    let styled = styled_of(object);
    let unit = styled.units.borrow()[at..at + count].to_vec();
    let mut r = styled.runs.borrow().clone();
    let (a, b) = (cut(&mut r, at), cut(&mut r, at + count));
    (unit, r[a..b].to_vec())
}

unsafe fn whole(object: Id) -> (Vec<u16>, Runs) {
    if try_ivars::<Styled>(object).is_some() {
        piece(object, 0, len(object))
    } else {
        (vec![], vec![])
    }
}

unsafe fn plain(s: Id, object: Id) -> (Vec<u16>, Runs) {
    let s = wide(&super::base::text(s));
    let count = s.len();
    (
        s,
        if count > 0 {
            vec![(
                count,
                Own::new(if object == 0 {
                    empty()
                } else {
                    objc_autorelease(msg!(object, "copy", () -> Id))
                }),
            )]
        } else {
            vec![]
        },
    )
}

unsafe fn put(object: Id, at: usize, count: usize, new: (Vec<u16>, Runs)) {
    {
        let styled = styled_of(object);
        styled.units.borrow_mut().splice(at..at + count, new.0);
        let mut r = styled.runs.borrow_mut();
        let (a, b) = (cut(&mut r, at), cut(&mut r, at + count));
        r.splice(a..b, new.1);
    }
    changed(object);
}

unsafe fn style(object: Id, range: Range, f: impl Fn(Id) -> Id) {
    if range.length > 0 {
        let mut runs = styled_of(object).runs.borrow_mut();
        let (a, b) = (
            cut(&mut runs, range.at),
            cut(&mut runs, range.at + range.length),
        );
        for x in &mut runs[a..b] {
            x.1 = Own::new(f(x.1.get()));
        }
    }
    changed(object);
}

unsafe fn with(old: Id, f: impl Fn(Id)) -> Id {
    let m = objc_autorelease(msg!(old, "mutableCopy", () -> Id));
    f(m);
    m
}

unsafe fn span(object: Id, i: usize, lim: Range, f: impl Fn(Id) -> Id) -> (Id, Range) {
    let mut a = 0;
    let runs: Vec<_> = styled_of(object)
        .runs
        .borrow()
        .iter()
        .map(|(n, x)| {
            a += n;
            (a - n, a, f(x.get()))
        })
        .collect();
    let Some(index) = runs.iter().position(|x| (x.0..x.1).contains(&i)) else {
        return (0, Range { at: i, length: 0 });
    };
    let (mut place, mut q) = (index, index);
    while place > 0 && same(runs[place - 1].2, runs[index].2) {
        place -= 1;
    }
    while q + 1 < runs.len() && same(runs[q + 1].2, runs[index].2) {
        q += 1;
    }
    let (a, b) = (
        runs[place].0.max(lim.at),
        runs[q].1.min(lim.at + lim.length),
    );
    (
        runs[index].2,
        Range {
            at: a,
            length: b.max(a) - a,
        },
    )
}

unsafe fn look_up(
    me: Id,
    selector: Sel,
    i: usize,
    out: usize,
    lim: Option<Range>,
    f: impl Fn(Id) -> Id,
) -> Id {
    if i >= len(me) {
        check(me, selector, i, 1);
    }
    let (v, range) = span(
        me,
        i,
        lim.unwrap_or(Range {
            at: 0,
            length: len(me),
        }),
        f,
    );
    if out != 0 {
        write_at(out, range);
    }
    v
}

unsafe fn walk(me: Id, selector: Sel, range: Range, b: Id, f: impl Fn(Id) -> Id + Copy) {
    check(me, selector, range.at, range.length);
    let (mut i, end, mut stop) = (range.at, range.at + range.length, 0i8);
    while i < end && stop == 0 {
        let (v, x) = span(me, i, range, f);
        let n = (x.at + x.length).max(i + 1) - i;
        crate::call_block!(
            b,
            (Id, Range, *mut i8) -> (),
            v,
            Range { at: i, length: n },
            &mut stop
        );
        i += n;
    }
}

unsafe fn changed(object: Id) {
    let Some(x) = try_ivars::<Shown>(object) else {
        return;
    };
    let v = x.0.get();
    if v == 0 || x.1.get() {
        return;
    }
    let text = String::from_utf16_lossy(&styled_of(object).units.borrow());
    if text != text::plain(v) {
        msg!(v, "setString:", (Id) -> (), string(&text));
    }
    let runs = styled_of(object).runs.borrow().clone();
    for (key, s) in [("NSFont", "setFont:"), ("NSColor", "setTextColor:")] {
        let mut map = runs.iter().map(|r| get(r.1.get(), key));
        if let Some(f) = map.next() {
            if map.any(|x| !same(x, f)) {
                partly!("NSTextView: one font and color is shown for the whole text");
            }
            if f != 0 {
                tell(v, sel(s), f);
            }
        }
    }
}

pub unsafe fn storage(view: Id, own: &Own) -> Id {
    if own.get() == 0 {
        let o = msg!(
            msg!(class("NSTextStorage"), "alloc", () -> Id),
            "init",
            () -> Id
        );
        ivars::<Shown>(o).0.set(view);
        own.adopt(o);
    }
    let o = own.get();
    let text = text::plain(view);
    if String::from_utf16_lossy(&styled_of(o).units.borrow()) != text {
        let q = &ivars::<Shown>(o).1;
        q.set(true);
        let n = len(o);
        put(o, 0, n, plain(string(&text), 0));
        q.set(false);
    }
    o
}

unsafe fn font(a: Id) -> Id {
    let f = get(a, "NSFont");
    if f == 0 {
        look::font("Helvetica", 12.0, false)
    } else {
        f
    }
}

unsafe fn first(o: Id) -> Id {
    styled_of(o).runs.borrow().first().map_or(0, |r| r.1.get())
}

unsafe fn size(t: &str, a: Id, most: Size, how: usize) -> Size {
    control::text_size(t, font(a), if how & 1 != 0 { most.w } else { 0.0 })
}

unsafe fn paint(text: &str, a: Id, rect: Rect) {
    let ink: Rgba = {
        let object = get(a, "NSColor");
        if object == 0 {
            [0.0, 0.0, 0.0, 1.0]
        } else {
            let mut list = [0.0f64; 4];
            let p = list.as_mut_ptr();
            msg!(
                object,
                "getRed:green:blue:alpha:",
                (*mut f64, *mut f64, *mut f64, *mut f64) -> (),
                p,
                p.add(1),
                p.add(2),
                p.add(3)
            );
            list
        }
    };

    let down = view::on_state(|s, _| s.matrix.d > 0.0).unwrap_or(true);
    let f = font(a);
    let (up, h) = control::line(f);
    for (i, l) in control::split(text, f, rect.w, rect.w > 1.0)
        .iter()
        .enumerate()
    {
        let y = up + i as f64 * h;
        look::write(
            l,
            rect.x,
            if down {
                rect.y + y
            } else {
                rect.y + rect.h - y
            },
            f,
            ink,
        );
    }
}

unsafe fn paint_at(text: &str, a: Id, point: Point) {
    let z = size(text, a, Size::default(), 0);
    paint(
        text,
        a,
        Rect {
            x: point.x,
            y: point.y,
            w: 0.0,
            h: z.h,
        },
    )
}

classes! {
    class NSAttributedString: NSObject [Styled] {
        - "initWithString:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            put(me, 0, 0, plain(t, 0));
            me
        }

        - "initWithString:attributes:" "@@:@@"
        fn(me: Id, s: Sel, t: Id, a: Id) -> Id {
            put(me, 0, 0, plain(t, a));
            me
        }

        - "initWithAttributedString:" "@@:@"
        fn(me: Id, s: Sel, o: Id) -> Id {
            put(me, 0, 0, whole(o));
            me
        }

        - "string" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&String::from_utf16_lossy(&styled_of(me).units.borrow()))
        }

        - "length" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            len(me)
        }

        - "attributesAtIndex:effectiveRange:" "@@:Q^{_NSRange=QQ}"
        fn(me: Id, s: Sel, i: usize, out: usize) -> Id {
            look_up(me, s, i, out, None, |a| a)
        }

        - "attributesAtIndex:longestEffectiveRange:inRange:" "@@:Q^{_NSRange=QQ}{_NSRange=QQ}"
        fn(me: Id, s: Sel, i: usize, out: usize, r: Range) -> Id {
            look_up(me, s, i, out, Some(r), |a| a)
        }

        - "attribute:atIndex:effectiveRange:" "@@:@Q^{_NSRange=QQ}"
        fn(me: Id, s: Sel, key: Id, i: usize, out: usize) -> Id {
            look_up(me, s, i, out, None, |a| {
                msg!(a, "objectForKey:", (Id) -> Id, key)
            })
        }

        - "attribute:atIndex:longestEffectiveRange:inRange:" "@@:@Q^{_NSRange=QQ}{_NSRange=QQ}"
        fn(me: Id, s: Sel, key: Id, i: usize, out: usize, r: Range) -> Id {
            look_up(me, s, i, out, Some(r), |a| {
                msg!(a, "objectForKey:", (Id) -> Id, key)
            })
        }

        - "enumerateAttribute:inRange:options:usingBlock:" "v@:@{_NSRange=QQ}Q@?"
        fn(me: Id, s: Sel, k: Id, r: Range, o: usize, b: Id) {
            walk(me, s, r, b, |a| msg!(a, "objectForKey:", (Id) -> Id, k))
        }

        - "enumerateAttributesInRange:options:usingBlock:" "v@:{_NSRange=QQ}Q@?"
        fn(me: Id, s: Sel, r: Range, o: usize, b: Id) {
            walk(me, s, r, b, |a| a)
        }

        - "attributedSubstringFromRange:" "@@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) -> Id {
            check(me, s, r.at, r.length);
            let o = new("NSAttributedString");
            put(o, 0, 0, piece(me, r.at, r.length));
            o
        }

        - "isEqualToAttributedString:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            if me == o {
                return true;
            }
            if try_ivars::<Styled>(o).is_none() || *styled_of(me).units.borrow() != *styled_of(o).units.borrow() {
                return false;
            }
            let n = len(me);
            let all = Range { at: 0, length: n };
            let mut i = 0;
            while i < n {
                let (object, x) = span(me, i, all, |a| a);
                let (b, y) = span(o, i, all, |a| a);
                if x != y || !same(object, b) {
                    return false;
                }
                i = x.at + x.length;
            }
            true
        }

        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            msg!(me, "isEqualToAttributedString:", (Id) -> bool, o)
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            styled_of(me)
                .units
                .borrow()
                .iter()
                .fold(5381, |a, c| a.wrapping_mul(33) ^ *c as usize)
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            let o = msg!(
                msg!(class("NSAttributedString"), "alloc", () -> Id),
                "init",
                () -> Id
            );
            put(o, 0, 0, whole(me));
            o
        }

        - "mutableCopyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            let o = msg!(
                msg!(class("NSMutableAttributedString"), "alloc", () -> Id),
                "init",
                () -> Id
            );
            put(o, 0, 0, whole(me));
            o
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let mut a = 0;
            let w = styled_of(me).units.borrow().clone();
            string(
                &styled_of(me)
                    .runs
                    .borrow()
                    .iter()
                    .map(|(n, x)| {
                        a += n;
                        format!(
                            "{}{}",
                            String::from_utf16_lossy(&w[a - n..a]),
                            super::base::text(msg!(x.get(), "description", () -> Id))
                        )
                    })
                    .collect::<String>(),
            )
        }

        - "size" "{CGSize=dd}@:"
        fn(me: Id, s: Sel) -> Size {
            size(&letters(me), first(me), Size::default(), 0)
        }

        - "boundingRectWithSize:options:" "{CGRect={CGPoint=dd}{CGSize=dd}}@:{CGSize=dd}q"
        fn(me: Id, s: Sel, z: Size, how: usize) -> Rect {
            let z = size(&letters(me), first(me), z, how);
            Rect {
                x: 0.0,
                y: 0.0,
                w: z.w,
                h: z.h,
            }
        }

        - "boundingRectWithSize:options:context:" "{CGRect={CGPoint=dd}{CGSize=dd}}@:{CGSize=dd}q@"
        fn(me: Id, s: Sel, z: Size, how: usize, c: Id) -> Rect {
            let z = size(&letters(me), first(me), z, how);
            Rect {
                x: 0.0,
                y: 0.0,
                w: z.w,
                h: z.h,
            }
        }

        - "drawAtPoint:" "v@:{CGPoint=dd}"
        fn(me: Id, s: Sel, p: Point) {
            paint_at(&letters(me), first(me), p)
        }

        - "drawInRect:" "v@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) {
            paint(&letters(me), first(me), r)
        }
    }

    class NSMutableAttributedString: NSAttributedString [()] {
        - "replaceCharactersInRange:withString:" "v@:{_NSRange=QQ}@"
        fn(me: Id, s: Sel, r: Range, t: Id) {
            check(me, s, r.at, r.length);
            let n = len(me);
            let a = if n == 0 {
                0
            } else {
                span(
                    me,
                    if r.length > 0 {
                        r.at
                    } else {
                        r.at.saturating_sub(1)
                    },
                    Range { at: 0, length: n },
                    |a| a,
                )
                .0
            };
            put(me, r.at, r.length, plain(t, a));
        }

        - "replaceCharactersInRange:withAttributedString:" "v@:{_NSRange=QQ}@"
        fn(me: Id, s: Sel, r: Range, o: Id) {
            check(me, s, r.at, r.length);
            put(me, r.at, r.length, whole(o));
        }

        - "appendAttributedString:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            let n = len(me);
            put(me, n, 0, whole(o));
        }

        - "insertAttributedString:atIndex:" "v@:@Q"
        fn(me: Id, s: Sel, o: Id, i: usize) {
            check(me, s, i, 0);
            put(me, i, 0, whole(o));
        }

        - "deleteCharactersInRange:" "v@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) {
            check(me, s, r.at, r.length);
            put(me, r.at, r.length, (vec![], vec![]));
        }

        - "setAttributedString:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            let n = len(me);
            put(me, 0, n, whole(o));
        }

        - "setAttributes:range:" "v@:@{_NSRange=QQ}"
        fn(me: Id, s: Sel, a: Id, r: Range) {
            check(me, s, r.at, r.length);
            let a = if a == 0 {
                empty()
            } else {
                objc_autorelease(msg!(a, "copy", () -> Id))
            };
            style(me, r, |_| a);
        }

        - "addAttribute:value:range:" "v@:@@{_NSRange=QQ}"
        fn(me: Id, s: Sel, key: Id, value: Id, r: Range) {
            check(me, s, r.at, r.length);
            style(me, r, |a| {
                with(a, |m| msg!(m, "setObject:forKey:", (Id, Id) -> (), value, key))
            });
        }

        - "addAttributes:range:" "v@:@{_NSRange=QQ}"
        fn(me: Id, s: Sel, l: Id, r: Range) {
            check(me, s, r.at, r.length);
            style(me, r, |a| {
                with(a, |m| msg!(m, "addEntriesFromDictionary:", (Id) -> (), l))
            });
        }

        - "removeAttribute:range:" "v@:@{_NSRange=QQ}"
        fn(me: Id, s: Sel, key: Id, r: Range) {
            check(me, s, r.at, r.length);
            style(me, r, |a| {
                with(a, |m| msg!(m, "removeObjectForKey:", (Id) -> (), key))
            });
        }

        - "beginEditing" "v@:"
        fn(me: Id, s: Sel) {}

        - "endEditing" "v@:"
        fn(me: Id, s: Sel) {}
    }

    class NSTextStorage: NSMutableAttributedString [Shown] {}
}

extend! { strings,
    NSString {
        - "sizeWithAttributes:" "{CGSize=dd}@:@"
        fn(me: Id, s: Sel, a: Id) -> Size {
            size(&super::base::text(me), a, Size::default(), 0)
        }

        - "boundingRectWithSize:options:attributes:" "{CGRect={CGPoint=dd}{CGSize=dd}}@:{CGSize=dd}q@"
        fn(me: Id, s: Sel, z: Size, how: usize, a: Id) -> Rect {
            let z = size(&super::base::text(me), a, z, how);
            Rect {
                x: 0.0,
                y: 0.0,
                w: z.w,
                h: z.h,
            }
        }

        - "boundingRectWithSize:options:attributes:context:" "{CGRect={CGPoint=dd}{CGSize=dd}}@:{CGSize=dd}q@@"
        fn(me: Id, s: Sel, z: Size, how: usize, a: Id, c: Id) -> Rect {
            let z = size(&super::base::text(me), a, z, how);
            Rect {
                x: 0.0,
                y: 0.0,
                w: z.w,
                h: z.h,
            }
        }

        - "drawAtPoint:withAttributes:" "v@:{CGPoint=dd}@"
        fn(me: Id, s: Sel, p: Point, a: Id) {
            paint_at(&super::base::text(me), a, p)
        }

        - "drawInRect:withAttributes:" "v@:{CGRect={CGPoint=dd}{CGSize=dd}}@"
        fn(me: Id, s: Sel, r: Rect, a: Id) {
            paint(&super::base::text(me), a, r)
        }
    }
}

pub fn setup() {
    register();
    strings();
}
