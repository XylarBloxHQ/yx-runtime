use super::desc::{Attachment, Pass as PassDesc};
use super::encode::*;
use super::pipeline::{Depth, Pipe};
use super::resource::*;
use super::sync::{self, Pass, A, F, V};
use super::track::{self, Track};
use super::*;

#[repr(C)]
pub struct Render {
    commands: usize,
    pipe: *const Pipe,
    dirty: bool,
    topo: u32,
    index_buffer: Handle,
    ibk: u32,
    id: u32,
    retain: bool,
    bufd: [u32; 2],
    smpd: [u32; 2],
    vsd: u32,
    texd: [u128; 2],
    trk: [u128; 2],
    push: [u32; 64],
    addr: [[u64; 31]; 2],
    vertex_buffers: [Handle; 31],
    vertex_offsets: [u64; 31],
    bufs: [[Id; 31]; 2],
    tex: [[u64; 128]; 2],
    tracks: [[*mut Track; 128]; 2],
    smp: [[u32; 16]; 2],
    pass: *mut Pass,
    cmd: Id,
    depth_state: *const Depth,
    sref: [u32; 2],
    cull: usize,
    front: usize,
    fill: usize,
    clip: usize,
    bias: [f32; 3],
    blend: [f32; 4],
    size: (f64, f64),
    visible: Id,
    query: (Handle, u32),
    counts: Vec<(Handle, u32, u64)>,
    parent: Id,
    label: Obj,
    depth_only: bool,
    scene: bool,
    draws: u32,
}

impl Default for Render {
    fn default() -> Self {
        let mut render = std::mem::MaybeUninit::<Render>::zeroed();
        unsafe {
            let p = render.as_mut_ptr();
            (&raw mut (*p).counts).write(vec![]);
            (&raw mut (*p).topo).write(!0);
            (&raw mut (*p).push).write([!0; 64]);
            render.assume_init()
        }
    }
}

struct Setup {
    colors: [vk::RenderingAttachmentInfo; 8],
    count: u32,
    depth: Option<vk::RenderingAttachmentInfo>,
    stencil: Option<vk::RenderingAttachmentInfo>,
    w: u32,
    h: u32,
    layers: u32,
    samples: u32,
}

const WORTH_AN_EARLY_START: u32 = 64;
const CLEAR: usize = 2;
pub const NOT_NEEDED: usize = 3;

unsafe fn setup(pass_desc: &PassDesc, pass: &mut Pass, held: Option<&mut Cmd>) -> Setup {
    let mut setup = Setup {
        colors: Default::default(),
        count: 0,
        depth: None,
        stencil: None,
        w: u32::MAX,
        h: u32::MAX,
        layers: pass_desc.layers.max(1) as u32,
        samples: 1,
    };
    let mut hold = held;
    let mut one = |attachment: *const Attachment,
                   s: &mut Setup,
                   p: &mut Pass|
     -> Option<vk::RenderingAttachmentInfo> {
        if attachment.is_null() || (*attachment).tex.0 == 0 {
            return None;
        }
        let a = &*attachment;
        let texture = &*data_of::<Tex>(a.tex.0);
        if let Some(command) = &mut hold {
            command.hold(a.tex.0);
            if a.resolve.0 != 0 {
                command.hold(a.resolve.0);
            }
        }
        let extent = texture.extent(a.level);
        s.w = s.w.min(extent.w);
        s.h = s.h.min(extent.h);
        s.samples = texture.desc.samples as u32;
        let layout = (*texture.track).target();
        p.touch(texture.track, A, A, layout);

        let mut i = vk::RenderingAttachmentInfo {
            view: texture.target(a.level, a.slice, a.plane, pass_desc.layers),
            layout,
            load: match a.load {
                CLEAR => 1,
                NOT_NEEDED => 2,
                _ => 0,
            },
            store: 0,
            ..Default::default()
        };
        if a.store & 2 != 0 && a.resolve.0 != 0 {
            let r = &*data_of::<Tex>(a.resolve.0);
            let layout = (*r.track).target();
            p.touch(r.track, A, A, layout);
            i.resolve = r.target(a.rlevel, a.rslice, a.rplane, pass_desc.layers);
            i.resolve_layout = layout;
            i.resolve_mode = if texture.format.aspect == 1 {
                if texture.format.kind == 0 {
                    2
                } else {
                    1
                }
            } else {
                [1, 4, 8][a.filter.min(2)]
            };
        }
        Some(i)
    };
    for index in 0..8 {
        let color = pass_desc.color(index);
        if let Some(mut i) = one(color, &mut setup, pass) {
            let clear = &(*color).clear;
            i.clear = match (*data_of::<Tex>((*color).tex.0)).format.kind {
                0 => clear.map(|v| (v as f32).to_bits()),
                1 => clear.map(|v| v as i32 as u32),
                _ => clear.map(|v| v as u32),
            };
            setup.colors[index] = i;
            setup.count = index as u32 + 1;
        } else {
            setup.colors[index] = vk::RenderingAttachmentInfo {
                load: 2,
                store: 1,
                ..Default::default()
            };
        }
    }
    if let Some(mut i) = one(PassDesc::one(&pass_desc.depth), &mut setup, pass) {
        i.clear[0] = ((*PassDesc::one(&pass_desc.depth)).depth as f32).to_bits();
        setup.depth = Some(i);
    }
    if let Some(mut i) = one(PassDesc::one(&pass_desc.stencil), &mut setup, pass) {
        i.clear[1] = (*PassDesc::one(&pass_desc.stencil)).stencil;
        setup.stencil = Some(i);
    }
    if setup.w == u32::MAX {
        setup.w = pass_desc.width.max(1) as u32;
        setup.h = pass_desc.height.max(1) as u32;
    } else {
        if pass_desc.width > 0 {
            setup.w = setup.w.min(pass_desc.width as u32);
        }
        if pass_desc.height > 0 {
            setup.h = setup.h.min(pass_desc.height as u32);
        }
    }
    setup
}

