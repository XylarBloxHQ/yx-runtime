use std::cell::UnsafeCell;
use std::sync::Arc;

use super::*;

enum Set {
    Ranges(Vec<(u32, u32)>),
    Class(fn(u32) -> bool),
    Any(Arc<Set>, Arc<Set>),
    Both(Arc<Set>, Arc<Set>),
    Not(Arc<Set>),
}

impl Set {
    fn has(&self, c: u32) -> bool {
        match self {
            Set::Ranges(v) => v.iter().any(|r| c >= r.0 && c <= r.1),
            Set::Class(f) => f(c),
            Set::Any(a, b) => a.has(c) || b.has(c),
            Set::Both(a, b) => a.has(c) && b.has(c),
            Set::Not(a) => !a.has(c),
        }
    }
}

pub struct CharSet(UnsafeCell<(Arc<Set>, u128)>);

impl Default for CharSet {
    fn default() -> Self {
        CharSet(UnsafeCell::new((Arc::new(Set::Ranges(vec![])), 0)))
    }
}

fn low(s: &Set) -> u128 {
    (0..128).filter(|c| s.has(*c)).fold(0, |m, c| m | 1 << c)
}

unsafe fn put(object: Id, set: Set) -> Id {
    let l = low(&set);
    *ivars::<CharSet>(object).0.get() = (Arc::new(set), l);
    object
}

unsafe fn new(me: Class, s: Set) -> Id {
    auto(put(msg!(me, "alloc", () -> Id), s))
}

unsafe fn get(o: Id) -> Arc<Set> {
    (*ivars::<CharSet>(o).0.get()).0.clone()
}

pub unsafe fn in_set(object: Id, c: u32) -> bool {
    let Some(char_set) = try_ivars::<CharSet>(object) else {
        return false;
    };
    let s = &*char_set.0.get();
    if c < 128 {
        s.1 >> c & 1 != 0
    } else {
        s.0.has(c)
    }
}

pub unsafe fn find_set(chars: &Chars, set: Id, o: usize, range: Range) -> Range {
    let mut last = NONE;
    let mut i = range.at;
    let end = range.at + range.length;
    while i < end {
        let (p, n) = chars.point(i);
        let hit = in_set(set, p);
        if hit && o & 4 == 0 {
            return Range { at: i, length: n };
        }
        if hit {
            last = Range { at: i, length: n };
        }
        if o & 8 != 0 && o & 4 == 0 {
            break;
        }
        i += n;
    }
    if o & 12 == 12 && last.at != NOT_FOUND && last.at + last.length != end {
        return NONE;
    }
    last
}

fn letter(c: u32, f: fn(char) -> bool) -> bool {
    char::from_u32(c).is_some_and(f)
}

fn points(s: &Chars) -> Set {
    Set::Ranges(s.points().map(|(_, c)| (c, c)).collect())
}

fn url(more: &str) -> Set {
    let mut v = vec![(48, 57), (65, 90), (97, 122)];
    v.extend(more.chars().map(|c| (c as u32, c as u32)));
    Set::Ranges(v)
}

fn punctuation(c: u32) -> bool {
    if c < 128 {
        return b"!\"#%&'()*,-./:;?@[\\]_{}".contains(&(c as u8));
    }
    matches!(
        c,
        0xa1 | 0xa7 | 0xab | 0xb6 | 0xb7 | 0xbb | 0xbf | 0x2010..=0x2027 | 0x2030..=0x205e
            | 0x3001..=0x3003 | 0x3008..=0x3011 | 0x3014..=0x301f | 0xff01..=0xff0f | 0xff1a
            | 0xff1b | 0xff1f
    )
}

fn white(c: u32) -> bool {
    matches!(
        c,
        9 | 32 | 0xa0 | 0x1680 | 0x2000..=0x200b | 0x202f | 0x205f | 0x3000
    )
}

fn newline(c: u32) -> bool {
    matches!(c, 10..=13 | 0x85 | 0x2028 | 0x2029)
}

