use std::collections::BTreeMap;
use std::fmt::Write;

#[derive(Clone, Debug)]
pub struct Sig {
    pub name: String,
    pub idx: u32,
    pub system_value: u32,
    pub ty: u32,
    pub reg: u32,
    pub mask: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Slot {
    Texture { t: u32, s: Option<u32>, unit: u32 },
    BufferRead { t: u32, at: u32 },
    BufferWrite { u: u32, at: u32 },
    Image { u: u32, at: u32 },
    Counter { u: u32, at: u32 },
}

#[derive(Debug)]
pub struct Shader {
    pub stage: usize,
    pub glsl: String,
    pub outputs: Vec<Sig>,
    pub slots: Vec<Slot>,
    pub cbs: Vec<u32>,
}

type Fallible<T> = Result<T, String>;

fn word_at(bytes: &[u8], o: usize) -> Fallible<u32> {
    Ok(u32::from_le_bytes(
        bytes
            .get(o..o + 4)
            .ok_or("shader is cut off")?
            .try_into()
            .unwrap(),
    ))
}

fn chunk<'a>(bytes: &'a [u8], names: &[&[u8; 4]]) -> Option<(&'a [u8], usize)> {
    for i in 0..word_at(bytes, 28).ok()? as usize {
        let o = word_at(bytes, 32 + i * 4).ok()? as usize;
        let n = bytes.get(o..o + 4)?;
        if let Some(k) = names.iter().position(|x| x[..] == *n) {
            return Some((
                bytes.get(o + 8..o + 8 + word_at(bytes, o + 4).ok()? as usize)?,
                k,
            ));
        }
    }
    None
}

fn signature(bytes: &[u8], names: [&[u8; 4]; 3]) -> Fallible<Vec<Sig>> {
    let Some((data, index)) = chunk(bytes, &names) else {
        return Ok(vec![]);
    };
    let (size, skip) = [(24, 0), (28, 4), (32, 4)][index];
    (0..word_at(data, 0)? as usize)
        .map(|i| {
            let o = 8 + i * size + skip;
            let count = word_at(data, o)? as usize;
            let e = data[count.min(data.len())..]
                .iter()
                .position(|x| *x == 0)
                .ok_or("bad shader name")?;
            Ok(Sig {
                name: String::from_utf8_lossy(&data[count..count + e]).to_uppercase(),
                idx: word_at(data, o + 4)?,
                system_value: word_at(data, o + 8)?,
                ty: word_at(data, o + 12)?,
                reg: word_at(data, o + 16)?,
                mask: word_at(data, o + 20)? as u8,
            })
        })
        .collect()
}

pub fn inputs(bytes: &[u8]) -> Fallible<Vec<Sig>> {
    if bytes.get(..4) != Some(b"DXBC") {
        return Err("not a DirectX shader".into());
    }
    signature(bytes, [b"ISGN", b"ISG5", b"ISG1"])
}

#[derive(Clone, Copy, PartialEq)]
enum Scalar {
    U,
    I,
    F,
}

#[derive(Clone, Debug, Default)]
struct Operand {
    kind: u32,
    comps: u32,
    sel: u32,
    bits: u32,
    neg: bool,
    abs: bool,
    idx: Vec<String>,
    num: Vec<u32>,
    imm: [u32; 4],
}

impl Operand {
    fn mask(&self) -> Vec<usize> {
        if self.comps == 1 {
            vec![0]
        } else if self.sel == 0 {
            (0..4).filter(|i| self.bits >> i & 1 != 0).collect()
        } else {
            vec![0, 1, 2, 3]
        }
    }

    fn pick(&self, c: usize) -> usize {
        if self.comps == 1 {
            0
        } else {
            match self.sel {
                1 => (self.bits >> (c * 2) & 3) as usize,
                2 => (self.bits & 3) as usize,
                _ => c,
            }
        }
    }
}

const XYZW: [char; 4] = ['x', 'y', 'z', 'w'];

fn uint_type(n: usize) -> &'static str {
    ["", "uint", "uvec2", "uvec3", "uvec4"][n]
}

fn cast(scalar: Scalar, count: usize, e: &str) -> String {
    match scalar {
        Scalar::U => e.into(),
        Scalar::F => format!("uintBitsToFloat({e})"),
        Scalar::I => format!("{}({e})", ["", "int", "ivec2", "ivec3", "ivec4"][count]),
    }
}

fn back(scalar: Scalar, count: usize, e: &str) -> String {
    match scalar {
        Scalar::U => e.into(),
        Scalar::F => format!("floatBitsToUint({e})"),
        Scalar::I => format!("{}({e})", uint_type(count)),
    }
}

fn dim(d: u32) -> Fallible<(&'static str, usize, usize)> {
    Ok(match d {
        1 => ("Buffer", 1, 1),
        2 => ("1D", 1, 1),
        3 => ("2D", 2, 2),
        4 => ("2DMS", 2, 2),
        5 => ("3D", 3, 3),
        6 => ("Cube", 3, 3),
        7 => ("1DArray", 2, 1),
        8 => ("2DArray", 3, 2),
        9 => ("2DMSArray", 3, 2),
        10 => ("CubeArray", 4, 3),
        _ => return Err(format!("texture kind {d}")),
    })
}

#[derive(Clone)]
enum Res {
    Tex { dim: u32, ty: u32 },
    Raw,
    Struct(u32),
}

struct Translator<'a> {
    words: Vec<u32>,
    stage: usize,
    head: String,
    body: String,
    res: BTreeMap<u32, Res>,
    uav: BTreeMap<u32, Res>,
    tgsm: BTreeMap<u32, u32>,
    slots: Vec<Slot>,
    cbs: Vec<u32>,
    outs: &'a [Sig],
    next_temp: usize,
}

