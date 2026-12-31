use super::ir::*;

pub struct Cfg {
    pub order: Vec<u32>,
    pub pos: Vec<u32>,
    pub idom: Vec<u32>,
    pub preds: Vec<Vec<u32>>,
    pub loops: Vec<Loop>,
    pub inner: Vec<u32>,
}

pub struct Loop {
    pub head: u32,
    pub up: u32,
    pub has: Vec<bool>,
    pub exits: Vec<u32>,
}

impl Cfg {
    pub fn new(body: &Body) -> Cfg {
        let blocks = body.blocks.len();
        let preds = body.preds();
        let mut post = vec![];
        let mut seen = vec![false; blocks];
        let mut st = vec![(0u32, body.blocks[0].term.succ(), 0usize)];
        seen[0] = true;
        while let Some((x, s, i)) = st.last_mut() {
            if let Some(y) = s.get(*i).copied() {
                *i += 1;
                if !seen[y as usize] {
                    seen[y as usize] = true;
                    let t = body.blocks[y as usize].term.succ();
                    st.push((y, t, 0));
                }
            } else {
                post.push(*x);
                st.pop();
            }
        }
        post.reverse();
        let order = post;
        let mut pos = vec![NONE; blocks];
        for (i, x) in order.iter().enumerate() {
            pos[*x as usize] = i as u32;
        }
        let mut idom = vec![NONE; blocks];
        idom[0] = 0;
        let mut again = true;
        while again {
            again = false;
            for x in order.iter().skip(1) {
                let mut d = NONE;
                for p in &preds[*x as usize] {
                    if idom[*p as usize] == NONE {
                        continue;
                    }
                    if d == NONE {
                        d = *p;
                    } else {
                        let (mut a, mut c) = (d, *p);
                        while a != c {
                            while pos[a as usize] > pos[c as usize] {
                                a = idom[a as usize];
                            }
                            while pos[c as usize] > pos[a as usize] {
                                c = idom[c as usize];
                            }
                        }
                        d = a;
                    }
                }
                if idom[*x as usize] != d {
                    idom[*x as usize] = d;
                    again = true;
                }
            }
        }
        let mut settings = Cfg {
            order,
            pos,
            idom,
            preds,
            loops: vec![],
            inner: vec![NONE; blocks],
        };

        for h in settings.order.clone() {
            let back: Vec<u32> = settings.preds[h as usize]
                .iter()
                .copied()
                .filter(|p| settings.pos[*p as usize] != NONE && settings.dom(h, *p))
                .collect();
            if back.is_empty() {
                continue;
            }
            let mut has = vec![false; blocks];
            has[h as usize] = true;
            let mut st = back;
            while let Some(x) = st.pop() {
                if !has[x as usize] {
                    has[x as usize] = true;
                    st.extend(
                        settings.preds[x as usize]
                            .iter()
                            .filter(|p| settings.pos[**p as usize] != NONE),
                    );
                }
            }
            let mut exits = vec![];
            for x in &settings.order {
                if has[*x as usize] {
                    for s in body.blocks[*x as usize].term.succ() {
                        if !has[s as usize] && !exits.contains(&s) {
                            exits.push(s);
                        }
                    }
                }
            }
            let loops = settings.loops.len() as u32;
            let up = settings.inner[h as usize];
            for (i, x) in has.iter().enumerate() {
                if *x {
                    settings.inner[i] = loops;
                }
            }
            settings.loops.push(Loop {
                head: h,
                up,
                has,
                exits,
            });
        }
        settings
    }

    pub fn dom(&self, a: u32, mut b: u32) -> bool {
        while self.pos[b as usize] > self.pos[a as usize] {
            b = self.idom[b as usize];
        }
        a == b
    }
}

