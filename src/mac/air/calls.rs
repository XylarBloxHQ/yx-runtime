use super::emit::*;
use super::ir::*;
use super::spv::op;
use super::{Dim, Kind, Stage};

pub fn acts(name: &str) -> bool {
    !name.starts_with("air.") && !name.starts_with("llvm.")
        || [
            "write_", "atomic", "discard", "barrier", "fence", "llvm.mem", "frexp", "modf",
            "sincos",
        ]
        .iter()
        .any(|x| name.contains(x))
}

fn one(i: u32) -> Rep {
    Rep::One(i, [0; 4])
}

fn none() -> Rep {
    Rep::Many(vec![])
}

impl Emitter<'_> {
    pub fn study_call(
        &mut self,
        name: &str,
        a: &[u32],
        value: u32,
        mem: &mut Vec<(u32, u32, bool, bool)>,
    ) -> Fallible<()> {
        let module = self.module.find(Type::Int(32));
        if name.starts_with("llvm.memcpy") || name.starts_with("llvm.memmove") {
            let t = self.copied(a)?;
            mem.push((a[0], t, true, false));
            mem.push((a[1], t, false, false));
        } else if name.starts_with("llvm.memset") {
            let number = self
                .body
                .int(a[2])
                .ok_or("clearing memory of unknown size")?;
            if self.body.int(a[1]) != Some(0) {
                return Err("filling memory with something else than zero".into());
            }
            let trace = self.trace(a[0])?;
            if let Root::Var(x) = trace.root {
                if trace.off != 0 || trace.step != 0 || number < self.vars[x as usize].size {
                    return Err("clearing a part of the shader's own memory".into());
                }
            } else {
                let t = self.module.find(Type::Array(number as u32 / 4, module));
                mem.push((a[0], t, true, false));
            }
        } else if name.contains("atomic") {
            mem.push((a[0], module, !name.contains(".load"), true));
            if name.contains("cmpxchg") {
                mem.push((a[1], module, true, false));
            }
        } else if name.contains("frexp") || name.contains("modf") || name.contains("sincos") {
            if let Some(p) = a.get(1) {
                let t = if let Type::Ptr { to, .. } = self.module.type_at(self.value_type(*p)) {
                    *to
                } else {
                    NONE
                };
                let t = if t != NONE {
                    t
                } else if name.contains("frexp") {
                    let n = self.count(value);
                    if n > 1 {
                        self.module.find(Type::Vec(n, module))
                    } else {
                        module
                    }
                } else {
                    self.value_type(value)
                };
                mem.push((*p, t, true, false));
            }
        }
        Ok(())
    }

    fn copied(&mut self, a: &[u32]) -> Fallible<u32> {
        let number = self
            .body
            .int(a[2])
            .ok_or("copying memory of unknown size")? as u32;
        if number % 4 != 0 {
            return Err(format!("copying {number} bytes"));
        }
        let module = self.module.find(Type::Int(32));
        let vars = matches!(self.trace(a[0])?.root, Root::Var(_))
            || matches!(self.trace(a[1])?.root, Root::Var(_));
        Ok(if number % 16 == 0 && !vars {
            let v = self.module.find(Type::Vec(4, module));
            self.module.find(Type::Array(number / 16, v))
        } else {
            self.module.find(Type::Array(number / 4, module))
        })
    }

    pub fn call(&mut self, name: &str, a: &[u32], value: u32) -> Fallible<Rep> {
        let bad = || format!("the function {name}");
        let value_type = self.value_type(value);
        let number = self.module.shape(value_type).1;
        let short = name
            .strip_prefix("air.")
            .or_else(|| name.strip_prefix("llvm."))
            .ok_or_else(bad)?;
        let w: Vec<&str> = short.split('.').collect();
        let fast = w[0].starts_with("fast_");
        let f = w[0].strip_prefix("fast_").unwrap_or(w[0]);
        if name.starts_with("llvm.") {
            if matches!(
                f,
                "lifetime" | "dbg" | "assume" | "invariant" | "experimental"
            ) {
                return Ok(none());
            }
            if f == "memcpy" || f == "memmove" {
                let t = self.copied(a)?;
                let al = if a.len() == 5 {
                    self.body.int(a[3]).unwrap_or(4).max(1) as u32
                } else {
                    4
                };
                let (pointer, s) = (self.ptr(a[0])?, self.ptr(a[1])?);
                let r = self.load(&s, t, al)?;
                self.store(&pointer, t, &r, al)?;
                return Ok(none());
            }
            if f == "memset" {
                let pointer = self.ptr(a[0])?;
                if let Root::Var(x) = pointer.root {
                    let parts: Vec<(u32, u32)> = self.vars[x as usize]
                        .parts
                        .iter()
                        .map(|p| (p.var, p.aty))
                        .collect();
                    for (v, t) in parts {
                        let z = self.spirv.con(46, t, &[]);
                        self.spirv.act(op::STORE, &[v, z]);
                    }
                } else {
                    let count = self.body.int(a[2]).unwrap_or(0) as i64;
                    let module = self.module.find(Type::Int(32));
                    let z = self.spirv.uint(0);
                    for i in 0..count / 4 {
                        self.write(
                            &Pointer {
                                off: pointer.off + i * 4,
                                ..pointer.clone()
                            },
                            module,
                            1,
                            z,
                            4,
                        )?;
                    }
                }
                return Ok(none());
            }
        }

        for key in [
            "sample_compare_",
            "sample_",
            "gather_compare_",
            "gather_",
            "read_",
            "write_",
            "get_width_",
            "get_height_",
            "get_depth_",
            "get_array_size_",
            "get_num_mip_levels_",
            "get_num_samples_",
            "calculate_clamped_lod_",
            "calculate_unclamped_lod_",
        ] {
            if let Some(rest) = f.strip_prefix(key) {
                if rest.starts_with("texture_") || rest.starts_with("depth_") {
                    return self.texture(key, rest.ends_with("_grad"), a, value_type);
                }
            }
        }
        if f == "atomic" {
            return self.atomics(&w, a, value_type);
        }
        if short.contains("barrier") {
            let k = self.body.int(a[0]).unwrap_or(7) as u32;
            let sem = (k & 1) << 6 | (k & 2) << 7 | (k & 4) << 9;
            let (e, m, s) = (
                self.spirv.uint(if w[0] == "simdgroup" { 3 } else { 2 }),
                self.spirv.uint(if k & 5 != 0 { 1 } else { 2 }),
                self.spirv.uint(if sem != 0 { sem | 8 } else { 0 }),
            );
            self.spirv.act(224, &[e, m, s]);
            return Ok(none());
        }
        if f == "discard_fragment" {
            self.spirv.cap(5379);
            self.spirv.act(5380, &[]);
            return Ok(none());
        }
        if f == "convert" {
            let signed = w.get(3) == Some(&"s");
            let ty = self.type_id(value_type)?;
            return Ok(match (w[1], w.get(3).copied().unwrap_or("f")) {
                ("f", "f") => self.rep(a[0])?,
                ("f", _) => one(self.to_float(a[0], signed, ty, number)?),
                (d, "f") => {
                    let i = self.value_id(a[0])?;
                    one(self.to_int(i, d == "s", value_type, number)?)
                }
                _ => {
                    let (x, y) = (self.bits(self.value_type(a[0])), self.bits(value_type));
                    if x == y {
                        self.rep(a[0])?
                    } else {
                        self.cast(
                            if y < x {
                                Cast::Trunc
                            } else if signed {
                                Cast::SExt
                            } else {
                                Cast::ZExt
                            },
                            a[0],
                            value_type,
                        )?
                    }
                }
            });
        }
        if f == "pack" || f == "unpack" {
            let k = match *w.get(1).ok_or_else(bad)? {
                "snorm4x8" => 0,
                "unorm4x8" => 1,
                "snorm2x16" => 2,
                "unorm2x16" => 3,
                _ => return Err(bad()),
            };
            let ty = self.type_id(value_type)?;
            let i = self.value_id(a[0])?;
            return Ok(one(self.spirv.glsl(
                if f == "pack" {
                    54 + k
                } else {
                    [63, 64, 60, 61][k as usize]
                },
                ty,
                &[i],
            )));
        }
        let ty = self.type_id(value_type)?;
        let float = a
            .first()
            .is_some_and(|x| self.is_float(self.value_type(*x)));
        if float {
            let mut x = vec![];
            for y in a {
                if !matches!(self.module.type_at(self.value_type(*y)), Type::Ptr { .. }) {
                    x.push(self.value_id(*y)?);
                }
            }
            let fl = self.spirv.f32();
            let k = match f {
                "floor" => 8,
                "ceil" => 9,
                "trunc" => 3,
                "fabs" => 4,
                "sign" => 6,
                "fract" => 10,
                "sin" => 13,
                "cos" => 14,
                "tan" => 15,
                "asin" => 16,
                "acos" => 17,
                "atan" => 18,
                "sinh" => 19,
                "cosh" => 20,
                "tanh" => 21,
                "asinh" => 22,
                "acosh" => 23,
                "atanh" => 24,
                "atan2" => 25,
                "pow" | "powr" => 26,
                "exp" => 27,
                "log" => 28,
                "exp2" => 29,
                "log2" => 30,
                "sqrt" => 31,
                "rsqrt" => 32,
                "rint" | "nearbyint" | "roundeven" => 2,
                "fma" | "fmuladd" => 50,
                "mix" => 46,
                "step" => 48,
                "smoothstep" => 49,
                "ldexp" => 53,
                "length" => 66,
                "distance" => 67,
                "cross" => 68,
                "normalize" => 69,
                "faceforward" => 70,
                "reflect" => 71,
                "refract" => 72,
                "fmin" | "min" => {
                    if fast {
                        37
                    } else {
                        79
                    }
                }
                "fmax" | "max" => {
                    if fast {
                        40
                    } else {
                        80
                    }
                }
                "minnum" => 79,
                "maxnum" => 80,
                "clamp" => {
                    if fast {
                        43
                    } else {
                        81
                    }
                }
                _ => 0,
            };
            if k != 0 {
                return Ok(one(self.spirv.glsl(k, ty, &x)));
            }
            return Ok(one(match f {
                "saturate" => {
                    let (z, o) = (self.floats(0.0, number), self.floats(1.0, number));
                    self.spirv.glsl(43, ty, &[x[0], z, o])
                }
                "dot" => {
                    if self.count(a[0]) == 1 {
                        self.spirv.emit(133, fl, &[x[0], x[1]])
                    } else {
                        self.spirv.emit(148, fl, &[x[0], x[1]])
                    }
                }

                "round" => {
                    let glsl = self.spirv.glsl(6, ty, &[x[0]]);
                    let h = self.floats(f32::from_bits(0x3eff_ffff), number);
                    let h = self.spirv.emit(133, ty, &[glsl, h]);
                    let y = self.spirv.emit(129, ty, &[x[0], h]);
                    self.spirv.glsl(3, ty, &[y])
                }
                "sinpi" | "cospi" | "tanpi" | "exp10" => {
                    let floats = self.floats(
                        if f == "exp10" {
                            std::f32::consts::LOG2_10
                        } else {
                            std::f32::consts::PI
                        },
                        number,
                    );
                    let y = self.spirv.emit(133, ty, &[x[0], floats]);
                    self.spirv.glsl(
                        match f {
                            "sinpi" => 13,
                            "cospi" => 14,
                            "tanpi" => 15,
                            _ => 29,
                        },
                        ty,
                        &[y],
                    )
                }
                "log10" => {
                    let y = self.spirv.glsl(30, ty, &[x[0]]);
                    let c = self.floats(std::f32::consts::LOG10_2, number);
                    self.spirv.emit(133, ty, &[y, c])
                }
                "fmod" => {
                    let q = self.spirv.emit(136, ty, &[x[0], x[1]]);
                    let q = self.spirv.glsl(3, ty, &[q]);
                    let q = self.spirv.emit(133, ty, &[q, x[1]]);
                    self.spirv.emit(131, ty, &[x[0], q])
                }
                "fdim" => {
                    let y = self.spirv.emit(131, ty, &[x[0], x[1]]);
                    let z = self.floats(0.0, number);
                    self.spirv.glsl(40, ty, &[y, z])
                }
                "copysign" => {
                    let u = self.spirv.u32();
                    let u = self.spirv.vec(u, number);
                    let (p, q) = (
                        self.spirv.emit(124, u, &[x[0]]),
                        self.spirv.emit(124, u, &[x[1]]),
                    );
                    let (m, s) = (self.all(0x7fff_ffff, number), self.all(0x8000_0000, number));
                    let p = self.spirv.emit(199, u, &[p, m]);
                    let q = self.spirv.emit(199, u, &[q, s]);
                    let r = self.spirv.emit(197, u, &[p, q]);
                    self.spirv.emit(124, ty, &[r])
                }
                "dfdx" | "dfdy" | "fwidth" => {
                    if self.stage == Stage::Fragment {
                        self.spirv.emit(
                            match f {
                                "dfdx" => 207,
                                "dfdy" => 208,
                                _ => 209,
                            },
                            ty,
                            &[x[0]],
                        )
                    } else {
                        self.floats(0.0, number)
                    }
                }
                "isnan" => self.spirv.emit(156, ty, &[x[0]]),
                "isinf" => self.spirv.emit(157, ty, &[x[0]]),
                "isfinite" => {
                    let (p, q) = (
                        self.spirv.emit(156, ty, &[x[0]]),
                        self.spirv.emit(157, ty, &[x[0]]),
                    );
                    let r = self.spirv.emit(166, ty, &[p, q]);
                    self.spirv.emit(168, ty, &[r])
                }
                "modf" | "sincos" => {
                    let pointer = self.ptr(*a.get(1).ok_or_else(bad)?)?;
                    let (r, o) = if f == "modf" {
                        let i = self.spirv.glsl(3, ty, &[x[0]]);
                        (self.spirv.emit(131, ty, &[x[0], i]), i)
                    } else {
                        (
                            self.spirv.glsl(13, ty, &[x[0]]),
                            self.spirv.glsl(14, ty, &[x[0]]),
                        )
                    };
                    let e = self.module.shape(value_type).0;
                    self.write(&pointer, e, number, o, 0)?;
                    r
                }
                "frexp" => {
                    let pointer = self.ptr(*a.get(1).ok_or_else(bad)?)?;
                    let i = self.spirv.i32();
                    let i = self.spirv.vec(i, number);
                    let type_id = self.spirv.type_id(30, &[ty, i]);
                    let glsl = self.spirv.glsl(52, type_id, &[x[0]]);
                    let u = self.spirv.u32();
                    let u = self.spirv.vec(u, number);
                    let e = self.spirv.emit(op::PICK, i, &[glsl, 1]);
                    let e = self.spirv.emit(124, u, &[e]);
                    let it = self.module.find(Type::Int(32));
                    self.write(&pointer, it, number, e, 0)?;
                    self.spirv.emit(op::PICK, ty, &[glsl, 0])
                }
                _ => return Err(bad()),
            }));
        }
        if f == "any" || f == "all" {
            let i = self.value_id(a[0])?;
            return Ok(one(if self.count(a[0]) == 1 {
                i
            } else {
                self.spirv
                    .emit(if f == "any" { 154 } else { 155 }, ty, &[i])
            }));
        }
        let signed = w.get(1) == Some(&"s")
            || matches!(f, "smin" | "smax" | "abs") && w.get(1) != Some(&"u");
        let mut x = vec![];
        for y in a {
            x.push(if signed {
                self.spread(*y)?
            } else {
                self.value_id(*y)?
            });
        }
        let bits = self.bits(value_type);
        let r = match f {
            "abs" | "iabs" => {
                if signed {
                    self.spirv.glsl(5, ty, &[x[0]])
                } else {
                    x[0]
                }
            }
            "min" | "smin" | "umin" => {
                self.spirv
                    .glsl(if signed { 39 } else { 38 }, ty, &[x[0], x[1]])
            }
            "max" | "smax" | "umax" => {
                self.spirv
                    .glsl(if signed { 42 } else { 41 }, ty, &[x[0], x[1]])
            }
            "clamp" => self.spirv.glsl(if signed { 45 } else { 44 }, ty, &x[..3]),
            "popcount" | "ctpop" if bits <= 32 => self.spirv.emit(205, ty, &[x[0]]),
            "clz" | "ctlz" if bits <= 32 => {
                let m = self.spirv.glsl(75, ty, &[x[0]]);
                let c = self.all(bits - 1, number);
                self.spirv.emit(130, ty, &[c, m])
            }
            "ctz" | "cttz" if bits <= 32 => {
                let m = self.spirv.glsl(73, ty, &[x[0]]);
                let c = self.all(bits, number);
                self.spirv.glsl(38, ty, &[m, c])
            }
            "reverse_bits" | "bitreverse" if bits == 32 => self.spirv.emit(204, ty, &[x[0]]),
            "rotate" | "fshl" if bits == 32 => {
                let (p, q, s) = if f == "rotate" {
                    (x[0], x[0], x[1])
                } else {
                    (x[0], x[1], x[2])
                };
                let (m, o) = (self.all(31, number), self.all(1, number));
                let s = self.spirv.emit(199, ty, &[s, m]);
                let r = self.spirv.emit(130, ty, &[m, s]);
                let h = self.spirv.emit(196, ty, &[p, s]);
                let l = self.spirv.emit(194, ty, &[q, o]);
                let l = self.spirv.emit(194, ty, &[l, r]);
                self.spirv.emit(197, ty, &[h, l])
            }
            "mul_hi" if bits == 32 => {
                let type_id = self.spirv.type_id(30, &[ty, ty]);
                let r = self
                    .spirv
                    .emit(if signed { 152 } else { 151 }, type_id, &[x[0], x[1]]);
                self.spirv.emit(op::PICK, ty, &[r, 1])
            }
            "extract_bits" if bits == 32 => {
                self.spirv.emit(if signed { 202 } else { 203 }, ty, &x[..3])
            }
            "insert_bits" if bits == 32 => self.spirv.emit(201, ty, &x[..4]),
            "abs_diff" if bits == 32 => {
                let k = signed as u32;
                let p = self.spirv.glsl(41 + k, ty, &[x[0], x[1]]);
                let q = self.spirv.glsl(38 + k, ty, &[x[0], x[1]]);
                self.spirv.emit(130, ty, &[p, q])
            }
            _ => return Err(bad()),
        };
        Ok(one(if signed { self.wrap(value_type, r)? } else { r }))
    }

    fn atomics(&mut self, w: &[&str], a: &[u32], t: u32) -> Fallible<Rep> {
        let out = *w.get(2).ok_or("an atomic operation without a name")?;
        if w.contains(&"f32") || w.contains(&"i64") {
            return Err(format!("the atomic operation {}", w.join(".")));
        }
        let signed = w.get(3) == Some(&"s");
        let pointer = self.ptr(a[0])?;
        let c = self.cell(&pointer)?;
        if out == "load" {
            return Ok(one(self.atomic(227, &pointer, c, &[])));
        }
        if out == "cmpxchg" {
            let e = self.ptr(a[1])?;
            let module = self.module.find(Type::Int(32));
            let old = self.read(&e, module, 1, 4)?;
            let x = self.value_id(a[2])?;
            let atomic = self.atomic(230, &pointer, c, &[x, old]);
            self.write(&e, module, 1, atomic, 4)?;
            let b = self.spirv.bool();
            let y = self.spirv.emit(170, b, &[atomic, old]);
            return Ok(one(if self.bits(t) == 1 {
                y
            } else {
                let ty = self.type_id(t)?;
                let (o, z) = (self.spirv.uint(1), self.spirv.uint(0));
                self.spirv.emit(op::SELECT, ty, &[y, o, z])
            }));
        }
        let x = self.value_id(a[1])?;
        let k = match out {
            "store" => 228,
            "xchg" | "exchange" => 229,
            "add" => 234,
            "sub" => 235,
            "min" => {
                if signed {
                    236
                } else {
                    237
                }
            }
            "max" => {
                if signed {
                    238
                } else {
                    239
                }
            }
            "and" => 240,
            "or" => 241,
            "xor" => 242,
            _ => return Err(format!("the atomic operation {out}")),
        };
        let r = self.atomic(k, &pointer, c, &[x]);
        Ok(if k == 228 { none() } else { one(r) })
    }

    fn image(&mut self, value: u32) -> Fallible<(usize, u32)> {
        let pointer = self.ptr(value)?;
        let Root::Tex(i) = pointer.root else {
            return Err("a texture that is chosen at run time".into());
        };
        let i = i as usize;
        if self.texs[i].count == 1 {
            return Ok((i, self.texs[i].val));
        }
        let (ty, var) = (self.texs[i].ty, self.texs[i].var);
        let index = self.index(&pointer, 8);
        let pt = self.spirv.ptr(0, ty);
        let a = self.spirv.emit(op::CHAIN, pt, &[var, index]);
        Ok((i, self.spirv.emit(op::LOAD, ty, &[a])))
    }

    fn texture(&mut self, key: &str, grad: bool, a: &[u32], t: u32) -> Fallible<Rep> {
        let (i, img) = self.image(a[0])?;
        let (dim, kind, array, ms, storage) = {
            let t = &self.texs[i];
            (t.dim, t.kind, t.array, t.multisampled, t.storage)
        };
        let base = match dim {
            Dim::D1 | Dim::Buffer => 1,
            Dim::D2 => 2,
            _ => 3,
        };
        let (u, f) = (self.spirv.u32(), self.spirv.f32());
        let st = match kind {
            Kind::Float => f,
            Kind::Int => self.spirv.i32(),
            Kind::Uint => u,
        };
        let v4 = self.spirv.vec(st, 4);
        if key.starts_with("get_") {
            self.spirv.cap(50);
            if key == "get_num_mip_levels_" {
                return Ok(one(self.spirv.emit(106, u, &[img])));
            }
            if key == "get_num_samples_" {
                return Ok(one(self.spirv.emit(107, u, &[img])));
            }
            let number = if dim == Dim::Cube { 2 } else { base };
            let all = number + array as u32;
            let ty = self.spirv.vec(u, all);
            let r = if ms || storage || dim == Dim::Buffer {
                self.spirv.emit(104, ty, &[img])
            } else {
                let l = match a.get(1) {
                    Some(l) => self.value_id(*l)?,
                    None => self.spirv.uint(0),
                };
                self.spirv.emit(103, ty, &[img, l])
            };
            let c = match key {
                "get_width_" => 0,
                "get_height_" => 1,
                "get_depth_" => 2,
                _ => all - 1,
            };
            let r = if all == 1 {
                r
            } else {
                self.spirv.emit(op::PICK, u, &[r, c])
            };
            return Ok(one(self.wrap(t, r)?));
        }
        if key == "read_" || key == "write_" {
            if dim == Dim::Cube {
                return Err("reading or writing single points of a cube".into());
            }
            let mut at = 2;
            let mut c = self.value_id(a[1])?;
            if array {
                let l = self.value_id(a[2])?;
                at = 3;
                let ty = self.spirv.vec(u, base + 1);
                c = self.spirv.emit(op::CONSTRUCT, ty, &[c, l]);
            }
            if key == "write_" {
                self.spirv.cap(56);
                let x = self.value_id(a[at])?;
                let number = self.count(a[at]);
                let x = if kind == Kind::Int {
                    let ty = self.spirv.vec(st, number);
                    let x = if self.bits(self.value_type(a[at])) < 32 {
                        self.spread(a[at])?
                    } else {
                        x
                    };
                    self.spirv.emit(op::BITCAST, ty, &[x])
                } else {
                    x
                };
                self.spirv.act(99, &[img, c, x]);
                return Ok(none());
            }
            let r = if storage {
                self.spirv.cap(55);
                self.spirv.emit(98, v4, &[img, c])
            } else if ms {
                let s = self.value_id(*a.get(at).ok_or("a read without a sample")?)?;
                self.spirv.emit(95, v4, &[img, c, 64, s])
            } else if dim == Dim::Buffer {
                self.spirv.emit(95, v4, &[img, c])
            } else {
                let l = match a.get(at) {
                    Some(l) => self.value_id(*l)?,
                    None => self.spirv.uint(0),
                };
                self.spirv.emit(95, v4, &[img, c, 2, l])
            };
            return self.texel(r, kind, t, true);
        }
        let s = {
            let pointer = self.ptr(a[1])?;
            let Root::Smp(s) = pointer.root else {
                return Err("a sampler that is chosen at run time".into());
            };
            self.smps[s as usize].val
        };
        let ty = self.texs[i].ty;
        let sit = self.spirv.type_id(27, &[ty]);
        let mut place = 2;
        while place < a.len() && !self.is_float(self.value_type(a[place])) {
            place += 1;
        }
        let mut next = |emitter: &mut Self| -> Fallible<u32> {
            let value = *a
                .get(place)
                .ok_or("a texture call with too few arguments")?;
            place += 1;
            let _ = emitter;
            Ok(value)
        };
        let value = next(self)?;
        let mut c = self.value_id(value)?;
        if array {
            let l = next(self)?;
            let (l, m) = (self.value_id(l)?, self.spirv.uint(0xffff));

            let l = self.spirv.emit(199, u, &[l, m]);
            let l = self.spirv.emit(112, f, &[l]);
            let ty = self.spirv.vec(f, base + 1);
            c = self.spirv.emit(op::CONSTRUCT, ty, &[c, l]);
        }
        let si = self.spirv.emit(86, sit, &[img, s]);
        if key.starts_with("calculate_") {
            self.spirv.cap(50);
            let f2 = self.spirv.vec(f, 2);
            let r = self.spirv.emit(105, f2, &[si, c]);
            return Ok(one(self.spirv.emit(
                op::PICK,
                f,
                &[r, (key == "calculate_unclamped_lod_") as u32],
            )));
        }
        let cmp = key.contains("compare");
        let mut w = vec![si, c];
        if cmp {
            let r = next(self)?;
            w.push(self.value_id(r)?);
        }
        let (mut mask, mut extra) = (0, vec![]);
        let mut lod = false;
        let g = if grad {
            let (x, y) = (next(self)?, next(self)?);
            lod = true;
            mask |= 4;
            extra.push(self.value_id(x)?);
            extra.push(self.value_id(y)?);
            true
        } else {
            false
        };

        let mut off = 0;
        if dim != Dim::Cube {
            if let (Some(_), Some(o)) = (a.get(place), a.get(place + 1)) {
                let o = *o;
                if !self.is_float(self.value_type(o)) {
                    place += 2;
                    let count = self.count(o);
                    let mut list = vec![];
                    for i in 0..count as usize {
                        match self.elem(o, i) {
                            Some((_, x)) => list.push(x.unwrap_or(0) as u32 as i32),
                            None => return Err("a texture offset that is not constant".into()),
                        }
                    }
                    if list.iter().any(|x| *x != 0) {
                        let e = self.spirv.i32();
                        let ids: Vec<u32> = list.iter().map(|x| self.spirv.sint(*x)).collect();
                        let ty = self.spirv.vec(e, count);
                        off = if count == 1 {
                            ids[0]
                        } else {
                            self.spirv.con(44, ty, &ids)
                        };
                    }
                }
            }
        }
        if key.starts_with("gather") {
            if !cmp {
                let c = a.get(place).and_then(|x| self.body.int(*x)).unwrap_or(0) as u32;
                w.push(self.spirv.uint(c));
            }
            if off != 0 {
                w.extend([8, off]);
            }
            let r = self.spirv.emit(if cmp { 97 } else { 96 }, v4, &w);
            return self.texel(r, kind, t, true);
        }
        if !g {
            let level = a.get(place).and_then(|x| self.body.int(*x)).unwrap_or(0) != 0;
            let x = a.get(place + 1).copied();
            if level {
                let x = x.ok_or("a texture level that is missing")?;
                lod = true;
                mask |= 2;
                extra.push(self.value_id(x)?);
            } else if self.stage != Stage::Fragment {
                lod = true;
                mask |= 2;
                extra.push(self.spirv.float(0.0));
            } else if let Some(x) = x {
                if self.elem(x, 0).is_none_or(|e| e.1 != Some(0)) {
                    mask |= 1;
                    extra.push(self.value_id(x)?);
                }
            }
        }
        if off != 0 {
            mask |= 8;
            extra.push(off);
        }
        if mask != 0 {
            w.push(mask);
            w.extend(extra);
        }
        let r = self.spirv.emit(
            if cmp { 89 } else { 87 } + lod as u32,
            if cmp { f } else { v4 },
            &w,
        );
        self.texel(r, kind, t, !cmp)
    }

    fn texel(&mut self, r: u32, kind: Kind, t: u32, four: bool) -> Fallible<Rep> {
        let (vt, group) = if let Type::Struct { fields, .. } = self.module.type_at(t) {
            (fields[0], true)
        } else {
            (t, false)
        };
        let number = self.module.shape(vt).1;
        let ty = self.type_id(vt)?;
        let mut x = r;
        if kind == Kind::Int {
            let u = self.spirv.u32();
            let u = self.spirv.vec(u, 4);
            x = self.spirv.emit(op::BITCAST, u, &[x]);
        }
        if four && number == 1 {
            x = self.spirv.emit(op::PICK, ty, &[x, 0]);
        }
        if kind != Kind::Float {
            x = self.wrap(vt, x)?;
        }
        let x = one(x);
        Ok(if group {
            let y = self.spirv.uint(1);
            Rep::Many(vec![x, one(y)])
        } else {
            x
        })
    }
}
