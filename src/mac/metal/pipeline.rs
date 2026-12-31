use std::borrow::Cow;
use std::sync::Arc;

use super::super::air::{Kind, Stage};
use super::desc::*;
use super::shader::{Code, Func, Layout};
use super::sync::{self, Trash};
use super::*;

unsafe fn stage<R>(
    c: &Code,
    code: bool,
    spec: *const vk::SpecializationInfo,
    f: impl FnOnce(vk::PipelineShaderStageCreateInfo) -> R,
) -> Result<R, String> {
    let classic = gpu().heaps.classic.is_some();
    let cow = if code {
        c.last()?
    } else {
        Cow::Borrowed(&[][..])
    };
    let maps = vk::ShaderDescriptorSetAndBindingMappingInfoEXT {
        count: c.maps.len() as u32,
        mappings: c.maps.as_ptr(),
        ..Default::default()
    };
    let maps = if classic { 0 } else { &raw const maps as usize };
    let info = vk::ShaderModuleCreateInfo {
        next: maps,
        size: cow.len() * 4,
        code: cow.as_ptr(),
        ..Default::default()
    };
    Ok(f(vk::PipelineShaderStageCreateInfo {
        next: if code { &raw const info as usize } else { maps },
        stage: match c.function.stage {
            Stage::Vertex => 1,
            Stage::Fragment => 0x10,
            _ => 0x20,
        },
        name: c"main".as_ptr(),
        spec,
        ..Default::default()
    }))
}

pub struct State {
    vertex: Arc<Code>,
    fragment: Option<Arc<Code>>,
    attrs: Vec<vk::VertexInputAttributeDescription>,
    binds: Vec<vk::VertexInputBindingDescription>,
    divs: Vec<vk::VertexInputBindingDivisorDescription>,
    blends: Vec<vk::PipelineColorBlendAttachmentState>,
    formats: Vec<i32>,
    depth: i32,
    stencil: i32,
    samples: u32,
    a2c: u32,
    a2one: u32,
    discard: u32,
    key: u128,
}

unsafe impl Send for State {}

unsafe impl Sync for State {}

const DYNAMIC: [u32; 19] = [
    1000267003, 1000267004, 1000267000, 1000267001, 1000267002, 1000377004, 1000267006, 1000267007,
    1000267008, 1000267010, 1000267011, 6, 7, 8, 1000377002, 3, 4, 1000455004, 1000455003,
];

const CLIP: u32 = 1000455016;
const HEAP: u64 = 0x10_0000_0000;
const CAPTURE: u64 = 0x8000_0000;

fn made(keep: bool) -> u64 {
    (if gpu().heaps.classic.is_some() {
        0
    } else {
        HEAP
    }) | if keep { CAPTURE } else { 0 }
}

fn first_of(flags: &vk::PipelineCreateFlags2CreateInfo) -> usize {
    if flags.flags == 0 {
        flags.next
    } else {
        flags as *const _ as usize
    }
}

fn layout() -> Handle {
    gpu().heaps.classic.as_ref().map_or(0, |k| k.layout)
}