impl Setup {
    fn draws_the_scene(&self) -> bool {
        self.count > 0 && self.depth.is_some() && stats::is_drawn_size(self.w, self.h)
    }

    unsafe fn start(&self, c: usize, flags: u32) {
        let r = |o: &Option<vk::RenderingAttachmentInfo>| {
            o.as_ref().map_or(std::ptr::null(), |a| a as *const _)
        };
        tape::CmdBeginRendering(
            c,
            &vk::RenderingInfo {
                flags,
                area: vk::Rect2D {
                    x: 0,
                    y: 0,
                    w: self.w,
                    h: self.h,
                },
                layers: self.layers,
                count: self.count,
                colors: self.colors.as_ptr(),
                depth: r(&self.depth),
                stencil: r(&self.stencil),
                ..Default::default()
            },
        );
    }
}

unsafe fn encoder(
    cmd: Id,
    c: usize,
    pass: *mut Pass,
    setup: &Setup,
    visible: Id,
    parent: Id,
) -> Id {
    let object = create(class("YXMetalRenderEncoder"));
    let render = &mut *data_of::<Render>(object);
    let g = gpu();
    render.commands = c;
    render.pass = pass;
    render.id = (*pass).id;
    render.cmd = objc_retain(cmd);
    render.retain = (*data_of::<Cmd>(cmd)).retain;
    render.size = (setup.w as f64, setup.h as f64);
    (*pass).size = [
        setup.w,
        setup.h,
        setup.count,
        setup.depth.is_some() as u32,
        setup.samples,
    ];
    render.visible = visible;
    render.parent = parent;
    render.addr = [[g.zero; 31]; 2];
    render.vertex_buffers = [g.zero_buffer; 31];
    render.vertex_offsets = [g.zero_off; 31];
    render.vsd = !0;
    render.fill = 0;
    render.dirty = true;
    render.scene = parent == 0 && setup.draws_the_scene();
    viewports(
        render,
        &[[0.0, 0.0, setup.w as f64, setup.h as f64, 0.0, 1.0]],
    );
    tape::CmdSetScissorWithCount(
        c,
        1,
        &vk::Rect2D {
            x: 0,
            y: 0,
            w: setup.w,
            h: setup.h,
        },
    );
    tape::CmdSetCullMode(c, 0);
    tape::CmdSetFrontFace(c, 1);
    tape::CmdSetPrimitiveRestartEnable(c, 0);
    tape::CmdSetDepthTestEnable(c, 0);
    tape::CmdSetDepthWriteEnable(c, 0);
    tape::CmdSetDepthCompareOp(c, 7);
    tape::CmdSetStencilTestEnable(c, 0);
    tape::CmdSetStencilOp(c, 3, 0, 0, 0, 7);
    tape::CmdSetStencilCompareMask(c, 3, !0);
    tape::CmdSetStencilWriteMask(c, 3, !0);
    tape::CmdSetStencilReference(c, 3, 0);
    tape::CmdSetDepthBiasEnable(c, 0);
    tape::CmdSetDepthBias(c, 0.0, 0.0, 0.0);
    tape::CmdSetBlendConstants(c, render.blend.as_ptr());
    tape::CmdSetPolygonModeEXT(c, 0);
    tape::CmdSetDepthClampEnableEXT(c, 0);
    tape::CmdSetDepthClipEnableEXT(c, 1);
    objc_autorelease(object)
}

pub unsafe fn begin(cmd: Id, d: Id) -> Id {
    if d == 0 {
        return 0;
    }
    let command = &mut *data_of::<Cmd>(cmd);
    let pass = &*data_of::<PassDesc>(d);
    let record = &mut *command.rec;
    let c = record.begin_with_heaps();
    let p = record.pass(V | F | A);
    (*p).commands = c;
    let hold = command.retain;
    let s = setup(pass, &mut *p, hold.then_some(&mut *command));
    if hold && pass.visible.0 != 0 {
        command.hold(pass.visible.0);
    }
    if s.draws_the_scene() {
        tape::may_miss_draws(c);
    }
    s.start(c, 0);
    encoder(cmd, c, p, &s, pass.visible.0, 0)
}

pub unsafe fn set_viewport(encoder: Id, view: [f64; 6]) {
    viewports(&mut *data_of::<Render>(encoder), &[view]);
}

unsafe fn viewports(render: &mut Render, list: &[[f64; 6]]) {
    let viewports: Vec<_>;
    let one;
    let l = if list.len() == 1 {
        one = [flip(&list[0])];
        &one[..]
    } else {
        viewports = list.iter().map(flip).collect();
        &viewports[..]
    };
    tape::CmdSetViewportWithCount(render.commands, l.len() as u32, l.as_ptr());
}

fn flip(list: &[f64; 6]) -> vk::Viewport {
    vk::Viewport {
        x: list[0] as f32,
        y: (list[1] + list[3]) as f32,
        w: list[2] as f32,
        h: -list[3] as f32,
        near: list[4] as f32,
        far: list[5] as f32,
    }
}

#[inline(never)]
unsafe fn hold(render: &Render, object: Id) {
    if render.parent != 0 {
        (*data_of::<Part>(render.parent))
            .held
            .push(Obj::keep(object));
    } else {
        (*data_of::<Cmd>(render.cmd)).hold(object);
    }
}

