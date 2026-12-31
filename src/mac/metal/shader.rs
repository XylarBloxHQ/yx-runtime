use std::borrow::Cow;
use std::sync::Arc;

use super::super::air::{self, Dim, Function, Kind, Stage};
use super::desc::*;
use super::pipeline::{disk, Comp, Depth, Pipe};
use super::{resource, *};

const VERTEX_PUSH: u32 = 96;
const PUSH: u32 = 256;

pub struct Own(Vec<Function>, Vec<String>);

enum Source {
    Air(air::Library),
    Own(Own),
}

pub struct Lib {
    src: Source,
    key: u128,
}

unsafe impl Send for Lib {}

unsafe impl Sync for Lib {}

impl Lib {
    fn open(bytes: &[u8]) -> Result<Lib, String> {
        let key = Hash::new().bytes(bytes).end();
        if !bytes.starts_with(b"FBSP") {
            return Ok(Lib {
                src: Source::Air(air::open(bytes)?),
                key,
            });
        }
        let w = |o: usize| {
            bytes
                .get(o..o + 4)
                .map(|x| u32::from_le_bytes(x.try_into().unwrap()) as usize)
                .ok_or("cut off")
        };
        let mut own = Own(vec![], vec![]);
        let mut o = 8;
        for _ in 0..w(4)? {
            let (t, s) = (w(o)?, w(o + 4)?);
            o += 8;
            let text = std::str::from_utf8(bytes.get(o..o + t).ok_or("cut off")?)
                .map_err(|e| e.to_string())?;
            let code = bytes.get(o + t..o + t + s).ok_or("cut off")?;
            o += t + s;
            let (name, mut function) = read(text).ok_or("bad description")?;
            function.spirv = code
                .chunks_exact(4)
                .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
                .collect();
            own.0.push(function);
            own.1.push(name);
        }
        Ok(Lib {
            src: Source::Own(own),
            key,
        })
    }

    fn names(&self) -> Vec<(String, Stage)> {
        match &self.src {
            Source::Air(a) => a.names(),
            Source::Own(owned) => owned
                .1
                .iter()
                .cloned()
                .zip(owned.0.iter().map(|f| f.stage))
                .collect(),
        }
    }

    fn translate(&self, name: &str, options: &air::Options) -> Result<Function, String> {
        match &self.src {
            Source::Air(a) => a.translate(name, options),
            Source::Own(x) => {
                x.1.iter()
                    .zip(&x.0)
                    .position(|(m, f)| {
                        m == name && (options.uniform || !f.buffers.iter().any(|b| b.uniform))
                    })
                    .map(|i| x.0[i].clone())
                    .ok_or("no such function".into())
            }
        }
    }
}

fn write(name: &str, function: &Function) -> String {
    use std::fmt::Write;
    let mut text = format!(
        "n {name}\nS {}\np {}\nl {} {} {}\nd {}\n",
        function.stage as u8,
        function.push_size,
        function.local[0],
        function.local[1],
        function.local[2],
        function.writes_depth as u8
    );
    for buffer in &function.buffers {
        let _ = writeln!(
            text,
            "b {} {} {} {} {} {}",
            buffer.index,
            buffer.push_offset,
            buffer.writes as u8,
            buffer.constant as u8,
            buffer.size,
            buffer.uniform as u8
        );
    }
    for texture in &function.textures {
        let _ = writeln!(
            text,
            "t {} {} {} {} {} {} {} {} {} {}",
            texture.index,
            texture.count,
            texture.binding,
            texture.dim as u8,
            texture.kind as u8,
            texture.array as u8,
            texture.multisample as u8,
            texture.depth as u8,
            texture.storage as u8,
            texture.writes as u8
        );
    }
    for x in &function.samplers {
        let _ = write!(text, "s {} {}", x.index, x.binding);
        if let Some(i) = &x.fixed {
            let _ = write!(
                text,
                " {} {} {} {} {} {} {} {} {} {} {} {}",
                i.min,
                i.mag,
                i.mip,
                i.address[0],
                i.address[1],
                i.address[2],
                i.normalized as u8,
                i.compare,
                i.anisotropy,
                i.lod[0],
                i.lod[1],
                i.border
            );
        }
        text.push('\n');
    }
    for (key, attributes) in [("i", &function.inputs), ("o", &function.outputs)] {
        for a in attributes {
            let _ = writeln!(
                text,
                "{key} {} {} {}",
                a.location, a.kind as u8, a.components
            );
        }
    }
    text
}