impl State {
    unsafe fn new(pipe_desc: &PipeDesc) -> Result<State, String> {
        if pipe_desc.vertex.0 == 0 {
            return Err("a pipeline without a vertex function".into());
        }
        let code = Func::code(pipe_desc.vertex.0)?;
        let fs = if pipe_desc.fragment.0 != 0 && pipe_desc.raster != 0 {
            Some(Func::code(pipe_desc.fragment.0)?)
        } else {
            None
        };
        let (mut attrs, mut binds, mut divs) = (vec![], vec![], vec![]);
        if !code.function.inputs.is_empty() {
            if pipe_desc.input.0 == 0 {
                return Err(
                    "the vertex function wants attributes but there is no vertex descriptor".into(),
                );
            }
            let vertex_desc = &*data_of::<VertexDesc>(pipe_desc.input.0);
            for i in &code.function.inputs {
                let attr = vertex_desc.attr(i.location as usize);
                if attr.is_null() || (*attr).format == 0 {
                    return Err(format!("vertex attribute {} is not described", i.location));
                }
                let attribute = &*attr;
                let format = format::vertex(attribute.format, i.kind == Kind::Float);
                if format == 0 || attribute.buffer > 30 {
                    return Err(format!("vertex format {}", attribute.format));
                }
                attrs.push(vk::VertexInputAttributeDescription {
                    location: i.location,
                    binding: attribute.buffer as u32,
                    format,
                    offset: attribute.offset as u32,
                });
                if !binds.iter().any(|b: &vk::VertexInputBindingDescription| {
                    b.binding == attribute.buffer as u32
                }) {
                    let blank = Stream::default();
                    let stream = vertex_desc.stream(attribute.buffer);
                    let s = if stream.is_null() { &blank } else { &*stream };
                    let buffer = attribute.buffer as u32;
                    binds.push(vk::VertexInputBindingDescription {
                        binding: buffer,
                        stride: s.stride as u32,
                        rate: (s.step != 1) as u32,
                    });
                    if s.step > 2 {
                        return Err("tessellation is not written yet".into());
                    }
                    let n = if s.step == 0 { 0 } else { s.rate as u32 };
                    if s.step != 1 && n != 1 {
                        divs.push(vk::VertexInputBindingDivisorDescription {
                            binding: buffer,
                            divisor: n,
                        });
                    }
                }
            }
        }
        let (mut blends, mut formats) = (vec![], vec![]);
        const FACTOR: [u32; 19] = [
            0, 1, 2, 3, 6, 7, 4, 5, 8, 9, 14, 10, 11, 12, 13, 15, 16, 17, 18,
        ];
        let fac = |v: usize| FACTOR[v.min(18)];
        for i in 0..8 {
            let color = pipe_desc.color(i);
            if color.is_null() || (*color).format == 0 {
                formats.push(0);
                blends.push(Default::default());
                continue;
            }
            let blend = &*color;
            let format =
                format::format(blend.format).ok_or(format!("pixel format {}", blend.format))?;
            formats.push(format.vk);
            blends.push(vk::PipelineColorBlendAttachmentState {
                enable: (blend.on != 0 && format.kind == 0) as u32,
                src: fac(blend.src),
                dst: fac(blend.dst),
                op: blend.op.min(4) as u32,
                src_a: fac(blend.asrc),
                dst_a: fac(blend.adst),
                op_a: blend.aop.min(4) as u32,
                mask: (blend.mask as u32 & 15).reverse_bits() >> 28,
            });
        }
        let n = formats.iter().rposition(|f| *f != 0).map_or(0, |i| i + 1);
        formats.truncate(n);
        blends.truncate(n);
        let one = |f: usize| {
            if f == 0 {
                Ok(0)
            } else {
                format::format(f)
                    .map(|f| f.vk)
                    .ok_or(format!("pixel format {f}"))
            }
        };
        let mut state = State {
            vertex: code,
            fragment: fs,
            attrs,
            binds,
            divs,
            blends,
            formats,
            depth: one(pipe_desc.depth)?,
            stencil: one(pipe_desc.stencil)?,
            samples: pipe_desc.samples.max(1) as u32,
            a2c: (pipe_desc.a2c != 0) as u32,
            a2one: (pipe_desc.a2one != 0) as u32,
            discard: (pipe_desc.raster == 0) as u32,
            key: 0,
        };
        state.key = state
            .fixed(
                Hash::new()
                    .bytes(&state.vertex.key.to_le_bytes())
                    .bytes(&state.fragment.as_ref().map_or(0, |f| f.key).to_le_bytes()),
            )
            .end();
        Ok(state)
    }

    fn content(&self) -> Result<Hash, String> {
        let mut h = self.vertex.content(Hash::new())?;
        if let Some(f) = &self.fragment {
            h = f.content(h)?;
        }
        Ok(self.fixed(h))
    }

    fn fixed(&self, h: Hash) -> Hash {
        h.bytes(raw(&self.attrs))
            .bytes(raw(&self.binds))
            .bytes(raw(&self.divs))
            .bytes(raw(&self.blends))
            .bytes(raw(&self.formats))
            .bytes(raw(&[
                self.depth as u32,
                self.stencil as u32,
                self.samples,
                self.a2c,
                self.a2one,
                self.discard,
            ]))
    }