#[inline(always)]
unsafe fn buffer(me: Id, s: usize, b: Id, off: usize, i: usize) {
    if i >= 31 {
        return;
    }
    let render = &mut *data_of::<Render>(me);
    let (a, h, o) = if b != 0 {
        let x = &*data_of::<Buf>(b);
        if x.stamps.read.load(Relaxed) != render.id {
            x.stamps.read.store(render.id, Relaxed);
            if render.retain {
                hold(render, b);
            }
        }
        (x.addr + off as u64, x.vk, x.off + off as u64)
    } else {
        let g = gpu();
        (g.zero, g.zero_buffer, g.zero_off)
    };
    *render.bufs.get_unchecked_mut(s).get_unchecked_mut(i) = b;
    place_buffer(render, s, i, a, h, o);
}

#[inline(always)]
unsafe fn place_buffer(render: &mut Render, s: usize, i: usize, a: u64, h: Handle, o: u64) {
    let x = render.addr.get_unchecked_mut(s).get_unchecked_mut(i);
    if *x != a {
        *x = a;
        render.bufd[s] |= 1 << i;
        render.dirty = true;
        if s == 0 {
            *render.vertex_buffers.get_unchecked_mut(i) = h;
            *render.vertex_offsets.get_unchecked_mut(i) = o;
            render.vsd |= 1 << i;
        }
    }
}

#[inline(always)]
unsafe fn offset(me: Id, s: usize, off: usize, i: usize) {
    if i >= 31 {
        return;
    }
    let render = &mut *data_of::<Render>(me);
    let buffer = render.bufs[s][i];
    if buffer == 0 {
        return;
    }
    let x = &*data_of::<Buf>(buffer);
    place_buffer(render, s, i, x.addr + off as u64, x.vk, x.off + off as u64);
}

unsafe fn bytes_(me: Id, s: usize, pointer: usize, count: usize, i: usize) {
    if i >= 31 || pointer == 0 {
        return;
    }
    let render = &mut *data_of::<Render>(me);
    let (to, a, h, o) = room(render, count);
    std::ptr::copy_nonoverlapping(pointer as *const u8, to as *mut u8, count);
    render.bufs[s][i] = 0;
    place_buffer(render, s, i, a, h, o);
}

unsafe fn room(e: &mut Render, n: usize) -> (usize, u64, Handle, u64) {
    (*rec(e)).room(n, 64)
}

unsafe fn rec(render: &Render) -> *mut sync::Rec {
    if render.parent != 0 {
        (*data_of::<Part>(render.parent)).rec
    } else {
        (*data_of::<Cmd>(render.cmd)).rec
    }
}

#[inline(always)]
unsafe fn texture(me: Id, s: usize, t: Id, i: usize) {
    if i >= 128 {
        return;
    }
    let render = &mut *data_of::<Render>(me);
    let (value, track) = if t != 0 {
        let x = &*data_of::<Tex>(t);
        let stamps = &*x.stamps;
        if stamps.read.load(Relaxed) != render.id {
            stamps.read.store(render.id, Relaxed);
            if render.retain {
                hold(render, t);
            }
        }
        (x.bound(), x.track)
    } else {
        (0, std::ptr::null_mut())
    };
    let x = render.tex.get_unchecked_mut(s).get_unchecked_mut(i);
    if *x != value {
        *x = value;
        let bit = 1u128 << i;
        render.texd[s] |= bit;
        render.dirty = true;
        *render.tracks.get_unchecked_mut(s).get_unchecked_mut(i) = track;
        if track.is_null() {
            render.trk[s] &= !bit;
        } else {
            render.trk[s] |= bit;
        }
    }
}

#[inline(always)]
unsafe fn samp(me: Id, s: usize, x: Id, i: usize) {
    if i >= 16 {
        return;
    }
    let render = &mut *data_of::<Render>(me);
    let value = if x == 0 {
        0
    } else {
        (*data_of::<Samp>(x)).slot
    };
    if render.smp[s][i] != value {
        render.smp[s][i] = value;
        render.smpd[s] |= 1 << i;
        render.dirty = true;
    }
}

#[inline(never)]
unsafe fn bind(render: &mut Render) -> bool {
    if render.pipe.is_null() {
        if !render.scene {
            once!("a draw without a pipeline");
        }
        return false;
    }
    let pipe = &*render.pipe;
    let (mut lo, mut hi) = (64, 0);
    let rec = rec(render);
    for s in 0..2 {
        let layout = &pipe.lay[s];
        let d = (render.bufd[s], render.texd[s], render.smpd[s]);
        if d.0 & layout.bufs == 0 && d.1 & layout.texs == 0 && d.2 & layout.smps == 0 {
            continue;
        }
        layout.fill(
            &mut render.push,
            d,
            &render.addr[s],
            &render.tex[s],
            &render.smp[s],
            &mut *rec,
            &mut lo,
            &mut hi,
        );
        let on = if s == 0 { V } else { F };
        let mut m = d.1 & layout.texs & render.trk[s];
        while m != 0 {
            let i = m.trailing_zeros() as usize;
            m &= m - 1;
            let track = render.tracks[s][i];
            let write = if layout.wtexs >> i & 1 != 0 { on } else { 0 };
            let sampled = track::sampled(track);
            (*render.pass)
                .touch(track, on, write, sampled)
                .also(sampled);
        }
        let mut buffers = d.0 & layout.wbufs;
        while buffers != 0 {
            let i = buffers.trailing_zeros() as usize;
            buffers &= buffers - 1;
            let buffer = render.bufs[s][i];
            if buffer == 0 {
                continue;
            }
            let b = &*data_of::<Buf>(buffer);
            let r = b.stamps.wrote.swap(render.id, Relaxed);
            if r != render.id {
                Pass::after(&mut (*render.pass).war, r);
            }
            (*render.pass).release |= on;
            (*render.pass).full = true;
            if b.map != 0 {
                (*render.pass).host = true;
            }
        }
    }
    render.bufd = [0; 2];
    render.texd = [0; 2];
    render.smpd = [0; 2];
    if hi > lo {
        push(render.commands, &render.push, lo, hi);
    }
    let mut streams = render.vsd & pipe.streams;
    render.vsd &= !streams;
    while streams != 0 {
        let i = streams.trailing_zeros();
        let n = (streams >> i).trailing_ones();
        tape::CmdBindVertexBuffers(
            render.commands,
            i,
            n,
            render.vertex_buffers.as_ptr().add(i as usize),
            render.vertex_offsets.as_ptr().add(i as usize),
        );
        streams &= !(((1u64 << n) - 1) << i) as u32;
    }
    render.dirty = false;
    true
}