impl Translator<'_> {
    fn operand(&self, p: &mut usize) -> Fallible<Operand> {
        let g = |p: usize| {
            self.words
                .get(p)
                .copied()
                .ok_or("shader is cut off".to_string())
        };
        let k = g(*p)?;
        *p += 1;
        let mut operand = Operand {
            kind: k >> 12 & 0xff,
            comps: [0, 1, 4, 4][(k & 3) as usize],
            sel: k >> 2 & 3,
            bits: k >> 4 & 0xff,
            ..Default::default()
        };
        let mut e = k;
        while e >> 31 != 0 {
            e = g(*p)?;
            *p += 1;
            if e & 63 == 1 {
                operand.neg = e >> 6 & 1 != 0;
                operand.abs = e >> 7 & 1 != 0;
            }
        }
        if operand.kind == 4 {
            if operand.comps == 1 {
                operand.imm = [g(*p)?; 4];
                *p += 1;
            } else {
                for i in 0..4 {
                    operand.imm[i] = g(*p + i)?;
                }
                *p += 4;
            }
            return Ok(operand);
        }
        if operand.kind == 5 {
            return Err("64-bit numbers".into());
        }
        for i in 0..(k >> 20 & 3) {
            let r = k >> (22 + i * 3) & 7;
            let mut number = 0;
            if r == 0 || r == 3 {
                number = g(*p)?;
                *p += 1;
            } else if r == 1 || r == 4 {
                number = g(*p + 1)?;
                *p += 2;
            }
            let mut text = number.to_string();
            if r >= 2 {
                let rel = self.operand(p)?;
                text = format!("int({})+{number}", self.get(&rel, Scalar::U, &[0])?);
            }
            operand.idx.push(text);
            operand.num.push(number);
        }
        Ok(operand)
    }

    fn reg(&self, operand: &Operand) -> Fallible<String> {
        let i = |k: usize| operand.idx.get(k).cloned().unwrap_or("0".into());
        Ok(match operand.kind {
            0 => format!("r{}", i(0)),
            1 => {
                if self.stage == 2 {
                    if operand.idx.len() > 1 {
                        format!("v[{}][{}]", i(0), i(1))
                    } else {
                        format!("vp[{}]", i(0))
                    }
                } else {
                    format!("v[{}]", i(0))
                }
            }
            2 => format!("o[{}]", i(0)),
            3 => format!("x{}[{}]", operand.num[0], i(1)),
            8 => format!("cb{}[{}]", operand.num[0], i(1)),
            9 => format!("icb[{}]", i(0)),
            11 => "uvec4(gl_PrimitiveIDIn)".into(),
            12 | 38 | 39 => "oDepth".into(),
            15 => "oCover".into(),
            32 => "uvec4(gl_GlobalInvocationID,0u)".into(),
            33 => "uvec4(gl_WorkGroupID,0u)".into(),
            34 => "uvec4(gl_LocalInvocationID,0u)".into(),
            35 => "uvec4(gl_SampleMaskIn[0])".into(),
            36 => "uvec4(gl_LocalInvocationIndex)".into(),
            37 => "uvec4(gl_InvocationID)".into(),
            k => return Err(format!("shader register kind {k}")),
        })
    }

    fn get(&self, operand: &Operand, scalar: Scalar, want: &[usize]) -> Fallible<String> {
        let count = want.len();
        let mut e = if operand.kind == 4 {
            let list: Vec<_> = want
                .iter()
                .map(|c| {
                    format!(
                        "0x{:x}u",
                        operand.imm[if operand.comps == 1 { 0 } else { *c }]
                    )
                })
                .collect();
            if count == 1 {
                list[0].clone()
            } else {
                format!("{}({})", uint_type(count), list.join(","))
            }
        } else {
            format!(
                "{}.{}",
                self.reg(operand)?,
                want.iter()
                    .map(|c| XYZW[operand.pick(*c)])
                    .collect::<String>()
            )
        };
        if scalar != Scalar::U || operand.neg || operand.abs {
            let m = if scalar == Scalar::U {
                Scalar::I
            } else {
                scalar
            };
            e = cast(m, count, &e);
            if operand.abs {
                e = format!("abs({e})");
            }
            if operand.neg {
                e = format!("(-{e})");
            }
            if scalar == Scalar::U {
                e = back(Scalar::I, count, &e);
            }
        }
        Ok(e)
    }

    fn put(&mut self, operand: &Operand, scalar: Scalar, sat: bool, e: &str) -> Fallible<()> {
        if operand.kind == 13 {
            return Ok(());
        }
        let mask = operand.mask();
        let e = if sat {
            format!("clamp({e},0.0,1.0)")
        } else {
            e.into()
        };
        let reg = self.reg(operand)?;
        writeln!(
            self.body,
            "{reg}.{}={};",
            mask.iter().map(|c| XYZW[*c]).collect::<String>(),
            back(scalar, mask.len(), &e)
        )
        .unwrap();
        Ok(())
    }

    fn tex(&mut self, t: u32, s: Option<u32>, shadow: bool) -> Fallible<(String, u32, u32)> {
        let Some(Res::Tex { dim: d, ty }) = self.res.get(&t).cloned() else {
            return Err("unknown texture".into());
        };
        let name = format!(
            "t{t}_{}{}",
            s.map_or("n".into(), |s| s.to_string()),
            if shadow { "c" } else { "" }
        );
        if !self.head.contains(&format!(" {name};")) {
            let unit = (self.stage * 32
                + self
                    .slots
                    .iter()
                    .filter(|x| matches!(x, Slot::Texture { .. }))
                    .count()) as u32;
            writeln!(
                self.head,
                "layout(binding={unit}) uniform {}sampler{}{} {name};",
                ["", "i", "u"][match ty {
                    3 => 1,
                    4 => 2,
                    _ => 0,
                }],
                dim(d)?.0,
                if shadow { "Shadow" } else { "" }
            )
            .unwrap();
            self.slots.push(Slot::Texture { t, s, unit });
        }
        Ok((name, d, ty))
    }

    fn storage(&mut self) -> u32 {
        (self.stage * 16
            + self
                .slots
                .iter()
                .filter(|x| {
                    matches!(
                        x,
                        Slot::BufferRead { .. } | Slot::BufferWrite { .. } | Slot::Counter { .. }
                    )
                })
                .count()) as u32
    }

    fn word(&self, operand: &Operand, a: &str, off: Option<&str>) -> Fallible<(String, String)> {
        let number = operand.num[0];
        let (name, stride) = match operand.kind {
            7 => (
                format!("t{number}"),
                self.res
                    .get(&number)
                    .map(|r| if let Res::Struct(s) = r { *s } else { 0 }),
            ),
            30 => (
                format!("u{number}"),
                self.uav
                    .get(&number)
                    .map(|r| if let Res::Struct(s) = r { *s } else { 0 }),
            ),
            _ => (format!("g{number}"), self.tgsm.get(&number).copied()),
        };
        let s = stride.ok_or("unknown buffer")?;
        Ok((
            name,
            match off {
                Some(o) => format!("({a}*{}u+({o}>>2))", s / 4),
                None => format!("({a}>>2)"),
            },
        ))
    }
}

fn put_tex(ty: u32, e: String) -> String {
    match ty {
        3 => format!("uvec4({e})"),
        4 => e,
        _ => format!("floatBitsToUint({e})"),
    }
}

