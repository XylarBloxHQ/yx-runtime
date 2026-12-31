use super::bits::Reader;
use super::emit::*;
use super::ir::*;
use super::spv::{class, op};
use super::{
    flow, Attribute, Buffer, Dim, Function, Kind, Library, Options, Sampler, Stage, Texture,
};

fn text_in(m: &Module, l: &[u32], s: &str) -> bool {
    l.iter().any(|x| m.text(*x) == Some(s))
}

fn after<'a>(module: &Module, list: &'a [u32], text: &str) -> &'a [u32] {
    list.iter()
        .position(|x| module.text(*x) == Some(text))
        .map_or(&[], |i| &list[i + 1..])
}

fn number(m: &Module, l: &[u32], s: &str) -> Option<u32> {
    m.number(*after(m, l, s).first()?).map(|v| v as u32)
}

fn type_name<'a>(module: &'a Module, list: &[u32]) -> &'a str {
    after(module, list, "air.arg_type_name")
        .first()
        .and_then(|x| module.text(*x))
        .unwrap_or("")
}

fn lists(module: &Module) -> impl Iterator<Item = &Vec<u32>> {
    module
        .named
        .iter()
        .filter(|n| matches!(n.0.as_str(), "air.vertex" | "air.fragment" | "air.kernel"))
        .map(|n| &n.1)
}

pub fn constants(module: &Module) -> Vec<(u32, String, usize)> {
    module
        .metadata
        .iter()
        .filter_map(|x| {
            let Meta::Node(list) = x else { return None };
            if !text_in(module, list, "air.function_constant") {
                return None;
            }
            let g = list.iter().find_map(|x| {
                if let Some(Meta::Val(value)) = module.metadata.get(*x as usize) {
                    if let ValueKind::Global(g) = module.vals.get(*value as usize)?.kind {
                        return Some(g as usize);
                    }
                    None
                } else {
                    None
                }
            })?;
            Some((
                number(module, list, "air.location_index")?,
                after(module, list, "air.arg_name")
                    .first()
                    .and_then(|x| module.text(*x))
                    .unwrap_or("")
                    .into(),
                g,
            ))
        })
        .collect()
}

pub fn locn(s: &str) -> Option<u32> {
    s.strip_prefix("user(locn")?.strip_suffix(')')?.parse().ok()
}

fn name_of(module: &Module, list: &[u32]) -> Option<String> {
    let r = if text_in(module, list, "air.vertex_output") {
        after(module, list, "air.vertex_output")
    } else {
        after(module, list, "air.fragment_input")
    };
    module.text(*r.first()?).map(|s| s.into())
}

pub fn varyings(module: &Module) -> Vec<String> {
    lists(module)
        .flatten()
        .flat_map(|e| module.node(*e).iter().skip(1).take(2))
        .flat_map(|l| module.node(*l))
        .filter_map(|x| name_of(module, module.node(*x)))
        .collect()
}

fn kind_of(text: &str) -> Kind {
    let s = text.trim_start();
    if ["int", "short", "char", "long"]
        .iter()
        .any(|x| s.starts_with(x))
    {
        Kind::Int
    } else if s.starts_with('u') || s.starts_with("bool") {
        Kind::Uint
    } else {
        Kind::Float
    }
}

fn texture(module: &Module, list: &[u32]) -> Fallible<Tex> {
    let name = type_name(module, list);
    let at = name
        .find("texture")
        .or_else(|| name.find("depth"))
        .ok_or_else(|| format!("a texture of type {name}"))?;
    let n = &name[at..];
    let (head, rest) = n.split_once('<').unwrap_or((n, "float"));
    let place = after(module, list, "air.location_index");
    let dim = if head.contains("buffer") {
        Dim::Buffer
    } else if head.contains("cube") {
        Dim::Cube
    } else if head.contains("3d") {
        Dim::D3
    } else if head.contains("1d") {
        Dim::D1
    } else {
        Dim::D2
    };
    let writes = text_in(module, list, "air.write") || text_in(module, list, "air.read_write");
    Ok(Tex {
        index: place
            .first()
            .and_then(|x| module.number(*x))
            .ok_or("a texture without a number")? as u32,
        count: place
            .get(1)
            .and_then(|x| module.number(*x))
            .unwrap_or(1)
            .max(1) as u32,
        dim,
        kind: kind_of(rest),
        array: head.contains("_array"),
        multisampled: head.contains("_ms"),
        depth: head.starts_with("depth"),
        storage: writes,
        writes,
        used: false,
        binding: 0,
        ty: 0,
        var: 0,
        val: 0,
    })
}