#[inline(always)]
unsafe fn ready(render: &mut Render, prim: usize) -> bool {
    render.draws += 1;
    if render.topo != prim as u32 {
        render.topo = prim as u32;
        tape::CmdSetPrimitiveTopology(render.commands, prim as u32);
        tape::CmdSetPrimitiveRestartEnable(render.commands, (prim == 2 || prim == 4) as u32);
    }
    !render.dirty || bind(render)
}

#[inline(always)]
unsafe fn indices(render: &mut Render, b: Id, off: usize, kind: usize) -> u32 {
    let x = &*data_of::<Buf>(b);
    if x.stamps.read.load(Relaxed) != render.id {
        x.stamps.read.store(render.id, Relaxed);
        if render.retain {
            hold(render, b);
        }
    }
    if render.index_buffer != x.vk || render.ibk != kind as u32 {
        render.index_buffer = x.vk;
        render.ibk = kind as u32;
        tape::CmdBindIndexBuffer(render.commands, x.vk, 0, kind as u32);
    }
    ((x.off + off as u64) >> (1 + kind)) as u32
}

#[inline(always)]
unsafe fn indexed(
    me: Id,
    prim: usize,
    count: usize,
    kind: usize,
    b: Id,
    off: usize,
    inst: usize,
    base: isize,
    i0: usize,
) {
    let render = &mut *data_of::<Render>(me);
    if b == 0 || !ready(render, prim) {
        return;
    }
    let f = indices(render, b, off, kind);
    tape::CmdDrawIndexed(
        render.commands,
        count as u32,
        inst as u32,
        f,
        base as i32,
        i0 as u32,
    );
}

#[inline(always)]
unsafe fn plain(me: Id, prim: usize, v0: usize, count: usize, inst: usize, i0: usize) {
    let render = &mut *data_of::<Render>(me);
    if ready(render, prim) {
        tape::CmdDraw(
            render.commands,
            count as u32,
            inst as u32,
            v0 as u32,
            i0 as u32,
        );
    }
}

unsafe fn indirect(render: &mut Render, b: Id) {
    if render.retain {
        hold(render, b);
    }
    (*data_of::<Buf>(b)).stamps.seen(render.id);
}

unsafe fn stop_query(render: &mut Render) {
    if render.query.0 != 0 {
        tape::CmdEndQuery(render.commands, render.query.0, render.query.1);
        render.query.0 = 0;
    }
}

unsafe fn end(render: &mut Render) {
    if render.cmd == 0 {
        return;
    }
    stop_query(render);
    tape::CmdEndRendering(render.commands);
    let draws = std::mem::take(&mut render.draws);
    (*render.pass).draws += draws;
    if render.parent != 0 {
        tape::end(render.commands);
        objc_release(std::mem::take(&mut render.parent));
    } else if !render.counts.is_empty() && render.visible != 0 {
        let buffer = &*data_of::<Buf>(render.visible);
        let mut i = 0;
        while i < render.counts.len() {
            let (q, first, to) = render.counts[i];
            let mut n = 1;
            while i + n < render.counts.len()
                && render.counts[i + n] == (q, first + n as u32, to + 8 * n as u64)
            {
                n += 1;
            }
            tape::CmdCopyQueryPoolResults(
                render.commands,
                q,
                first,
                n as u32,
                buffer.vk,
                buffer.off + to,
                8,
                3,
            );
            i += n;
        }
        let pass = &mut *render.pass;
        let id = pass.id;
        let r = buffer.stamps.read.load(Relaxed);
        if r != id {
            Pass::after(&mut pass.war, r);
        }
        buffer.stamps.wrote.store(id, Relaxed);
        pass.release |= sync::T;
        pass.host |= buffer.map != 0;
    }
    render.counts.clear();
    if render.parent == 0 && draws >= WORTH_AN_EARLY_START {
        (*rec(render)).start_early(render.commands);
    }
    objc_release(std::mem::take(&mut render.cmd));
}

pub struct Parallel {
    cmd: Id,
    pass: *mut Pass,
    set: Option<Setup>,
    parts: Vec<Id>,
    label: Obj,
}

impl Default for Parallel {
    fn default() -> Self {
        Parallel {
            cmd: 0,
            pass: std::ptr::null_mut(),
            set: None,
            parts: vec![],
            label: Obj(0),
        }
    }
}

