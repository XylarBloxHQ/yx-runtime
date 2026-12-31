use super::classic::{Classic, SAMPLERS};
use super::desc::*;
use super::format::*;
use super::memory::{Alloc, Kind};
use super::sync::{self, Trash};
use super::track::{self, Track, GENERAL};
use super::*;

#[derive(Default)]
pub struct Stamps {
    pub read: AtomicU32,
    pub wrote: AtomicU32,
}

impl Stamps {
    #[inline(always)]
    pub fn seen(&self, id: u32) {
        if self.read.load(Relaxed) != id {
            self.read.store(id, Relaxed);
        }
    }
}

#[repr(C)]
#[derive(Default)]
pub struct Buf {
    pub addr: u64,
    pub vk: Handle,
    pub off: u64,
    pub stamps: Stamps,
    pub map: usize,
    pub len: usize,
    opts: usize,
    mem: Alloc,
    pub side: Alloc,
    label: Obj,
    heap: Obj,
    foreign: (Handle, Handle),
    done: usize,
}

fn kind(opts: usize) -> Kind {
    match (opts >> 4 & 15, opts & 1) {
        (0, 0) => Kind::Host,
        (0 | 1, _) => Kind::Bar,
        _ => Kind::Device,
    }
}

pub unsafe fn new_buffer(len: usize, opts: usize) -> Id {
    if len == 0 {
        return 0;
    }
    let two = opts >> 4 & 15 == 1 && !gpu().bar;
    let k = if two { Kind::Device } else { kind(opts) };
    let Some(mem) = memory::buffer(k, len as u64, 256) else {
        return 0;
    };
    let side = if two {
        let Some(buffer) = memory::buffer(Kind::Host, len as u64, 256) else {
            memory::free(mem);
            return 0;
        };
        buffer
    } else {
        Alloc::default()
    };
    let map = if two { side.map() } else { mem.map() };
    if map != 0 && (two || k != Kind::Device) {
        std::ptr::write_bytes(map as *mut u8, 0, len);
    }
    if k == Kind::Device {
        sync::empty(mem);
    }
    fill("YXMetalBuffer", |buffer: &mut Buf| {
        buffer.addr = mem.addr();
        buffer.vk = mem.block_of().buffer;
        buffer.off = mem.off;
        buffer.map = if k == Kind::Device && !two { 0 } else { map };
        buffer.len = len;
        buffer.opts = opts;
        buffer.mem = mem;
        buffer.side = side;
    })
}

pub unsafe fn changed(b: Id, at_: usize, count: usize) {
    let buffer = &*data_of::<Buf>(b);
    if !buffer.side.block.is_null() && at_ < buffer.len {
        sync::changed(
            buffer.mem,
            buffer.side,
            at_ as u64,
            count.min(buffer.len - at_) as u64,
        );
    }
}

impl Drop for Buf {
    fn drop(&mut self) {
        unsafe {
            if self.foreign.0 != 0 {
                sync::trash(Trash::Foreign(
                    self.foreign.0,
                    self.foreign.1,
                    self.done,
                    self.map,
                    self.len,
                ));
            } else if !self.mem.block.is_null() {
                sync::trash(Trash::Mem(self.mem));
                if !self.side.block.is_null() {
                    sync::trash(Trash::Mem(self.side));
                }
            }
            if self.heap.0 != 0 {
                (*data_of::<Heap>(self.heap.0))
                    .used
                    .fetch_sub(self.len.next_multiple_of(256), Relaxed);
            }
        }
    }
}

#[repr(C)]
pub struct Tex {
    slots: u64,
    pub track: *mut Track,
    pub stamps: *const Stamps,
    pub image: Handle,
    pub format: Format,
    pub desc: TexDesc,
    pub level: u32,
    pub layer: u32,
    pub layers: u32,
    pub kind: u32,
    own: Stamps,
    mem: Alloc,
    views: Mutex<Vec<(u32, Handle)>>,
    pub parent: Obj,
    pub buffer: Obj,
    pub boff: usize,
    pub brow: usize,
    label: Obj,
    heap: Obj,
    pub swap: usize,
    size: usize,
    pub texels: bool,
    general: Mutex<u64>,
}

unsafe impl Send for Tex {}

impl Tex {
    pub fn extent(&self, level: usize) -> vk::Extent3D {
        let s = |v: usize| (v >> level).max(1) as u32;
        vk::Extent3D {
            w: s(self.desc.width),
            h: s(self.desc.height),
            d: s(self.desc.depth),
        }
    }

    pub unsafe fn target(&self, level: usize, slice: usize, plane: usize, layers: usize) -> Handle {
        let first = if self.desc.kind == 7 { plane } else { slice } as u32;
        let key = level as u32 | first << 5 | (layers as u32) << 18;
        let mut views = self.views.lock().unwrap();
        if let Some(v) = views.iter().find(|v| v.0 == key) {
            return v.1;
        }
        let info = vk::ImageViewUsageCreateInfo {
            usage: if self.format.aspect & 6 != 0 {
                0x20
            } else {
                0x10
            },
            ..Default::default()
        };
        let mut h = 0;
        let i = vk::ImageViewCreateInfo {
            next: &raw const info as usize,
            image: self.image,
            kind: if layers > 0 { 5 } else { 1 },
            format: self.format.vk,
            range: vk::ImageSubresourceRange {
                aspect: self.format.aspect,
                level: self.level + level as u32,
                levels: 1,
                layer: if self.desc.kind == 7 { 0 } else { self.layer } + first,
                layers: layers.max(1) as u32,
            },
            ..Default::default()
        };
        if vk::CreateImageView(gpu().dev, &i, 0, &mut h) != 0 {
            eprintln!("yx: Metal: no view of a render target");
        }
        views.push((key, h));
        h
    }
}

impl Tex {
    #[inline(always)]
    pub unsafe fn bound(&self) -> u64 {
        if !self.track.is_null() && (*self.track).read_while_drawn_on() {
            return self.in_general();
        }
        self.slots
    }