fn read(text: &str) -> Option<(String, Function)> {
    let mut name = String::new();
    let mut function = Function {
        stage: Stage::Vertex,
        spirv: vec![],
        buffers: vec![],
        textures: vec![],
        samplers: vec![],
        inputs: vec![],
        outputs: vec![],
        writes_depth: false,
        local: [0; 3],
        push_size: 0,
    };
    let kind = |v: u32| [Kind::Float, Kind::Int, Kind::Uint][v.min(2) as usize];
    for line in text.lines() {
        let (key, rest) = line.split_once(' ')?;
        if key == "n" {
            name = rest.into();
            continue;
        }
        let words: Vec<&str> = rest.split(' ').collect();
        let n: Vec<u32> = words.iter().map(|w| w.parse().unwrap_or(0)).collect();
        let g = |i: usize| n.get(i).copied().unwrap_or(0);
        let on = |i: usize| g(i) != 0;
        match key {
            "S" => {
                function.stage =
                    [Stage::Vertex, Stage::Fragment, Stage::Compute][g(0).min(2) as usize]
            }
            "p" => function.push_size = g(0),
            "l" => function.local = [g(0), g(1), g(2)],
            "d" => function.writes_depth = on(0),
            "b" => function.buffers.push(air::Buffer {
                index: g(0),
                push_offset: g(1),
                writes: on(2),
                constant: on(3),
                size: g(4),
                uniform: on(5),
            }),
            "t" => function.textures.push(air::Texture {
                index: g(0),
                count: g(1),
                binding: g(2),
                dim: [Dim::D1, Dim::D2, Dim::D3, Dim::Cube, Dim::Buffer][g(3).min(4) as usize],
                kind: kind(g(4)),
                array: on(5),
                multisample: on(6),
                depth: on(7),
                storage: on(8),
                writes: on(9),
            }),
            "s" => function.samplers.push(air::Sampler {
                index: g(0),
                binding: g(1),
                fixed: (n.len() > 2).then(|| air::SamplerInfo {
                    min: g(2) as u8,
                    mag: g(3) as u8,
                    mip: g(4) as u8,
                    address: [g(5) as u8, g(6) as u8, g(7) as u8],
                    normalized: on(8),
                    compare: g(9) as u8,
                    anisotropy: g(10) as u8,
                    lod: [
                        words[11].parse().unwrap_or(0.0),
                        words[12].parse().unwrap_or(1000.0),
                    ],
                    border: g(13) as u8,
                }),
            }),
            "i" => function.inputs.push(air::Attribute {
                location: g(0),
                kind: kind(g(1)),
                components: g(2),
            }),
            "o" => function.outputs.push(air::Attribute {
                location: g(0),
                kind: kind(g(1)),
                components: g(2),
            }),
            _ => return None,
        }
    }
    Some((name, function))
}

#[derive(Clone)]
pub struct Layout {
    pub bufs: u32,
    pub wbufs: u32,
    pub smps: u32,
    pub snear: u32,
    pub texs: u128,
    pub near: u128,
    pub stores: u128,
    pub wtexs: u128,
    pub bpos: [u8; 31],
    pub spos: [u8; 16],
    pub tpos: [u8; 128],
    pub table: u8,
    pub far: (u128, u32),
    pub over: Vec<(u8, u8)>,
}

impl Default for Layout {
    fn default() -> Self {
        Layout {
            bufs: 0,
            wbufs: 0,
            smps: 0,
            snear: 0,
            texs: 0,
            near: 0,
            stores: 0,
            wtexs: 0,
            bpos: [0; 31],
            spos: [0; 16],
            tpos: [0; 128],
            table: 0,
            far: (0, 0),
            over: vec![],
        }
    }
}