    unsafe fn build(
        &self,
        binaries: Option<&vk::PipelineBinaryInfoKHR>,
        keep: bool,
    ) -> Result<Handle, String> {
        let code = binaries.is_none();
        let null = std::ptr::null();
        let go = |info, f| -> Result<Handle, String> {
            let stages = [info, f];
            let count = 1 + self.fragment.is_some() as u32;
            let n = |l: usize| l as u32;
            let divs = vk::PipelineVertexInputDivisorStateCreateInfo {
                count: n(self.divs.len()),
                divisors: self.divs.as_ptr(),
                ..Default::default()
            };
            let vertex = vk::PipelineVertexInputStateCreateInfo {
                next: if self.divs.is_empty() {
                    0
                } else {
                    &raw const divs as usize
                },
                binding_count: n(self.binds.len()),
                bindings: self.binds.as_ptr(),
                attribute_count: n(self.attrs.len()),
                attributes: self.attrs.as_ptr(),
                ..Default::default()
            };
            let assembly = vk::PipelineInputAssemblyStateCreateInfo {
                topology: 3,
                ..Default::default()
            };
            let viewport = vk::PipelineViewportStateCreateInfo::default();
            let raster = vk::PipelineRasterizationStateCreateInfo {
                discard: self.discard,
                line: 1.0,
                ..Default::default()
            };
            let multisample = vk::PipelineMultisampleStateCreateInfo {
                samples: self.samples,
                alpha_coverage: self.a2c,
                alpha_one: self.a2one,
                ..Default::default()
            };
            let depth = vk::PipelineDepthStencilStateCreateInfo {
                max: 1.0,
                ..Default::default()
            };
            let blend = vk::PipelineColorBlendStateCreateInfo {
                count: n(self.blends.len()),
                attachments: self.blends.as_ptr(),
                ..Default::default()
            };
            let mut states = DYNAMIC.to_vec();
            states.push(CLIP);
            let dynamic = vk::PipelineDynamicStateCreateInfo {
                count: n(states.len()),
                states: states.as_ptr(),
                ..Default::default()
            };
            let rendering = vk::PipelineRenderingCreateInfo {
                next: binaries.map_or(0, |b| b as *const _ as usize),
                count: n(self.formats.len()),
                colors: self.formats.as_ptr(),
                depth: self.depth,
                stencil: self.stencil,
                ..Default::default()
            };
            let flags = vk::PipelineCreateFlags2CreateInfo {
                next: &raw const rendering as usize,
                flags: made(keep),
                ..Default::default()
            };
            let i = vk::GraphicsPipelineCreateInfo {
                next: first_of(&flags),
                stage_count: count,
                stages: stages.as_ptr(),
                vertex: &vertex,
                assembly: &assembly,
                viewport: &viewport,
                raster: &raster,
                multisample: &multisample,
                depth: &depth,
                blend: &blend,
                dynamic: &dynamic,
                layout: layout(),
                base_index: -1,
                ..Default::default()
            };
            let mut p = 0;
            let result = vk::CreateGraphicsPipelines(gpu().dev, 0, 1, &i, 0, &mut p);
            if result == 0 {
                Ok(p)
            } else {
                Err(format!("the driver refused a pipeline ({result})"))
            }
        };
        stage(&self.vertex, code, null, |v| match &self.fragment {
            Some(f) => stage(f, code, null, |f| go(v, f))?,
            None => go(v, Default::default()),
        })?
    }
}

unsafe fn binaries_of(handle: Handle) -> Option<Vec<u8>> {
    let g = gpu();
    let i = vk::PipelineBinaryCreateInfoKHR {
        pipeline: handle,
        ..Default::default()
    };
    let mut info = vk::PipelineBinaryHandlesInfoKHR::default();
    if vk::CreatePipelineBinariesKHR(g.dev, &i, 0, &mut info) != 0 {
        return None;
    }
    let mut h = vec![0; info.count as usize];
    info.binaries = h.as_mut_ptr();
    let result = vk::CreatePipelineBinariesKHR(g.dev, &i, 0, &mut info);
    let mut bytes = (h.len() as u32).to_le_bytes().to_vec();
    let mut ok = result == 0;
    for h in &h {
        let q = vk::PipelineBinaryDataInfoKHR {
            binary: *h,
            ..Default::default()
        };
        let mut key = vk::PipelineBinaryKeyKHR::default();
        let mut n = 0;
        ok &= vk::GetPipelineBinaryDataKHR(g.dev, &q, &mut key, &mut n, 0) == 0;
        let mut data = vec![0u8; n];
        ok &= vk::GetPipelineBinaryDataKHR(g.dev, &q, &mut key, &mut n, data.as_mut_ptr() as usize)
            == 0;
        bytes.extend(key.size.to_le_bytes());
        bytes.extend(key.key);
        bytes.extend((n as u32).to_le_bytes());
        bytes.extend(&data);
        vk::DestroyPipelineBinaryKHR(g.dev, *h, 0);
    }
    vk::ReleaseCapturedPipelineDataKHR(
        g.dev,
        &vk::ReleaseCapturedPipelineDataInfoKHR {
            pipeline: handle,
            ..Default::default()
        },
        0,
    );
    ok.then_some(bytes)
}