    #[cold]
    unsafe fn in_general(&self) -> u64 {
        let mut general = self.general.lock().unwrap();
        if *general == 0 && self.slots != 0 {
            let range = vk::ImageSubresourceRange {
                aspect: self.format.aspect,
                level: self.level,
                levels: self.desc.levels as u32,
                layer: self.layer,
                layers: self.layers,
            };
            const ONLY_SAMPLED: u32 = 4;
            *general = describe(
                &self.desc,
                &self.format,
                self.image,
                range,
                ONLY_SAMPLED,
                GENERAL,
            );
        }
        *general
    }
}

impl Drop for Tex {
    fn drop(&mut self) {
        unsafe {
            let views = std::mem::take(&mut *self.views.lock().unwrap())
                .into_iter()
                .map(|v| v.1)
                .collect::<Vec<_>>();
            let own = self.parent.0 == 0 && self.swap == 0;
            let slots = self.slots | *self.general.lock().unwrap() << 32;
            if slots != 0 || !views.is_empty() || own {
                sync::trash(Trash::Tex {
                    image: if own { self.image } else { 0 },
                    views,
                    mem: if own { self.mem } else { Alloc::default() },
                    slots,
                    track: if own {
                        self.track
                    } else {
                        std::ptr::null_mut()
                    },
                });
            }
            if self.heap.0 != 0 {
                (*data_of::<Heap>(self.heap.0))
                    .used
                    .fetch_sub(self.size, Relaxed);
            }
        }
    }
}

const VIEW: [u32; 10] = [0, 4, 1, 5, 1, 3, 6, 2, 5, 1];

fn usage(desc: &TexDesc, format: &Format) -> u32 {
    unsafe {
        let a = abilities(format.vk);
        let u = if desc.usage == 0 { 7 } else { desc.usage };
        let mut value = 3;
        if u & 1 != 0 && a & 1 != 0 {
            value |= 4;
        }
        if u & 0x22 != 0 && a & 2 != 0 {
            value |= 8;
        }
        if u & 4 != 0 {
            if format.aspect & 6 != 0 {
                if a & 0x200 != 0 {
                    value |= 0x20;
                }
            } else if a & 0x80 != 0 {
                value |= 0x10;
            }
        }
        value
    }
}

unsafe fn describe(
    desc: &TexDesc,
    format: &Format,
    image: Handle,
    range: vk::ImageSubresourceRange,
    used: u32,
    layout: u32,
) -> u64 {
    let g = gpu();
    let mut out = 0;
    let s = |k: usize| (desc.swizzle >> (k * 8) & 255) + 1;
    let own = [3, 4, 5, 6];
    for (number, bit) in [(0, 4), (1, 8)] {
        if used & bit == 0 {
            continue;
        }
        let info = vk::ImageViewUsageCreateInfo {
            usage: bit,
            ..Default::default()
        };
        let aspect = if desc.format == 261 || desc.format == 262 {
            4
        } else if range.aspect & 2 != 0 {
            2
        } else {
            range.aspect
        };
        let v = vk::ImageViewCreateInfo {
            next: &raw const info as usize,
            image,
            kind: VIEW[desc.kind],
            format: format.vk,
            swizzle: if number == 0 {
                [s(0), s(1), s(2), s(3)]
            } else {
                own
            },
            range: vk::ImageSubresourceRange {
                aspect,
                levels: if number == 0 { range.levels } else { 1 },
                ..range
            },
            ..Default::default()
        };
        let slot = g.heaps.slot();
        let layout = if number == 0 { layout } else { GENERAL };
        g.heaps.image(slot, 2 + number, &v, layout);
        out |= (slot as u64) << (32 * number);
    }
    out
}

pub unsafe fn image_info(desc: &TexDesc, format: &Format) -> Option<vk::ImageCreateInfo> {
    let limits = &gpu().limits;
    let cube = desc.kind == 5 || desc.kind == 6;
    let kind = match desc.kind {
        0 | 1 => 0,
        7 => 2,
        9 => return None,
        _ => 1,
    };
    let max = match kind {
        0 => limits.dim_1d,
        1 => limits.dim_2d,
        _ => limits.dim_3d,
    } as usize;
    let layers = desc.layers.max(1) * if cube { 6 } else { 1 };
    if desc.width == 0
        || desc.height == 0
        || desc.width.max(desc.height).max(desc.depth) > max
        || layers > limits.layers as usize
        || desc.levels > full_mips(desc.width, desc.height, desc.depth)
        || desc.levels == 0
    {
        return None;
    }
    let mut flags = if cube || desc.kind == 3 && layers % 6 == 0 && desc.width == desc.height {
        0x10
    } else {
        0
    };
    if desc.kind == 7 && desc.usage & 4 != 0 {
        flags |= 0x20;
    }
    if format.twin != 0 || desc.usage & 0x10 != 0 {
        flags |= 8;
    }
    Some(vk::ImageCreateInfo {
        flags,
        kind,
        format: format.vk,
        extent: vk::Extent3D {
            w: desc.width as u32,
            h: desc.height as u32,
            d: desc.depth.max(1) as u32,
        },
        levels: desc.levels as u32,
        layers: layers as u32,
        samples: desc.samples.max(1) as u32,
        usage: usage(desc, format),
        ..Default::default()
    })
}