pub fn clean(body: &mut Body, keeps: &dyn Fn(u32) -> bool) {
    for i in 0..body.blocks.len() {
        let term = match &body.blocks[i].term {
            Term::If(_, x, y) if x == y => Term::Br(*x),
            Term::If(c, x, y) => match body.int(*c) {
                Some(k) => Term::Br(if k & 1 != 0 { *x } else { *y }),
                None => continue,
            },
            Term::Switch(c, d, list) => match body.int(*c) {
                Some(k) => Term::Br(list.iter().find(|x| x.0 == k).map_or(*d, |x| x.1)),
                None if list.iter().all(|x| x.1 == *d) => Term::Br(*d),
                None => continue,
            },
            _ => continue,
        };
        body.blocks[i].term = term;
    }
    let blocks = body.blocks.len();
    let mut live = vec![false; blocks];
    let mut st = vec![0u32];
    while let Some(x) = st.pop() {
        if !std::mem::replace(&mut live[x as usize], true) {
            st.extend(body.blocks[x as usize].term.succ());
        }
    }
    let preds = body.preds();
    let mut same: Vec<(u32, u32)> = vec![];
    for i in 0..blocks {
        if live[i] {
            for value in body.phis(i as u32).collect::<Vec<_>>() {
                let ValueKind::Phi(list) = &mut body.vals[value as usize].kind else {
                    continue;
                };
                let mut seen = vec![];
                list.retain(|x| {
                    live[x.1 as usize] && preds[i].contains(&x.1) && !seen.contains(&x.1) && {
                        seen.push(x.1);
                        true
                    }
                });
                if list.len() == 1 {
                    same.push((value, list[0].0));
                }
            }
        } else {
            body.blocks[i] = Block {
                code: vec![],
                term: Term::Unreachable,
            };
        }
    }
    replace(body, &same);
    for (value, _) in &same {
        for x in &mut body.blocks {
            x.code.retain(|c| c != value);
        }
    }

    let mut preds = vec![0u32; blocks];
    for (i, x) in body.blocks.iter().enumerate() {
        if live[i] {
            for s in x.term.succ() {
                preds[s as usize] += 1;
            }
        }
    }
    preds[0] += 1;
    let mut into: Vec<u32> = (0..blocks as u32).collect();
    for i in 0..blocks {
        if !live[i] {
            continue;
        }
        while let Term::Br(t) = body.blocks[i].term {
            let t = t as usize;
            if t == i || preds[t] != 1 {
                break;
            }
            let x = std::mem::replace(
                &mut body.blocks[t],
                Block {
                    code: vec![],
                    term: Term::Unreachable,
                },
            );
            body.blocks[i].code.extend(x.code);
            body.blocks[i].term = x.term;
            live[t] = false;
            into[t] = i as u32;
        }
    }
    let mut num = vec![NONE; blocks];
    let mut k = 0;
    for i in 0..blocks {
        if live[i] {
            num[i] = k;
            k += 1;
        }
    }
    let home = |mut x: u32| {
        while into[x as usize] != x {
            x = into[x as usize];
        }
        num[x as usize]
    };
    let mut i = 0;
    body.blocks.retain(|_| {
        i += 1;
        live[i - 1]
    });
    for x in &mut body.blocks {
        x.term.retarget(home);
    }

    let mut need = vec![false; body.vals.len()];
    let mut st = vec![];
    for x in &body.blocks {
        st.extend(x.term.used());
        for value in &x.code {
            if match &body.vals[*value as usize].kind {
                ValueKind::Store(..) | ValueKind::Rmw(..) | ValueKind::Fence => true,
                ValueKind::Call(f, ..) => keeps(*f),
                _ => false,
            } {
                st.push(*value);
            }
        }
    }
    while let Some(value) = st.pop() {
        if !std::mem::replace(&mut need[value as usize], true) {
            body.vals[value as usize].kind.uses(|u| st.push(u));
        }
    }
    for x in &mut body.blocks {
        x.code.retain(|v| need[*v as usize]);
    }
    for x in &body.blocks {
        for value in &x.code {
            if let ValueKind::Phi(list) = &mut body.vals[*value as usize].kind {
                for y in list {
                    y.1 = home(y.1);
                }
            }
        }
    }
}