fn lay(
    function: &Function,
) -> Result<(Layout, Vec<vk::DescriptorSetAndBindingMappingEXT>), String> {
    let h = &gpu().heaps;
    let (size, ssize) = (h.size, h.sampler_size);
    let (base, limit) = match function.stage {
        Stage::Vertex => (0, VERTEX_PUSH),
        Stage::Fragment => (VERTEX_PUSH, PUSH),
        _ => (0, PUSH),
    };
    let set = (function.stage == Stage::Fragment) as u32;
    if function.push_size > limit {
        return Err(format!(
            "a shader with {} buffers is not possible yet",
            function.buffers.len()
        ));
    }
    let mut layout = Layout::default();
    let mut mappings = vec![];
    let mut at_ = function.push_size.max(base).next_multiple_of(4);
    let mut map = |binding, count, source, d: [u32; 5]| {
        let mut data = vk::MappingData::default();
        data.0[..5].copy_from_slice(&d);
        mappings.push(vk::DescriptorSetAndBindingMappingEXT {
            set,
            binding,
            count,
            mask: 0x7fff_ffff,
            source,
            data,
            ..Default::default()
        });
    };
    for buffer in &function.buffers {
        if buffer.index > 30 {
            return Err(format!("buffer {}", buffer.index));
        }
        layout.bufs |= 1 << buffer.index;
        if buffer.writes {
            layout.wbufs |= 1 << buffer.index;
        }
        layout.bpos[buffer.index as usize] = (buffer.push_offset / 4) as u8;
        if buffer.uniform {
            map(64 + buffer.index, 1, 6, [buffer.push_offset, 0, 0, 0, 0]);
        }
    }
    let single = function.textures.iter().filter(|t| t.count <= 1).count()
        + function
            .samplers
            .iter()
            .filter(|s| s.fixed.is_none())
            .count();
    let mut room = ((limit - at_) / 4) as usize;
    let far = single > room || function.textures.iter().any(|t| t.count > 1);
    if far {
        at_ = at_.next_multiple_of(8).max(8);
        if at_ + 8 > limit {
            return Err("too many resources".into());
        }
        layout.table = (at_ / 4) as u8;
        at_ += 8;
        room = ((limit - at_) / 4) as usize;
    }
    for sampler in &function.samplers {
        if sampler.index > 15 && sampler.fixed.is_none() {
            return Err(format!("sampler {}", sampler.index));
        }
        if let Some(i) = &sampler.fixed {
            let n = unsafe {
                resource::sampler(&SampDesc {
                    min: i.min as usize,
                    mag: i.mag as usize,
                    mip: i.mip as usize,
                    wrap_s: i.address[0] as usize,
                    wrap_t: i.address[1] as usize,
                    wrap_r: i.address[2] as usize,
                    aniso: i.anisotropy as usize,
                    border: i.border as usize,
                    normal: i.normalized as u8,
                    lod: i.lod,
                    compare: i.compare as usize,
                    ..Default::default()
                })
            };
            map(sampler.binding, 1, 0, [n * ssize, ssize, 0, 0, 0]);
            continue;
        }
        let bit = 1 << sampler.index;
        layout.smps |= bit;
        if room > 0 {
            room -= 1;
            layout.snear |= bit;
            layout.spos[sampler.index as usize] = (at_ / 4) as u8;
            map(sampler.binding, 1, 1, [0, at_, ssize, ssize, 0]);
            at_ += 4;
        } else {
            layout.far.1 |= bit;
            map(
                sampler.binding,
                1,
                2,
                [
                    0,
                    layout.table as u32 * 4,
                    layout.over.len() as u32 * 4,
                    ssize,
                    ssize,
                ],
            );
            layout.over.push((2, sampler.index as u8));
        }
    }
    for texture in &function.textures {
        let count = texture.count.max(1);
        if texture.index + count > 128 {
            return Err(format!("texture {}", texture.index));
        }
        for k in texture.index..texture.index + count {
            let bit = 1u128 << k;
            layout.texs |= bit;
            if texture.storage {
                layout.stores |= bit;
            }
            if texture.writes {
                layout.wtexs |= bit;
            }
        }
        if count == 1 && room > 0 {
            room -= 1;
            layout.near |= 1 << texture.index;
            layout.tpos[texture.index as usize] = (at_ / 4) as u8;
            map(texture.binding, 1, 1, [0, at_, size, size, 0]);
            at_ += 4;
        } else {
            map(
                texture.binding,
                1,
                if count > 1 { 3 } else { 2 },
                [
                    0,
                    layout.table as u32 * 4,
                    layout.over.len() as u32 * 4,
                    size,
                    if count > 1 { 0 } else { size },
                ],
            );
            for k in texture.index..texture.index + count {
                layout.far.0 |= 1u128 << k;
                layout.over.push((texture.storage as u8, k as u8));
            }
        }
    }
    Ok((layout, mappings))
}