pub unsafe fn new_texture(desc: &TexDesc) -> Id {
    let g = gpu();
    let Some(f) = format(desc.format).filter(|f| abilities(f.vk) & 1 != 0) else {
        once!(
            "pictures in the pixel format {} are not possible on this card",
            desc.format
        );
        return 0;
    };
    let Some(mut i) = image_info(desc, &f) else {
        once!(
            "a texture of kind {} with {}x{}x{}, {} layers, {} levels is not possible",
            desc.kind,
            desc.width,
            desc.height,
            desc.depth,
            desc.layers,
            desc.levels
        );
        return 0;
    };

    let two = [f.vk, f.twin];
    let list = vk::ImageFormatListCreateInfo {
        count: 2,
        formats: two.as_ptr(),
        ..Default::default()
    };
    if f.twin != 0 && desc.usage & 0x10 == 0 {
        i.next = &raw const list as usize;
    }
    let mut image = 0;
    if vk::CreateImage(g.dev, &i, 0, &mut image) != 0 {
        return 0;
    }
    let Some(mem) = memory::image(image, i.usage & 0x30 != 0) else {
        vk::DestroyImage(g.dev, image, 0);
        return 0;
    };
    let track = if desc.usage & 6 != 0 || desc.usage == 0 {
        Track::new(image, f.aspect, desc, 0)
    } else {
        std::ptr::null_mut()
    };
    let image_subresource_range = vk::ImageSubresourceRange {
        aspect: f.aspect,
        level: 0,
        levels: i.levels,
        layer: 0,
        layers: i.layers,
    };
    sync::fresh(image, f, vk::ImageCreateInfo { next: 0, ..i });
    let layout = track::sampled(track);
    let slots = describe(desc, &f, image, image_subresource_range, i.usage, layout);
    finish(make(
        "YXMetalTexture",
        Tex {
            slots,
            track,
            stamps: std::ptr::null(),
            image,
            format: f,
            desc: desc.clone(),
            level: 0,
            layer: 0,
            layers: i.layers,
            kind: VIEW[desc.kind],
            own: Stamps::default(),
            size: mem.size as usize,
            mem,
            views: Mutex::default(),
            parent: Obj(0),
            buffer: Obj(0),
            boff: 0,
            brow: 0,
            label: Obj(0),
            heap: Obj(0),
            swap: 0,
            texels: false,
            general: Mutex::default(),
        },
    ))
}

unsafe fn finish(object: Id) -> Id {
    let texture = data_of::<Tex>(object);
    if (*texture).stamps.is_null() {
        (*texture).stamps = &raw const (*texture).own;
    }
    object
}

pub unsafe fn swap_texture(
    image: Handle,
    format_: usize,
    w: usize,
    h: usize,
    used: u32,
    swap: usize,
) -> Id {
    let f = format(format_).unwrap();
    let desc = TexDesc {
        format: format_,
        width: w,
        height: h,
        usage: 4 | (used >> 2 & 1) as usize | (used >> 2 & 2) as usize,
        storage: 2,
        ..Default::default()
    };
    let image_subresource_range = vk::ImageSubresourceRange {
        aspect: 1,
        level: 0,
        levels: 1,
        layer: 0,
        layers: 1,
    };
    let track = Track::new(image, f.aspect, &desc, swap);
    let layout = track::sampled(track);
    finish(make(
        "YXMetalTexture",
        Tex {
            slots: describe(&desc, &f, image, image_subresource_range, used, layout),
            track,
            stamps: std::ptr::null(),
            image,
            format: f,
            desc: desc,
            level: 0,
            layer: 0,
            layers: 1,
            kind: 1,
            own: Stamps::default(),
            mem: Alloc::default(),
            size: 0,
            views: Mutex::default(),
            parent: Obj(0),
            buffer: Obj(0),
            boff: 0,
            brow: 0,
            label: Obj(0),
            heap: Obj(0),
            swap,
            texels: false,
            general: Mutex::default(),
        },
    ))
}

pub unsafe fn stand_in(format: usize, w: usize, h: usize, swap: usize) -> (Id, Handle) {
    let texture = new_texture(&TexDesc {
        format,
        width: w,
        height: h,
        usage: 5,
        storage: 2,
        ..Default::default()
    });
    if texture == 0 {
        return (0, 0);
    }
    let tex = &mut *data_of::<Tex>(texture);
    (*tex.track).swap = swap;
    (texture, tex.image)
}

unsafe fn view(me: Id, desc: TexDesc, level: usize, slice: usize) -> Id {
    let texture = &*data_of::<Tex>(me);
    let Some(f) = format(desc.format) else {
        return 0;
    };
    let layers = (desc.layers.max(1)
        * if desc.kind == 5 || desc.kind == 6 {
            6
        } else {
            1
        }) as u32;
    let (level, layer) = (texture.level + level as u32, texture.layer + slice as u32);
    let used = usage(&desc, &f) & usage(&texture.desc, &texture.format);
    let slots = describe(
        &desc,
        &f,
        texture.image,
        vk::ImageSubresourceRange {
            aspect: f.aspect,
            level,
            levels: desc.levels as u32,
            layer,
            layers,
        },
        used,
        track::sampled(texture.track),
    );
    make(
        "YXMetalTexture",
        Tex {
            slots,
            track: texture.track,
            stamps: texture.stamps,
            image: texture.image,
            format: f,
            kind: VIEW[desc.kind],
            desc: desc,
            level,
            layer,
            layers,
            own: Stamps::default(),
            mem: Alloc::default(),
            size: 0,
            views: Mutex::default(),
            parent: Obj::keep(if texture.parent.0 != 0 {
                texture.parent.0
            } else {
                me
            }),
            buffer: Obj(0),
            boff: 0,
            brow: 0,
            label: Obj(0),
            heap: Obj(0),
            swap: texture.swap,
            texels: false,
            general: Mutex::default(),
        },
    )
}

pub unsafe fn place(
    texture: &Tex,
    region: &Region,
    level: usize,
    slice: usize,
) -> (vk::ImageSubresourceLayers, vk::Offset3D, vk::Extent3D) {
    (
        vk::ImageSubresourceLayers {
            aspect: if texture.format.aspect == 6 {
                2
            } else {
                texture.format.aspect
            },
            level: texture.level + level as u32,
            layer: texture.layer + slice as u32,
            layers: 1,
        },
        vk::Offset3D {
            x: region.x as i32,
            y: region.y as i32,
            z: region.z as i32,
        },
        vk::Extent3D {
            w: region.size.w as u32,
            h: region.size.h as u32,
            d: region.size.depth as u32,
        },
    )
}