fn replace(body: &mut Body, list: &[(u32, u32)]) {
    if list.is_empty() {
        return;
    }
    let mut to: Vec<u32> = (0..body.vals.len() as u32).collect();
    for (a, c) in list {
        to[*a as usize] = *c;
    }
    let f = |mut value: u32| {
        for _ in 0..list.len() {
            let t = to[value as usize];
            if t == value {
                break;
            }
            value = t;
        }
        value
    };
    for v in &mut body.vals {
        v.kind.map(f);
    }
    for x in &mut body.blocks {
        if let Some(u) = x.term.used_mut() {
            *u = f(*u);
        }
    }
}

pub fn inline(
    body: &mut Body,
    module: &Module,
    mut get: impl FnMut(usize) -> Fallible<Body>,
) -> Fallible<()> {
    let base = module.vals.len() as u32;
    let mut left = 4000;
    'again: loop {
        for i in 0..body.blocks.len() {
            for index in 0..body.blocks[i].code.len() {
                let at = body.blocks[i].code[index];
                let ValueKind::Call(f, args, _) = &body.vals[at as usize].kind else {
                    continue;
                };
                let ValueKind::Func(f) = body.vals[*f as usize].kind else {
                    return Err("a call through a pointer".into());
                };
                if module.funs[f as usize].proto {
                    continue;
                }
                left -= 1;
                if left == 0 {
                    return Err("the shader's functions call themselves".into());
                }
                let args = args.clone();
                let c = get(f as usize)?;
                let (first, v0) = (body.blocks.len() as u32, body.vals.len() as u32);
                let shift = |v: u32| if v < base { v } else { v - base + v0 };
                for value in &c.vals[base as usize..] {
                    let mut v = value.clone();
                    if let ValueKind::Arg(a) = v.kind {
                        v.kind = ValueKind::Freeze(
                            *args
                                .get(a as usize)
                                .ok_or("a call with too few arguments")?,
                        );
                    } else {
                        v.kind.map(shift);
                        if let ValueKind::Phi(list) = &mut v.kind {
                            for x in list {
                                x.1 += first;
                            }
                        }
                    }
                    body.vals.push(v);
                }

                let alias: Vec<(u32, u32)> = (0..args.len() as u32)
                    .map(|a| (v0 + a, args[a as usize]))
                    .collect();
                let rest = body.blocks[i].code.split_off(index + 1);
                body.blocks[i].code.pop();
                let after = first + c.blocks.len() as u32;
                let term = std::mem::replace(&mut body.blocks[i].term, Term::Br(first));
                let mut res = vec![];
                for x in &c.blocks {
                    let mut t = x.term.clone();
                    t.retarget(|s| s + first);
                    if let Some(u) = t.used_mut() {
                        *u = shift(*u);
                    }
                    if let Term::Ret(r) = t {
                        if let Some(r) = r {
                            res.push((r, body.blocks.len() as u32));
                        }
                        t = Term::Br(after);
                    }
                    body.blocks.push(Block {
                        code: x.code.iter().map(|v| shift(*v)).collect(),
                        term: t,
                    });
                }
                let mut code = rest;
                if !res.is_empty() {
                    body.vals[at as usize].kind = ValueKind::Phi(res);
                    code.insert(0, at);
                }
                body.blocks.push(Block { code, term });
                for value in body.vals.iter_mut() {
                    if let ValueKind::Phi(list) = &mut value.kind {
                        for x in list {
                            if x.1 == i as u32 {
                                x.1 = after;
                            }
                        }
                    }
                }
                replace(body, &alias);
                continue 'again;
            }
        }
        return Ok(());
    }
}