unsafe fn from_binaries(
    bytes: &[u8],
    f: impl FnOnce(&vk::PipelineBinaryInfoKHR) -> Result<Handle, String>,
) -> Option<Handle> {
    let w = |o: usize| {
        bytes
            .get(o..o + 4)
            .map(|x| u32::from_le_bytes(x.try_into().unwrap()))
    };
    let count = w(0)?;
    let (mut keys, mut data) = (vec![], vec![]);
    let mut o = 4;
    for _ in 0..count {
        let size = w(o)?;
        keys.push(vk::PipelineBinaryKeyKHR {
            size,
            key: bytes.get(o + 4..o + 36)?.try_into().unwrap(),
            ..Default::default()
        });
        let len = w(o + 36)? as usize;
        let d = bytes.get(o + 40..o + 40 + len)?;
        data.push(vk::PipelineBinaryDataKHR {
            size: len,
            data: d.as_ptr() as usize,
        });
        o += 40 + len;
    }
    let g = gpu();
    let kd = vk::PipelineBinaryKeysAndDataKHR {
        count: count,
        keys: keys.as_ptr(),
        data: data.as_ptr(),
    };
    let mut h = vec![0; count as usize];
    let mut out = vk::PipelineBinaryHandlesInfoKHR {
        count: count,
        binaries: h.as_mut_ptr(),
        ..Default::default()
    };
    let result = vk::CreatePipelineBinariesKHR(
        g.dev,
        &vk::PipelineBinaryCreateInfoKHR {
            data: &kd,
            ..Default::default()
        },
        0,
        &mut out,
    );
    let p = if result == 0 {
        f(&vk::PipelineBinaryInfoKHR {
            count: count,
            binaries: h.as_ptr(),
            ..Default::default()
        })
        .ok()
    } else {
        None
    };
    for h in h {
        if h != 0 {
            vk::DestroyPipelineBinaryKHR(g.dev, h, 0);
        }
    }
    p
}

unsafe fn cached(
    key: u128,
    content: impl Fn() -> Result<Hash, String>,
    build: impl Fn(Option<&vk::PipelineBinaryInfoKHR>, bool) -> Result<Handle, String>,
) -> Result<Handle, String> {
    if !gpu().has.binary {
        return build(None, false);
    }
    let load = |k| {
        disk()
            .get(k)
            .and_then(|b| from_binaries(&b, |i| build(Some(i), false)))
    };
    if let Some(p) = load(key) {
        return Ok(p);
    }

    let what = content()?.end();
    let p = match load(what) {
        Some(p) => p,
        None => {
            let p = build(None, true)?;
            if let Some(b) = binaries_of(p) {
                disk().put(what, b);
            }
            p
        }
    };
    disk().also(key, what);
    Ok(p)
}

pub struct Disk(Mutex<DiskState>);

#[derive(Default)]
struct DiskState {
    map: HashMap<u128, (u64, u32)>,
    files: Option<(std::fs::File, std::fs::File)>,
    end: u64,
}

impl DiskState {
    fn enter(&mut self, k: u128, (at_, count): (u64, u32)) {
        use std::io::Write;
        let mut bytes = k.to_le_bytes().to_vec();
        bytes.extend(at_.to_le_bytes());
        bytes.extend((count as u64).to_le_bytes());
        if let Some((i, _)) = &mut self.files {
            let _ = i.write_all(&bytes);
        }
        self.map.insert(k, (at_, count));
    }
}

pub fn disk() -> &'static Disk {
    static D: OnceLock<Disk> = OnceLock::new();
    D.get_or_init(|| Disk(Mutex::new(Disk::open().unwrap_or_default())))
}