pub fn pitch(format: &Format, row: usize, picture: usize, size: &Size) -> (u32, u32) {
    let r = if row == 0 || size.h <= format.h as usize && size.depth <= 1 {
        0
    } else {
        (row / format.bytes as usize) as u32 * format.w
    };
    let row = if row == 0 {
        size.w.div_ceil(format.w as usize) * format.bytes as usize
    } else {
        row
    };
    (
        r,
        if picture == 0 || size.depth <= 1 {
            0
        } else {
            (picture / row) as u32 * format.h
        },
    )
}

pub struct Heap {
    desc: HeapDesc,
    used: AtomicUsize,
    label: Obj,
}

impl Default for Heap {
    fn default() -> Self {
        Heap {
            desc: Default::default(),
            used: Default::default(),
            label: Obj(0),
        }
    }
}

pub unsafe fn new_heap(heap_desc: &HeapDesc) -> Id {
    make(
        "YXMetalHeap",
        Heap {
            desc: heap_desc.clone(),
            ..Default::default()
        },
    )
}

unsafe fn take(h: Id, count: usize) -> bool {
    let h = &*data_of::<Heap>(h);
    h.used
        .try_update(Relaxed, Relaxed, |u| {
            (u + count <= h.desc.size).then_some(u + count)
        })
        .is_ok()
}

#[derive(Default)]
pub struct Samp {
    pub slot: u32,
    label: Obj,
}

impl Samp {
    pub fn new(slot: u32, label: Obj) -> Samp {
        Samp { slot, label }
    }
}

pub unsafe fn sampler(desc: &SampDesc) -> u32 {
    let near = |v: usize| (v == 1) as u32;
    let to = |v: usize| [2, 4, 0, 1, 3, 3][v.min(5)];
    let mut i = vk::SamplerCreateInfo {
        mag: near(desc.mag),
        min: near(desc.min),
        mip: (desc.mip == 2) as u32,
        u: to(desc.wrap_s),
        v: to(desc.wrap_t),
        w: to(desc.wrap_r),
        aniso: (desc.aniso > 1) as u32,
        max_aniso: desc.aniso.clamp(1, 16) as f32,
        compare: (desc.compare != 0) as u32,
        op: desc.compare as u32,
        min_lod: desc.lod[0],
        max_lod: desc.lod[1].min(1000.0),
        border: if [desc.wrap_s, desc.wrap_t, desc.wrap_r].contains(&5) {
            desc.border as u32 * 2
        } else {
            0
        },
        ..Default::default()
    };
    if desc.mip == 0 {
        i.min_lod = 0.0;
        i.max_lod = 0.25;
    }
    if desc.normal == 0 {
        i.unnormalized = 1;
        i.min = i.mag;
        i.mip = 0;
        i.min_lod = 0.0;
        i.max_lod = 0.0;
        i.aniso = 0;
        i.compare = 0;
        for a in [&mut i.u, &mut i.v] {
            if *a != 3 {
                *a = 2;
            }
        }
    }
    let key = [
        i.mag
            | i.min << 1
            | i.mip << 2
            | i.u << 3
            | i.v << 6
            | i.w << 9
            | i.aniso << 12
            | i.compare << 13
            | i.op << 14
            | i.border << 17
            | i.unnormalized << 20,
        i.max_aniso.to_bits(),
        i.min_lod.to_bits(),
        i.max_lod.to_bits(),
    ];
    let h = &gpu().heaps;
    let mut samplers = h.samplers.lock().unwrap();
    if let Some(s) = samplers.get(&key) {
        return *s;
    }
    let number = samplers.len() as u32;
    if number >= h.sampler_max {
        once!("more than {number} different samplers");
        return 0;
    }
    if let Some(classic) = &h.classic {
        classic.sampler(number, &i);
        samplers.insert(key, number);
        return number;
    }
    vk::WriteSamplerDescriptorsEXT(
        gpu().dev,
        1,
        &i,
        &vk::HostAddressRangeEXT {
            at: h.smap + (number * h.sampler_size) as usize,
            size: h.sampler_size as usize,
        },
    );
    samplers.insert(key, number);
    number
}

pub struct Heaps {
    pub info: [vk::BindHeapInfoEXT; 2],
    map: usize,
    smap: usize,
    pub size: u32,
    pub sampler_size: u32,
    max: u32,
    sampler_max: u32,
    next: AtomicU32,
    spare: Mutex<Vec<u32>>,
    samplers: Mutex<HashMap<[u32; 4], u32>>,
    pub classic: Option<Classic>,
}

unsafe impl Sync for Heaps {}

impl Heaps {
    pub unsafe fn new(
        properties: &vk::PhysicalDeviceDescriptorHeapPropertiesEXT,
        raw: impl Fn(u64) -> Option<(u64, usize)>,
    ) -> Option<Heaps> {
        let size = properties
            .image_size
            .max(properties.buffer_size)
            .next_multiple_of(
                properties
                    .image_desc_align
                    .max(properties.buffer_desc_align),
            );
        let ssize = properties
            .sampler_size
            .next_multiple_of(properties.sampler_desc_align);
        let max = 65536u64.min((properties.max_resource - properties.resource_reserved) / size);
        let smax = 2048u64.min((properties.max_sampler - properties.sampler_reserved) / ssize);
        let (r, s) = (
            (max * size).next_multiple_of(properties.resource_align),
            (smax * ssize).next_multiple_of(properties.sampler_align),
        );
        let (a, map) = raw(r + properties.resource_reserved)?;
        let (sa, smap) = raw(s + properties.sampler_reserved)?;
        let info = |a, used: u64, more: u64| vk::BindHeapInfoEXT {
            range: vk::DeviceAddressRangeEXT {
                at: a,
                size: used + more,
            },
            reserved: used,
            reserved_size: more,
            ..Default::default()
        };
        Some(Heaps {
            info: [
                info(a, r, properties.resource_reserved),
                info(sa, s, properties.sampler_reserved),
            ],
            map,
            smap,
            size: size as u32,
            sampler_size: ssize as u32,
            max: max as u32,
            sampler_max: smax as u32,
            next: AtomicU32::new(1),
            spare: Mutex::default(),
            samplers: Mutex::default(),
            classic: None,
        })
    }

