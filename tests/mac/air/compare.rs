use std::collections::HashMap;

use crate::air::{self, Kind, Stage};
use crate::interp::*;

#[repr(C)]
#[derive(Clone, Copy)]
struct Tex {
    dim: i32,
    array: i32,
    kind: i32,
    ms: i32,
    storage: i32,
    binding: i32,
    w: i32,
    h: i32,
    d: i32,
    layers: i32,
    data: u32,
    size: u32,
}

#[repr(C)]
struct Ubo {
    binding: i32,
    at: u32,
    size: u32,
}

#[repr(C)]
struct Attr {
    location: i32,
    kind: i32,
    n: i32,
    at: u32,
}

#[repr(C)]
struct Job {
    stage: i32,
    code: *const u32,
    words: u32,
    other: *const u32,
    other_words: u32,
    ntex: i32,
    tex: *const Tex,
    nsmp: i32,
    smp: *const i32,
    nubo: i32,
    ubo: *const Ubo,
    nout: i32,
    out: *const i32,
    depth: i32,
    push: [u32; 64],
    w: u32,
    h: u32,
    local: [u32; 3],
    groups: [u32; 3],
    result: u32,
    nattr: i32,
    attr: *const Attr,
    repeat: u32,
    ns: f64,
}

extern "C" {
    fn gpu_open(m: *mut *mut u8, a: *mut u64) -> i32;
    fn gpu_run(j: *mut Job) -> i32;
}

pub struct Gpu {
    pub time: Option<f64>,
    mem: &'static mut [u8],
    base: u64,
    vs: HashMap<String, Vec<u32>>,
    dir: String,
}

const WILD: &str = "reads outside of its memory with made-up input";
const DATA: usize = 2 << 20;
const TEX: usize = 3 << 20;
const OUT: usize = 4 << 20;

pub enum Res {
    Same(usize, usize),
    Differs(usize, usize, usize, String),
    Skip(String),
}

fn close(a: u32, b: u32, float: bool) -> bool {
    if a == b {
        return true;
    }
    if !float {
        return false;
    }
    let (x, y) = (f32::from_bits(a), f32::from_bits(b));
    if !x.is_finite() || !y.is_finite() {
        return (x.is_nan() || x.abs() > 1e18) && (y.is_nan() || y.abs() > 1e18)
            || x.is_nan() && y == 0.0
            || y.is_nan();
    }
    (x - y).abs() <= 2e-3 + 4e-3 * x.abs().max(y.abs())
}

fn kd(k: Kind) -> i32 {
    match k {
        Kind::Float => 0,
        Kind::Int => 1,
        Kind::Uint => 2,
    }
}

impl Gpu {
    pub fn new(dir: &str) -> Gpu {
        let (mut m, mut a) = (std::ptr::null_mut(), 0);
        let r = unsafe { gpu_open(&mut m, &mut a) };
        assert_eq!(r, 0, "no graphics card");
        Gpu {
            time: None,
            mem: unsafe { std::slice::from_raw_parts_mut(m, 8 << 20) },
            base: a,
            vs: HashMap::new(),
            dir: dir.into(),
        }
    }

    fn put(&mut self, at: usize, v: &[u32]) {
        for (i, x) in v.iter().enumerate() {
            self.mem[at + i * 4..at + i * 4 + 4].copy_from_slice(&x.to_le_bytes());
        }
    }