pub fn prepare(mut reader: Reader, name: &str) -> Fallible<(Module, Body, usize)> {
    let funs = reader
        .module
        .funs
        .iter()
        .position(|f| f.name == name && !f.proto)
        .ok_or("the function is not in its own module")?;
    let mut body = reader.body(funs)?;

    let calls_own = |value: &u32| match &body.vals[*value as usize].kind {
        ValueKind::Call(f, ..) => match body.vals[*f as usize].kind {
            ValueKind::Func(g) => !reader.module.funs[g as usize].proto,
            _ => true,
        },
        _ => false,
    };
    if body.blocks.iter().flat_map(|x| &x.code).any(calls_own) {
        let mut all: Vec<Option<Body>> = vec![];
        for i in 0..reader.module.funs.len() {
            all.push(if reader.module.funs[i].proto {
                None
            } else {
                Some(reader.body(i)?)
            });
        }
        flow::inline(&mut body, &reader.module, |i| {
            all.get(i)
                .cloned()
                .flatten()
                .ok_or("a function without code".into())
        })?;
    }
    Ok((reader.module, body, funs))
}

pub fn translate(
    lib: &Library,
    mut module: Module,
    mut body: Body,
    n: usize,
    stage: Stage,
    options: &Options,
) -> Fallible<Function> {
    for (i, _, g) in constants(&module) {
        module.globals[g].raw = Some(
            options
                .constants
                .iter()
                .find(|c| c.0 == i)
                .map_or(vec![], |c| c.1.clone()),
        );
    }
    let describes = |list: &Vec<u32>| {
        let Some(Some(Meta::Val(value))) = list.first().map(|f| module.metadata.get(*f as usize))
        else {
            return false;
        };
        matches!(module.vals[*value as usize].kind, ValueKind::Func(f) if f as usize == n)
    };
    let node = lists(&module)
        .flatten()
        .map(|e| module.node(*e).to_vec())
        .find(describes)
        .ok_or("no description of the shader's arguments")?;
    let (outs, ins): (Vec<Vec<u32>>, Vec<Vec<u32>>) = {
        let get = |k: usize| {
            node.get(k).map_or(vec![], |l| {
                module
                    .node(*l)
                    .iter()
                    .map(|x| module.node(*x).to_vec())
                    .collect()
            })
        };
        (get(1), get(2))
    };
    let extra: Vec<Vec<u32>> = node
        .iter()
        .skip(3)
        .map(|x| {
            let list = module.node(*x);
            if list.is_empty() {
                vec![*x]
            } else {
                list.to_vec()
            }
        })
        .collect();
    let mut table: Option<Vec<(String, u32)>> = None;
    let mut place = |text: &str| -> Fallible<u32> {
        if let Some(k) = locn(text) {
            return Ok(k);
        }
        if table.is_none() {
            table = Some(lib.varyings()?);
        }
        table
            .as_ref()
            .unwrap()
            .iter()
            .find(|x| x.0 == text)
            .map(|x| x.1)
            .ok_or("a varying without a place".into())
    };
    let Type::Func { ret, args: types } = module.type_at(module.funs[n].ty).clone() else {
        return Err("a function without a type".into());
    };
    let (mut bufs, mut texs, mut smps) = (vec![], vec![], vec![]);
    let mut args = vec![Arg::None; types.len()];
    let mut kinds = vec![Kind::Float; types.len()];
    for list in &ins {
        let Some(i) = list
            .first()
            .and_then(|x| module.number(*x))
            .map(|x| x as usize)
            .filter(|i| *i < args.len())
        else {
            continue;
        };
        let what = list.get(1).and_then(|x| module.text(*x)).unwrap_or("");
        kinds[i] = kind_of(type_name(&module, list));
        let at = number(&module, list, "air.location_index");
        args[i] = match what {
            "air.buffer" | "air.indirect_buffer" => {
                let space = if let Type::Ptr { space, .. } = module.type_at(types[i]) {
                    *space
                } else {
                    1
                };
                if space == 3 {
                    return Err("threadgroup memory given as an argument".into());
                }
                let size = number(&module, list, "air.buffer_size");
                let constant = space == 2;
                bufs.push(Buf {
                    index: at.ok_or("a buffer without a number")?,
                    constant,
                    size: size
                        .or_else(|| number(&module, list, "air.arg_type_size"))
                        .unwrap_or(0),
                    used: false,
                    writes: false,
                    uniform: options.uniform
                        && constant
                        && size.is_some_and(|s| s > 0 && s <= 65536),
                    slot: 0,
                    addr: 0,
                });
                Arg::Buf(bufs.len() as u32 - 1)
            }
            "air.texture" => {
                texs.push(texture(&module, list)?);
                Arg::Tex(texs.len() as u32 - 1)
            }
            "air.sampler" => {
                smps.push(Smp {
                    index: at.ok_or("a sampler without a number")?,
                    fixed: None,
                    used: false,
                    binding: 0,
                    ty: 0,
                    var: 0,
                    val: 0,
                });
                Arg::Smp(smps.len() as u32 - 1)
            }
            "air.vertex_input" => Arg::In {
                location: at.ok_or("a vertex input without a number")?,
                deco: vec![],
            },
            "air.fragment_input" => {
                let text = list.get(2).and_then(|x| module.text(*x)).unwrap_or("");
                let mut deco = vec![];
                if text_in(&module, list, "air.flat") || kinds[i] != Kind::Float {
                    deco.push(14);
                } else {
                    for (s, d) in [
                        ("air.centroid", 16),
                        ("air.sample", 17),
                        ("air.no_perspective", 13),
                    ] {
                        if text_in(&module, list, s) {
                            deco.push(d);
                        }
                    }
                }
                Arg::In {
                    location: place(text)?,
                    deco,
                }
            }
            "air.render_target" => return Err("reading the frame buffer".into()),
            w => Arg::Builtin(w.strip_prefix("air.").unwrap_or(w).to_string()),
        };
    }
    let fields = match module.type_at(ret).clone() {
        Type::Void => vec![],
        Type::Struct { fields, .. } => fields,
        _ => vec![ret],
    };
    let mut out = vec![];
    let mut okinds = vec![];
    for list in &outs {
        okinds.push(kind_of(type_name(&module, list)));
        let t = |k: usize| list.get(k).and_then(|x| module.text(*x)).unwrap_or("");
        out.push(match t(0) {
            "air.vertex_output" => Out::Place(place(t(1))?),
            "air.render_target" => Out::Color(
                list.get(1).and_then(|x| module.number(*x)).unwrap_or(0) as u32,
                list.get(2).and_then(|x| module.number(*x)).unwrap_or(0) as u32,
            ),
            "air.position" => Out::Position(text_in(&module, list, "air.invariant")),
            "air.point_size" => Out::PointSize,
            "air.clip_distance" => Out::Clip,
            "air.render_target_array_index" => Out::Layer,
            "air.viewport_array_index" => Out::Viewport,
            "air.depth" => Out::Depth(if text_in(&module, list, "air.greater") {
                14
            } else if text_in(&module, list, "air.less") {
                15
            } else {
                0
            }),
            "air.sample_mask" => Out::Mask,
            x => return Err(format!("the shader output {x}")),
        });
    }
    let names: Vec<bool> = body
        .vals
        .iter()
        .map(|value| {
            if let ValueKind::Func(f) = value.kind {
                super::calls::acts(&module.funs[f as usize].name)
            } else {
                true
            }
        })
        .collect();
    let keeps = |f: u32| names.get(f as usize).copied().unwrap_or(true);
    let cfg = flow::shape(&mut body, &mut module, &keeps)?;
    let first = body.args;
    let mut used = vec![false; body.vals.len()];
    let mut st = vec![];
    for x in &body.blocks {
        st.extend(x.term.used());
        for v in &x.code {
            body.vals[*v as usize].kind.uses(|u| st.push(u));
        }
    }
    while let Some(value) = st.pop() {
        if !std::mem::replace(&mut used[value as usize], true) {
            body.vals[value as usize].kind.uses(|u| st.push(u));
        }
    }
    let mut emitter = Emitter::new(
        &mut module,
        body,
        cfg,
        stage,
        bufs,
        texs,
        smps,
        args.clone(),
        out,
    );
    let set = (stage == Stage::Fragment) as u32;
    for (i, arg) in args.iter().enumerate() {
        if used[first as usize + i] {
            match arg {
                Arg::Buf(b) => emitter.bufs[*b as usize].used = true,
                Arg::Tex(t) => emitter.texs[*t as usize].used = true,
                Arg::Smp(s) => emitter.smps[*s as usize].used = true,
                _ => {}
            }
        }
    }
    emitter.study()?;
    emitter.find_lazy();
    let start = emitter.spirv.new_id();
    emitter.open(start);

    let mut end = options.push_base.next_multiple_of(8);
    for b in emitter.bufs.iter_mut().filter(|b| b.used) {
        b.slot = end;
        end += 8;
    }
    let mine: Vec<usize> = (0..emitter.bufs.len())
        .filter(|i| emitter.bufs[*i].used && !emitter.bufs[*i].uniform)
        .collect();
    if !mine.is_empty()
        || emitter.bufs.iter().any(|b| b.used && !b.uniform)
        || emitter.texs.is_empty() && false
    {
        let l = emitter.spirv.u64();
        let type_id = emitter.spirv.type_id(30, &vec![l; mine.len()]);
        emitter.spirv.deco(type_id, 2, &[]);
        for (k, i) in mine.iter().enumerate() {
            let at = emitter.bufs[*i].slot;
            emitter.spirv.member(type_id, k as u32, 35, &[at]);
        }
        let value = emitter.spirv.var(class::PUSH, type_id, None);
        let p = emitter.spirv.ptr(class::PUSH, l);
        emitter.spirv.cap(5347);
        for (k, i) in mine.iter().enumerate() {
            let k = emitter.spirv.uint(k as u32);
            let a = emitter.spirv.emit(op::CHAIN, p, &[value, k]);
            emitter.bufs[*i].addr = emitter.spirv.emit(op::LOAD, l, &[a]);
        }
    }
    let mut bind = 0;
    for i in 0..emitter.texs.len() {
        if !emitter.texs[i].used {
            continue;
        }
        let texture = &emitter.texs[i];
        let (dim, ms, array, depth, storage, count, kind) = (
            texture.dim,
            texture.multisampled,
            texture.array,
            texture.depth,
            texture.storage,
            texture.count,
            texture.kind,
        );
        let e = match kind {
            Kind::Float => emitter.spirv.f32(),
            Kind::Int => emitter.spirv.i32(),
            Kind::Uint => emitter.spirv.u32(),
        };
        match (dim, storage) {
            (Dim::D1, s) => emitter.spirv.cap(if s { 44 } else { 43 }),
            (Dim::Buffer, s) => emitter.spirv.cap(if s { 47 } else { 46 }),
            (Dim::Cube, s) if array => emitter.spirv.cap(if s { 34 } else { 45 }),
            _ => {}
        }
        if ms && storage {
            emitter.spirv.cap(27);
            if array {
                emitter.spirv.cap(48);
            }
        }
        let ty = emitter.spirv.type_id(
            25,
            &[
                e,
                match dim {
                    Dim::D1 => 0,
                    Dim::D2 => 1,
                    Dim::D3 => 2,
                    Dim::Cube => 3,
                    Dim::Buffer => 5,
                },
                depth as u32,
                array as u32,
                ms as u32,
                1 + storage as u32,
                0,
            ],
        );
        let (var, val) = handle(&mut emitter, ty, count, set, bind);
        let t = &mut emitter.texs[i];
        t.ty = ty;
        t.var = var;
        t.val = val;
        t.binding = bind;
        bind += 1;
    }
    for i in 0..emitter.smps.len() {
        if !emitter.smps[i].used {
            continue;
        }
        let ty = emitter.spirv.type_id(26, &[]);
        let (var, val) = handle(&mut emitter, ty, 1, set, bind);
        let sampler = &mut emitter.smps[i];
        sampler.ty = ty;
        sampler.var = var;
        sampler.val = val;
        sampler.binding = bind;
        bind += 1;
    }
    let mut local = [0; 3];
    if stage == Stage::Compute {
        for list in &extra {
            if list.iter().any(|x| {
                emitter.module.text(*x).is_some_and(|s| {
                    s.contains("threads_per_threadgroup") || s.contains("work_group_size")
                })
            }) {
                let n: Vec<u64> = list
                    .iter()
                    .filter_map(|x| emitter.module.number(*x))
                    .collect();
                if n.len() >= 3
                    && !list
                        .iter()
                        .any(|x| emitter.module.text(*x).is_some_and(|s| s.contains("max_")))
                {
                    local = [n[0] as u32, n[1] as u32, n[2] as u32];
                }
            }
        }
        let u = emitter.spirv.u32();
        for index in 0..3 {
            let i = emitter.spirv.spec(50, u, &[local[index].max(1)]);
            emitter.spirv.deco(i, 1, &[index as u32]);
            emitter.size[index] = i;
        }
        let value = emitter.spirv.vec(u, 3);
        let s = emitter.size;
        emitter.size[3] = emitter.spirv.spec(51, value, &s[..3]);
        emitter.spirv.mode_ids(38, &s[..3]);
    } else if stage == Stage::Fragment {
        emitter.spirv.mode(7, &[]);
        if extra.iter().flatten().chain(&node).any(|x| {
            emitter
                .module
                .text(*x)
                .is_some_and(|s| s.contains("early_fragment_tests"))
        }) {
            emitter.spirv.mode(9, &[]);
        }
    }
    let mut inputs = vec![];
    for (i, arg) in args.iter().enumerate() {
        let value = first + i as u32;
        if !used[value as usize] {
            continue;
        }
        let t = types[i];
        match arg {
            Arg::In { location, deco } => {
                let number = emitter.count(value);
                let kind = kinds[i];
                let e = match kind {
                    Kind::Float => emitter.spirv.f32(),
                    Kind::Int => emitter.spirv.i32(),
                    Kind::Uint => emitter.spirv.u32(),
                };
                let it = emitter.spirv.vec(e, number);
                let var = emitter.spirv.var(class::INPUT, it, None);
                emitter.spirv.deco(var, 30, &[*location]);
                for d in deco {
                    if *d == 17 {
                        emitter.spirv.cap(35);
                    }
                    emitter.spirv.deco(var, *d, &[]);
                }
                inputs.push(Attribute {
                    location: *location,
                    kind: kind,
                    components: number,
                });
                let ty = emitter.type_id(t)?;
                let mut x = emitter.spirv.emit(op::LOAD, it, &[var]);
                if kind == Kind::Int {
                    x = emitter.spirv.emit(op::BITCAST, ty, &[x]);
                }
                if !emitter.is_float(t) {
                    x = if emitter.bits(t) == 1 {
                        let z = emitter.all(0, number);
                        emitter.spirv.emit(171, ty, &[x, z])
                    } else {
                        emitter.wrap(t, x)?
                    };
                }
                emitter.reps[value as usize] = Some(Rep::One(x, [0; 4]));
            }
            Arg::Builtin(b) => {
                let x = emitter.builtin(b, t)?;
                emitter.reps[value as usize] = Some(Rep::One(x, [0; 4]));
            }
            Arg::Buf(b) => {
                emitter.reps[value as usize] = Some(Rep::Ptr(Pointer {
                    root: Root::Buf(*b),
                    base: 0,
                    terms: vec![],
                    off: 0,
                }))
            }
            Arg::Tex(k) => {
                emitter.reps[value as usize] = Some(Rep::Ptr(Pointer {
                    root: Root::Tex(*k),
                    base: 0,
                    terms: vec![],
                    off: 0,
                }))
            }
            Arg::Smp(k) => {
                emitter.reps[value as usize] = Some(Rep::Ptr(Pointer {
                    root: Root::Smp(*k),
                    base: 0,
                    terms: vec![],
                    off: 0,
                }))
            }
            Arg::None => {}
        }
    }
    let mut outputs = vec![];
    let mut depth = false;
    for (i, w) in emitter.outs.clone().iter().enumerate() {
        let t = *fields.get(i).ok_or("more outputs than values")?;
        let (mut e, number) = if let Type::Array(n, e) = *emitter.module.type_at(t) {
            let e = emitter.type_id(e)?;
            let k = emitter.spirv.uint(n);
            (emitter.spirv.type_id(28, &[e, k]), 0)
        } else {
            (emitter.type_id(t)?, emitter.module.shape(t).1)
        };
        let mut signed = 0;
        if matches!(w, Out::Place(_) | Out::Color(..)) && okinds[i] == Kind::Int {
            let s = emitter.spirv.i32();
            e = emitter.spirv.vec(s, number);
            signed = e;
        }
        if let Out::Mask = w {
            let u = emitter.spirv.u32();
            let k = emitter.spirv.uint(1);
            e = emitter.spirv.type_id(28, &[u, k]);
            signed = e;
        }
        if let Out::Clip = w {
            if number > 0 {
                let f = emitter.spirv.f32();
                let k = emitter.spirv.uint(number);
                e = emitter.spirv.type_id(28, &[f, k]);
                signed = e;
            }
        }
        let value = emitter.spirv.var(class::OUTPUT, e, None);
        emitter.out_vars.push((value, signed));
        let mut b = |k: u32| emitter.spirv.deco(value, 11, &[k]);
        match w {
            Out::Place(k) => {
                emitter.spirv.deco(value, 30, &[*k]);
                outputs.push(Attribute {
                    location: *k,
                    kind: okinds[i],
                    components: number,
                });
            }
            Out::Color(k, x) => {
                emitter.spirv.deco(value, 30, &[*k]);
                if *x > 0 {
                    emitter.spirv.deco(value, 32, &[*x]);
                }
                outputs.push(Attribute {
                    location: *k,
                    kind: okinds[i],
                    components: number,
                });
            }
            Out::Position(inv) => {
                b(0);
                if *inv {
                    emitter.spirv.deco(value, 18, &[]);
                }
            }
            Out::PointSize => b(1),
            Out::Clip => {
                b(3);
                emitter.spirv.cap(32);
            }
            Out::Layer => {
                b(9);
                emitter.spirv.cap(69);
            }
            Out::Viewport => {
                b(10);
                emitter.spirv.cap(70);
            }
            Out::Depth(m) => {
                b(22);
                depth = true;
                emitter.spirv.mode(12, &[]);
                if *m > 0 {
                    emitter.spirv.mode(*m, &[]);
                }
            }
            Out::Mask => b(20),
        }
    }
    emitter.run(0)?;
    if emitter.spirv.vars.len() > 4000 {
        return Err("too many variables".into());
    }
    let function = Function {
        stage,
        buffers: emitter
            .bufs
            .iter()
            .filter(|b| b.used)
            .map(|buffer| Buffer {
                index: buffer.index,
                push_offset: buffer.slot,
                writes: buffer.writes,
                constant: buffer.constant,
                size: buffer.size,
                uniform: buffer.uniform,
            })
            .collect(),
        textures: emitter
            .texs
            .iter()
            .filter(|t| t.used)
            .map(|texture| Texture {
                index: texture.index,
                count: texture.count,
                binding: texture.binding,
                dim: texture.dim,
                kind: texture.kind,
                array: texture.array,
                multisample: texture.multisampled,
                depth: texture.depth,
                storage: texture.storage,
                writes: texture.writes,
            })
            .collect(),
        samplers: emitter
            .smps
            .iter()
            .filter(|s| s.used)
            .map(|sampler| Sampler {
                index: sampler.index,
                binding: sampler.binding,
                fixed: sampler.fixed,
            })
            .collect(),
        inputs,
        outputs,
        writes_depth: depth,
        local,
        push_size: if emitter.bufs.iter().any(|b| b.used) {
            end
        } else {
            0
        },
        spirv: emitter.spirv.finish(match stage {
            Stage::Vertex => 0,
            Stage::Fragment => 4,
            Stage::Compute => 5,
        }),
    };
    Ok(function)
}

