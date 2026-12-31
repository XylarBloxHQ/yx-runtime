use super::base::*;
use super::view::{bounds, view_of};
use crate::props;

#[derive(Default)]
pub struct Rule {
    first: Cell<Id>,
    first_attribute: Cell<i64>,
    how: Cell<i64>,
    second: Cell<Id>,
    second_attribute: Cell<i64>,
    times: Cell<f64>,
    plus: Cell<f64>,
    rank: Cell<f32>,
    on: Cell<Id>,
    name: Own,
}

fn rule_of(o: Id) -> &'static Rule {
    unsafe { ivars::<Rule>(o) }
}

pub unsafe fn add(view: Id, object: Id) {
    if object == 0 || rule_of(object).on.get() == view {
        return;
    }
    if rule_of(object).on.get() != 0 {
        remove(rule_of(object).on.get(), object);
    }
    objc_retain(object);
    rule_of(object).on.set(view);
    view_of(view).rules.borrow_mut().push(object);
    msg!(view, "setNeedsLayout:", (i32) -> (), 1);
}

pub unsafe fn remove(view: Id, object: Id) {
    if object != 0 && rule_of(object).on.get() == view {
        rule_of(object).on.set(0);
        view_of(view).rules.borrow_mut().retain(|x| *x != object);
        objc_autorelease(object);
        msg!(view, "setNeedsLayout:", (i32) -> (), 1);
    }
}

pub unsafe fn leave(object: Id) {
    let mut up = view_of(object).up.get();
    while up != 0 {
        let rules: Vec<Id> = view_of(up)
            .rules
            .borrow()
            .iter()
            .copied()
            .filter(|c| rule_of(*c).first.get() == object || rule_of(*c).second.get() == object)
            .collect();
        for c in rules {
            remove(up, c);
        }
        up = view_of(up).up.get();
    }
}

pub unsafe fn drop_all(object: Id) {
    for c in view_of(object).rules.take() {
        rule_of(c).on.set(0);
        objc_release(c);
    }
}

unsafe fn set_active(c: Id, on: bool) {
    let rule = rule_of(c);
    if !on {
        remove(rule.on.get(), c);
        return;
    }
    if rule.on.get() != 0 {
        return;
    }
    let (a, b) = (rule.first.get(), rule.second.get());
    let mut list = vec![];
    let mut u = a;
    while u != 0 {
        list.push(u);
        u = view_of(u).up.get();
    }
    let mut u = if b == 0 { a } else { b };
    while u != 0 && !list.contains(&u) {
        u = view_of(u).up.get();
    }
    if u == 0 {
        eprintln!("yx: a layout rule names views of different windows and is ignored");
        return;
    }
    add(u, c);
}

pub unsafe fn solve(top: Id) {
    unsafe fn walk(object: Id, list: &mut Vec<Id>, n: &mut Vec<Id>) {
        list.push(object);
        n.extend(view_of(object).rules.borrow().iter());
        for s in view_of(object).subs.borrow().iter() {
            walk(*s, list, n);
        }
    }

    for _ in 0..4 {
        let (mut views, mut rules) = (vec![], vec![]);
        walk(top, &mut views, &mut rules);
        let frames = || {
            views
                .iter()
                .map(|o| view_of(*o).frame.get())
                .collect::<Vec<_>>()
        };
        let old = frames();
        if !rules.is_empty() {
            place(top, &views, &rules);
        }
        for o in &views {
            msg!(*o, "layout", () -> ());
        }
        if frames().iter().zip(&old).all(|(a, b)| near(a, b)) {
            break;
        }
    }
}

fn near(a: &Rect, b: &Rect) -> bool {
    (a.x - b.x).abs() + (a.y - b.y).abs() + (a.w - b.w).abs() + (a.h - b.h).abs() < 0.01
}