pub struct Part {
    rec: *mut sync::Rec,
    pass: Box<Pass>,
    commands: usize,
    held: Vec<Obj>,
}

impl Default for Part {
    fn default() -> Self {
        Part {
            rec: std::ptr::null_mut(),
            pass: Box::default(),
            commands: 0,
            held: vec![],
        }
    }
}

pub unsafe fn begin_parallel(cmd: Id, d: Id) -> Id {
    if d == 0 {
        return 0;
    }
    let command = &mut *data_of::<Cmd>(cmd);
    let pass = &*data_of::<PassDesc>(d);
    let record = &mut *command.rec;
    let c = record.begin();
    let p = record.pass(V | F | A);
    (*p).commands = c;
    let hold = command.retain;
    let s = setup(pass, &mut *p, hold.then_some(&mut *command));
    if pass.visible.0 != 0 {
        once!("counting visible pixels in a parallel pass is not written yet");
    }
    s.start(c, 2);
    tape::CmdEndRendering(c);
    objc_autorelease(make(
        "YXMetalParallelEncoder",
        Parallel {
            cmd: objc_retain(cmd),
            pass: p,
            set: Some(s),
            parts: vec![],
            label: Obj(0),
        },
    ))
}

unsafe fn end_parallel(parallel: &mut Parallel) {
    if parallel.cmd == 0 {
        return;
    }
    let command = &mut *data_of::<Cmd>(parallel.cmd);
    let record = &mut *command.rec;
    let pass = &mut *parallel.pass;
    for object in std::mem::take(&mut parallel.parts) {
        let part = &mut *data_of::<Part>(object);
        pass.between.push(part.commands);
        for u in part.pass.uses.drain(..) {
            pass.touch(u.track, u.read, u.write, u.enter).also(u.enter);
        }
        Pass::after(&mut pass.war, part.pass.war);
        pass.release |= part.pass.release;
        pass.host |= part.pass.host;
        pass.full |= part.pass.full;
        pass.draws += part.pass.draws;
        command.held.append(&mut part.held);
        let rec = part.rec;
        part.rec = std::ptr::null_mut();
        record.join(Box::from_raw(rec));
        objc_release(object);
    }
    let c = record.begin();
    parallel.set.as_ref().unwrap().start(c, 4);
    tape::CmdEndRendering(c);
    pass.last = c;
    let s = parallel.set.as_ref().unwrap();
    pass.size = [s.w, s.h, s.count, s.depth.is_some() as u32, s.samples];
    objc_release(std::mem::take(&mut parallel.cmd));
}