fn handle(emitter: &mut Emitter, ty: u32, count: u32, set: u32, bind: u32) -> (u32, u32) {
    let vt = if count > 1 {
        let n = emitter.spirv.uint(count);
        emitter.spirv.type_id(28, &[ty, n])
    } else {
        ty
    };
    let var = emitter.spirv.var(class::CONST, vt, None);
    emitter.spirv.deco(var, 34, &[set]);
    emitter.spirv.deco(var, 33, &[bind]);
    let val = if count > 1 {
        0
    } else {
        emitter.spirv.emit(op::LOAD, ty, &[var])
    };
    (var, val)
}

impl Emitter<'_> {
    fn builtin(&mut self, name: &str, t: u32) -> Fallible<u32> {
        let (k, f, number) = match name {
            "vertex_id" => (42, 1, 1),
            "instance_id" => (43, 1, 1),
            "base_vertex" => {
                self.spirv.cap(4427);
                (4424, 1, 1)
            }
            "base_instance" => {
                self.spirv.cap(4427);
                (4425, 1, 1)
            }
            "position" => (15, 0, 4),
            "point_coord" => (16, 0, 2),
            "front_facing" => (17, 2, 1),
            "sample_id" => {
                self.spirv.cap(35);
                (18, 1, 1)
            }
            "sample_mask_in" | "sample_mask" => (20, 3, 1),
            "primitive_id" => {
                self.spirv.cap(2);
                (7, 1, 1)
            }
            "render_target_array_index" => {
                self.spirv.cap(2);
                (9, 1, 1)
            }
            "viewport_array_index" => {
                self.spirv.cap(57);
                (10, 1, 1)
            }
            "thread_position_in_grid" => (28, 1, 3),
            "thread_position_in_threadgroup" => (27, 1, 3),
            "thread_index_in_threadgroup" => (29, 1, 1),
            "threadgroup_position_in_grid" => (26, 1, 3),
            "threadgroups_per_grid" => (24, 1, 3),
            "threads_per_threadgroup" | "dispatch_threads_per_threadgroup" => (0, 4, 3),
            "threads_per_grid" => (24, 5, 3),
            "simdgroup_index_in_threadgroup" => {
                self.spirv.cap(61);
                (40, 1, 1)
            }
            "simdgroups_per_threadgroup" => {
                self.spirv.cap(61);
                (38, 1, 1)
            }
            "thread_index_in_simdgroup" => {
                self.spirv.cap(61);
                (41, 1, 1)
            }
            "threads_per_simdgroup" => {
                self.spirv.cap(61);
                (36, 1, 1)
            }
            _ => return Err(format!("the shader input {name}")),
        };
        let u = self.spirv.u32();
        let e = match f {
            0 => self.spirv.f32(),
            2 => self.spirv.bool(),
            _ => u,
        };
        let ty = self.spirv.vec(e, number);
        let mut x = if f == 4 {
            self.size[3]
        } else {
            let vt = if f == 3 {
                let one = self.spirv.uint(1);
                self.spirv.type_id(28, &[u, one])
            } else {
                ty
            };
            let value = self.spirv.var(class::INPUT, vt, None);
            self.spirv.deco(value, 11, &[k]);
            if self.stage == Stage::Fragment && matches!(f, 1 | 3) {
                self.spirv.deco(value, 14, &[]);
            }
            if f == 3 {
                let p = self.spirv.ptr(class::INPUT, u);
                let z = self.spirv.uint(0);
                let a = self.spirv.emit(op::CHAIN, p, &[value, z]);
                self.spirv.emit(op::LOAD, u, &[a])
            } else {
                self.spirv.emit(op::LOAD, ty, &[value])
            }
        };
        if f == 5 {
            let s = self.size[3];
            x = self.spirv.emit(132, ty, &[x, s]);
        }
        let want = self.module.shape(t).1;
        let type_id = self.type_id(t)?;
        if want < number {
            x = if want == 1 {
                self.spirv.emit(op::PICK, e, &[x, 0])
            } else {
                let w: Vec<u32> = [x, x].into_iter().chain(0..want).collect();
                let vt = self.spirv.vec(e, want);
                self.spirv.emit(op::SHUFFLE, vt, &w)
            };
        }
        if f == 2 && self.bits(t) > 1 {
            let (o, z) = (self.all(1, 1), self.all(0, 1));
            return Ok(self.spirv.emit(op::SELECT, type_id, &[x, o, z]));
        }
        if f == 0 || f == 2 {
            Ok(x)
        } else {
            self.wrap(t, x)
        }
    }

    pub fn finish_outputs(&mut self, r: Option<u32>) -> Fallible<()> {
        let Some(r) = r else { return Ok(()) };
        if self.outs.is_empty() {
            return Ok(());
        }
        let reps = match self.rep(r)? {
            Rep::Many(l) => l,
            x => vec![x],
        };
        let value_type = self.value_type(r);
        let fields = if let Type::Struct { fields, .. } = self.module.type_at(value_type).clone() {
            fields
        } else {
            vec![value_type]
        };
        for (i, w) in self.outs.clone().iter().enumerate() {
            let (value, signed) = self.out_vars[i];
            let field = fields[i];
            let mut x = match &reps[i] {
                Rep::One(0, p) => {
                    let ty = self.type_id(field)?;
                    let n = self.module.shape(field).1 as usize;
                    self.spirv.emit(op::CONSTRUCT, ty, &p[..n])
                }
                Rep::One(i, _) => *i,
                Rep::Many(list) => {
                    let ids: Vec<u32> = list
                        .iter()
                        .map(|x| if let Rep::One(i, _) = x { *i } else { 0 })
                        .collect();
                    let Type::Array(n, e) = *self.module.type_at(field) else {
                        return Err("an output of an unknown kind".into());
                    };
                    let type_id = self.type_id(e)?;
                    let n = self.spirv.uint(n);
                    let a = self.spirv.type_id(28, &[type_id, n]);
                    self.spirv.emit(op::CONSTRUCT, a, &ids)
                }
                _ => return Err("a pointer as an output".into()),
            };
            if signed != 0 {
                x = match w {
                    Out::Mask => self.spirv.emit(op::CONSTRUCT, signed, &[x]),
                    Out::Clip => {
                        let f = self.spirv.f32();
                        let count = self.module.shape(field).1;
                        let list: Vec<u32> = if count == 1 {
                            vec![x]
                        } else {
                            (0..count)
                                .map(|k| self.spirv.emit(op::PICK, f, &[x, k]))
                                .collect()
                        };
                        self.spirv.emit(op::CONSTRUCT, signed, &list)
                    }
                    _ => {
                        if self.bits(field) < 32 {
                            let ty = self.type_id(field)?;
                            let (z, b) = (self.spirv.uint(0), self.spirv.uint(self.bits(field)));
                            x = self.spirv.emit(202, ty, &[x, z, b]);
                        }
                        self.spirv.emit(op::BITCAST, signed, &[x])
                    }
                };
            }
            self.spirv.act(op::STORE, &[value, x]);
        }
        Ok(())
    }
}