const MADE_BY: u64 = sum(
    sum(
        sum(
            sum(
                sum(
                    sum(
                        sum(
                            sum(
                                sum(
                                    sum(
                                        sum(
                                            sum(START, include_bytes!("shader.rs")),
                                            include_bytes!("classic.rs"),
                                        ),
                                        include_bytes!("../air/bits.rs"),
                                    ),
                                    include_bytes!("../air/calls.rs"),
                                ),
                                include_bytes!("../air/emit.rs"),
                            ),
                            include_bytes!("../air/entry.rs"),
                        ),
                        include_bytes!("../air/flow.rs"),
                    ),
                    include_bytes!("../air/ir.rs"),
                ),
                include_bytes!("../air/mod.rs"),
            ),
            include_bytes!("../air/msl.rs"),
        ),
        include_bytes!("../air/spv.rs"),
    ),
    include_bytes!("pipeline.rs"),
);

pub struct Code {
    pub function: Function,
    pub lay: Layout,
    pub maps: Vec<vk::DescriptorSetAndBindingMappingEXT>,
    pub key: u128,
    lib: Arc<Lib>,
    pub name: String,
    opts: air::Options,
    spirv: OnceLock<Result<Vec<u32>, String>>,
}

unsafe impl Send for Code {}

unsafe impl Sync for Code {}

impl Code {
    fn new(
        lib: &Arc<Lib>,
        name: &str,
        stage: Stage,
        constants: &[(u32, Vec<u8>)],
    ) -> Result<Code, String> {
        let opts = air::Options {
            push_base: if stage == Stage::Fragment {
                VERTEX_PUSH
            } else {
                0
            },
            constants: constants.to_vec(),
            uniform: gpu().heaps.classic.is_none(),
        };
        let mut h = Hash::new()
            .bytes(&MADE_BY.to_le_bytes())
            .bytes(&lib.key.to_le_bytes())
            .bytes(name.as_bytes());
        for (i, v) in constants {
            h = h.bytes(&i.to_le_bytes()).bytes(v);
        }
        let key = h.end();
        let spirv = OnceLock::new();
        let function = match disk()
            .get(key)
            .and_then(|b| read(std::str::from_utf8(&b).ok()?))
        {
            Some(f) => f.1,
            None => {
                let mut f = lib.translate(name, &opts)?;
                let code = std::mem::take(&mut f.spirv);
                disk().put(key, write(name, &f).into_bytes());
                let _ = spirv.set(Ok(code));
                f
            }
        };
        let (lay, maps) = lay(&function).map_err(|e| format!("{name}: {e}"))?;

        let key = if maps.iter().any(|m| m.source == 0) {
            maps.iter()
                .filter(|m| m.source == 0)
                .fold(Hash::new().bytes(&key.to_le_bytes()), |h, m| {
                    h.bytes(raw(&[m.binding, m.data.0[0]]))
                })
                .end()
        } else {
            key
        };
        Ok(Code {
            function: function,
            lay,
            maps,
            key,
            lib: lib.clone(),
            name: name.into(),
            opts,
            spirv,
        })
    }