pub fn translate(bytes: &[u8]) -> Fallible<Shader> {
    let inputs = inputs(bytes)?;
    let outs = signature(bytes, [b"OSGN", b"OSG5", b"OSG1"])?;
    let (code, _) = chunk(bytes, &[b"SHDR", b"SHEX"])
        .ok_or("no shader code this driver understands (DXIL?)")?;
    let t: Vec<u32> = code
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
        .collect();
    let stage = match t.first().map(|v| v >> 16) {
        Some(1) => 0,
        Some(0) => 1,
        Some(2) => 2,
        Some(5) => 5,
        _ => return Err("tessellation shaders are not supported yet".into()),
    };
    let mut translator = Translator {
        words: t,
        stage,
        head: String::new(),
        body: String::new(),
        res: BTreeMap::new(),
        uav: BTreeMap::new(),
        tgsm: BTreeMap::new(),
        slots: vec![],
        cbs: vec![],
        outs: &outs,
        next_temp: 0,
    };
    let mut p = 2;
    let mut flat = [""; 32];
    let mut verts = 0;
    let mut depth_mode = "";
    let mut atomics: Vec<u32> = vec![];
    {
        let mut place = 2;
        while place < translator.words.len() {
            let word = translator.words[place];
            let l = if word & 0x7ff == 53 {
                *translator.words.get(place + 1).unwrap_or(&0)
            } else {
                word >> 24 & 127
            } as usize;
            if l == 0 {
                break;
            }
            let op = word & 0x7ff;
            if (169..=177).contains(&op) || (180..=189).contains(&op) || op == 163 {
                let mut a = place + 1;
                let mut e = word;
                while e >> 31 != 0 {
                    e = translator.words[a];
                    a += 1;
                }
                for _ in 0..if op == 163 {
                    3
                } else if op >= 180 {
                    2
                } else {
                    1
                } {
                    if let Ok(operand) = translator.operand(&mut a) {
                        if operand.kind == 30 {
                            atomics.push(operand.num[0]);
                        }
                    }
                }
            }
            place += l;
        }
    }
    while p < translator.words.len() {
        let k = translator.words[p];
        let op = k & 0x7ff;
        let len = if op == 53 {
            *translator.words.get(p + 1).ok_or("cut off")?
        } else {
            k >> 24 & 127
        } as usize;
        if len == 0 {
            return Err("damaged shader".into());
        }
        let end = p + len;
        let mut a = p + 1;
        let mut e = k;
        let mut off = [0i32; 3];
        if op != 53 {
            while e >> 31 != 0 {
                e = *translator.words.get(a).ok_or("cut off")?;
                a += 1;
                if e & 63 == 1 {
                    for (i, o) in off.iter_mut().enumerate() {
                        *o = ((e >> (9 + i * 4) & 15) as i32) << 28 >> 28;
                    }
                }
            }
        }
        let sat = k >> 13 & 1 != 0;
        let nz = k >> 18 & 1 != 0;
        let word = |i: usize| translator.words.get(i).copied().unwrap_or(0);

        match op {
            53 => {
                if k >> 11 == 3 {
                    let list: Vec<_> = translator.words[p + 2..end.min(translator.words.len())]
                        .chunks(4)
                        .map(|q| {
                            format!(
                                "uvec4({})",
                                q.iter()
                                    .map(|x| format!("0x{x:x}u"))
                                    .collect::<Vec<_>>()
                                    .join(",")
                            )
                        })
                        .collect();
                    writeln!(
                        translator.head,
                        "const uvec4 icb[{}]=uvec4[]({});",
                        list.len(),
                        list.join(",")
                    )
                    .unwrap();
                }
                p = end;
                continue;
            }
            88 => {
                let operand = translator.operand(&mut a)?;
                let ty = translator.words[a] & 15;
                translator.res.insert(
                    operand.num[0],
                    Res::Tex {
                        dim: k >> 11 & 31,
                        ty,
                    },
                );
                p = end;
                continue;
            }
            89 => {
                let operand = translator.operand(&mut a)?;
                let (number, s) = (operand.num[0], operand.num.get(1).copied().unwrap_or(4096));
                writeln!(
                    translator.head,
                    "layout(std140,binding={}) uniform C{number} {{ uvec4 cb{number}[{}]; }};",
                    translator.stage as u32 * 14 + number,
                    if s == 0 { 4096 } else { s }
                )
                .unwrap();
                translator.cbs.push(number);
                p = end;
                continue;
            }
            161 | 162 => {
                let operand = translator.operand(&mut a)?;
                let number = operand.num[0];
                let at = translator.storage();
                translator.res.insert(
                    number,
                    if op == 161 {
                        Res::Raw
                    } else {
                        Res::Struct(translator.words[a])
                    },
                );
                writeln!(
                    translator.head,
                    "layout(std430,binding={at}) readonly buffer T{number} {{ uint t{number}[]; }};"
                )
                .unwrap();
                translator.slots.push(Slot::BufferRead { t: number, at });
                p = end;
                continue;
            }
            156 => {
                let operand = translator.operand(&mut a)?;
                let number = operand.num[0];
                let ty = translator.words[a] & 15;
                let d = k >> 11 & 31;
                let at = translator
                    .slots
                    .iter()
                    .filter(|x| matches!(x, Slot::Image { .. }))
                    .count() as u32;
                let (pre, f) = match ty {
                    3 => ("i", "r32i"),
                    4 => ("u", "r32ui"),
                    _ => ("", "r32f"),
                };
                writeln!(
                    translator.head,
                    "layout(binding={at}{}) {}uniform {pre}image{} u{number};",
                    if atomics.contains(&number) {
                        format!(",{f}")
                    } else {
                        String::new()
                    },
                    if atomics.contains(&number) {
                        "coherent "
                    } else {
                        "writeonly "
                    },
                    dim(d)?.0
                )
                .unwrap();
                translator.uav.insert(number, Res::Tex { dim: d, ty });
                translator.slots.push(Slot::Image { u: number, at });
                p = end;
                continue;
            }
            157 | 158 => {
                let operand = translator.operand(&mut a)?;
                let number = operand.num[0];
                let at = translator.storage();
                translator.uav.insert(
                    number,
                    if op == 157 {
                        Res::Raw
                    } else {
                        Res::Struct(translator.words[a])
                    },
                );
                writeln!(
                    translator.head,
                    "layout(std430,binding={at}) coherent buffer U{number} {{ uint u{number}[]; }};"
                )
                .unwrap();
                translator.slots.push(Slot::BufferWrite { u: number, at });
                if k >> 23 & 1 != 0 {
                    let at = translator.storage();
                    writeln!(
                        translator.head,
                        "layout(std430,binding={at}) coherent buffer N{number} {{ uint n{number}; }};"
                    )
                    .unwrap();
                    translator.slots.push(Slot::Counter { u: number, at });
                }
                p = end;
                continue;
            }
            159 | 160 => {
                let operand = translator.operand(&mut a)?;
                let number = operand.num[0];
                let (s, cnt) = if op == 159 {
                    (0, translator.words[a] / 4)
                } else {
                    (
                        translator.words[a],
                        translator.words[a] / 4 * translator.words[a + 1],
                    )
                };
                translator.tgsm.insert(number, s);
                writeln!(translator.head, "shared uint g{number}[{cnt}];").unwrap();
                p = end;
                continue;
            }
            98 | 100 => {
                let operand = translator.operand(&mut a)?;
                let message = [
                    "",
                    "flat ",
                    "",
                    "centroid ",
                    "noperspective ",
                    "noperspective centroid ",
                    "sample ",
                    "noperspective sample ",
                ][(k >> 11 & 7) as usize];
                if let Some(f) = flat.get_mut(operand.num[0] as usize) {
                    *f = message;
                }
                p = end;
                continue;
            }
            101 | 103 => {
                let operand = translator.operand(&mut a)?;
                if operand.kind == 38 {
                    depth_mode = "layout(depth_greater) out float gl_FragDepth;\n";
                }
                if operand.kind == 39 {
                    depth_mode = "layout(depth_less) out float gl_FragDepth;\n";
                }
                p = end;
                continue;
            }
            104 => {
                for i in 0..word(p + 1) {
                    writeln!(translator.head, "uvec4 r{i};").unwrap();
                }
                p = end;
                continue;
            }
            105 => {
                let (i, n) = (word(p + 1), word(p + 2));
                writeln!(translator.head, "uvec4 x{i}[{n}];").unwrap();
                p = end;
                continue;
            }
            106 => {
                if k >> 13 & 1 != 0 && stage == 1 {
                    translator
                        .head
                        .push_str("layout(early_fragment_tests) in;\n");
                }
                p = end;
                continue;
            }
            155 => {
                let text = format!(
                    "layout(local_size_x={},local_size_y={},local_size_z={}) in;",
                    word(p + 1),
                    word(p + 2),
                    word(p + 3)
                );
                writeln!(translator.head, "{text}").unwrap();
                p = end;
                continue;
            }
            92 => {
                writeln!(
                    translator.head,
                    "layout({}) out;",
                    match k >> 11 & 63 {
                        1 => "points",
                        3 => "line_strip",
                        _ => "triangle_strip",
                    }
                )
                .unwrap();
                p = end;
                continue;
            }
            93 => {
                let (name, value) = match k >> 11 & 63 {
                    1 => ("points", 1),
                    2 => ("lines", 2),
                    6 => ("lines_adjacency", 4),
                    7 => ("triangles_adjacency", 6),
                    _ => ("triangles", 3),
                };
                verts = value;
                writeln!(translator.head, "layout({name}) in;").unwrap();
                p = end;
                continue;
            }
            94 => {
                let value = word(p + 1);
                writeln!(translator.head, "layout(max_vertices={value}) out;").unwrap();
                p = end;
                continue;
            }
            206 => {
                let value = word(p + 1);
                writeln!(translator.head, "layout(invocations={value}) in;").unwrap();
                p = end;
                continue;
            }
            90 | 91 | 95..=97 | 99 | 102 | 107 | 143 | 58 => {
                p = end;
                continue;
            }
            _ => {}
        }

        let mut operands = vec![];
        while a < end {
            operands.push(translator.operand(&mut a)?);
        }
        let need = |n: usize| {
            if operands.len() >= n {
                Ok(())
            } else {
                Err(format!("instruction {op} is cut off"))
            }
        };

        macro_rules! g {
            ($i:expr, $t:expr, $m:expr) => {
                translator.get(&operands[$i], $t, $m)?
            };
        }

        macro_rules! each {
            ($ty:expr, $n:expr, $out:expr, $f:expr) => {{
                need(1 + $n)?;
                let m = operands[0].mask();
                let s: Vec<String> = (1..=$n)
                    .map(|i| translator.get(&operands[i], $ty, &m))
                    .collect::<Fallible<_>>()?;
                let f: fn(&[String], usize) -> String = $f;
                let e = f(&s, m.len());
                translator.put(&operands[0], $out, sat, &e)?;
            }};
        }

        macro_rules! cmp {
            ($ty:expr, $fun:expr, $sym:expr) => {{
                need(3)?;
                let m = operands[0].mask();
                let (x, y) = (g!(1, $ty, &m), g!(2, $ty, &m));
                let n = m.len();
                let e = if n == 1 {
                    format!("({x}{}{y}?~0u:0u)", $sym)
                } else {
                    format!("mix(uvec{n}(0u),uvec{n}(~0u),{}({x},{y}))", $fun)
                };
                translator.put(&operands[0], Scalar::U, false, &e)?;
            }};
        }

        macro_rules! line {
            ($($x:tt)*) => {
                writeln!(translator.body, $($x)*).unwrap()
            };
        }
        let test = |c: &Translator, i: usize| -> Fallible<String> {
            Ok(format!(
                "{}{}0u",
                c.get(&operands[i], Scalar::U, &[0])?,
                if nz { "!=" } else { "==" }
            ))
        };
        let fill = |operand: &Operand, e: String| {
            let n = operand.mask().len();
            if n == 1 {
                e
            } else {
                format!("vec{n}({e})")
            }
        };
        let fillu = |operand: &Operand, e: String| {
            let n = operand.mask().len();
            if n == 1 {
                e
            } else {
                format!("uvec{n}({e})")
            }
        };

        const ALL: [usize; 4] = [0, 1, 2, 3];
        match op {
            0 => each!(Scalar::F, 2, Scalar::F, |s, _| format!("{}+{}", s[0], s[1])),
            56 => each!(Scalar::F, 2, Scalar::F, |s, _| format!("{}*{}", s[0], s[1])),
            14 => each!(Scalar::F, 2, Scalar::F, |s, _| format!("{}/{}", s[0], s[1])),
            50 => each!(Scalar::F, 3, Scalar::F, |s, _| format!(
                "({}*{}+{})",
                s[0], s[1], s[2]
            )),
            51 => each!(Scalar::F, 2, Scalar::F, |s, _| format!(
                "min({},{})",
                s[0], s[1]
            )),
            52 => each!(Scalar::F, 2, Scalar::F, |s, _| format!(
                "max({},{})",
                s[0], s[1]
            )),
            25 => each!(Scalar::F, 1, Scalar::F, |s, _| format!("exp2({})", s[0])),
            47 => each!(Scalar::F, 1, Scalar::F, |s, _| format!("log2({})", s[0])),
            26 => each!(Scalar::F, 1, Scalar::F, |s, _| format!("fract({})", s[0])),
            64 => each!(Scalar::F, 1, Scalar::F, |s, _| format!(
                "roundEven({})",
                s[0]
            )),
            65 => each!(Scalar::F, 1, Scalar::F, |s, _| format!("floor({})", s[0])),
            66 => each!(Scalar::F, 1, Scalar::F, |s, _| format!("ceil({})", s[0])),
            67 => each!(Scalar::F, 1, Scalar::F, |s, _| format!("trunc({})", s[0])),
            68 => each!(Scalar::F, 1, Scalar::F, |s, _| format!(
                "inversesqrt({})",
                s[0]
            )),
            75 => each!(Scalar::F, 1, Scalar::F, |s, _| format!("sqrt({})", s[0])),
            129 => each!(Scalar::F, 1, Scalar::F, |s, _| format!("1.0/{}", s[0])),
            11 => each!(Scalar::F, 1, Scalar::F, |s, _| format!("dFdx({})", s[0])),
            12 => each!(Scalar::F, 1, Scalar::F, |s, _| format!("dFdy({})", s[0])),
            122 => each!(Scalar::F, 1, Scalar::F, |s, _| format!(
                "dFdxCoarse({})",
                s[0]
            )),
            123 => each!(Scalar::F, 1, Scalar::F, |s, _| format!(
                "dFdxFine({})",
                s[0]
            )),
            124 => each!(Scalar::F, 1, Scalar::F, |s, _| format!(
                "dFdyCoarse({})",
                s[0]
            )),
            125 => each!(Scalar::F, 1, Scalar::F, |s, _| format!(
                "dFdyFine({})",
                s[0]
            )),
            15..=17 => {
                need(3)?;
                let m = &ALL[..op as usize - 13];
                let e = fill(
                    &operands[0],
                    format!("dot({},{})", g!(1, Scalar::F, m), g!(2, Scalar::F, m)),
                );
                translator.put(&operands[0], Scalar::F, sat, &e)?;
            }
            54 => {
                need(2)?;
                let mask = operands[0].mask();
                let f = sat || operands[1].neg || operands[1].abs;
                let t = if f { Scalar::F } else { Scalar::U };
                let e = g!(1, t, &mask);
                translator.put(&operands[0], t, sat, &e)?;
            }
            55 => {
                need(4)?;
                let mask = operands[0].mask();
                let (q, scalar) = (
                    g!(1, Scalar::U, &mask),
                    if sat { Scalar::F } else { Scalar::U },
                );
                let (x, y) = if sat
                    || operands[2].neg
                    || operands[2].abs
                    || operands[3].neg
                    || operands[3].abs
                {
                    (g!(2, Scalar::F, &mask), g!(3, Scalar::F, &mask))
                } else {
                    (g!(2, scalar, &mask), g!(3, scalar, &mask))
                };
                let f = x.contains("ToFloat") || y.contains("ToFloat");
                let n = mask.len();
                let e = if n == 1 {
                    format!("({q}!=0u?{x}:{y})")
                } else {
                    format!("mix({y},{x},notEqual({q},uvec{n}(0u)))")
                };
                translator.put(&operands[0], if f { Scalar::F } else { Scalar::U }, sat, &e)?;
            }
            142 => {
                need(5)?;
                for (d, x, y) in [(0, 3, 4), (1, 4, 3)] {
                    let mask = operands[d].mask();
                    let count = mask.len();
                    let value = format!("uvec{count}");
                    let (q, x, y) = (
                        g!(2, Scalar::U, &mask),
                        g!(x, Scalar::U, &mask),
                        g!(y, Scalar::U, &mask),
                    );
                    let ty = if count == 1 { "uint" } else { &value };
                    if count == 1 {
                        line!("{ty} s{}_{d}={q}!=0u?{y}:{x};", translator.next_temp);
                    } else {
                        line!(
                            "{ty} s{}_{d}=mix({x},{y},notEqual({q},uvec{count}(0u)));",
                            translator.next_temp
                        );
                    }
                }
                let i = translator.next_temp;
                translator.next_temp += 1;
                for d in 0..2 {
                    let e = format!("s{i}_{d}");
                    translator.put(&operands[d], Scalar::U, false, &e)?;
                }
            }
            77 => {
                need(3)?;
                let mut list = vec![];
                for (d, f) in [(0, "sin"), (1, "cos")] {
                    if operands[d].kind != 13 {
                        let m = operands[d].mask();
                        list.push((d, format!("{f}({})", g!(2, Scalar::F, &m)), m.len()));
                    }
                }
                let i = translator.next_temp;
                translator.next_temp += 1;
                for (d, e, n) in &list {
                    line!(
                        "{} s{i}_{d}={e};",
                        ["", "float", "vec2", "vec3", "vec4"][*n]
                    );
                }
                for (d, ..) in &list {
                    let e = format!("s{i}_{d}");
                    translator.put(&operands[*d], Scalar::F, sat, &e)?;
                }
            }
            24 => cmp!(Scalar::F, "equal", "=="),
            29 => cmp!(Scalar::F, "greaterThanEqual", ">="),
            49 => cmp!(Scalar::F, "lessThan", "<"),
            57 => cmp!(Scalar::F, "notEqual", "!="),
            32 => cmp!(Scalar::U, "equal", "=="),
            39 => cmp!(Scalar::U, "notEqual", "!="),
            33 => cmp!(Scalar::I, "greaterThanEqual", ">="),
            34 => cmp!(Scalar::I, "lessThan", "<"),
            79 => cmp!(Scalar::U, "lessThan", "<"),
            80 => cmp!(Scalar::U, "greaterThanEqual", ">="),
            1 => each!(Scalar::U, 2, Scalar::U, |s, _| format!("{}&{}", s[0], s[1])),
            60 => each!(Scalar::U, 2, Scalar::U, |s, _| format!("{}|{}", s[0], s[1])),
            87 => each!(Scalar::U, 2, Scalar::U, |s, _| format!("{}^{}", s[0], s[1])),
            59 => each!(Scalar::U, 1, Scalar::U, |s, _| format!("~{}", s[0])),
            30 => each!(Scalar::U, 2, Scalar::U, |s, _| format!("{}+{}", s[0], s[1])),
            35 | 82 => each!(Scalar::U, 3, Scalar::U, |s, _| format!(
                "{}*{}+{}",
                s[0], s[1], s[2]
            )),
            40 => each!(Scalar::I, 1, Scalar::I, |s, _| format!("-{}", s[0])),
            36 => each!(Scalar::I, 2, Scalar::I, |s, _| format!(
                "max({},{})",
                s[0], s[1]
            )),
            37 => each!(Scalar::I, 2, Scalar::I, |s, _| format!(
                "min({},{})",
                s[0], s[1]
            )),
            83 => each!(Scalar::U, 2, Scalar::U, |s, _| format!(
                "max({},{})",
                s[0], s[1]
            )),
            84 => each!(Scalar::U, 2, Scalar::U, |s, _| format!(
                "min({},{})",
                s[0], s[1]
            )),
            41 => each!(Scalar::U, 2, Scalar::U, |s, _| format!(
                "{}<<({}&31u)",
                s[0], s[1]
            )),
            85 => each!(Scalar::U, 2, Scalar::U, |s, _| format!(
                "{}>>({}&31u)",
                s[0], s[1]
            )),
            42 => {
                need(3)?;
                let m = operands[0].mask();
                let e = format!("{}>>({}&31u)", g!(1, Scalar::I, &m), g!(2, Scalar::U, &m));
                translator.put(&operands[0], Scalar::I, false, &e)?;
            }
            38 | 81 => {
                need(4)?;
                let scalar = if op == 38 { Scalar::I } else { Scalar::U };
                let i = translator.next_temp;
                translator.next_temp += 1;
                let mut done = vec![];
                for d in 0..2 {
                    if operands[d].kind == 13 {
                        continue;
                    }
                    let mask = operands[d].mask();
                    let count = mask.len();
                    let (x, y) = (g!(2, scalar, &mask), g!(3, scalar, &mask));
                    let ty = if op == 38 {
                        ["", "int", "ivec2", "ivec3", "ivec4"][count]
                    } else {
                        uint_type(count)
                    };
                    if d == 1 {
                        line!("{ty} s{i}_1={x}*{y};");
                    } else {
                        line!(
                            "{ty} s{i}_0,z{i};{}({x},{y},s{i}_0,z{i});",
                            if op == 38 {
                                "imulExtended"
                            } else {
                                "umulExtended"
                            }
                        );
                    }
                    done.push(d);
                }
                for d in done {
                    let e = format!("s{i}_{d}");
                    translator.put(&operands[d], scalar, false, &e)?;
                }
            }
            78 => {
                need(4)?;
                let i = translator.next_temp;
                translator.next_temp += 1;
                let mut done = vec![];
                for d in 0..2 {
                    if operands[d].kind == 13 {
                        continue;
                    }
                    let mask = operands[d].mask();
                    let count = mask.len();
                    let (x, y) = (g!(2, Scalar::U, &mask), g!(3, Scalar::U, &mask));
                    let q = if d == 0 { "/" } else { "%" };
                    if count == 1 {
                        line!("uint s{i}_{d}={y}==0u?~0u:{x}{q}{y};");
                    } else {
                        line!(
                            "uvec{count} \
                             s{i}_{d}=mix({x}{q}max({y},uvec{count}(1u)),uvec{count}(~0u),equal({y},uvec{count}(0u)));"
                        );
                    }
                    done.push(d);
                }
                for d in done {
                    let e = format!("s{i}_{d}");
                    translator.put(&operands[d], Scalar::U, false, &e)?;
                }
            }
            132 | 133 => {
                need(4)?;
                let i = translator.next_temp;
                translator.next_temp += 1;
                let mut done = vec![];
                for d in 0..2 {
                    if operands[d].kind == 13 {
                        continue;
                    }
                    let mask = operands[d].mask();
                    let name = uint_type(mask.len());
                    let (x, y) = (g!(2, Scalar::U, &mask), g!(3, Scalar::U, &mask));
                    line!(
                        "{name} s{i}_{d},z{i}_{d};{}={}({x},{y},{});",
                        if d == 0 {
                            format!("s{i}_0")
                        } else {
                            format!("z{i}_1")
                        },
                        if op == 132 { "uaddCarry" } else { "usubBorrow" },
                        if d == 0 {
                            format!("z{i}_0")
                        } else {
                            format!("s{i}_1")
                        }
                    );
                    done.push(d);
                }
                for d in done {
                    let e = format!("s{i}_{d}");
                    translator.put(&operands[d], Scalar::U, false, &e)?;
                }
            }
            27 => each!(Scalar::F, 1, Scalar::I, |list, n| format!(
                "{}({})",
                ["", "int", "ivec2", "ivec3", "ivec4"][n],
                list[0]
            )),
            28 => each!(Scalar::F, 1, Scalar::U, |list, n| format!(
                "{}(max({},0.0))",
                uint_type(n),
                list[0]
            )),
            43 => each!(Scalar::I, 1, Scalar::F, |list, n| format!(
                "{}({})",
                ["", "float", "vec2", "vec3", "vec4"][n],
                list[0]
            )),
            86 => each!(Scalar::U, 1, Scalar::F, |list, n| format!(
                "{}({})",
                ["", "float", "vec2", "vec3", "vec4"][n],
                list[0]
            )),
            134 => each!(Scalar::U, 1, Scalar::I, |s, _| format!(
                "bitCount({})",
                s[0]
            )),
            136 => each!(Scalar::U, 1, Scalar::I, |s, _| format!("findLSB({})", s[0])),
            141 => each!(Scalar::U, 1, Scalar::U, |s, _| format!(
                "bitfieldReverse({})",
                s[0]
            )),

            130 | 131 | 135 | 137..=140 => {
                let k = if op == 140 {
                    5
                } else if op >= 138 {
                    4
                } else {
                    2
                };
                need(k)?;
                let mut list = vec![];
                for m in operands[0].mask() {
                    let s: Vec<String> = (1..k)
                        .map(|i| translator.get(&operands[i], Scalar::U, &[m]))
                        .collect::<Fallible<_>>()?;
                    list.push(match op {
                        130 => format!("packHalf2x16(vec2(uintBitsToFloat({}),0.0))", s[0]),
                        131 => format!("floatBitsToUint(unpackHalf2x16({}).x)", s[0]),
                        135 => format!("hibit(findMSB({}))", s[0]),
                        137 => format!("hibit(findMSB(int({})))", s[0]),
                        138 => format!(
                            "bitfieldExtract({},int({}&31u),int({}&31u))",
                            s[2], s[1], s[0]
                        ),
                        139 => format!(
                            "uint(bitfieldExtract(int({}),int({}&31u),int({}&31u)))",
                            s[2], s[1], s[0]
                        ),
                        _ => format!(
                            "bitfieldInsert({},{},int({}&31u),int({}&31u))",
                            s[3], s[2], s[1], s[0]
                        ),
                    });
                }
                let e = if list.len() == 1 {
                    list.remove(0)
                } else {
                    format!("uvec{}({})", list.len(), list.join(","))
                };
                translator.put(&operands[0], Scalar::U, false, &e)?;
            }

            4 => line!("sub{}();", operands[0].num[0]),
            5 => {
                let e = test(&translator, 0)?;
                line!("if({e})sub{}();", operands[1].num[0]);
            }
            44 => {
                let n = operands[0].num[0];
                writeln!(translator.head, "void sub{n}();").unwrap();
                line!("}}\nvoid sub{n}(){{");
            }
            31 => {
                let e = test(&translator, 0)?;
                line!("if({e}){{");
            }
            18 => line!("}}else{{"),
            21 | 22 => line!("}}"),
            48 => line!("while(true){{"),
            2 => line!("break;"),
            3 => {
                let e = test(&translator, 0)?;
                line!("if({e})break;");
            }
            7 => line!("continue;"),
            8 => {
                let e = test(&translator, 0)?;
                line!("if({e})continue;");
            }
            76 => {
                let e = g!(0, Scalar::I, &[0]);
                line!("switch({e}){{");
            }
            6 => {
                let e = g!(0, Scalar::I, &[0]);
                line!(
                    "case {}:",
                    if operands[0].kind == 4 {
                        (operands[0].imm[0] as i32)
                            .to_string()
                            .replace("-2147483648", "int(0x80000000u)")
                    } else {
                        e
                    }
                );
            }
            10 => line!("default:"),
            23 => line!("break;}}"),
            62 => line!("return;"),
            63 => {
                let e = test(&translator, 0)?;
                line!("if({e})return;");
            }
            13 => {
                let e = test(&translator, 0)?;
                line!("if({e})discard;");
            }
            19 | 117 => line!("outs();EmitVertex();"),
            9 | 118 => line!("EndPrimitive();"),
            20 | 119 => line!("outs();EmitVertex();EndPrimitive();"),
            190 => {
                if k >> 13 & 3 != 0 {
                    line!("memoryBarrier();");
                }
                if k >> 12 & 1 != 0 {
                    line!("groupMemoryBarrier();");
                }
                if k >> 11 & 1 != 0 {
                    line!("barrier();");
                }
            }

            69..=74 | 109 | 126..=128 => {
                need(4)?;
                let po = op == 127 || op == 128;
                let i = if po { 3 } else { 2 };
                need(i + 2)?;
                let shadow = matches!(op, 70 | 71 | 126 | 128);
                let (tn, d, ty) =
                    translator.tex(operands[i].num[0], Some(operands[i + 1].num[0]), shadow)?;
                let (_, nc, ns) = dim(d)?;
                let mut at = g!(1, Scalar::F, &ALL[..nc]);
                let mut extra = String::new();
                if shadow {
                    let rest = g!(i + 2, Scalar::F, &[0]);
                    if matches!(op, 126 | 128) || d == 10 {
                        extra = format!(",{rest}");
                    } else if d == 2 {
                        at = format!("vec3({at},0.0,{rest})");
                    } else {
                        at = format!("vec{}({at},{rest})", nc + 1);
                    }
                }
                let ofs = if off != [0; 3] && !matches!(d, 6 | 10) {
                    if ns == 1 {
                        format!(",{}", off[0])
                    } else {
                        format!(
                            ",ivec{ns}({})",
                            off[..ns]
                                .iter()
                                .map(|x| x.to_string())
                                .collect::<Vec<_>>()
                                .join(",")
                        )
                    }
                } else {
                    String::new()
                };
                let of = if ofs.is_empty() { "" } else { "Offset" };
                let zero = if ns == 1 {
                    "0.0".to_string()
                } else {
                    format!("vec{ns}(0.0)")
                };
                let e = match op {
                    69 | 70 => format!("texture{of}({tn},{at}{extra}{ofs})"),
                    71 if matches!(d, 6 | 8) => {
                        format!("textureGrad{of}({tn},{at},{zero},{zero}{ofs})")
                    }
                    71 if d == 10 => format!("texture({tn},{at}{extra})"),
                    71 => format!("textureLod{of}({tn},{at},0.0{ofs})"),
                    72 => format!("textureLod{of}({tn},{at},{}{ofs})", g!(4, Scalar::F, &[0])),
                    74 => format!("texture{of}({tn},{at}{ofs},{})", g!(4, Scalar::F, &[0])),
                    73 => {
                        need(6)?;
                        format!(
                            "textureGrad{of}({tn},{at},{},{}{ofs})",
                            g!(4, Scalar::F, &ALL[..ns]),
                            g!(5, Scalar::F, &ALL[..ns])
                        )
                    }
                    _ => {
                        let ofs = if po {
                            format!(",{}", g!(2, Scalar::I, &[0, 1]))
                        } else {
                            ofs
                        };
                        let of = if ofs.is_empty() { "" } else { "Offset" };
                        if shadow {
                            format!("textureGather{of}({tn},{at}{extra}{ofs})")
                        } else {
                            format!(
                                "textureGather{of}({tn},{at}{ofs},{})",
                                operands[i + 1].pick(0)
                            )
                        }
                    }
                };
                let full = if shadow && !matches!(op, 126 | 128) {
                    format!("uvec4(floatBitsToUint({e}))")
                } else {
                    put_tex(ty, e)
                };
                store(&mut translator, &operands[0], &operands[i], &full)?;
            }
            45 | 46 => {
                need(3)?;
                let (tn, d, ty) = translator.tex(operands[2].num[0], None, false)?;
                let (_, nc, ns) = dim(d)?;
                let mut at = g!(1, Scalar::I, &ALL[..nc]);
                if off != [0; 3] {
                    let mut list: Vec<String> = off[..ns].iter().map(|x| x.to_string()).collect();
                    list.resize(nc, "0".into());
                    at = format!(
                        "{at}+{}({})",
                        ["", "int", "ivec2", "ivec3", "ivec4"][nc],
                        list.join(",")
                    );
                }
                let line = if d == 1 {
                    String::new()
                } else if op == 46 {
                    format!(",{}", g!(3, Scalar::I, &[0]))
                } else if matches!(d, 4 | 9) {
                    ",0".into()
                } else {
                    format!(",{}", g!(1, Scalar::I, &[3]))
                };
                store(
                    &mut translator,
                    &operands[0],
                    &operands[2],
                    &put_tex(ty, format!("texelFetch({tn},{at}{line})")),
                )?;
            }
            108 => {
                need(4)?;
                let (tn, d, _) =
                    translator.tex(operands[2].num[0], Some(operands[3].num[0]), false)?;
                let at = g!(1, Scalar::F, &ALL[..dim(d)?.2]);
                store(
                    &mut translator,
                    &operands[0],
                    &operands[2],
                    &format!("floatBitsToUint(vec4(textureQueryLod({tn},{at}),0.0,0.0))"),
                )?;
            }
            61 => {
                need(3)?;
                let line = g!(1, Scalar::I, &[0]);
                let (tn, d, img) = if operands[2].kind == 30 {
                    let n = operands[2].num[0];
                    let Some(Res::Tex { dim, .. }) = translator.uav.get(&n) else {
                        return Err("unknown texture".into());
                    };
                    (format!("u{n}"), *dim, true)
                } else {
                    let x = translator.tex(operands[2].num[0], None, false)?;
                    (x.0, x.1, false)
                };
                let n = match d {
                    1 | 2 => 1,
                    3 | 4 | 6 | 7 => 2,
                    _ => 3,
                };
                let text = if img {
                    format!("imageSize({tn})")
                } else if matches!(d, 1 | 4 | 9) {
                    format!("textureSize({tn})")
                } else {
                    format!("textureSize({tn},{line})")
                };
                let lv = if img || matches!(d, 1 | 4 | 9) {
                    "1".into()
                } else {
                    format!("textureQueryLevels({tn})")
                };
                let value = format!(
                    "uvec4({text}{})",
                    [",0,0,", ",0,", ","][n - 1].to_string() + &lv
                );
                let full = match k >> 11 & 3 {
                    2 => value,
                    1 => format!("floatBitsToUint(vec4(1.0/vec3({value}.xyz),float({lv})))"),
                    _ => format!("floatBitsToUint(vec4({value}))"),
                };
                store(&mut translator, &operands[0], &operands[2], &full)?;
            }
            111 => {
                need(2)?;
                let e = if operands[1].kind == 7 {
                    let x = translator.tex(operands[1].num[0], None, false)?;
                    format!("textureSamples({})", x.0)
                } else {
                    "gl_NumSamples".into()
                };
                let full = if k >> 11 & 3 == 2 {
                    format!("uvec4({e},0,0,0)")
                } else {
                    format!("floatBitsToUint(vec4({e},0,0,0))")
                };
                store(
                    &mut translator,
                    &operands[0],
                    &Operand {
                        comps: 4,
                        sel: 1,
                        bits: 0xe4,
                        ..Default::default()
                    },
                    &full,
                )?;
            }
            110 => {
                let e = "vec2(0.0)";
                let m = operands[0].mask().len().min(2);
                translator.put(
                    &operands[0],
                    Scalar::F,
                    false,
                    if m == 1 { "0.0" } else { e },
                )?;
            }

            121 => {
                need(2)?;
                let number = operands[1].num[0];
                let resource = if operands[1].kind == 7 {
                    translator.res.get(&number)
                } else {
                    translator.uav.get(&number)
                }
                .cloned()
                .ok_or("unknown buffer")?;
                let name = format!("{}{number}", if operands[1].kind == 7 { "t" } else { "u" });
                let e = match resource {
                    Res::Raw => format!("uint({name}.length())*4u"),
                    Res::Struct(s) => format!("uint({name}.length())/{}u", s / 4),
                    Res::Tex { .. } if operands[1].kind == 30 => format!("uint(imageSize({name}))"),
                    _ => {
                        let x = translator.tex(number, None, false)?;
                        format!("uint(textureSize({}))", x.0)
                    }
                };
                let e = fillu(&operands[0], e);
                translator.put(&operands[0], Scalar::U, false, &e)?;
            }
            165 | 167 => {
                let i = if op == 165 { 2 } else { 3 };
                need(i + 1)?;
                let x = g!(1, Scalar::U, &[0]);
                let y = if op == 167 {
                    Some(g!(2, Scalar::U, &[0]))
                } else {
                    None
                };
                let (name, w) = translator.word(&operands[i], &x, y.as_deref())?;
                let j = translator.next_temp;
                translator.next_temp += 1;
                line!("uint w{j}={w};");
                let mask: Vec<_> = operands[0]
                    .mask()
                    .iter()
                    .map(|m| format!("{name}[w{j}+{}u]", operands[i].pick(*m)))
                    .collect();
                let e = if mask.len() == 1 {
                    mask[0].clone()
                } else {
                    format!("uvec{}({})", mask.len(), mask.join(","))
                };
                translator.put(&operands[0], Scalar::U, false, &e)?;
            }
            166 | 168 => {
                let i = if op == 166 { 2 } else { 3 };
                need(i + 1)?;
                let x = g!(1, Scalar::U, &[0]);
                let y = if op == 168 {
                    Some(g!(2, Scalar::U, &[0]))
                } else {
                    None
                };
                let (name, w) = translator.word(&operands[0], &x, y.as_deref())?;
                let j = translator.next_temp;
                translator.next_temp += 1;
                line!("uint w{j}={w};");
                for m in operands[0].mask() {
                    let e = g!(i, Scalar::U, &[m]);
                    line!("{name}[w{j}+{m}u]={e};");
                }
            }
            163 => {
                need(3)?;
                let number = operands[2].num[0];
                let Some(Res::Tex { dim: d, ty }) = translator.uav.get(&number).cloned() else {
                    return Err("unknown texture".into());
                };
                let at = g!(1, Scalar::I, &ALL[..dim(d)?.1]);
                store(
                    &mut translator,
                    &operands[0],
                    &operands[2],
                    &put_tex(ty, format!("imageLoad(u{number},{at})")),
                )?;
            }
            164 => {
                need(3)?;
                let number = operands[0].num[0];
                let Some(Res::Tex { dim: d, ty }) = translator.uav.get(&number).cloned() else {
                    return Err("unknown texture".into());
                };
                let at = g!(1, Scalar::I, &ALL[..dim(d)?.1]);
                let value = g!(
                    2,
                    match ty {
                        3 => Scalar::I,
                        4 => Scalar::U,
                        _ => Scalar::F,
                    },
                    &ALL
                );
                line!("imageStore(u{number},{at},{value});");
            }
            178 | 179 => {
                need(2)?;
                let n = operands[1].num[0];
                let e = if op == 178 {
                    format!("atomicAdd(n{n},1u)")
                } else {
                    format!("(atomicAdd(n{n},~0u)-1u)")
                };
                let e = fillu(&operands[0], e);
                translator.put(&operands[0], Scalar::U, false, &e)?;
            }
            169..=177 | 180..=189 => {
                let r = if op >= 180 { 1 } else { 0 };
                need(r + 3)?;
                let f = match op {
                    169 | 181 => "And",
                    170 | 182 => "Or",
                    171 | 183 => "Xor",
                    172 | 185 => "CompSwap",
                    173 | 180 => "Add",
                    174 | 176 | 186 | 188 => "Max",
                    175 | 177 | 187 | 189 => "Min",
                    _ => "Exchange",
                };
                let signed = matches!(op, 174 | 175 | 186 | 187);
                let number = operands[r].num[0];
                let val: Vec<String> = (r + 2..operands.len())
                    .map(|i| translator.get(&operands[i], Scalar::U, &[0]))
                    .collect::<Fallible<_>>()?;
                let tex = if operands[r].kind == 30 {
                    translator.uav.get(&number).cloned()
                } else {
                    None
                };
                let e = if let Some(Res::Tex { dim: d, ty }) = tex {
                    let at = g!(r + 1, Scalar::I, &ALL[..dim(d)?.1]);
                    let list: Vec<_> = val
                        .iter()
                        .map(|value| {
                            if ty == 3 {
                                format!("int({value})")
                            } else {
                                value.clone()
                            }
                        })
                        .collect();
                    format!("uint(imageAtomic{f}(u{number},{at},{}))", list.join(","))
                } else {
                    let st = if operands[r].kind == 31 {
                        translator.tgsm.get(&number).copied().unwrap_or(0) > 0
                    } else {
                        matches!(tex, Some(Res::Struct(_)))
                    };
                    let (x, y) = (
                        g!(r + 1, Scalar::U, &[0]),
                        if st {
                            Some(g!(r + 1, Scalar::U, &[1]))
                        } else {
                            None
                        },
                    );
                    let (nm, w) = translator.word(&operands[r], &x, y.as_deref())?;
                    if signed {
                        format!("signed{f}({nm}[{w}],{})", val[0])
                    } else {
                        format!("atomic{f}({nm}[{w}],{})", val.join(","))
                    }
                };
                let e = if e.starts_with("signed") {
                    let (nm, value) = e[e.find('(').unwrap() + 1..e.len() - 1]
                        .rsplit_once("],")
                        .unwrap();
                    let j = translator.next_temp;
                    translator.next_temp += 1;
                    line!(
                        "uint \
                         a{j}={nm}];while(true){{uint q=atomicCompSwap({nm}],a{j},uint({}(int(a{j}),int({value}))));if(q==a{j})break;a{j}=q;}}",
                        f.to_lowercase()
                    );
                    format!("a{j}")
                } else {
                    e
                };
                if r == 1 {
                    let e = fillu(&operands[0], e);
                    translator.put(&operands[0], Scalar::U, false, &e)?;
                } else if !e.starts_with('a') || e.contains('(') {
                    line!("{e};");
                }
            }
            _ => return Err(format!("shader instruction {op}")),
        }
        p = end;
    }

    let mut head = String::new();
    let mut start = String::new();
    let mut outs_ = String::new();
    let mut seen = vec![];
    let float = |m: u8, e: &str| {
        let n = m.count_ones() as usize;
        let text: String = (0..4)
            .filter(|i| m >> i & 1 != 0)
            .map(|i| XYZW[i])
            .collect();
        (n, text, e.to_string())
    };
    let max = |signatures: &[Sig]| {
        signatures
            .iter()
            .filter(|s| s.reg < 64)
            .map(|s| s.reg + 1)
            .max()
            .unwrap_or(1)
    };
    if stage != 5 {
        if stage == 2 {
            writeln!(head, "uvec4 v[{verts}][{}];uvec4 vp[1];", max(&inputs)).unwrap();
        } else {
            writeln!(head, "uvec4 v[{}];", max(&inputs)).unwrap();
        }
        writeln!(head, "uvec4 o[{}];uvec4 oDepth;uvec4 oCover;", max(&outs)).unwrap();
    }
    for input in &inputs {
        if input.reg >= 64 {
            continue;
        }
        let (_, message, _) = float(input.mask, "");
        let reg = input.reg;
        let sys = match (stage, input.system_value) {
            (0, 6) => "uint(gl_VertexID-gl_BaseVertex)",
            (0, 8) => "uint(gl_InstanceID)",
            (1, 1) => "floatBitsToUint(vec4(gl_FragCoord.xyz,1.0/gl_FragCoord.w))",
            (1, 9) => "(gl_FrontFacing?~0u:0u)",
            (1, 10) => "uint(gl_SampleID)",
            (1, 7) => "uint(gl_PrimitiveID)",
            (1, 4) => "uint(gl_Layer)",
            (1, 5) => "uint(gl_ViewportIndex)",
            _ => "",
        };
        if !sys.is_empty() {
            let e = if input.system_value == 1 {
                format!("{sys}.{message}")
            } else {
                sys.into()
            };
            writeln!(start, "v[{reg}].{message}={e};").unwrap();
            continue;
        }
        match stage {
            0 => {
                let (path, f) = match input.ty {
                    1 => ("u", "vi"),
                    2 => ("i", "uvec4(vi"),
                    _ => ("", "floatBitsToUint(vi"),
                };
                if !seen.contains(&reg) {
                    writeln!(head, "layout(location={reg}) in {path}vec4 vi{reg};").unwrap();
                    seen.push(reg);
                }
                let f = format!("{f}{reg}{}", if f.contains('(') { ")" } else { "" });
                writeln!(start, "v[{reg}].{message}={f}.{message};").unwrap();
            }
            1 => {
                if !seen.contains(&reg) {
                    writeln!(
                        head,
                        "#ifdef OUT{reg}\nlayout(location={reg}) {}in vec4 l{reg};\n#else\nconst vec4 \
                         l{reg}=vec4(0.0);\n#endif",
                        flat.get(reg as usize).unwrap_or(&"")
                    )
                    .unwrap();
                    seen.push(reg);
                }
                writeln!(
                    start,
                    "v[{reg}].{message}=floatBitsToUint(l{reg}).{message};"
                )
                .unwrap();
            }
            2 => {
                if input.system_value == 1 {
                    writeln!(
                        start,
                        "for(int \
                         i=0;i<{verts};i++)v[i][{reg}].{message}=floatBitsToUint(gl_in[i].gl_Position).{message};"
                    )
                    .unwrap();
                } else {
                    if !seen.contains(&reg) {
                        writeln!(
                            head,
                            "#ifdef OUT{reg}\nlayout(location={reg}) in vec4 l{reg}[];\n#endif"
                        )
                        .unwrap();
                        seen.push(reg);
                    }
                    writeln!(
                        start,
                        "#ifdef OUT{reg}\nfor(int \
                         i=0;i<{verts};i++)v[i][{reg}].{message}=floatBitsToUint(l{reg}[i]).{message};\n#endif"
                    )
                    .unwrap();
                }
            }
            _ => {}
        }
    }
    seen.clear();
    let mut clips = 0;
    for out in &outs {
        let reg = out.reg;
        let (n, message, _) = float(out.mask, "");
        if stage == 1 {
            if out.name == "SV_DEPTH"
                || out.name == "SV_DEPTHGREATEREQUAL"
                || out.name == "SV_DEPTHLESSEQUAL"
            {
                outs_.push_str("gl_FragDepth=uintBitsToFloat(oDepth.x);\n");
            } else if out.name == "SV_COVERAGE" {
                outs_.push_str("gl_SampleMask[0]=int(oCover.x);\n");
            } else if reg < 8 {
                let (path, f) = match out.ty {
                    1 => ("u", "o"),
                    2 => ("i", "ivec4(o"),
                    _ => ("", "uintBitsToFloat(o"),
                };
                writeln!(head, "layout(location={reg}) out {path}vec4 c{reg};").unwrap();
                writeln!(
                    outs_,
                    "c{reg}={f}[{reg}]{};",
                    if f.contains('(') { ")" } else { "" }
                )
                .unwrap();
            }
            continue;
        }
        match out.system_value {
            1 => writeln!(outs_, "gl_Position=uintBitsToFloat(o[{reg}]);").unwrap(),
            2 => {
                for letter in message.chars() {
                    writeln!(
                        outs_,
                        "gl_ClipDistance[{clips}]=uintBitsToFloat(o[{reg}].{letter});"
                    )
                    .unwrap();
                    clips += 1;
                }
            }
            4 => writeln!(outs_, "gl_Layer=int(o[{reg}].{message});").unwrap(),
            5 => writeln!(outs_, "gl_ViewportIndex=int(o[{reg}].{message});").unwrap(),
            _ => {
                if n > 0 && !seen.contains(&reg) {
                    writeln!(head, "layout(location={reg}) out vec4 e{reg};").unwrap();
                    writeln!(outs_, "e{reg}=uintBitsToFloat(o[{reg}]);").unwrap();
                    seen.push(reg);
                }
            }
        }
    }
    if clips > 0 {
        writeln!(head, "out float gl_ClipDistance[{clips}];").unwrap();
    }
    let _ = translator.outs;

    let mut names: Vec<String> = translator
        .cbs
        .iter()
        .flat_map(|n| [format!("C{n}"), format!("cb{n}")])
        .collect();
    for slot in &translator.slots {
        match slot {
            Slot::Texture { t, s, .. } => {
                let n = format!("t{t}_{}", s.map_or("n".into(), |s| s.to_string()));
                names.push(format!("{n}c"));
                names.push(n);
            }
            Slot::BufferRead { t, .. } => names.extend([format!("T{t}"), format!("t{t}")]),
            Slot::BufferWrite { u, .. } => names.extend([format!("U{u}"), format!("u{u}")]),
            Slot::Image { u, .. } => names.push(format!("u{u}")),
            Slot::Counter { u, .. } => names.extend([format!("N{u}"), format!("n{u}")]),
        }
    }
    names.sort();
    names.dedup();
    let names: String = names
        .iter()
        .map(|name| {
            format!(
                "#define {name} {name}_{}\n",
                ["vs", "ps", "gs", "", "", "cs"][stage]
            )
        })
        .collect();
    let glsl = format!(
        "{names}uint hibit(int x){{return x<0?~0u:uint(31-x);}}\nuvec2 hibit(ivec2 \
         x){{return uvec2(hibit(x.x),hibit(x.y));}}\n{depth_mode}{head}{}void \
         outs(){{\n{outs_}}}\nvoid body(){{\n{}}}\nvoid main(){{\n{start}body();\n{}}}\n",
        translator.head,
        translator.body,
        if stage == 2 { "" } else { "outs();\n" }
    );
    let (slots, cbs) = (translator.slots, translator.cbs);
    Ok(Shader {
        stage,
        glsl,
        outputs: outs,
        slots,
        cbs,
    })
}

fn store(
    translator: &mut Translator,
    operand: &Operand,
    res: &Operand,
    full: &str,
) -> Fallible<()> {
    if operand.kind == 13 {
        return Ok(());
    }
    let mask: String = operand
        .mask()
        .iter()
        .map(|m| XYZW[if res.sel == 1 { res.pick(*m) } else { *m }])
        .collect();
    let e = format!("({full}).{mask}");
    translator.put(operand, Scalar::U, false, &e)
}