    pub unsafe fn classic(dev: usize) -> Option<Heaps> {
        let max = 65536;
        Some(Heaps {
            info: Default::default(),
            map: 0,
            smap: 0,
            size: 1,
            sampler_size: 1,
            max,
            sampler_max: SAMPLERS,
            next: AtomicU32::new(1),
            spare: Mutex::default(),
            samplers: Mutex::default(),
            classic: Some(Classic::new(dev, max)?),
        })
    }

    fn slot(&self) -> u32 {
        if let Some(s) = self.spare.lock().unwrap().pop() {
            return s;
        }
        let n = self.next.fetch_add(1, Relaxed);
        if n < self.max {
            n
        } else {
            self.next.store(self.max, Relaxed);
            once!("more than {} textures at once", self.max);
            0
        }
    }

    pub fn give_back(&self, slots: u64) {
        let mut spare = self.spare.lock().unwrap();
        for number in [slots as u32, (slots >> 32) as u32] {
            if number != 0 {
                if let Some(classic) = &self.classic {
                    unsafe {
                        classic.free(number);
                    }
                }
                spare.push(number);
            }
        }
    }

    unsafe fn write(&self, slot: u32, kind: u32, data: usize) {
        if slot == 0 && data != 0 {
            return;
        }
        vk::WriteResourceDescriptorsEXT(
            gpu().dev,
            1,
            &vk::ResourceDescriptorInfoEXT {
                kind,
                data,
                ..Default::default()
            },
            &vk::HostAddressRangeEXT {
                at: self.map + (slot * self.size) as usize,
                size: self.size as usize,
            },
        );
    }

    unsafe fn image(&self, slot: u32, kind: u32, info: &vk::ImageViewCreateInfo, layout: u32) {
        if slot == 0 {
            return;
        }
        if let Some(k) = &self.classic {
            k.image(slot, kind, info, layout);
            return;
        }
        self.write(
            slot,
            kind,
            &raw const *&vk::ImageDescriptorInfoEXT {
                view: info,
                layout,
                ..Default::default()
            } as usize,
        );
    }

    unsafe fn texels(&self, slot: u32, kind: u32, buffer: &Buf, at_: u64, size: u64, format: i32) {
        if slot == 0 {
            return;
        }
        if let Some(classic) = &self.classic {
            classic.texels(
                slot,
                kind + 2,
                &vk::BufferViewCreateInfo {
                    buffer: buffer.vk,
                    format,
                    at: buffer.off + at_,
                    size,
                    ..Default::default()
                },
            );
            return;
        }
        self.write(
            slot,
            kind + 2,
            &raw const *&vk::TexelBufferDescriptorInfoEXT {
                format,
                range: vk::DeviceAddressRangeEXT {
                    at: buffer.addr + at_,
                    size,
                },
                ..Default::default()
            } as usize,
        );
    }

    pub unsafe fn empty(&self) {
        if gpu().has.null {
            if let Some(k) = &self.classic {
                k.empty();
            } else {
                self.write(0, 2, 0);
            }
        }
        sampler(&SampDesc::default());
    }
}

fn opts_of(d: &TexDesc) -> usize {
    d.cpu | d.storage << 4 | d.hazard << 8
}

macro_rules! tex {
    ($($sel:literal $f:ident)*) => {
        vec![
            $({
                unsafe extern "C" fn g(me: Id, _: Sel) -> usize { (*data_of::<Tex>(me)).desc.$f }
                Method { sel: $sel, enc: "Q@:", imp: g as *const () as usize }
            }),*
        ]
    };
}