impl Disk {
    fn open() -> Option<DiskState> {
        use std::io::{Read, Write};
        let path = std::env::var_os("YX_CACHE").map(Into::into).or_else(|| {
            Some(std::path::PathBuf::from(std::env::var_os("HOME")?).join(".local/share/yx/cache"))
        })?;
        std::fs::create_dir_all(&path).ok()?;
        let open = |name: &str| {
            std::fs::OpenOptions::new()
                .read(true)
                .append(true)
                .create(true)
                .open(path.join(name))
                .ok()
        };
        let (mut i, data) = (open("metal.index")?, open("metal.data")?);
        let mut head = Hash::new()
            .bytes(&gpu().driver.to_le_bytes())
            .bytes(&driver_key())
            .end()
            .to_le_bytes()
            .to_vec();
        head.extend(*b"yx cache");
        head.extend(BUILT_BY.to_le_bytes());
        let mut bytes = vec![];
        i.read_to_end(&mut bytes).ok()?;
        let mut end = data.metadata().ok()?.len();
        if bytes.get(..32) != Some(&head[..]) || end > 1 << 30 {
            i.set_len(0).ok()?;
            data.set_len(0).ok()?;
            i.write_all(&head).ok()?;
            bytes.clear();
            end = 0;
        }
        let mut map = HashMap::new();
        for e in bytes.get(32..).unwrap_or(&[]).chunks_exact(32) {
            let q = |o: usize| u64::from_le_bytes(e[o..o + 8].try_into().unwrap());
            let (at_, n) = (q(16), q(24));
            if at_ + n <= end {
                map.insert(
                    u128::from_le_bytes(e[..16].try_into().unwrap()),
                    (at_, n as u32),
                );
            }
        }
        Some(DiskState {
            map,
            files: Some((i, data)),
            end,
        })
    }

    pub fn get(&self, k: u128) -> Option<Vec<u8>> {
        use std::os::unix::fs::FileExt;
        let disk_state = self.0.lock().unwrap();
        let (at_, number) = *disk_state.map.get(&k)?;
        let mut bytes = vec![0; number as usize + 8];
        disk_state
            .files
            .as_ref()?
            .1
            .read_exact_at(&mut bytes, at_)
            .ok()?;
        let sum = Hash::new().bytes(&bytes[8..]).end() as u64;
        if bytes[..8] != sum.to_le_bytes() {
            return None;
        }
        bytes.drain(..8);
        Some(bytes)
    }

    pub fn put(&self, k: u128, bytes: Vec<u8>) {
        use std::io::Write;
        let mut disk_state = self.0.lock().unwrap();
        if disk_state.map.contains_key(&k) {
            return;
        }
        let at_ = disk_state.end;
        let number = bytes.len() as u32;
        let Some((_, file)) = &mut disk_state.files else {
            return;
        };
        let mut end = (Hash::new().bytes(&bytes).end() as u64)
            .to_le_bytes()
            .to_vec();
        end.extend(bytes);
        if file.write_all(&end).is_err() {
            disk_state.files = None;
            return;
        }
        disk_state.end += end.len() as u64;
        disk_state.enter(k, (at_, number));
    }

    fn also(&self, k: u128, of: u128) {
        let mut disk_state = self.0.lock().unwrap();
        if !disk_state.map.contains_key(&k) {
            if let Some(e) = disk_state.map.get(&of).copied() {
                disk_state.enter(k, e);
            }
        }
    }
}

const BUILT_BY: u64 = sum(
    sum(START, include_bytes!("pipeline.rs")),
    include_bytes!("device.rs"),
);

fn driver_key() -> [u8; 32] {
    let g = gpu();
    let mut key = vk::PipelineBinaryKeyKHR::default();
    if g.has.binary && g.id >> 32 != 0x10de {
        unsafe {
            vk::GetPipelineKeyKHR(g.dev, std::ptr::null(), &mut key);
        }
    }
    key.key
}

pub struct Work {
    state: State,
    vk: AtomicU64,
    taken: AtomicBool,
}

unsafe impl Send for Work {}

unsafe impl Sync for Work {}

static WORK: (
    Mutex<(std::collections::VecDeque<Arc<Work>>, usize, usize)>,
    Condvar,
    Condvar,
) = (
    Mutex::new((std::collections::VecDeque::new(), 0, 0)),
    Condvar::new(),
    Condvar::new(),
);

impl Drop for Work {
    fn drop(&mut self) {
        let p = *self.vk.get_mut();
        if p != 0 && p != !0 {
            unsafe { sync::trash(Trash::Pipes(vec![p])) }
        }
    }
}

pub const NEVER: Handle = !0;

impl Work {
    #[inline(always)]
    pub fn ready(&self) -> Handle {
        self.vk.load(Acquire)
    }