unsafe fn shared(me: Class, name: &'static str, s: fn() -> Set) -> Id {
    if me == cls!("NSMutableCharacterSet") {
        return new(me, s());
    }

    static T: Mutex<Option<HashMap<&'static str, Id>>> = Mutex::new(None);
    *T.lock()
        .unwrap()
        .get_or_insert_default()
        .entry(name)
        .or_insert_with(|| put(create(cls!("NSCharacterSet")), s()))
}

crate::classes! {
    class NSCharacterSet: NSObject [CharSet] {
        + "characterSetWithCharactersInString:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            new(me, points(&chars(t)))
        }

        + "characterSetWithRange:" "@@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) -> Id {
            new(
                me,
                Set::Ranges(if r.length == 0 {
                    vec![]
                } else {
                    vec![(r.at as u32, (r.at + r.length - 1) as u32)]
                }),
            )
        }

        + "whitespaceCharacterSet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            shared(me, "white", || Set::Class(white))
        }

        + "whitespaceAndNewlineCharacterSet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            shared(me, "space", || Set::Class(|c| white(c) || newline(c)))
        }

        + "newlineCharacterSet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            shared(me, "newline", || Set::Class(newline))
        }

        + "decimalDigitCharacterSet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            shared(me, "digit", || {
                Set::Class(|c| {
                    c < 128 && (c as u8).is_ascii_digit()
                        || matches!(
                            c,
                            0x660..=0x669 | 0x6f0..=0x6f9 | 0x966..=0x96f | 0xff10..=0xff19
                        )
                })
            })
        }

        + "letterCharacterSet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            shared(me, "letter", || {
                Set::Class(|c| letter(c, char::is_alphabetic) || matches!(c, 0x300..=0x36f))
            })
        }

        + "alphanumericCharacterSet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            shared(me, "alnum", || {
                Set::Class(|c| letter(c, char::is_alphanumeric) || matches!(c, 0x300..=0x36f))
            })
        }

        + "uppercaseLetterCharacterSet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            shared(me, "upper", || {
                Set::Class(|c| letter(c, char::is_uppercase))
            })
        }

        + "lowercaseLetterCharacterSet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            shared(me, "lower", || {
                Set::Class(|c| letter(c, char::is_lowercase))
            })
        }

        + "capitalizedLetterCharacterSet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            shared(me, "title", || {
                Set::Class(|c| matches!(c, 0x1c5 | 0x1c8 | 0x1cb | 0x1f2))
            })
        }

        + "controlCharacterSet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            shared(me, "control", || {
                Set::Class(|c| {
                    letter(c, char::is_control)
                        || matches!(c, 0xad | 0x200b..=0x200f | 0x2028..=0x202e | 0xfeff)
                })
            })
        }

        + "illegalCharacterSet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            shared(me, "illegal", || {
                Set::Class(|c| char::from_u32(c).is_none() || c & 0xfffe == 0xfffe)
            })
        }

        + "punctuationCharacterSet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            shared(me, "punct", || Set::Class(punctuation))
        }

        + "symbolCharacterSet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            shared(me, "symbol", || {
                Set::Class(|c| {
                    if c < 128 {
                        b"$+<=>^`|~".contains(&(c as u8))
                    } else {
                        matches!(
                            c,
                            0xa2..=0xa6 | 0xa8 | 0xa9 | 0xac | 0xae..=0xb1 | 0xb4 | 0xb8 | 0xd7
                                | 0xf7 | 0x2030 | 0x20a0..=0x20cf | 0x2100..=0x214f
                                | 0x2190..=0x2bff | 0x1f000..=0x1faff
                        )
                    }
                })
            })
        }

        + "nonBaseCharacterSet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            shared(me, "marks", || {
                Set::Ranges(vec![
                    (0x300, 0x36f),
                    (0x483, 0x489),
                    (0x591, 0x5bd),
                    (0x64b, 0x65f),
                    (0x20d0, 0x20ff),
                    (0xfe00, 0xfe0f),
                    (0xfe20, 0xfe2f),
                ])
            })
        }

        + "URLQueryAllowedCharacterSet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            shared(me, "query", || url("!$&'()*+,-./:;=?@_~"))
        }

        + "URLFragmentAllowedCharacterSet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            shared(me, "query", || url("!$&'()*+,-./:;=?@_~"))
        }

        + "URLPathAllowedCharacterSet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            shared(me, "path", || url("!$&'()*+,-./:=@_~"))
        }

        + "URLHostAllowedCharacterSet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            shared(me, "host", || url("!$&'()*+,-.:;=[]_~"))
        }

        + "URLUserAllowedCharacterSet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            shared(me, "user", || url("!$&'()*+,-.;=_~"))
        }

        + "URLPasswordAllowedCharacterSet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            shared(me, "user", || url("!$&'()*+,-.;=_~"))
        }

        - "characterIsMember:" "c@:S"
        fn(me: Id, s: Sel, c: u16) -> bool {
            in_set(me, c as u32)
        }

        - "longCharacterIsMember:" "c@:I"
        fn(me: Id, s: Sel, c: u32) -> bool {
            in_set(me, c)
        }

        - "invertedSet" "@@:"
        fn(me: Id, s: Sel) -> Id {
            new(cls!("NSCharacterSet"), Set::Not(get(me)))
        }

        - "isSupersetOfSet:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            let (a, b) = (get(me), get(o));
            (0..0x110000).all(|c| !b.has(c) || a.has(c))
        }

        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            me == o
                || is!(o, "NSCharacterSet") && {
                    let (a, b) = (get(me), get(o));
                    Arc::ptr_eq(&a, &b) || (0..0x110000).all(|c| a.has(c) == b.has(c))
                }
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            let l = (*ivars::<CharSet>(me).0.get()).1;
            (l >> 64 ^ l) as usize
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            if is!(me, "NSMutableCharacterSet") {
                let set = get(me);
                let o = create(cls!("NSCharacterSet"));
                *ivars::<CharSet>(o).0.get() = (set.clone(), low(&set));
                o
            } else {
                objc_retain(me)
            }
        }

        - "mutableCopyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            let set = get(me);
            let o = create(cls!("NSMutableCharacterSet"));
            *ivars::<CharSet>(o).0.get() = (set.clone(), low(&set));
            o
        }
    }

    class NSMutableCharacterSet: NSCharacterSet [()] {
        - "addCharactersInString:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            put(me, Set::Any(get(me), Arc::new(points(&chars(t)))));
        }

        - "removeCharactersInString:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            put(
                me,
                Set::Both(get(me), Arc::new(Set::Not(Arc::new(points(&chars(t)))))),
            );
        }

        - "addCharactersInRange:" "v@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) {
            if r.length > 0 {
                put(
                    me,
                    Set::Any(
                        get(me),
                        Arc::new(Set::Ranges(vec![(r.at as u32, (r.at + r.length - 1) as u32)])),
                    ),
                );
            }
        }

        - "removeCharactersInRange:" "v@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) {
            if r.length > 0 {
                put(
                    me,
                    Set::Both(
                        get(me),
                        Arc::new(Set::Not(Arc::new(Set::Ranges(vec![(
                            r.at as u32,
                            (r.at + r.length - 1) as u32,
                        )])))),
                    ),
                );
            }
        }

        - "formUnionWithCharacterSet:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            put(me, Set::Any(get(me), get(o)));
        }

        - "formIntersectionWithCharacterSet:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            put(me, Set::Both(get(me), get(o)));
        }

        - "invert" "v@:"
        fn(me: Id, s: Sel) {
            put(me, Set::Not(get(me)));
        }
    }
}

crate::apis_c! {
    fn CFCharacterSetIsCharacterMember(o: Id, c: u16) -> bool {
        in_set(o, c as u32)
    }

    fn CFCharacterSetIsLongCharacterMember(o: Id, c: u32) -> bool {
        in_set(o, c)
    }

    fn CFCharacterSetCreateWithCharactersInString(a: Id, t: Id) -> Id {
        objc_retain(new(cls!("NSCharacterSet"), points(&chars(t))))
    }
}