crate::classes! {
    class YXMetalBuffer: NSObject [Buf] {
        - "contents" "^v@:"
        fn(me: Id, s: Sel) -> usize {
            (*data_of::<Buf>(me)).map
        }

        - "length" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            (*data_of::<Buf>(me)).len
        }

        - "didModifyRange:" "v@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) {
            changed(me, r.at, r.count);
        }

        - "gpuAddress" "Q@:"
        fn(me: Id, s: Sel) -> u64 {
            (*data_of::<Buf>(me)).addr
        }

        - "device" "@@:"
        fn(me: Id, s: Sel) -> Id {
            device::object()
        }

        - "resourceOptions" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            (*data_of::<Buf>(me)).opts
        }

        - "storageMode" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            (*data_of::<Buf>(me)).opts >> 4 & 15
        }

        - "cpuCacheMode" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            (*data_of::<Buf>(me)).opts & 15
        }

        - "hazardTrackingMode" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            2
        }

        - "allocatedSize" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            (*data_of::<Buf>(me)).len.next_multiple_of(256)
        }

        - "heap" "@@:"
        fn(me: Id, s: Sel) -> Id {
            (*data_of::<Buf>(me)).heap.0
        }

        - "label" "@@:"
        fn(me: Id, s: Sel) -> Id {
            (*data_of::<Buf>(me)).label.0
        }

        - "setLabel:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {
            (*data_of::<Buf>(me)).label = Obj(msg!(v, "copyWithZone:", (usize) -> Id, 0));
        }

        - "setPurgeableState:" "Q@:Q"
        fn(me: Id, s: Sel, v: usize) -> usize {
            2
        }

        - "makeAliasable" "v@:"
        fn(me: Id, s: Sel) {
            let buffer = &mut *data_of::<Buf>(me);
            if buffer.heap.0 != 0 {
                (*data_of::<Heap>(buffer.heap.0))
                    .used
                    .fetch_sub(buffer.len.next_multiple_of(256), Relaxed);
                buffer.heap = Obj(0);
            }
        }

        - "isAliasable" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "addDebugMarker:range:" "v@:@{_NSRange=QQ}"
        fn(me: Id, s: Sel, t: Id, r: Range) {}

        - "removeAllDebugMarkers" "v@:"
        fn(me: Id, s: Sel) {}

        - "newTextureWithDescriptor:offset:bytesPerRow:" "@@:@QQ"
        fn(me: Id, s: Sel, d: Id, at_: usize, row: usize) -> Id {
            let (buffer, desc) = (&*data_of::<Buf>(me), &*data_of::<TexDesc>(d));
            let Some(f) = format(desc.format) else { return 0 };
            if desc.kind != 9 {
                once!("a two-dimensional texture inside a buffer is not written yet");
                return 0;
            }
            let g = gpu();
            let mut slots = 0;
            for number in 0..2 {
                if number == 0 || desc.usage & 2 != 0 {
                    let k = g.heaps.slot();
                    g.heaps.texels(
                        k,
                        2 + number,
                        buffer,
                        at_ as u64,
                        (desc.width * f.bytes as usize) as u64,
                        f.vk,
                    );
                    slots |= (k as u64) << (32 * number);
                }
            }
            make(
                "YXMetalTexture",
                Tex {
                    slots,
                    track: std::ptr::null_mut(),
                    stamps: &buffer.stamps,
                    image: 0,
                    format: f,
                    desc: TexDesc {
                        storage: buffer.opts >> 4 & 15,
                        ..desc.clone()
                    },
                    level: 0,
                    layer: 0,
                    layers: 1,
                    kind: 0,
                    own: Stamps::default(),
                    mem: Alloc::default(),
                    size: 0,
                    views: Mutex::default(),
                    parent: Obj(0),
                    buffer: Obj::keep(me),
                    boff: at_,
                    brow: row,
                    label: Obj(0),
                    heap: Obj(0),
                    swap: 1,
                    texels: true,
                    general: Mutex::default(),
                },
            )
        }
    }

    class YXMetalTexture: NSObject [Tex] {
        - "device" "@@:"
        fn(me: Id, s: Sel) -> Id {
            device::object()
        }

        - "resourceOptions" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            opts_of(&(*data_of::<Tex>(me)).desc)
        }

        - "hazardTrackingMode" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            2
        }

        - "allocatedSize" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            (*data_of::<Tex>(me)).size
        }

        - "parentTexture" "@@:"
        fn(me: Id, s: Sel) -> Id {
            (*data_of::<Tex>(me)).parent.0
        }

        - "parentRelativeLevel" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            (*data_of::<Tex>(me)).level as usize
        }

        - "parentRelativeSlice" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            (*data_of::<Tex>(me)).layer as usize
        }

        - "buffer" "@@:"
        fn(me: Id, s: Sel) -> Id {
            (*data_of::<Tex>(me)).buffer.0
        }

        - "bufferOffset" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            (*data_of::<Tex>(me)).boff
        }

        - "bufferBytesPerRow" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            (*data_of::<Tex>(me)).brow
        }

        - "iosurface" "^v@:"
        fn(me: Id, s: Sel) -> usize {
            0
        }

        - "iosurfacePlane" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            0
        }

        - "swizzle" "{?=CCCC}@:"
        fn(me: Id, s: Sel) -> u32 {
            (*data_of::<Tex>(me)).desc.swizzle
        }

        - "isFramebufferOnly" "c@:"
        fn(me: Id, s: Sel) -> bool {
            let t = &*data_of::<Tex>(me);
            t.swap != 0 && t.desc.usage == 4
        }

        - "isShareable" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "isSparse" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "allowGPUOptimizedContents" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        - "heap" "@@:"
        fn(me: Id, s: Sel) -> Id {
            (*data_of::<Tex>(me)).heap.0
        }

        - "label" "@@:"
        fn(me: Id, s: Sel) -> Id {
            (*data_of::<Tex>(me)).label.0
        }

        - "setLabel:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {
            (*data_of::<Tex>(me)).label = Obj(msg!(v, "copyWithZone:", (usize) -> Id, 0));
        }

        - "setPurgeableState:" "Q@:Q"
        fn(me: Id, s: Sel, v: usize) -> usize {
            2
        }

        - "makeAliasable" "v@:"
        fn(me: Id, s: Sel) {
            let texture = &mut *data_of::<Tex>(me);
            if texture.heap.0 != 0 {
                (*data_of::<Heap>(texture.heap.0)).used.fetch_sub(texture.size, Relaxed);
                texture.heap = Obj(0);
            }
        }

        - "isAliasable" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "newTextureViewWithPixelFormat:" "@@:Q"
        fn(me: Id, s: Sel, f: usize) -> Id {
            let texture = &*data_of::<Tex>(me);
            view(
                me,
                TexDesc {
                    format: f,
                    ..texture.desc.clone()
                },
                0,
                0,
            )
        }

        - "newTextureViewWithPixelFormat:textureType:levels:slices:" "@@:QQ{_NSRange=QQ}{_NSRange=QQ}"
        fn(me: Id, s: Sel, f: usize, k: usize, l: Range, r: Range) -> Id {
            newer(me, f, k, l, r, None)
        }

        - "newTextureViewWithPixelFormat:textureType:levels:slices:swizzle:" "@@:QQ{_NSRange=QQ}{_NSRange=QQ}{?=CCCC}"
        fn(me: Id, s: Sel, f: usize, k: usize, l: Range, r: Range, z: u32) -> Id {
            newer(me, f, k, l, r, Some(z))
        }

        - "replaceRegion:mipmapLevel:withBytes:bytesPerRow:" "v@:{?={?=QQQ}{?=QQQ}}Q^vQ"
        fn(me: Id, s: Sel, r: Region, level: usize, p: usize, row: usize) {
            put(me, r, level, 0, p, row, 0)
        }

        - "replaceRegion:mipmapLevel:slice:withBytes:bytesPerRow:bytesPerImage:" "v@:{?={?=QQQ}{?=QQQ}}QQ^vQQ"
        fn(
            me: Id,
            s: Sel,
            r: Region,
            level: usize,
            slice: usize,
            p: usize,
            row: usize,
            picture: usize,
        ) {
            put(me, r, level, slice, p, row, picture)
        }

        - "getBytes:bytesPerRow:fromRegion:mipmapLevel:" "v@:^vQ{?={?=QQQ}{?=QQQ}}Q"
        fn(me: Id, s: Sel, p: usize, row: usize, r: Region, level: usize) {
            get(me, r, level, 0, p, row, 0)
        }

        - "getBytes:bytesPerRow:bytesPerImage:fromRegion:mipmapLevel:slice:" "v@:^vQQ{?={?=QQQ}{?=QQQ}}QQ"
        fn(
            me: Id,
            s: Sel,
            p: usize,
            row: usize,
            picture: usize,
            r: Region,
            level: usize,
            slice: usize,
        ) {
            get(me, r, level, slice, p, row, picture)
        }
    }

    class YXMetalSampler: NSObject [Samp] {
        - "device" "@@:"
        fn(me: Id, s: Sel) -> Id {
            device::object()
        }

        - "label" "@@:"
        fn(me: Id, s: Sel) -> Id {
            (*data_of::<Samp>(me)).label.0
        }
    }

    class YXMetalHeap: NSObject [Heap] {
        - "device" "@@:"
        fn(me: Id, s: Sel) -> Id {
            device::object()
        }

        - "size" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            (*data_of::<Heap>(me)).desc.size
        }

        - "usedSize" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            (*data_of::<Heap>(me)).used.load(Relaxed)
        }

        - "currentAllocatedSize" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            (*data_of::<Heap>(me)).used.load(Relaxed)
        }

        - "maxAvailableSizeWithAlignment:" "Q@:Q"
        fn(me: Id, s: Sel, a: usize) -> usize {
            let h = &*data_of::<Heap>(me);
            h.desc.size - h.used.load(Relaxed)
        }

        - "storageMode" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            (*data_of::<Heap>(me)).desc.storage
        }

        - "cpuCacheMode" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            (*data_of::<Heap>(me)).desc.cpu
        }

        - "type" "q@:"
        fn(me: Id, s: Sel) -> usize {
            (*data_of::<Heap>(me)).desc.kind
        }

        - "resourceOptions" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            let d = &(*data_of::<Heap>(me)).desc;
            d.cpu | d.storage << 4 | d.hazard << 8
        }

        - "hazardTrackingMode" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            (*data_of::<Heap>(me)).desc.hazard.max(1)
        }

        - "label" "@@:"
        fn(me: Id, s: Sel) -> Id {
            (*data_of::<Heap>(me)).label.0
        }

        - "setLabel:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {
            (*data_of::<Heap>(me)).label = Obj(msg!(v, "copyWithZone:", (usize) -> Id, 0));
        }

        - "setPurgeableState:" "Q@:Q"
        fn(me: Id, s: Sel, v: usize) -> usize {
            2
        }

        - "newBufferWithLength:options:" "@@:QQ"
        fn(me: Id, s: Sel, n: usize, o: usize) -> Id {
            if !take(me, n.next_multiple_of(256)) {
                return 0;
            }
            let buffer = new_buffer(n, (*data_of::<Heap>(me)).desc.storage << 4 | o & 15);
            if buffer != 0 {
                (*data_of::<Buf>(buffer)).heap = Obj::keep(me);
            }
            buffer
        }

        - "newTextureWithDescriptor:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            let desc = TexDesc {
                storage: (*data_of::<Heap>(me)).desc.storage,
                ..(*data_of::<TexDesc>(d)).clone()
            };
            let texture = new_texture(&desc);
            if texture == 0 {
                return 0;
            }
            if !take(me, (*data_of::<Tex>(texture)).size) {
                objc_release(texture);
                return 0;
            }
            (*data_of::<Tex>(texture)).heap = Obj::keep(me);
            texture
        }

        - "newBufferWithLength:options:offset:" "@@:QQQ"
        fn(me: Id, s: Sel, n: usize, o: usize, at_: usize) -> Id {
            once!("placing buffers by hand in a heap is not written yet");
            0
        }

        - "newTextureWithDescriptor:offset:" "@@:@Q"
        fn(me: Id, s: Sel, d: Id, at_: usize) -> Id {
            once!("placing textures by hand in a heap is not written yet");
            0
        }
    }
}