fn funnel(body: &mut Body, edges: &[(u32, u32)], module: &mut Module) -> u32 {
    let mut targets: Vec<u32> = vec![];
    for edge in edges {
        if !targets.contains(&edge.1) {
            targets.push(edge.1);
        }
    }
    let mut from = vec![];

    for (p, t) in edges {
        let q = if edges.iter().filter(|e| e.0 == *p).count() > 1 {
            body.blocks.push(Block {
                code: vec![],
                term: Term::Br(*t),
            });
            let q = body.blocks.len() as u32 - 1;
            body.blocks[*p as usize]
                .term
                .retarget(|s| if s == *t { q } else { s });
            q
        } else {
            *p
        };
        from.push((q, *t, *p));
    }
    let hub = body.blocks.len() as u32;
    let two = targets.len() == 2;
    let st = module.find(Type::Int(if two { 1 } else { 32 }));
    let mut code = vec![];
    let sel: Vec<(u32, u32)> = from
        .iter()
        .map(|(q, t, _)| {
            (
                body.add(
                    st,
                    ValueKind::Int(if two {
                        (*t == targets[0]) as u64
                    } else {
                        targets.iter().position(|x| x == t).unwrap() as u64
                    }),
                ),
                *q,
            )
        })
        .collect();
    let sel = body.add(st, ValueKind::Phi(sel));
    if targets.len() > 1 {
        code.push(sel);
    }
    for target in &targets {
        for value in body.phis(*target).collect::<Vec<_>>() {
            let ty = body.vals[value as usize].ty;
            let ValueKind::Phi(list) = body.vals[value as usize].kind.clone() else {
                continue;
            };
            let none = body.add(ty, ValueKind::Undef);
            let mine: Vec<(u32, u32)> = from
                .iter()
                .map(|(q, to, p)| {
                    (
                        if to == target {
                            list.iter().find(|x| x.1 == *p).map_or(none, |x| x.0)
                        } else {
                            none
                        },
                        *q,
                    )
                })
                .collect();
            let new = body.add(ty, ValueKind::Phi(mine));
            code.push(new);
            let mut l: Vec<(u32, u32)> = list
                .into_iter()
                .filter(|x| !from.iter().any(|f| f.2 == x.1 && f.1 == *target))
                .collect();
            l.push((new, hub));
            body.vals[value as usize].kind = ValueKind::Phi(l);
        }
    }
    for (q, t, _) in &from {
        body.blocks[*q as usize]
            .term
            .retarget(|s| if s == *t { hub } else { s });
    }
    let term = match targets.len() {
        1 => Term::Br(targets[0]),
        2 => Term::If(sel, targets[0], targets[1]),
        _ => Term::Switch(
            sel,
            targets[0],
            targets
                .iter()
                .enumerate()
                .skip(1)
                .map(|(i, t)| (i as u64, *t))
                .collect(),
        ),
    };
    body.blocks.push(Block { code, term });
    hub
}

fn irreducible(body: &Body, settings: &Cfg) -> Option<Vec<(u32, u32)>> {
    if !settings.order.iter().any(|x| {
        body.blocks[*x as usize].term.succ().iter().any(|s| {
            settings.pos[*s as usize] <= settings.pos[*x as usize] && !settings.dom(*s, *x)
        })
    }) {
        return None;
    }
    let mut todo = vec![settings.order.clone()];
    while let Some(set) = todo.pop() {
        let mut has = vec![false; body.blocks.len()];
        for x in &set {
            has[*x as usize] = true;
        }
        let mut done = vec![false; body.blocks.len()];
        for x in &set {
            if done[*x as usize] {
                continue;
            }
            let reach = |fwd: bool| {
                let mut r = vec![false; body.blocks.len()];
                let mut st = vec![*x];
                while let Some(y) = st.pop() {
                    let list = if fwd {
                        body.blocks[y as usize].term.succ()
                    } else {
                        settings.preds[y as usize].clone()
                    };
                    for z in list {
                        if has[z as usize] && !std::mem::replace(&mut r[z as usize], true) {
                            st.push(z);
                        }
                    }
                }
                r
            };
            let (f, r) = (reach(true), reach(false));
            let scc: Vec<u32> = set
                .iter()
                .copied()
                .filter(|y| f[*y as usize] && r[*y as usize])
                .collect();
            done[*x as usize] = true;
            if scc.is_empty() {
                continue;
            }
            for y in &scc {
                done[*y as usize] = true;
            }
            let into: Vec<u32> = scc
                .iter()
                .copied()
                .filter(|y| {
                    *y == 0
                        || settings.preds[*y as usize]
                            .iter()
                            .any(|p| settings.pos[*p as usize] != NONE && !scc.contains(p))
                })
                .collect();
            if into.len() > 1 {
                return Some(
                    into.iter()
                        .flat_map(|y| settings.preds[*y as usize].iter().map(move |p| (*p, *y)))
                        .collect(),
                );
            }
            todo.push(scc.into_iter().filter(|y| !into.contains(y)).collect());
        }
    }
    None
}