    fn spirv(&self) -> Result<&Vec<u32>, String> {
        self.spirv
            .get_or_init(|| self.lib.translate(&self.name, &self.opts).map(|f| f.spirv))
            .as_ref()
            .map_err(|e| e.clone())
    }

    pub fn last(&self) -> Result<Cow<'_, [u32]>, String> {
        let spirv = self.spirv()?;
        if gpu().heaps.classic.is_none() {
            return Ok(Cow::Borrowed(spirv));
        }
        super::classic::rewrite(spirv, &self.maps)
            .map(Cow::Owned)
            .map_err(|e| format!("{}: {e}", self.name))
    }

    pub fn content(&self, h: Hash) -> Result<Hash, String> {
        Ok(self.maps.iter().fold(h.bytes(raw(&self.last()?)), |h, m| {
            h.bytes(raw(&[m.set, m.binding, m.count, m.mask, m.source]))
                .bytes(raw(&m.data.0))
        }))
    }
}

pub struct Func {
    lib: Option<Arc<Lib>>,
    name: String,
    stage: Stage,
    constants: Vec<(u32, Vec<u8>)>,
    code: OnceLock<Result<Arc<Code>, String>>,
    label: Obj,
}

impl Default for Func {
    fn default() -> Self {
        Func {
            lib: None,
            name: String::new(),
            stage: Stage::Vertex,
            constants: vec![],
            code: OnceLock::new(),
            label: Obj(0),
        }
    }
}

impl Func {
    pub unsafe fn code(f: Id) -> Result<Arc<Code>, String> {
        let function = &*data_of::<Func>(f);
        function
            .code
            .get_or_init(|| {
                Code::new(
                    function.lib.as_ref().ok_or("no library")?,
                    &function.name,
                    function.stage,
                    &function.constants,
                )
                .map(Arc::new)
            })
            .clone()
    }
}

#[derive(Default)]
pub struct Library {
    lib: Option<Arc<Lib>>,
    label: Obj,
}

pub unsafe fn library(bytes: &[u8], err: *mut Id) -> Id {
    match Lib::open(bytes) {
        Ok(lib) => make(
            "YXMetalLibrary",
            Library {
                lib: Some(Arc::new(lib)),
                label: Obj(0),
            },
        ),
        Err(e) => {
            error(err, &format!("this shader library cannot be used: {e}"));
            0
        }
    }
}

pub unsafe fn from_text(text: &str, err: *mut Id) -> Id {
    match air::compile(text) {
        Ok(library) => make(
            "YXMetalLibrary",
            Library {
                lib: Some(Arc::new(Lib {
                    src: Source::Air(library),
                    key: Hash::new().bytes(b"text").bytes(text.as_bytes()).end(),
                })),
                label: Obj(0),
            },
        ),
        Err(e) => {
            eprintln!("yx: Metal source text: {e}");
            error(err, &e);
            0
        }
    }
}

unsafe fn function(me: Id, name: Id, values: Id) -> Id {
    let lib = (*data_of::<Library>(me)).lib.clone().unwrap();
    let n = text(name);
    let Some((_, stage)) = lib.names().into_iter().find(|x| x.0 == n) else {
        return 0;
    };
    let mut constants = vec![];
    if values != 0 {
        let known = match &lib.src {
            Source::Air(a) => a.constants(&n),
            _ => vec![],
        };
        for (i, name, bytes) in &(*data_of::<Constants>(values)).0 {
            if name.is_empty() {
                constants.push((*i, bytes.clone()));
            } else if let Some(k) = known.iter().find(|k| k.1 == *name) {
                constants.push((k.0, bytes.clone()));
            }
        }
        constants.sort();
    }
    make(
        "YXMetalFunction",
        Func {
            lib: Some(lib),
            name: n,
            stage,
            constants,
            code: OnceLock::new(),
            label: Obj(0),
        },
    )
}