impl Default for Tex {
    fn default() -> Self {
        Tex {
            slots: 0,
            track: std::ptr::null_mut(),
            stamps: std::ptr::null(),
            image: 0,
            format: Format::default(),
            desc: TexDesc::default(),
            level: 0,
            layer: 0,
            layers: 1,
            kind: 1,
            own: Stamps::default(),
            mem: Alloc::default(),
            views: Mutex::default(),
            parent: Obj(0),
            buffer: Obj(0),
            boff: 0,
            brow: 0,
            label: Obj(0),
            heap: Obj(0),
            swap: 1,
            size: 0,
            texels: false,
            general: Mutex::default(),
        }
    }
}

unsafe fn newer(me: Id, f: usize, k: usize, range: Range, r: Range, z: Option<u32>) -> Id {
    let texture = &*data_of::<Tex>(me);
    let cube = k == 5 || k == 6;
    let extent = texture.extent(range.at);
    view(
        me,
        TexDesc {
            kind: k,
            format: f,
            width: extent.w as usize,
            height: extent.h as usize,
            depth: extent.d as usize,
            levels: range.count,
            layers: if cube { r.count / 6 } else { r.count },
            swizzle: z.unwrap_or(texture.desc.swizzle),
            ..texture.desc.clone()
        },
        range.at,
        r.at,
    )
}