fn repair(body: &mut Body, settings: &Cfg) {
    let mut home = vec![NONE; body.vals.len()];
    for (i, x) in body.blocks.iter().enumerate() {
        for v in &x.code {
            home[*v as usize] = i as u32;
        }
    }
    let mut bad: Vec<(u32, u32, u32)> = vec![];
    for x in &settings.order {
        let x = *x;
        let mut see = |user: u32, value: u32, at: u32| {
            if home[value as usize] != NONE && !settings.dom(home[value as usize], at) {
                bad.push((value, user, at));
            }
        };
        for value in &body.blocks[x as usize].code {
            if let ValueKind::Phi(list) = &body.vals[*value as usize].kind {
                for (a, p) in list {
                    see(*value, *a, *p);
                }
            } else {
                body.vals[*value as usize].kind.uses(|u| see(*value, u, x));
            }
        }
        if let Some(u) = body.blocks[x as usize].term.used() {
            see(NONE, u, x);
        }
    }
    bad.sort();
    let mut i = 0;
    while i < bad.len() {
        let value = bad[i].0;
        let ty = body.vals[value as usize].ty;
        let mut start: Vec<u32> = vec![NONE; body.blocks.len()];
        let undef = body.add(ty, ValueKind::Undef);

        fn at_end(
            b: &mut Body,
            c: &Cfg,
            start: &mut Vec<u32>,
            v: u32,
            def: u32,
            undef: u32,
            x: u32,
        ) -> u32 {
            if x == def {
                return v;
            }
            if start[x as usize] != NONE {
                return start[x as usize];
            }
            let p = &c.preds[x as usize];
            if x == 0 || p.is_empty() {
                start[x as usize] = undef;
                return undef;
            }
            if p.len() == 1 && p[0] != x {
                let r = at_end(b, c, start, v, def, undef, p[0]);
                start[x as usize] = r;
                return r;
            }
            let ty = b.vals[v as usize].ty;
            let phi = b.add(ty, ValueKind::Phi(vec![]));
            b.blocks[x as usize].code.insert(0, phi);
            start[x as usize] = phi;
            let list = p
                .iter()
                .map(|p| (at_end(b, c, start, v, def, undef, *p), *p))
                .collect();
            b.vals[phi as usize].kind = ValueKind::Phi(list);
            phi
        }
        while i < bad.len() && bad[i].0 == value {
            let (_, user, at) = bad[i];
            i += 1;
            let def = home[value as usize];
            let new = at_end(body, settings, &mut start, value, def, undef, at);
            if user == NONE {
                if let Some(u) = body.blocks[at as usize].term.used_mut() {
                    *u = new;
                }
            } else if let ValueKind::Phi(list) = &mut body.vals[user as usize].kind {
                for y in list {
                    if y.0 == value && y.1 == at {
                        y.0 = new;
                    }
                }
            } else {
                body.vals[user as usize]
                    .kind
                    .map(|u| if u == value { new } else { u });
            }
        }
    }
}

fn own_end(body: &mut Body, edges: &[(u32, u32)]) {
    for (p, t) in edges {
        let base = body.blocks[*t as usize].clone();
        let mut to: Vec<(u32, u32)> = vec![];
        let mut code = vec![];
        let new = body.blocks.len() as u32;
        for value in &base.code {
            let mut x = body.vals[*value as usize].clone();
            if let ValueKind::Phi(list) = &x.kind {
                let a = list.iter().find(|x| x.1 == *p).map_or(*value, |x| x.0);
                to.push((*value, a));
                continue;
            }
            let f = |u: u32| to.iter().find(|x| x.0 == u).map_or(u, |x| x.1);
            x.kind.map(f);
            body.vals.push(x);
            to.push((*value, body.vals.len() as u32 - 1));
            code.push(body.vals.len() as u32 - 1);
        }
        let mut term = base.term.clone();
        if let Some(u) = term.used_mut() {
            *u = to.iter().find(|x| x.0 == *u).map_or(*u, |x| x.1);
        }
        for value in base.code {
            if let ValueKind::Phi(l) = &mut body.vals[value as usize].kind {
                l.retain(|x| x.1 != *p);
            }
        }
        body.blocks.push(Block { code, term });
        body.blocks[*p as usize]
            .term
            .retarget(|s| if s == *t { new } else { s });
    }
}

