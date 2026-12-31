#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Vertex,
    Fragment,
    Compute,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dim {
    D1,
    D2,
    D3,
    Cube,
    Buffer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Float,
    Int,
    Uint,
}

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub push_base: u32,
    pub constants: Vec<(u32, Vec<u8>)>,
    pub uniform: bool,
}

#[derive(Clone, Debug)]
pub struct Buffer {
    pub index: u32,
    pub push_offset: u32,
    pub writes: bool,
    pub constant: bool,
    pub size: u32,
    pub uniform: bool,
}

#[derive(Clone, Debug)]
pub struct Texture {
    pub index: u32,
    pub count: u32,
    pub binding: u32,
    pub dim: Dim,
    pub kind: Kind,
    pub array: bool,
    pub multisample: bool,
    pub depth: bool,
    pub storage: bool,
    pub writes: bool,
}

#[derive(Clone, Debug)]
pub struct Sampler {
    pub index: u32,
    pub binding: u32,
    pub fixed: Option<SamplerInfo>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SamplerInfo {
    pub min: u8,
    pub mag: u8,
    pub mip: u8,
    pub address: [u8; 3],
    pub normalized: bool,
    pub compare: u8,
    pub anisotropy: u8,
    pub lod: [f32; 2],
    pub border: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Attribute {
    pub location: u32,
    pub kind: Kind,
    pub components: u32,
}

#[derive(Clone, Debug)]
pub struct Function {
    pub stage: Stage,
    pub spirv: Vec<u32>,
    pub buffers: Vec<Buffer>,
    pub textures: Vec<Texture>,
    pub samplers: Vec<Sampler>,
    pub inputs: Vec<Attribute>,
    pub outputs: Vec<Attribute>,
    pub writes_depth: bool,
    pub local: [u32; 3],
    pub push_size: u32,
}

pub(crate) mod bits;
mod calls;
mod emit;
mod entry;
mod flow;
pub(crate) mod ir;
mod msl;
mod spv;

pub use emit::{half, to_half};
use ir::*;
pub use msl::compile;

pub(crate) struct Entry {
    name: String,
    pub(crate) stage: Stage,
    at: usize,
    len: usize,
}

pub struct Library {
    data: Vec<u8>,
    list: Vec<Entry>,
    text: Option<msl::Program>,
}

pub fn open(data: &[u8]) -> Result<Library, String> {
    let bad = || "this is no Metal library, or it is damaged".to_string();
    let w = |o: usize| {
        data.get(o..o + 4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize)
            .ok_or_else(bad)
    };
    let q = |o: usize| {
        data.get(o..o + 8)
            .map(|b| u64::from_le_bytes(b.try_into().unwrap()) as usize)
            .ok_or_else(bad)
    };

    if w(0)? == 0xbeba_fecb {
        let b = |o| w(o).map(|v| (v as u32).swap_bytes() as usize);
        for le in [true, false] {
            for i in 0..(if le { w(4)? } else { b(4)? }).min(64) {
                let o = 8 + i * 20;
                let (a, n) = if le {
                    (w(o + 8)?, w(o + 12)?)
                } else {
                    (b(o + 8)?, b(o + 12)?)
                };
                if let Some(bytes) = data.get(a..a.saturating_add(n)) {
                    if bytes.starts_with(b"MTLB") {
                        return open(bytes);
                    }
                }
            }
        }
        return Err(bad());
    }
    if data.get(..4) != Some(b"MTLB") {
        return Err(bad());
    }
    let (mut o, code) = (q(0x18)?, q(0x48)?);
    let count = w(o)?;
    o += 4;
    let mut list = vec![];
    for _ in 0..count {
        let end = o.checked_add(w(o)?).ok_or_else(bad)?;
        let mut p = o + 4;
        let mut entry = Entry {
            name: String::new(),
            stage: Stage::Compute,
            at: 0,
            len: 0,
        };
        let mut known = false;
        while p + 6 <= end {
            let tag = data.get(p..p + 4).ok_or_else(bad)?;
            if tag == b"ENDT" {
                break;
            }
            let n = u16::from_le_bytes(data.get(p + 4..p + 6).ok_or_else(bad)?.try_into().unwrap())
                as usize;
            let bytes = data.get(p + 6..p + 6 + n).ok_or_else(bad)?;
            match tag {
                b"NAME" => {
                    entry.name =
                        String::from_utf8_lossy(bytes.split(|c| *c == 0).next().unwrap_or(&[]))
                            .into()
                }
                b"TYPE" => {
                    known = true;
                    entry.stage = match bytes.first() {
                        Some(0) => Stage::Vertex,
                        Some(1) => Stage::Fragment,
                        Some(2) => Stage::Compute,
                        _ => {
                            known = false;
                            Stage::Compute
                        }
                    };
                }
                b"OFFT" if n >= 24 => entry.at = code + q(p + 6 + 16)?,
                b"MDSZ" if n >= 8 => entry.len = q(p + 6)?,
                _ => {}
            }
            p += 6 + n;
        }
        if known {
            if data
                .get(entry.at..entry.at.saturating_add(entry.len))
                .is_none()
            {
                return Err(bad());
            }
            list.push(entry);
        }
        o = end;
    }
    Ok(Library {
        data: data.into(),
        list,
        text: None,
    })
}

impl Library {
    pub fn names(&self) -> Vec<(String, Stage)> {
        self.list
            .iter()
            .map(|e| (e.name.clone(), e.stage))
            .collect()
    }

    pub(crate) fn read(&self, name: &str) -> Fallible<(bits::Reader<'_>, &Entry)> {
        let entry = self
            .list
            .iter()
            .find(|e| e.name == name)
            .ok_or_else(|| format!("no shader function called {name}"))?;
        Ok((
            bits::Reader::open(&self.data[entry.at..entry.at + entry.len])?,
            entry,
        ))
    }

    pub fn constants(&self, name: &str) -> Vec<(u32, String, u8)> {
        if self.text.is_some() {
            return vec![];
        }
        self.read(name)
            .map(|(reader, _)| {
                entry::constants(&reader.module)
                    .into_iter()
                    .map(|(i, n, g)| {
                        (
                            i,
                            n,
                            reader.module.layout(reader.module.globals[g].ty).0 as u8,
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn translate(&self, name: &str, options: &Options) -> Result<Function, String> {
        if let Some(program) = &self.text {
            let entry = self
                .list
                .iter()
                .find(|e| e.name == name)
                .ok_or_else(|| format!("no shader function called {name}"))?;
            let mut body = program.bodies[entry.at]
                .clone()
                .ok_or("a function without code")?;
            flow::inline(&mut body, &program.module, |i| {
                program
                    .bodies
                    .get(i)
                    .cloned()
                    .flatten()
                    .ok_or("a function without code".into())
            })?;
            return entry::translate(
                self,
                program.module.clone(),
                body,
                entry.at,
                entry.stage,
                options,
            );
        }
        let (r, e) = self.read(name)?;
        let (m, b, n) = entry::prepare(r, name)?;
        entry::translate(self, m, b, n, e.stage, options)
    }

    fn varyings(&self) -> Fallible<Vec<(String, u32)>> {
        let mut lines: Vec<String> = vec![];
        if let Some(t) = &self.text {
            lines.extend(entry::varyings(&t.module));
        }
        for e in self.list.iter().filter(|_| self.text.is_none()) {
            let r = bits::Reader::open(&self.data[e.at..e.at + e.len])?;
            lines.extend(entry::varyings(&r.module));
        }
        lines.sort();
        lines.dedup();
        let mut taken = [false; 32];
        let mut out = vec![];
        for name in &lines {
            if let Some(k) = entry::locn(name).filter(|k| *k < 32) {
                taken[k as usize] = true;
            }
        }
        for name in lines {
            if entry::locn(&name).is_some() {
                continue;
            }
            let h = name.bytes().fold(0x811c_9dc5u32, |h, c| {
                (h ^ c as u32).wrapping_mul(0x0100_0193)
            });
            let k = (0..32)
                .map(|i| (h % 32 + i) % 32)
                .find(|k| !taken[*k as usize])
                .ok_or("more than 32 varyings in one library")?;
            taken[k as usize] = true;
            out.push((name, k));
        }
        Ok(out)
    }
}