fn part(k: i64) -> Option<(usize, usize)> {
    Some(match k {
        1 | 5 => (0, 0),
        2 | 6 => (1, 0),
        7 => (2, 0),
        9 => (3, 0),
        3 => (0, 1),
        4 | 11 | 12 => (1, 1),
        8 => (2, 1),
        10 => (3, 1),
        _ => return None,
    })
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

fn more(a: &mut [f64], k: f64, b: &[f64]) {
    for (a, b) in a.iter_mut().zip(b) {
        *a += k * b;
    }
}

fn value(r: &[f64], x: &[f64]) -> f64 {
    dot(r, x) + r[x.len()]
}

struct Want {
    rank: f32,
    more: bool,
    row: Vec<f64>,
}

struct Space {
    x: Vec<f64>,
    settled: Vec<Vec<f64>>,
    walls: Vec<Vec<f64>>,
}

impl Space {
    fn open(&self, row: &[f64]) -> Vec<f64> {
        let mut g = row[..self.x.len()].to_vec();
        for _ in 0..2 {
            for q in &self.settled {
                let k = dot(&g, q);
                more(&mut g, -k, q);
            }
        }
        g
    }

    fn toward(&mut self, row: &[f64]) {
        let mut near: Vec<usize> = vec![];
        for _ in 0..40 * (self.walls.len() + 1) {
            let now = value(row, &self.x);
            if now.abs() < 1e-7 {
                return;
            }
            let mut way = self.open(row);
            if now > 0.0 {
                for a in &mut way {
                    *a = -*a;
                }
            }

            let (mut dirs, mut mix): (Vec<Vec<f64>>, Vec<Vec<f64>>) = (vec![], vec![]);
            for i in &near {
                let mut w = self.open(&self.walls[*i]);
                let mut m = vec![];
                for dir in &dirs {
                    let k = dot(&w, dir);
                    more(&mut w, -k, dir);
                    m.push(k);
                }
                let k = dot(&w, &w).sqrt();
                for a in &mut w {
                    *a /= k;
                }
                m.push(k);
                dirs.push(w);
                mix.push(m);
            }
            let mut held: Vec<f64> = dirs
                .iter()
                .map(|q| {
                    let k = dot(&way, q);
                    more(&mut way, -k, q);
                    k
                })
                .collect();
            let pace = dot(&way, &way);
            if pace < 1e-12 {
                for j in (0..held.len()).rev() {
                    held[j] /= mix[j][j];
                    for i in 0..j {
                        held[i] -= mix[j][i] * held[j];
                    }
                }
                match (0..held.len())
                    .filter(|j| held[*j] > 1e-9)
                    .min_by_key(|j| near[*j])
                {
                    Some(j) => {
                        near.remove(j);
                        continue;
                    }
                    None => return,
                }
            }
            let (mut far, mut hit) = (now.abs() / pace, None);
            for (i, w) in self.walls.iter().enumerate() {
                let k = -dot(w, &way);
                if k > 1e-9 && !near.contains(&i) {
                    let time = value(w, &self.x).max(0.0) / k;
                    if time < far {
                        far = time;
                        hit = Some(i);
                    }
                }
            }
            more(&mut self.x, far, &way);
            match hit {
                Some(i) => near.push(i),
                None => return,
            }
        }
    }
}

fn best(mut list: Vec<Want>, x: Vec<f64>) -> Vec<f64> {
    list.sort_by(|a, b| b.rank.total_cmp(&a.rank));
    let mut space = Space {
        x,
        settled: vec![],
        walls: vec![],
    };
    for w in list {
        let g = space.open(&w.row);
        if dot(&g, &g) < 1e-12 {
            continue;
        }
        if !w.more || value(&w.row, &space.x) < 0.0 {
            space.toward(&w.row);
        }
        if w.more && value(&w.row, &space.x) > -1e-6 {
            space.walls.push(w.row);
        } else {
            let k = dot(&g, &g).sqrt().recip();
            space.settled.push(g.iter().map(|a| a * k).collect());
        }
    }
    space.x
}

unsafe fn place(top: Id, views: &[Id], rules: &[Id]) {
    let free: Vec<Id> = views
        .iter()
        .copied()
        .filter(|o| *o != top && view_of(*o).ruled.get() && !super::control::stacked(*o))
        .collect();
    let n = free.len() * 2;
    if n == 0 {
        return;
    }
    let unknown = |o: Id| free.iter().position(|x| *x == o).map(|i| i * 2);
    let flipped = |o: Id| msg!(o, "isFlipped", () -> i8) != 0;
    let from_top = |object: Id, up: Id| {
        let (rect, b) = (view_of(object).frame.get(), bounds(up));
        if flipped(up) {
            rect.y - b.y
        } else {
            b.y + b.h - rect.y - rect.h
        }
    };

    let low = |object: Id, d: usize, k: f64, row: &mut [f64]| -> bool {
        let mut o = object;
        while o != top {
            if let Some(i) = unknown(o) {
                row[i] += k;
                return true;
            }
            let up = view_of(o).up.get();
            if up == 0 {
                return false;
            }
            row[n] += k * if d == 0 {
                view_of(o).frame.get().x - bounds(up).x
            } else {
                from_top(o, up)
            };
            o = up;
        }
        true
    };
    let size = |object: Id, d: usize, k: f64, row: &mut [f64]| {
        if let Some(i) = unknown(object) {
            row[i + 1] += k
        } else {
            let rect = if object == top {
                bounds(object)
            } else {
                view_of(object).frame.get()
            };
            row[n] += k * if d == 0 { rect.w } else { rect.h }
        }
    };
    let term = |object: Id, (p, d): (usize, usize), k: f64, row: &mut [f64]| -> bool {
        if p != 0 {
            size(object, d, if p == 3 { k / 2.0 } else { k }, row);
        }
        p == 2 || low(object, d, k, row)
    };
    let x = [0, 1].map(|d| {
        let (mut list, mut old) = (vec![], vec![0.0; n]);
        for rule in rules {
            let c = rule_of(*rule);
            let Some(a) = part(c.first_attribute.get()).filter(|a| a.1 == d) else {
                continue;
            };
            let mut row = vec![0.0; n + 1];
            if !term(c.first.get(), a, 1.0, &mut row) {
                continue;
            }
            if c.second.get() != 0 {
                let Some(b) = part(c.second_attribute.get()).filter(|b| b.1 == d) else {
                    continue;
                };
                if !term(c.second.get(), b, -c.times.get(), &mut row) {
                    continue;
                }
            }
            row[n] -= c.plus.get();
            if c.how.get() < 0 {
                for a in &mut row {
                    *a = -*a;
                }
            }
            list.push(Want {
                rank: c.rank.get(),
                more: c.how.get() != 0,
                row,
            });
        }
        for (i, o) in free.iter().enumerate() {
            let one = |k: usize, c: f64| {
                let mut r = vec![0.0; n + 1];
                r[i * 2 + k] = 1.0;
                r[n] = -c;
                r
            };
            let frame = view_of(*o).frame.get();
            let own = msg!(*o, "intrinsicContentSize", () -> Size);
            let (own, now) = if d == 0 {
                (own.w, frame.w)
            } else {
                (own.h, frame.h)
            };
            old[i * 2 + 1] = now;
            list.push(Want {
                rank: 1001.0,
                more: true,
                row: one(1, 0.0),
            });
            if own >= 0.0 {
                list.push(Want {
                    rank: view_of(*o).firm.get()[d],
                    more: true,
                    row: one(1, own),
                });
                list.push(Want {
                    rank: view_of(*o).hug.get()[d],
                    more: false,
                    row: one(1, own),
                });
            }

            list.push(Want {
                rank: 0.2,
                more: false,
                row: one(1, now),
            });
            let mut r = vec![0.0; n + 1];
            let up = view_of(*o).up.get();
            low(up, d, -1.0, &mut r);
            r[i * 2] += 1.0;
            r[n] -= if d == 0 {
                frame.x - bounds(up).x
            } else {
                from_top(*o, up)
            };
            list.push(Want {
                rank: 0.1,
                more: false,
                row: r,
            });
        }
        best(list, old)
    });
    let at = |object: Id, d: usize| {
        let mut r = vec![0.0; n + 1];
        low(object, d, 1.0, &mut r);
        value(&r, &x[d])
    };

    let new: Vec<_> = free
        .iter()
        .enumerate()
        .map(|(i, o)| {
            let up = view_of(*o).up.get();
            let [(x, w), (y, h)] = [0, 1].map(|d| {
                let a = at(*o, d) - at(up, d);
                (a.round(), (a + x[d][i * 2 + 1]).round() - a.round())
            });
            (*o, up, x, y, w, h)
        })
        .collect();
    for (object, up, x, time, w, h) in new {
        let area = bounds(up);
        let rect = Rect {
            x: area.x + x,
            y: if flipped(up) {
                area.y + time
            } else {
                area.y + area.h - time - h
            },
            w,
            h,
        };
        if !near(&rect, &view_of(object).frame.get()) {
            msg!(object, "setFrame:", (Rect) -> (), rect);
        }
    }
}

classes! {
    class NSLayoutConstraint: NSObject [Rule] {
        + "constraintWithItem:attribute:relatedBy:toItem:attribute:multiplier:constant:" "@@:@qq@qdd"
        fn(me: Id, s: Sel, a: Id, ka: i64, how: i64, b: Id, kb: i64, m: f64, c: f64) -> Id {
            let o = new("NSLayoutConstraint");
            let rule = rule_of(o);
            rule.first.set(a);
            rule.first_attribute.set(ka);
            rule.how.set(how);
            rule.second.set(b);
            rule.second_attribute.set(kb);
            rule.times.set(m);
            rule.plus.set(c);
            rule.rank.set(1000.0);
            o
        }

        + "activateConstraints:" "v@:@"
        fn(me: Id, s: Sel, l: Id) {
            for c in each(l) {
                set_active(c, true);
            }
        }

        + "deactivateConstraints:" "v@:@"
        fn(me: Id, s: Sel, l: Id) {
            for c in each(l) {
                set_active(c, false);
            }
        }

        - "isActive" "c@:"
        fn(me: Id, s: Sel) -> bool {
            rule_of(me).on.get() != 0
        }

        - "setActive:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            set_active(me, on != 0)
        }

        - "constant" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            rule_of(me).plus.get()
        }

        - "setConstant:" "v@:d"
        fn(me: Id, s: Sel, c: f64) {
            rule_of(me).plus.set(c);
            let object = rule_of(me).on.get();
            if object != 0 {
                msg!(object, "setNeedsLayout:", (i32) -> (), 1);
            }
        }

        - "multiplier" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            rule_of(me).times.get()
        }

        - "firstItem" "@@:"
        fn(me: Id, s: Sel) -> Id {
            rule_of(me).first.get()
        }

        - "secondItem" "@@:"
        fn(me: Id, s: Sel) -> Id {
            rule_of(me).second.get()
        }

        - "firstAttribute" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            rule_of(me).first_attribute.get()
        }

        - "secondAttribute" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            rule_of(me).second_attribute.get()
        }

        - "animator" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }
    }
}

props! { rule_props, NSLayoutConstraint, Rule {
    n "priority" "setPriority:" rank f32,
    c "identifier" "setIdentifier:" name Id
} }

pub fn setup() {
    register();
    rule_props();
}

pub unsafe fn fixed(object: Id) -> (Option<f64>, Option<f64>) {
    let mut z = (None, None);
    let mut up = object;
    while up != 0 {
        for rule in view_of(up).rules.borrow().iter() {
            let d = rule_of(*rule);
            if d.first.get() == object && d.second.get() == 0 && d.how.get() == 0 {
                match d.first_attribute.get() {
                    7 => z.0 = Some(d.plus.get()),
                    8 => z.1 = Some(d.plus.get()),
                    _ => {}
                }
            }
        }
        up = view_of(up).up.get();
    }
    z
}