crate::classes! {
    class YXMetalPart: NSObject [Part] {}

    class YXMetalRenderEncoder: NSObject [Render] {
        - "setVertexBuffer:offset:atIndex:" "v@:@QQ"
        fn(me: Id, s: Sel, b: Id, off: usize, i: usize) {
            buffer(me, 0, b, off, i)
        }

        - "setFragmentBuffer:offset:atIndex:" "v@:@QQ"
        fn(me: Id, s: Sel, b: Id, off: usize, i: usize) {
            buffer(me, 1, b, off, i)
        }

        - "setVertexBufferOffset:atIndex:" "v@:QQ"
        fn(me: Id, s: Sel, off: usize, i: usize) {
            offset(me, 0, off, i)
        }

        - "setFragmentBufferOffset:atIndex:" "v@:QQ"
        fn(me: Id, s: Sel, off: usize, i: usize) {
            offset(me, 1, off, i)
        }

        - "setVertexBuffers:offsets:withRange:" "v@:^@^Q{_NSRange=QQ}"
        fn(me: Id, s: Sel, b: *const Id, o: *const usize, r: Range) {
            for k in 0..r.count {
                buffer(me, 0, *b.add(k), *o.add(k), r.at + k);
            }
        }

        - "setFragmentBuffers:offsets:withRange:" "v@:^@^Q{_NSRange=QQ}"
        fn(me: Id, s: Sel, b: *const Id, o: *const usize, r: Range) {
            for k in 0..r.count {
                buffer(me, 1, *b.add(k), *o.add(k), r.at + k);
            }
        }

        - "setVertexBytes:length:atIndex:" "v@:^vQQ"
        fn(me: Id, s: Sel, p: usize, n: usize, i: usize) {
            bytes_(me, 0, p, n, i)
        }

        - "setFragmentBytes:length:atIndex:" "v@:^vQQ"
        fn(me: Id, s: Sel, p: usize, n: usize, i: usize) {
            bytes_(me, 1, p, n, i)
        }

        - "setVertexTexture:atIndex:" "v@:@Q"
        fn(me: Id, s: Sel, t: Id, i: usize) {
            texture(me, 0, t, i)
        }

        - "setFragmentTexture:atIndex:" "v@:@Q"
        fn(me: Id, s: Sel, t: Id, i: usize) {
            texture(me, 1, t, i)
        }

        - "setVertexTextures:withRange:" "v@:^@{_NSRange=QQ}"
        fn(me: Id, s: Sel, t: *const Id, r: Range) {
            for k in 0..r.count {
                texture(me, 0, *t.add(k), r.at + k);
            }
        }

        - "setFragmentTextures:withRange:" "v@:^@{_NSRange=QQ}"
        fn(me: Id, s: Sel, t: *const Id, r: Range) {
            for k in 0..r.count {
                texture(me, 1, *t.add(k), r.at + k);
            }
        }

        - "setVertexSamplerState:atIndex:" "v@:@Q"
        fn(me: Id, s: Sel, x: Id, i: usize) {
            samp(me, 0, x, i)
        }

        - "setFragmentSamplerState:atIndex:" "v@:@Q"
        fn(me: Id, s: Sel, x: Id, i: usize) {
            samp(me, 1, x, i)
        }

        - "setVertexSamplerStates:withRange:" "v@:^@{_NSRange=QQ}"
        fn(me: Id, s: Sel, x: *const Id, r: Range) {
            for k in 0..r.count {
                samp(me, 0, *x.add(k), r.at + k);
            }
        }

        - "setFragmentSamplerStates:withRange:" "v@:^@{_NSRange=QQ}"
        fn(me: Id, s: Sel, x: *const Id, r: Range) {
            for k in 0..r.count {
                samp(me, 1, *x.add(k), r.at + k);
            }
        }

        - "setRenderPipelineState:" "v@:@"
        fn(me: Id, s: Sel, p: Id) {
            let render = &mut *data_of::<Render>(me);
            let pipe = if p == 0 {
                std::ptr::null()
            } else {
                data_of::<Pipe>(p) as *const Pipe
            };
            if pipe == render.pipe || pipe.is_null() {
                return;
            }
            if render.retain {
                hold(render, p);
            }
            if !(*pipe).bind(render.commands, render.scene) {
                render.pipe = std::ptr::null();
                render.dirty = true;
                return;
            }
            render.pipe = pipe;
            let k = &*pipe;
            for s in 0..2 {
                let layout = &k.lay[s];
                render.bufd[s] |= layout.bufs;
                render.texd[s] |= layout.texs;
                render.smpd[s] |= layout.smps;
            }
            render.dirty = true;
        }

        - "setDepthStencilState:" "v@:@"
        fn(me: Id, s: Sel, d: Id) {
            let render = &mut *data_of::<Render>(me);
            if d == 0 {
                return;
            }
            let depth = data_of::<Depth>(d) as *const Depth;
            if depth == render.depth_state {
                return;
            }
            if render.retain {
                hold(render, d);
            }
            let commands = render.commands;
            let n = &*depth;
            static FIRST: Depth = Depth::BLANK;
            let o = if render.depth_state.is_null() { &FIRST } else { &*render.depth_state };
            render.depth_state = n;
            if n.test != o.test {
                tape::CmdSetDepthTestEnable(commands, n.test);
            }
            if n.write != o.write {
                tape::CmdSetDepthWriteEnable(commands, n.write);
            }
            if n.compare != o.compare {
                tape::CmdSetDepthCompareOp(commands, n.compare);
            }
            if n.stencil != o.stencil {
                tape::CmdSetStencilTestEnable(commands, n.stencil);
            }
            for f in 0..2 {
                let (a, b) = (&n.faces[f], &o.faces[f]);
                let w = 1 << f;
                if a[..4] != b[..4] {
                    tape::CmdSetStencilOp(commands, w, a[0], a[1], a[2], a[3]);
                }
                if a[4] != b[4] {
                    tape::CmdSetStencilCompareMask(commands, w, a[4]);
                }
                if a[5] != b[5] {
                    tape::CmdSetStencilWriteMask(commands, w, a[5]);
                }
            }
        }

        - "drawIndexedPrimitives:indexCount:indexType:indexBuffer:indexBufferOffset:" "v@:QQQ@Q"
        fn(me: Id, s: Sel, p: usize, n: usize, k: usize, b: Id, o: usize) {
            indexed(me, p, n, k, b, o, 1, 0, 0)
        }

        - "drawIndexedPrimitives:indexCount:indexType:indexBuffer:indexBufferOffset:instanceCount:" "v@:QQQ@QQ"
        fn(me: Id, s: Sel, p: usize, n: usize, k: usize, b: Id, o: usize, i: usize) {
            indexed(me, p, n, k, b, o, i, 0, 0)
        }

        - "drawIndexedPrimitives:indexCount:indexType:indexBuffer:indexBufferOffset:instanceCount:baseVertex:baseInstance:" "v@:QQQ@QQqQ"
        fn(
            me: Id,
            s: Sel,
            p: usize,
            n: usize,
            k: usize,
            b: Id,
            o: usize,
            i: usize,
            v: isize,
            i0: usize,
        ) {
            indexed(me, p, n, k, b, o, i, v, i0)
        }

        - "drawPrimitives:vertexStart:vertexCount:" "v@:QQQ"
        fn(me: Id, s: Sel, p: usize, v: usize, n: usize) {
            plain(me, p, v, n, 1, 0)
        }

        - "drawPrimitives:vertexStart:vertexCount:instanceCount:" "v@:QQQQ"
        fn(me: Id, s: Sel, p: usize, v: usize, n: usize, i: usize) {
            plain(me, p, v, n, i, 0)
        }

        - "drawPrimitives:vertexStart:vertexCount:instanceCount:baseInstance:" "v@:QQQQQ"
        fn(me: Id, s: Sel, p: usize, v: usize, n: usize, i: usize, i0: usize) {
            plain(me, p, v, n, i, i0)
        }

        - "drawPrimitives:indirectBuffer:indirectBufferOffset:" "v@:Q@Q"
        fn(me: Id, s: Sel, p: usize, b: Id, o: usize) {
            let render = &mut *data_of::<Render>(me);
            if b == 0 || !ready(render, p) {
                return;
            }
            indirect(render, b);
            let x = &*data_of::<Buf>(b);
            tape::CmdDrawIndirect(render.commands, x.vk, x.off + o as u64, 1, 16);
        }

        - "drawIndexedPrimitives:indexType:indexBuffer:indexBufferOffset:indirectBuffer:indirectBufferOffset:" "v@:QQ@Q@Q"
        fn(me: Id, s: Sel, p: usize, k: usize, ib: Id, io: usize, b: Id, o: usize) {
            let render = &mut *data_of::<Render>(me);
            if b == 0 || ib == 0 || !ready(render, p) {
                return;
            }
            indirect(render, b);
            indirect(render, ib);
            let i = &*data_of::<Buf>(ib);
            tape::CmdBindIndexBuffer(render.commands, i.vk, i.off + io as u64, k as u32);
            render.index_buffer = 0;
            let x = &*data_of::<Buf>(b);
            tape::CmdDrawIndexedIndirect(render.commands, x.vk, x.off + o as u64, 1, 20);
        }

        - "setViewport:" "v@:{?=dddddd}"
        fn(me: Id, s: Sel, v: View) {
            viewports(&mut *data_of::<Render>(me), &[v.0])
        }

        - "setViewports:count:" "v@:^{?=dddddd}Q"
        fn(me: Id, s: Sel, v: *const [f64; 6], n: usize) {
            if n > 0 {
                viewports(&mut *data_of::<Render>(me), std::slice::from_raw_parts(v, n))
            }
        }

        - "setScissorRect:" "v@:{?=QQQQ}"
        fn(me: Id, s: Sel, r: Cut) {
            let r = r.0;
            tape::CmdSetScissorWithCount(
                (*data_of::<Render>(me)).commands,
                1,
                &vk::Rect2D {
                    x: r[0] as i32,
                    y: r[1] as i32,
                    w: r[2] as u32,
                    h: r[3] as u32,
                },
            );
        }

        - "setScissorRects:count:" "v@:^{?=QQQQ}Q"
        fn(me: Id, s: Sel, r: *const [usize; 4], n: usize) {
            let bytes: Vec<_> = std::slice::from_raw_parts(r, n)
                .iter()
                .map(|r| vk::Rect2D {
                    x: r[0] as i32,
                    y: r[1] as i32,
                    w: r[2] as u32,
                    h: r[3] as u32,
                })
                .collect();
            if n > 0 {
                tape::CmdSetScissorWithCount((*data_of::<Render>(me)).commands, n as u32, bytes.as_ptr());
            }
        }

        - "setCullMode:" "v@:Q"
        fn(me: Id, s: Sel, v: usize) {
            let render = &mut *data_of::<Render>(me);
            if render.cull != v {
                render.cull = v;
                tape::CmdSetCullMode(render.commands, v as u32);
            }
        }

        - "setFrontFacingWinding:" "v@:Q"
        fn(me: Id, s: Sel, v: usize) {
            let render = &mut *data_of::<Render>(me);
            if render.front != v {
                render.front = v;
                tape::CmdSetFrontFace(render.commands, 1 - v.min(1) as u32);
            }
        }

        - "setTriangleFillMode:" "v@:Q"
        fn(me: Id, s: Sel, v: usize) {
            let render = &mut *data_of::<Render>(me);
            if render.fill != v {
                render.fill = v;
                tape::CmdSetPolygonModeEXT(render.commands, v as u32);
            }
        }

        - "setDepthClipMode:" "v@:Q"
        fn(me: Id, s: Sel, v: usize) {
            let render = &mut *data_of::<Render>(me);
            if render.clip != v {
                render.clip = v;
                tape::CmdSetDepthClampEnableEXT(render.commands, v as u32);
                tape::CmdSetDepthClipEnableEXT(render.commands, 1 - v.min(1) as u32);
            }
        }

        - "setDepthBias:slopeScale:clamp:" "v@:fff"
        fn(me: Id, s: Sel, a: f32, b: f32, c: f32) {
            let render = &mut *data_of::<Render>(me);
            let n = [a, b, c];
            if render.bias == n {
                return;
            }
            let (was, on) = (render.bias != [0.0; 3], n != [0.0; 3]);
            render.bias = n;
            if was != on {
                tape::CmdSetDepthBiasEnable(render.commands, on as u32);
            }
            if on {
                tape::CmdSetDepthBias(render.commands, a, c, b);
            }
        }

        - "setStencilReferenceValue:" "v@:I"
        fn(me: Id, s: Sel, v: u32) {
            let render = &mut *data_of::<Render>(me);
            if render.sref != [v; 2] {
                render.sref = [v; 2];
                tape::CmdSetStencilReference(render.commands, 3, v);
            }
        }

        - "setStencilFrontReferenceValue:backReferenceValue:" "v@:II"
        fn(me: Id, s: Sel, a: u32, b: u32) {
            let render = &mut *data_of::<Render>(me);
            render.sref = [a, b];
            tape::CmdSetStencilReference(render.commands, 1, a);
            tape::CmdSetStencilReference(render.commands, 2, b);
        }

        - "setBlendColorRed:green:blue:alpha:" "v@:ffff"
        fn(me: Id, s: Sel, r: f32, g: f32, b: f32, a: f32) {
            let render = &mut *data_of::<Render>(me);
            let n = [r, g, b, a];
            if render.blend != n {
                render.blend = n;
                tape::CmdSetBlendConstants(render.commands, n.as_ptr());
            }
        }

        - "setVisibilityResultMode:offset:" "v@:QQ"
        fn(me: Id, s: Sel, m: usize, o: usize) {
            let render = &mut *data_of::<Render>(me);
            stop_query(render);
            if m == 0 || render.visible == 0 {
                return;
            }
            let queries = (*rec(render)).queries();
            let (h, i) = *queries;
            queries.1 += 1;
            render.query = (h, i);
            render.counts.push((h, i, o as u64));
            tape::CmdBeginQuery(render.commands, h, i, (m == 2) as u32);
        }

        - "endEncoding" "v@:"
        fn(me: Id, s: Sel) {
            end(&mut *data_of::<Render>(me));
        }

        - "dealloc" "v@:"
        fn(me: Id, s: Sel) {
            end(&mut *data_of::<Render>(me));
            super_dealloc(me);
        }

        - "setColorStoreAction:atIndex:" "v@:QQ"
        fn(me: Id, s: Sel, a: usize, i: usize) {
            once!("a store action set while drawing is ignored");
        }

        - "setDepthStoreAction:" "v@:Q"
        fn(me: Id, s: Sel, a: usize) {
            once!("a store action set while drawing is ignored");
        }

        - "setStencilStoreAction:" "v@:Q"
        fn(me: Id, s: Sel, a: usize) {
            once!("a store action set while drawing is ignored");
        }

        - "textureBarrier" "v@:"
        fn(me: Id, s: Sel) {
            once!("a barrier inside a render pass is ignored");
        }

        - "memoryBarrierWithScope:afterStages:beforeStages:" "v@:QQQ"
        fn(me: Id, s: Sel, k: usize, a: usize, b: usize) {
            once!("a barrier inside a render pass is ignored");
        }

        - "memoryBarrierWithResources:count:afterStages:beforeStages:" "v@:^@QQQ"
        fn(me: Id, s: Sel, r: usize, n: usize, a: usize, b: usize) {
            once!("a barrier inside a render pass is ignored");
        }

        - "device" "@@:"
        fn(me: Id, s: Sel) -> Id {
            device::object()
        }

        - "label" "@@:"
        fn(me: Id, s: Sel) -> Id {
            (*data_of::<Render>(me)).label.0
        }

        - "setLabel:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {
            (*data_of::<Render>(me)).label = Obj(msg!(v, "copyWithZone:", (usize) -> Id, 0));
        }

        - "useResource:usage:" "v@:@Q"
        fn(me: Id, s: Sel, r: Id, u: usize) {}

        - "useResource:usage:stages:" "v@:@QQ"
        fn(me: Id, s: Sel, r: Id, u: usize, t: usize) {}

        - "useResources:count:usage:" "v@:^@QQ"
        fn(me: Id, s: Sel, r: usize, n: usize, u: usize) {}

        - "useResources:count:usage:stages:" "v@:^@QQQ"
        fn(me: Id, s: Sel, r: usize, n: usize, u: usize, t: usize) {}

        - "useHeap:" "v@:@"
        fn(me: Id, s: Sel, h: Id) {}

        - "useHeap:stages:" "v@:@Q"
        fn(me: Id, s: Sel, h: Id, t: usize) {}

        - "useHeaps:count:" "v@:^@Q"
        fn(me: Id, s: Sel, h: usize, n: usize) {}

        - "updateFence:afterStages:" "v@:@Q"
        fn(me: Id, s: Sel, f: Id, t: usize) {}

        - "waitForFence:beforeStages:" "v@:@Q"
        fn(me: Id, s: Sel, f: Id, t: usize) {}

        - "pushDebugGroup:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {}

        - "popDebugGroup" "v@:"
        fn(me: Id, s: Sel) {}

        - "insertDebugSignpost:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {}
    }

    class YXMetalParallelEncoder: NSObject [Parallel] {
        - "device" "@@:"
        fn(me: Id, s: Sel) -> Id {
            device::object()
        }

        - "label" "@@:"
        fn(me: Id, s: Sel) -> Id {
            (*data_of::<Parallel>(me)).label.0
        }

        - "setLabel:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {
            (*data_of::<Parallel>(me)).label = Obj(msg!(v, "copyWithZone:", (usize) -> Id, 0));
        }

        - "renderCommandEncoder" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let parallel = &mut *data_of::<Parallel>(me);
            let rec = Box::into_raw(sync::Rec::get());
            let c = (*rec).begin_with_heaps();
            let set = parallel.set.as_ref().unwrap();
            set.start(c, 6);
            let object = make(
                "YXMetalPart",
                Part {
                    rec,
                    pass: Box::new(Pass {
                        id: (*parallel.pass).id,
                        on: V | F | A,
                        ..Default::default()
                    }),
                    commands: c,
                    held: vec![],
                },
            );
            parallel.parts.push(object);
            encoder(
                parallel.cmd,
                c,
                &raw mut *(*data_of::<Part>(object)).pass,
                set,
                0,
                objc_retain(object),
            )
        }

        - "endEncoding" "v@:"
        fn(me: Id, s: Sel) {
            end_parallel(&mut *data_of::<Parallel>(me));
        }

        - "dealloc" "v@:"
        fn(me: Id, s: Sel) {
            end_parallel(&mut *data_of::<Parallel>(me));
            super_dealloc(me);
        }

        - "setColorStoreAction:atIndex:" "v@:QQ"
        fn(me: Id, s: Sel, a: usize, i: usize) {
            once!("a store action set while drawing is ignored");
        }

        - "setDepthStoreAction:" "v@:Q"
        fn(me: Id, s: Sel, a: usize) {
            once!("a store action set while drawing is ignored");
        }

        - "setStencilStoreAction:" "v@:Q"
        fn(me: Id, s: Sel, a: usize) {
            once!("a store action set while drawing is ignored");
        }

        - "pushDebugGroup:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {}

        - "popDebugGroup" "v@:"
        fn(me: Id, s: Sel) {}

        - "insertDebugSignpost:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {}
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct View([f64; 6]);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Cut([usize; 4]);