pub fn shape(body: &mut Body, module: &mut Module, keeps: &dyn Fn(u32) -> bool) -> Fallible<Cfg> {
    clean(body, keeps);
    let mut settings = Cfg::new(body);
    let mut left = 1000;
    let mut dirty = false;
    loop {
        left -= 1;
        if left == 0 {
            return Err("the shader's control flow could not be untangled".into());
        }
        if let Some(e) = irreducible(body, &settings) {
            funnel(body, &e, module);
            dirty = true;
            settings = Cfg::new(body);
            continue;
        }

        let Some(loops) = settings.loops.iter().rev().find(|l| l.exits.len() > 1) else {
            break;
        };
        let edges = |t: u32| -> Vec<(u32, u32)> {
            settings.preds[t as usize]
                .iter()
                .copied()
                .filter(|p| loops.has[*p as usize])
                .map(|p| (p, t))
                .collect()
        };
        let short = loops
            .exits
            .iter()
            .find(|t| {
                let x = &body.blocks[**t as usize];
                matches!(x.term, Term::Ret(_))
                    && x.code
                        .iter()
                        .filter(|value| {
                            !matches!(
                                body.vals[**value as usize].kind,
                                ValueKind::Phi(_)
                                    | ValueKind::InsertVal(..)
                                    | ValueKind::Insert(..)
                                    | ValueKind::Shuffle(..)
                            )
                        })
                        .count()
                        <= 6
                    && settings.preds[**t as usize].len() > 1
            })
            .copied();
        if let Some(t) = short {
            let e = edges(t);
            own_end(body, &e);
        } else {
            let e: Vec<_> = loops.exits.iter().flat_map(|t| edges(*t)).collect();
            funnel(body, &e, module);
            dirty = true;
        }
        settings = Cfg::new(body);
    }
    if dirty {
        repair(body, &settings);
    }
    if left < 999 {
        drop(settings);
        clean_phis(body, keeps);
        settings = Cfg::new(body);
    }
    Ok(settings)
}

fn clean_phis(body: &mut Body, keeps: &dyn Fn(u32) -> bool) {
    let settings = Cfg::new(body);
    if settings.order.len() != body.blocks.len() {
        let mut num = vec![NONE; body.blocks.len()];
        let mut k = 0;
        for i in 0..num.len() {
            if settings.pos[i] != NONE {
                num[i] = k;
                k += 1;
            }
        }
        let mut i = 0;
        body.blocks.retain(|_| {
            i += 1;
            settings.pos[i - 1] != NONE
        });
        for x in &mut body.blocks {
            x.term.retarget(|s| num[s as usize]);
        }
        for value in &mut body.vals {
            if let ValueKind::Phi(list) = &mut value.kind {
                list.retain(|x| num.get(x.1 as usize).is_some_and(|n| *n != NONE));
                for x in list {
                    x.1 = num[x.1 as usize];
                }
            }
        }
    }
    let mut need = vec![false; body.vals.len()];
    let mut st = vec![];
    for x in &body.blocks {
        st.extend(x.term.used());
        for value in &x.code {
            if match &body.vals[*value as usize].kind {
                ValueKind::Store(..) | ValueKind::Rmw(..) | ValueKind::Fence => true,
                ValueKind::Call(f, ..) => keeps(*f),
                _ => false,
            } {
                st.push(*value);
            }
        }
    }
    while let Some(value) = st.pop() {
        if !std::mem::replace(&mut need[value as usize], true) {
            body.vals[value as usize].kind.uses(|u| st.push(u));
        }
    }
    for x in &mut body.blocks {
        x.code.retain(|v| need[*v as usize]);
    }
}