    fn get(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.mem[at..at + 4].try_into().unwrap())
    }

    fn glsl(&mut self, s: String) -> Vec<u32> {
        if let Some(v) = self.vs.get(&s) {
            return v.clone();
        }
        let p = format!("{}/t{}.vert", self.dir, std::process::id());
        std::fs::write(&p, &s).unwrap();
        let o = std::process::Command::new("glslangValidator")
            .args([
                "-V",
                "--target-env",
                "vulkan1.3",
                &p,
                "-o",
                &format!("{p}.spv"),
            ])
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
        let v: Vec<u32> = std::fs::read(format!("{p}.spv"))
            .unwrap()
            .chunks(4)
            .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
            .collect();
        self.vs.insert(s, v.clone());
        v
    }

    pub fn compare(
        &mut self,
        lib: &air::Library,
        name: &str,
        stage: Stage,
        uniform: bool,
        seed: u64,
    ) -> Result<Res, String> {
        let mut r = Ok(Res::Skip(WILD.into()));
        for size in [
            None,
            Some([8, 8, 1]),
            Some([4, 4, 1]),
            Some([64, 1, 1]),
            Some([32, 1, 1]),
            Some([1, 1, 1]),
        ] {
            if size.is_some() && stage != Stage::Compute {
                break;
            }
            r = self.sized(lib, name, stage, uniform, seed, size);
            if !matches!(&r, Ok(Res::Skip(w)) if w == WILD) {
                break;
            }
        }
        r
    }

    fn sized(
        &mut self,
        lib: &air::Library,
        name: &str,
        stage: Stage,
        uniform: bool,
        seed: u64,
        size: Option<[u32; 3]>,
    ) -> Result<Res, String> {
        let mut p = Prog::new(lib.read(name)?.0, name)?;
        if stage == Stage::Compute {
            for x in &mut p.src {
                if let Src::Tex(t) = x {
                    if t.dim == 1 {
                        t.size = [64, 64, 1];
                    }
                }
            }
        }
        let base = if stage == Stage::Fragment { 96 } else { 0 };
        let fun = lib.translate(
            name,
            &air::Options {
                uniform,
                push_base: base,
                ..Default::default()
            },
        )?;
        let barrier = p.b.vals.iter().any(|v| matches!(&v.v, air::ir::V::Func(f) if p.m.funs[*f as usize].name.contains("barrier")));
        let local = size.unwrap_or(if barrier { [16, 16, 1] } else { [4, 4, 4u32] });
        let n = if stage == Stage::Compute {
            local.iter().product::<u32>() as usize
        } else {
            64
        };

        let mut w = World::new(p.src.len(), seed);
        for b in fun.buffers.iter().filter(|b| b.uniform) {
            if let Some(k) = p
                .src
                .iter()
                .position(|x| matches!(x, Src::Buf(i, _) if *i == b.index))
            {
                w.limit[k] = b.size as usize;
            }
        }
        let mut s = seed ^ 77;
        let mut ins: Vec<Vec<[u32; 4]>> = vec![];
        for x in &p.src {
            ins.push(
                (0..n)
                    .map(|_| {
                        std::array::from_fn(|_| {
                            if let Src::In(_, k, _) = x {
                                let r = rnd(&mut s);
                                match k {
                                    Kind::Float => ((r % 3000) as f32 / 1000.0 - 1.0).to_bits(),
                                    _ => {
                                        if seed % 2 == 0 {
                                            r % 16
                                        } else {
                                            r % 256
                                        }
                                    }
                                }
                            } else {
                                0
                            }
                        })
                    })
                    .collect(),
            );
        }
        let variants = std::env::var("AIR_VARIANTS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(8);
        let mut all: Vec<Vec<Lane>> = (0..variants + 1)
            .map(|_| {
                (0..n)
                    .map(|i| {
                        let q = [
                            i as u32 % local[0],
                            i as u32 / local[0] % local[1],
                            i as u32 / local[0] / local[1],
                        ];
                        p.lane(
                            i,
                            p.src
                                .iter()
                                .enumerate()
                                .map(|(k, x)| match x {
                                    Src::Buf(..) => X::P(Sp::Buf(k), 0),
                                    Src::Tex(_) => X::P(Sp::Tex(k), 0),
                                    Src::Smp => X::P(Sp::Smp, 0),
                                    Src::In(..) => X::V(ins[k][i].map(|x| x as u64)),
                                    Src::Sys(s) => X::V(match s.as_str() {
                                        "position" => [
                                            ((i % 8) as f32 + 0.5).to_bits() as u64,
                                            ((i / 8) as f32 + 0.5).to_bits() as u64,
                                            0.25f32.to_bits() as u64,
                                            1f32.to_bits() as u64,
                                        ],
                                        "front_facing" => [1, 0, 0, 0],
                                        "vertex_id" => [i as u64, 0, 0, 0],
                                        "thread_index_in_threadgroup" => [i as u64, 0, 0, 0],
                                        "thread_position_in_grid"
                                        | "thread_position_in_threadgroup" => {
                                            [q[0] as u64, q[1] as u64, q[2] as u64, 0]
                                        }
                                        _ => [0; 4],
                                    }),
                                })
                                .collect(),
                        )
                    })
                    .collect()
            })
            .collect();
        let mut lanes = all.remove(0);

        let mut run = |w: &mut World| -> Result<(), String> {
            let mut wait: Vec<bool> = vec![true; n];
            while wait.iter().any(|x| *x) {
                for i in 0..n {
                    if wait[i] {
                        wait[i] = p.run(&mut lanes[i], w)?;
                    }
                }
            }
            Ok(())
        };
        let mut before = World::new(0, 0);
        let _ = &mut before;
        let r = run(&mut w);
        r?;
        if w.wild {
            return Ok(Res::Skip(WILD.into()));
        }
        if stage != Stage::Compute && w.writer.is_empty() {
            for (k, l) in all.iter_mut().enumerate() {
                for (i, l) in l.iter_mut().enumerate() {
                    l.noise = (k * 977 + i + 1) as u64;
                    l.dir = 8 | k as u32 % 8;
                    p.run(l, &mut w)?;
                }
            }
        } else {
            all.clear();
        }
        let member = |r: &Option<X>, k: usize, q: usize| match r {
            Some(X::A(l)) => {
                if let Some(X::V(v)) = l.get(k) {
                    v[q] as u32
                } else {
                    0
                }
            }
            Some(X::V(v)) => v[q] as u32,
            _ => 0,
        };

        let mut texs = vec![];
        let mut at = TEX;
        self.mem[..DATA].fill(0);
        let mut push = [0u32; 64];
        for b in &fun.buffers {
            let k = p
                .src
                .iter()
                .position(|x| matches!(x, Src::Buf(i, _) if *i == b.index))
                .ok_or("buffer")?;
            self.mem[k * SIZE..(k + 1) * SIZE].copy_from_slice(&w.mem[k]);
            let a = self.base + (k * SIZE) as u64;
            push[b.push_offset as usize / 4] = a as u32;
            push[b.push_offset as usize / 4 + 1] = (a >> 32) as u32;
            for ((bk, i), _) in &w.writer {
                if *bk == k {
                    let o = k * SIZE + i * 4;
                    self.mem[o..o + 4].fill(0);
                }
            }
        }
        if p.src.len() > 32
            && fun.buffers.iter().any(|b| {
                p.src
                    .iter()
                    .position(|x| matches!(x, Src::Buf(i, _) if *i == b.index))
                    .unwrap()
                    >= 32
            })
        {
            return Ok(Res::Skip("too many arguments for the test".into()));
        }
        let mut tex_at = HashMap::new();
        for t in &fun.textures {
            let k = p
                .src
                .iter()
                .position(|x| matches!(x, Src::Tex(i) if i.index == t.index))
                .ok_or("texture")?;
            let Src::Tex(i) = p.src[k] else {
                unreachable!()
            };
            let c = i.size[0] * i.size[1] * i.size[2] * i.layers;
            for q in 0..c {
                let v = if t.storage {
                    [7; 4]
                } else {
                    texel(k, i.kind, q)
                };
                self.put(at + q as usize * 16, &v);
            }
            tex_at.insert(k, at);
            texs.push(Tex {
                dim: i.dim as i32,
                array: i.array as i32,
                kind: kd(i.kind),
                ms: i.ms as i32,
                storage: t.storage as i32,
                binding: t.binding as i32,
                w: i.size[0],
                h: i.size[1],
                d: i.size[2],
                layers: i.layers,
                data: at as u32,
                size: 0,
            });
            at += c as usize * 16;
        }
        let mut attrs = vec![];
        let mut da = DATA;
        for a in &fun.inputs {
            let k = p
                .src
                .iter()
                .position(|x| matches!(x, Src::In(l, ..) if *l == a.location))
                .ok_or("input")?;
            for i in 0..n {
                let v = ins[k][i];
                self.put(da + i * 16, &v);
            }
            attrs.push(Attr {
                location: a.location as i32,
                kind: kd(a.kind),
                n: a.components as i32,
                at: da as u32,
            });
            da += n * 16;
        }
        let smps: Vec<i32> = fun.samplers.iter().map(|s| s.binding as i32).collect();
        let ubos: Vec<Ubo> = fun
            .buffers
            .iter()
            .filter(|b| b.uniform)
            .map(|b| {
                let k = p
                    .src
                    .iter()
                    .position(|x| matches!(x, Src::Buf(i, _) if *i == b.index))
                    .unwrap();
                Ubo {
                    binding: 64 + b.index as i32,
                    at: (k * SIZE) as u32,
                    size: b.size.next_multiple_of(16),
                }
            })
            .collect();
        let mut outs = vec![];
        let mut code = fun.spirv.clone();
        let mut vs = vec![];
        let mut glsl = String::new();
        let mut fields = 0;
        if stage == Stage::Fragment {
            for o in &fun.outputs {
                while outs.len() <= o.location as usize {
                    outs.push(-1);
                }
                outs[o.location as usize] = kd(o.kind);
            }
            let mut g = String::from("#version 460\n");
            let mut m = String::new();
            for a in &fun.inputs {
                let t = |n: u32| match a.kind {
                    Kind::Float => ["", "float", "vec2", "vec3", "vec4"][n as usize],
                    Kind::Int => ["", "int", "ivec2", "ivec3", "ivec4"][n as usize],
                    Kind::Uint => ["", "uint", "uvec2", "uvec3", "uvec4"][n as usize],
                };
                let l = a.location;
                g += &format!(
                    "layout(location={l}) in {} a{l}; layout(location={l}) {}out {} v{l};\n",
                    t(4),
                    if a.kind == Kind::Float { "" } else { "flat " },
                    t(a.components)
                );
                m += &format!("v{l}={}(a{l});", t(a.components));
            }
            g += &format!(
                "void main() \
                 {{ {m} gl_PointSize=1.0; gl_Position=vec4((vec2(gl_VertexIndex%8,gl_VertexIndex/8)+0.5)/4.0-1.0,0.25,1.0); \
                 }}"
            );
            vs = self.glsl(g.clone());
            glsl = g;
        } else if stage == Stage::Vertex {
            fields = capture(&mut code);
        }
        self.mem[OUT..OUT + (1 << 20)].fill(0);
        let mut j = Job {
            stage: stage as i32,
            code: code.as_ptr(),
            words: code.len() as u32,
            other: vs.as_ptr(),
            other_words: vs.len() as u32,
            ntex: texs.len() as i32,
            tex: texs.as_ptr(),
            nsmp: smps.len() as i32,
            smp: smps.as_ptr(),
            nubo: ubos.len() as i32,
            ubo: ubos.as_ptr(),
            nout: outs.len() as i32,
            out: outs.as_ptr(),
            depth: fun.writes_depth as i32,
            push,
            w: 8,
            h: 8,
            local,
            groups: [1; 3],
            result: OUT as u32,
            nattr: attrs.len() as i32,
            attr: attrs.as_ptr(),
            repeat: 0,
            ns: 0.0,
        };
        let r = unsafe { gpu_run(&mut j) };
        if r != 0 {
            return Err(format!("the card says {r}"));
        }
        if self.time.is_some() && stage == Stage::Fragment {
            let v = self.glsl(format!(
                "{}}}",
                glsl.trim_end_matches('}').replace(
                    "gl_PointSize=1.0; \
                     gl_Position=vec4((vec2(gl_VertexIndex%8,gl_VertexIndex/8)+0.5)/4.0-1.0,0.25,1.0);",
                    "gl_Position=vec4(gl_VertexIndex==1?3.0:-1.0,gl_VertexIndex==2?3.0:-1.0,0.25,1.0);"
                )
            ));
            j.other = v.as_ptr();
            j.other_words = v.len() as u32;
            j.w = 512;
            j.h = 512;
            j.repeat = 32;
            let mut best = f64::MAX;
            for _ in 0..7 {
                if unsafe { gpu_run(&mut j) } != 0 {
                    return Err("the card gave up".into());
                }
                best = best.min(j.ns);
            }
            self.time = Some(best);
            return Ok(Res::Same(0, 0));
        }
        let (mut good, mut bad, mut unsure) = (0, 0, 0);
        let mut first = String::new();
        let mut see = |a: u32, b: u32, fl: bool, what: String| {
            if close(a, b, fl) {
                good += 1
            } else {
                bad += 1;
                if first.is_empty() {
                    first = if fl {
                        format!(
                            "{what}: card {} cpu {}",
                            f32::from_bits(a),
                            f32::from_bits(b)
                        )
                    } else {
                        format!("{what}: card {a} cpu {b}")
                    };
                }
            }
        };
        if stage == Stage::Compute {
            for ((k, i), (_, v, race)) in &w.writer {
                if !race {
                    let a = self.get(k * SIZE + i * 4);
                    see(a, *v, true, format!("buffer {k} word {i}"));
                }
            }
            for ((k, i), v) in &w.texels {
                if !w.mixed.contains_key(&(*k, *i)) {
                    let Src::Tex(t) = p.src[*k] else { continue };
                    for c in 0..4 {
                        let a = self.get(tex_at[k] + *i as usize * 16 + c * 4);
                        see(
                            a,
                            v[c],
                            t.kind == Kind::Float,
                            format!("texture {k} texel {i}.{c}"),
                        );
                    }
                }
            }
        } else {
            for i in 0..n {
                let odd =
                    lanes[i].odd || all.iter().any(|a| a[i].odd || a[i].dead != lanes[i].dead);
                let l = match lanes[i].ret.clone() {
                    Some(X::A(l)) => l,
                    Some(X::None) | None => vec![],
                    Some(x) => vec![x],
                };
                for (k, x) in l.iter().enumerate() {
                    let X::V(x) = x else {
                        return Ok(Res::Skip("an output of an unusual kind".into()));
                    };
                    let o: Vec<&str> = p.outs[k].split(' ').collect();
                    let c = o[2]
                        .chars()
                        .last()
                        .and_then(|c| c.to_digit(10))
                        .unwrap_or(1) as usize;
                    let fl = o[2].starts_with("float");
                    for q in 0..c {
                        let shaky = odd
                            || fl
                                && all
                                    .iter()
                                    .any(|a| !close(member(&a[i].ret, k, q), x[q] as u32, true))
                            || !fl && all.iter().any(|a| member(&a[i].ret, k, q) != x[q] as u32);
                        let a = if stage == Stage::Vertex {
                            self.get(OUT + i * fields * 16 + k * 16 + q * 4)
                        } else if o[0] == "air.depth" {
                            self.get(OUT + outs.len() * 65536 + i * 4)
                        } else {
                            let loc: usize = o[1].parse().unwrap();
                            self.get(OUT + loc * 65536 + i * 16 + q * 4)
                        };
                        let want = if lanes[i].dead {
                            if o[0] == "air.depth" {
                                0.123f32.to_bits()
                            } else {
                                0x4640_e400
                            }
                        } else if o[0] == "air.depth" {
                            f32::from_bits(x[q] as u32).clamp(0.0, 1.0).to_bits()
                        } else {
                            x[q] as u32
                        };
                        if shaky && !close(a, want, fl && !lanes[i].dead) {
                            unsure += 1;
                            continue;
                        }
                        if lanes[i].dead {
                            see(
                                a,
                                if o[0] == "air.depth" {
                                    0.123f32.to_bits()
                                } else {
                                    0x4640_e400
                                },
                                false,
                                format!("output {k} of discarded {i}"),
                            );
                        } else if o[0] == "air.depth" {
                            let v = f32::from_bits(x[q] as u32).clamp(0.0, 1.0);
                            see(a, v.to_bits(), fl, format!("depth {i}"));
                        } else {
                            see(a, x[q] as u32, fl, format!("output {k}.{q} of {i}"));
                        }
                    }
                }
            }
        }
        Ok(if good + bad == 0 && unsure > 0 {
            Res::Skip("only results that hang on rounding or are undefined".into())
        } else if good + bad == 0 {
            Res::Skip("nothing comes out that could be compared".into())
        } else if bad == 0 {
            Res::Same(good, unsure)
        } else {
            Res::Differs(good, bad, unsure, first)
        })
    }
}

fn capture(code: &mut Vec<u32>) -> usize {
    let mut vars = vec![];
    let mut deco = 0;
    let mut main = 0;
    let mut p = 5;
    while p < code.len() {
        let (o, l) = (code[p] & 0xffff, (code[p] >> 16) as usize);
        if o == 15 {
            main = code[p + 2];
        }
        if o == 71 && deco == 0 {
            deco = p;
        }
        if o == 59 && code[p + 3] == 3 {
            vars.push(code[p + 2]);
        }
        p += l;
    }
    let mut add = vec![3 << 16 | 16, main, 11];
    for (i, v) in vars.iter().enumerate() {
        for (d, x) in [(35, i as u32 * 16), (36, 0), (37, vars.len() as u32 * 16)] {
            add.extend([4 << 16 | 71, *v, d, x]);
        }
    }
    code.splice(deco..deco, add);
    code.splice(5..5, [2 << 16 | 17, 53]);
    vars.len()
}