    pub fn ready_or_hurry(&self) -> Handle {
        let pipeline = self.ready();
        if pipeline == 0 && !self.taken.load(Acquire) {
            let mut waiting = WORK.0.lock().unwrap();
            let place = waiting.0.iter().position(|w| std::ptr::eq(&**w, self));
            if let Some(work) = place.and_then(|place| waiting.0.remove(place)) {
                waiting.0.push_front(work);
            }
        }
        pipeline
    }

    unsafe fn run(&self) {
        if self.taken.swap(true, AcqRel) {
            return;
        }
        let p = cached(
            self.state.key,
            || self.state.content(),
            |b, keep| self.state.build(b, keep),
        )
        .unwrap_or_else(|e| {
            eprintln!("yx: Vulkan: {}: {e}", self.state.vertex.name);
            NEVER
        });
        let _l = WORK.0.lock().unwrap();
        self.vk.store(p, Release);
        WORK.2.notify_all();
    }

    #[cold]
    pub unsafe fn wait(&self) -> Handle {
        self.run();
        let mut l = WORK.0.lock().unwrap();
        while self.vk.load(Acquire) == 0 {
            l = WORK.2.wait(l).unwrap();
        }
        drop(l);
        self.vk.load(Acquire)
    }

    fn queue(self: &Arc<Work>) {
        static MOST: OnceLock<usize> = OnceLock::new();
        let most = *MOST.get_or_init(|| {
            std::thread::available_parallelism()
                .map_or(1, |n| n.get() / 2)
                .clamp(1, 6)
        });
        let mut l = WORK.0.lock().unwrap();
        l.0.push_back(self.clone());
        if l.2 >= l.0.len() {
            WORK.1.notify_one();
            return;
        }
        if l.1 == most {
            return;
        }
        l.1 += 1;
        drop(l);
        sync::thread("Metal pipelines", || {
            extern "C" {
                fn setpriority(w: i32, who: u32, p: i32) -> i32;
            }
            unsafe {
                setpriority(0, 0, 5);
            }
            let mut l = WORK.0.lock().unwrap();
            loop {
                if let Some(w) = l.0.pop_front() {
                    drop(l);
                    if Arc::strong_count(&w) > 1 {
                        unsafe { w.run() }
                    }
                    drop(w);
                    l = WORK.0.lock().unwrap();
                    continue;
                }
                l.2 += 1;
                let (m, t) = WORK
                    .1
                    .wait_timeout(l, std::time::Duration::from_secs(3))
                    .unwrap();
                l = m;
                l.2 -= 1;
                if t.timed_out() && l.0.is_empty() {
                    l.1 -= 1;
                    return;
                }
            }
        });
    }
}

#[derive(Default)]
pub struct Pipe {
    work: Option<Arc<Work>>,
    pub streams: u32,
    pub lay: [Layout; 2],
    pub label: Obj,
}

impl Pipe {
    pub unsafe fn finish(&self) {
        if let Some(work) = &self.work {
            work.wait();
        }
    }

    #[inline(always)]
    pub unsafe fn bind(&self, commands: usize, may_miss: bool) -> bool {
        self.work
            .as_ref()
            .is_some_and(|work| tape::bind_pipeline(commands, work, may_miss))
    }
}

pub unsafe fn pipeline(pipe_desc: &PipeDesc, err: *mut Id) -> Id {
    let state = match State::new(pipe_desc) {
        Ok(s) => s,
        Err(e) => {
            error(err, &e);
            return 0;
        }
    };
    let streams = state.binds.iter().fold(0, |a, b| a | 1 << b.binding);
    let lay = [
        state.vertex.lay.clone(),
        state
            .fragment
            .as_ref()
            .map_or(Layout::default(), |f| f.lay.clone()),
    ];
    let w = Arc::new(Work {
        state: state,
        vk: AtomicU64::new(0),
        taken: AtomicBool::new(false),
    });
    w.queue();
    make(
        "YXMetalRenderPipeline",
        Pipe {
            work: Some(w),
            streams,
            lay,
            label: pipe_desc.label.clone(),
        },
    )
}

#[derive(Default)]
pub struct Comp {
    code: Option<Arc<Code>>,
    pub lay: Layout,
    sizes: Mutex<Vec<([u32; 3], Handle)>>,
    pub label: Obj,
}