crate::classes! {
    class YXMetalLibrary: NSObject [Library] {
        - "device" "@@:"
        fn(me: Id, s: Sel) -> Id {
            device::object()
        }

        - "label" "@@:"
        fn(me: Id, s: Sel) -> Id {
            (*data_of::<Library>(me)).label.0
        }

        - "setLabel:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {
            (*data_of::<Library>(me)).label = Obj(msg!(v, "copyWithZone:", (usize) -> Id, 0));
        }

        - "functionNames" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let names: Vec<Id> = (*data_of::<Library>(me))
                .lib
                .as_ref()
                .unwrap()
                .names()
                .iter()
                .map(|n| string(&n.0))
                .collect();
            msg!(
                class("NSArray"),
                "arrayWithObjects:count:",
                (*const Id, usize) -> Id,
                names.as_ptr(),
                names.len()
            )
        }

        - "newFunctionWithName:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            function(me, n, 0)
        }

        - "newFunctionWithName:constantValues:error:" "@@:@@^@"
        fn(me: Id, s: Sel, n: Id, v: Id, e: *mut Id) -> Id {
            let f = function(me, n, v);
            if f == 0 {
                error(e, &format!("there is no function {}", text(n)));
            }
            f
        }

        - "newFunctionWithName:constantValues:completionHandler:" "v@:@@@?"
        fn(me: Id, s: Sel, n: Id, v: Id, b: Id) {
            let mut e = 0;
            let object = msg!(
                me,
                "newFunctionWithName:constantValues:error:",
                (Id, Id, *mut Id) -> Id,
                n,
                v,
                &mut e
            );
            call_block!(b, (Id, Id) -> (), object, e);
            objc_release(object);
        }

        - "type" "q@:"
        fn(me: Id, s: Sel) -> usize {
            0
        }
    }

    class YXMetalFunction: NSObject [Func] {
        - "device" "@@:"
        fn(me: Id, s: Sel) -> Id {
            device::object()
        }

        - "label" "@@:"
        fn(me: Id, s: Sel) -> Id {
            (*data_of::<Func>(me)).label.0
        }

        - "setLabel:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {
            (*data_of::<Func>(me)).label = Obj(msg!(v, "copyWithZone:", (usize) -> Id, 0));
        }

        - "name" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&(*data_of::<Func>(me)).name)
        }

        - "functionType" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            match (*data_of::<Func>(me)).stage {
                Stage::Vertex => 1,
                Stage::Fragment => 2,
                _ => 3,
            }
        }

        - "options" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            0
        }

        - "patchType" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            0
        }

        - "patchControlPointCount" "q@:"
        fn(me: Id, s: Sel) -> isize {
            -1
        }

        - "newArgumentEncoderWithBufferIndex:" "@@:Q"
        fn(me: Id, s: Sel, i: usize) -> Id {
            once!("argument buffers are not written yet");
            0
        }
    }

    class YXMetalRenderPipeline: NSObject [Pipe] {
        - "device" "@@:"
        fn(me: Id, s: Sel) -> Id {
            device::object()
        }

        - "label" "@@:"
        fn(me: Id, s: Sel) -> Id {
            (*data_of::<Pipe>(me)).label.0
        }

        - "maxTotalThreadsPerThreadgroup" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            0
        }

        - "threadgroupSizeMatchesTileSize" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "supportIndirectCommandBuffers" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }
    }

    class YXMetalComputePipeline: NSObject [Comp] {
        - "device" "@@:"
        fn(me: Id, s: Sel) -> Id {
            device::object()
        }

        - "label" "@@:"
        fn(me: Id, s: Sel) -> Id {
            (*data_of::<Comp>(me)).label.0
        }

        - "maxTotalThreadsPerThreadgroup" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            gpu().limits.invocations as usize
        }

        - "threadExecutionWidth" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            32
        }

        - "staticThreadgroupMemoryLength" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            0
        }

        - "supportIndirectCommandBuffers" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }
    }

    class YXMetalDepthStencil: NSObject [Depth] {
        - "device" "@@:"
        fn(me: Id, s: Sel) -> Id {
            device::object()
        }

        - "label" "@@:"
        fn(me: Id, s: Sel) -> Id {
            (*data_of::<Depth>(me)).label.0
        }
    }
}