unsafe fn put(
    me: Id,
    region: Region,
    level: usize,
    slice: usize,
    pointer: usize,
    row: usize,
    picture: usize,
) {
    let texture = &*data_of::<Tex>(me);
    if texture.texels {
        let buffer = &*data_of::<Buf>(texture.buffer.0);
        let n = texture.format.bytes as usize;
        std::ptr::copy_nonoverlapping(
            pointer as *const u8,
            (buffer.map + texture.boff + region.x * n) as *mut u8,
            region.size.w * n,
        );
        return;
    }
    if texture.desc.storage > 1 {
        once!("replaceRegion on a private texture");
        return;
    }
    let (sub, at_, extent) = place(texture, &region, level, slice);
    let (l, h) = pitch(&texture.format, row, picture, &region.size);
    let n = bytes(&texture.format, &region.size, row, picture);
    let Some(buffer) = memory::buffer(Kind::Host, n as u64, 256) else {
        return;
    };
    std::ptr::copy_nonoverlapping(pointer as *const u8, buffer.map() as *mut u8, n);
    sync::upload(
        texture.image,
        texture.track,
        buffer,
        vk::BufferImageCopy {
            offset: buffer.off,
            row: l,
            height: h,
            sub,
            at: at_,
            extent,
        },
    );
}

pub fn bytes(format: &Format, size: &Size, row: usize, picture: usize) -> usize {
    let line = size.w.div_ceil(format.w as usize) * format.bytes as usize;
    let lines = size.h.div_ceil(format.h as usize);
    let row = if row == 0 { line } else { row };
    let picture = if picture == 0 { row * lines } else { picture };
    (size.depth.max(1) - 1) * picture + (lines.max(1) - 1) * row + line
}

unsafe fn get(
    me: Id,
    region: Region,
    level: usize,
    slice: usize,
    pointer: usize,
    row: usize,
    picture: usize,
) {
    let texture = &*data_of::<Tex>(me);
    if texture.texels {
        let buffer = &*data_of::<Buf>(texture.buffer.0);
        let n = texture.format.bytes as usize;
        std::ptr::copy_nonoverlapping(
            (buffer.map + texture.boff + region.x * n) as *const u8,
            pointer as *mut u8,
            region.size.w * n,
        );
        return;
    }
    let (sub, at_, extent) = place(texture, &region, level, slice);
    let (l, h) = pitch(&texture.format, row, picture, &region.size);

    let n = bytes(&texture.format, &region.size, row, picture);
    let Some(buffer) = memory::buffer(Kind::Host, n as u64, 256) else {
        return;
    };
    sync::now(texture.track, |c| {
        vk::CmdCopyImageToBuffer(
            c,
            texture.image,
            1,
            buffer.block_of().buffer,
            1,
            &vk::BufferImageCopy {
                offset: buffer.off,
                row: l,
                height: h,
                sub,
                at: at_,
                extent,
            },
        )
    });
    let line = region.size.w.div_ceil(texture.format.w as usize) * texture.format.bytes as usize;
    let lines = region.size.h.div_ceil(texture.format.h as usize);
    let row = if row == 0 { line } else { row };
    let picture = if picture == 0 { row * lines } else { picture };
    for z in 0..region.size.depth.max(1) {
        for y in 0..lines {
            let o = z * picture + y * row;
            std::ptr::copy_nonoverlapping(
                (buffer.map() + o) as *const u8,
                (pointer + o) as *mut u8,
                line,
            );
        }
    }
    memory::free(buffer);
}

pub unsafe fn borrow(p: usize, len: usize, opts: usize, done: Id) -> Id {
    let g = gpu();
    if p != crate::sys::page_start(p) || len == 0 {
        return 0;
    }
    let size = crate::sys::whole_pages(len) as u64;
    let ext = vk::ExternalMemoryBufferCreateInfo {
        types: 0x80,
        ..Default::default()
    };
    let mut b = 0;
    if vk::CreateBuffer(
        g.dev,
        &vk::BufferCreateInfo {
            next: &raw const ext as usize,
            size,
            usage: 0x201ff,
            ..Default::default()
        },
        0,
        &mut b,
    ) != 0
    {
        return 0;
    }
    let mut properties = vk::MemoryHostPointerPropertiesEXT::default();
    if !vk::has("GetMemoryHostPointerPropertiesEXT")
        || vk::GetMemoryHostPointerPropertiesEXT(g.dev, 0x80, p, &mut properties) != 0
        || properties.types == 0
    {
        vk::DestroyBuffer(g.dev, b, 0);
        once!("the driver cannot use the program's own memory for a buffer");
        return 0;
    }
    let i = vk::ImportMemoryHostPointerInfoEXT {
        kind: 0x80,
        at: p,
        ..Default::default()
    };
    let info = vk::MemoryAllocateFlagsInfo {
        next: &raw const i as usize,
        flags: 2,
        ..Default::default()
    };
    let mut m = 0;
    let result = vk::AllocateMemory(
        g.dev,
        &vk::MemoryAllocateInfo {
            next: &raw const info as usize,
            size,
            kind: properties.types.trailing_zeros(),
            ..Default::default()
        },
        0,
        &mut m,
    );
    if result != 0 || vk::BindBufferMemory(g.dev, b, m, 0) != 0 {
        vk::DestroyBuffer(g.dev, b, 0);
        return 0;
    }
    let addr = vk::GetBufferDeviceAddress(
        g.dev,
        &vk::BufferDeviceAddressInfo {
            buffer: b,
            ..Default::default()
        },
    );
    fill("YXMetalBuffer", |x: &mut Buf| {
        x.addr = addr;
        x.vk = b;
        x.map = p;
        x.len = len;
        x.opts = opts;
        x.foreign = (b, m);
        x.done = if done != 0 { _Block_copy(done) } else { 0 };
    })
}

pub fn setup() {
    register();
    add_methods(
        "YXMetalTexture",
        tex!(
            "textureType" kind
            "pixelFormat" format
            "width" width
            "height" height
            "depth" depth
            "mipmapLevelCount" levels
            "arrayLength" layers
            "sampleCount" samples
            "usage" usage
            "storageMode" storage
            "cpuCacheMode" cpu
        ),
        vec![],
    );
}