impl Drop for Comp {
    fn drop(&mut self) {
        let sizes: Vec<_> = self.sizes.lock().unwrap().iter().map(|x| x.1).collect();
        if !sizes.is_empty() {
            unsafe { sync::trash(Trash::Pipes(sizes)) }
        }
    }
}

impl Comp {
    pub unsafe fn sized(&self, s: [u32; 3]) -> Handle {
        let code = self.code.as_ref().unwrap();
        let s = if code.function.local[0] != 0 {
            code.function.local
        } else {
            s
        };
        let mut sizes = self.sizes.lock().unwrap();
        if let Some(p) = sizes.iter().find(|p| p.0 == s) {
            return p.1;
        }
        let p = match compute(code, s) {
            Ok(p) => p,
            Err(error) => {
                eprintln!("yx: Vulkan: {}: {error}", code.name);
                0
            }
        };
        sizes.push((s, p));
        p
    }
}

unsafe fn compute(code: &Code, s: [u32; 3]) -> Result<Handle, String> {
    let specialization_map_entries: [_; 3] = std::array::from_fn(|i| vk::SpecializationMapEntry {
        id: i as u32,
        offset: i as u32 * 4,
        size: 4,
    });
    let spec = vk::SpecializationInfo {
        count: 3,
        entries: specialization_map_entries.as_ptr(),
        size: 12,
        data: s.as_ptr(),
    };
    let key = Hash::new()
        .bytes(&code.key.to_le_bytes())
        .bytes(raw(&s))
        .end();
    cached(
        key,
        || Ok(code.content(Hash::new())?.bytes(raw(&s))),
        |info, keep| {
            stage(code, info.is_none(), &spec, |st| {
                let flags = vk::PipelineCreateFlags2CreateInfo {
                    next: info.map_or(0, |b| b as *const _ as usize),
                    flags: made(keep),
                    ..Default::default()
                };
                let i = vk::ComputePipelineCreateInfo {
                    next: first_of(&flags),
                    stage: st,
                    layout: layout(),
                    base_index: -1,
                    ..Default::default()
                };
                let mut p = 0;
                let result = vk::CreateComputePipelines(gpu().dev, 0, 1, &i, 0, &mut p);
                if result == 0 {
                    Ok(p)
                } else {
                    Err(format!("the driver refused a compute pipeline ({result})"))
                }
            })?
        },
    )
}

pub unsafe fn compute_pipeline(f: Id, label: Obj, err: *mut Id) -> Id {
    if f == 0 {
        error(err, "a compute pipeline without a function");
        return 0;
    }
    match Func::code(f) {
        Ok(code) => {
            let o = make(
                "YXMetalComputePipeline",
                Comp {
                    lay: code.lay.clone(),
                    code: Some(code.clone()),
                    sizes: Mutex::default(),
                    label,
                },
            );
            if code.function.local[0] != 0 {
                (*data_of::<Comp>(o)).sized(code.function.local);
            }
            o
        }
        Err(e) => {
            error(err, &e);
            0
        }
    }
}

pub struct Depth {
    pub test: u32,
    pub write: u32,
    pub compare: u32,
    pub stencil: u32,
    pub faces: [[u32; 6]; 2],
    pub label: Obj,
}

impl Depth {
    pub const BLANK: Depth = Depth {
        test: 0,
        write: 0,
        compare: 7,
        stencil: 0,
        faces: [[0, 0, 0, 7, !0, !0]; 2],
        label: Obj(0),
    };
}

impl Default for Depth {
    fn default() -> Self {
        Depth::BLANK
    }
}

unsafe impl Sync for Depth {}

pub unsafe fn depth(depth_desc: &DepthDesc) -> Id {
    let face = |object: &Obj| {
        if object.0 == 0 {
            Depth::BLANK.faces[0]
        } else {
            let f = &*data_of::<Face>(object.0);
            [
                f.fail as u32,
                f.pass as u32,
                f.zfail as u32,
                f.compare as u32,
                f.read,
                f.write,
            ]
        }
    };
    let faces = [face(&depth_desc.front), face(&depth_desc.back)];
    let still = |f: &[u32; 6]| f[..4] == [0, 0, 0, 7];
    make(
        "YXMetalDepthStencil",
        Depth {
            test: (depth_desc.compare != 7 || depth_desc.write != 0) as u32,
            write: (depth_desc.write != 0) as u32,
            compare: depth_desc.compare as u32,
            stencil: !faces.iter().all(still) as u32,
            faces,
            label: depth_desc.label.clone(),
        },
    )
}
