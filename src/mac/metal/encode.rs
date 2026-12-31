use std::collections::VecDeque;

use super::format::Format;
use super::pipeline::Comp;
use super::resource::*;
use super::shader::Layout;
use super::sync::{self, Pass, Rec, C, T};
use super::track::{self, Track, GENERAL};
use super::*;

#[derive(Default)]
pub struct Queue {
    label: Obj,
    order: Mutex<VecDeque<(Id, bool)>>,
}

pub struct Cmd {
    pub rec: *mut Rec,
    seq: u64,
    queue: Obj,
    status: AtomicU32,
    pub retain: bool,
    pub held: Vec<Obj>,
    pub presents: Vec<(Id, f64, f64)>,
    sched: Vec<Id>,
    done: Vec<Id>,
    wait: (Mutex<bool>, Condvar),
    label: Obj,
    pub waits: Vec<(Obj, u64)>,
    pub signals: Vec<(Obj, u64)>,
    queued: bool,
    log: Vec<Touched>,
    info: Obj,
    pub pace: u64,
}

impl Default for Cmd {
    fn default() -> Self {
        Cmd {
            rec: std::ptr::null_mut(),
            seq: 0,
            queue: Obj(0),
            status: AtomicU32::new(0),
            retain: false,
            held: vec![],
            presents: vec![],
            sched: vec![],
            done: vec![],
            wait: Default::default(),
            label: Obj(0),
            waits: vec![],
            signals: vec![],
            queued: false,
            log: vec![],
            info: Obj(0),
            pace: 0,
        }
    }
}

pub fn new_queue() -> Id {
    unsafe { make("YXMetalQueue", Queue::default()) }
}

unsafe fn new_cmd(queue: Id, retain: bool) -> Id {
    objc_autorelease(fill("YXMetalCommandBuffer", |command: &mut Cmd| {
        command.rec = Box::into_raw(Rec::get());
        command.seq = sync::born();
        command.queue = Obj::keep(queue);
        command.retain = retain;
    }))
}

impl Drop for Cmd {
    fn drop(&mut self) {
        if !self.rec.is_null() {
            unsafe {
                Box::from_raw(self.rec).give();
                sync::died(self.seq);
            }
        }
        for object in self
            .sched
            .drain(..)
            .chain(self.done.drain(..))
            .chain(self.presents.drain(..).map(|p| p.0))
        {
            unsafe { objc_release(object) }
        }
    }
}

impl Cmd {
    pub fn queue(&self) -> Id {
        self.queue.0
    }

    pub unsafe fn scheduled(&mut self, id: Id) {
        {
            let _l = self.wait.0.lock().unwrap();
            self.status.store(3, Release);
        }
        self.wait.1.notify_all();
        for b in std::mem::take(&mut self.sched) {
            call_block!(b, (Id) -> (), id);
            objc_release(b);
        }
    }

    pub unsafe fn clean(id: Id) {
        let command = &mut *data_of::<Cmd>(id);
        Box::from_raw(std::mem::replace(&mut command.rec, std::ptr::null_mut())).give();
        for (e, v) in std::mem::take(&mut command.signals) {
            sync::signal(e.0, v);
        }
        sync::died(command.seq);
        command.held.clear();
    }

    pub unsafe fn tell(id: Id) {
        static ONE: Mutex<()> = Mutex::new(());
        let command = &mut *data_of::<Cmd>(id);
        command
            .status
            .store(if sync::LOST.load(Acquire) { 5 } else { 4 }, Release);
        {
            let _one = ONE.lock().unwrap();
            for b in std::mem::take(&mut command.done) {
                call_block!(b, (Id) -> (), id);
                objc_release(b);
            }
        }
        *command.wait.0.lock().unwrap() = true;
        command.wait.1.notify_all();
        objc_release(id);
    }

    pub unsafe fn hold(&mut self, o: Id) {
        self.held.push(Obj::keep(o));
    }

    unsafe fn pass(&mut self, on: u8) -> *mut Pass {
        let record = &mut *self.rec;
        if on == T {
            if let Some(latest) = record.latest() {
                if latest.on == T && !latest.full {
                    return latest;
                }
            }
        }
        self.log.clear();
        let c = if on == T {
            record.begin()
        } else {
            record.begin_with_heaps()
        };
        let p = record.pass(on);
        (*p).commands = c;
        p
    }

    unsafe fn touch(
        &mut self,
        pass: *mut Pass,
        on: u8,
        what: u64,
        a: (u64, u64),
        b: (u64, u64),
        write: bool,
        stamps: &Stamps,
        track: *mut Track,
    ) {
        let hit = self.log.iter().any(|touched| {
            touched.what == what
                && (write || touched.write)
                && touched.bytes.0 < a.1
                && a.0 < touched.bytes.1
                && touched.parts.0 < b.1
                && b.0 < touched.parts.1
        });
        if hit || self.log.len() >= 128 {
            sync::barrier((*pass).commands, on, on);
            self.log.clear();
        }
        self.log.push(Touched {
            what,
            bytes: a,
            parts: b,
            write,
        });
        let id = (*pass).id;
        let (r, w) = (stamps.read.load(Relaxed), stamps.wrote.load(Relaxed));
        if w != id {
            Pass::after(&mut (*pass).raw, w);
        }
        if !track.is_null() {
            let (reads, writes) = if write { (0, on) } else { (on, 0) };
            if on == T {
                let layout = (*track).copied(write);
                (*pass)
                    .touch(track, reads, writes, layout)
                    .also_copied(layout, (*pass).commands);
            } else {
                (*pass).touch(track, reads, writes, (*track).sampled());
            }
        }
        if write {
            if r != id {
                Pass::after(&mut (*pass).war, r);
            }
            stamps.wrote.store(id, Relaxed);
            if track.is_null() {
                (*pass).release |= on;
            }
        } else {
            stamps.seen(id);
        }
    }
}

#[derive(Clone, Copy)]
struct Touched {
    what: u64,
    bytes: (u64, u64),
    parts: (u64, u64),
    write: bool,
}

pub struct Copy {
    cmd: Id,
    pass: *mut Pass,
    label: Obj,
}

impl Default for Copy {
    fn default() -> Self {
        Copy {
            cmd: 0,
            pass: std::ptr::null_mut(),
            label: Obj(0),
        }
    }
}

impl Copy {
    unsafe fn buf(&self, b: Id, at_: usize, count: usize, write: bool) -> (Handle, u64) {
        let command = &mut *data_of::<Cmd>(self.cmd);
        if command.retain {
            command.hold(b);
        }
        let buffer = &*data_of::<Buf>(b);
        let o = buffer.off + at_ as u64;
        command.touch(
            self.pass,
            T,
            buffer.vk,
            (o, o + count as u64),
            (0, 1),
            write,
            &buffer.stamps,
            std::ptr::null_mut(),
        );
        if write && buffer.map != 0 {
            (*self.pass).host = true;
        }
        (buffer.vk, o)
    }

    unsafe fn tex(
        &self,
        t: Id,
        level: usize,
        levels: usize,
        slice: usize,
        slices: usize,
        write: bool,
    ) -> &'static Tex {
        let command = &mut *data_of::<Cmd>(self.cmd);
        if command.retain {
            command.hold(t);
        }
        let texture = &*data_of::<Tex>(t);
        let (l, s) = (
            (texture.level as usize + level) as u64,
            (texture.layer as usize + slice) as u64,
        );
        command.touch(
            self.pass,
            T,
            texture.image,
            (l, l + levels as u64),
            (s, s + slices as u64),
            write,
            &*texture.stamps,
            texture.track,
        );
        texture
    }

    unsafe fn command_buffer(&self) -> usize {
        (*self.pass).commands
    }

    unsafe fn layout(&self, texture: &Tex) -> u32 {
        let uses = &(*self.pass).uses;
        let known = uses.iter().find(|u| u.track == texture.track);
        known.map_or(GENERAL, |u| u.leave)
    }
}

fn aspect(format: &Format, options: usize) -> (u32, Format) {
    if format.aspect != 6 {
        return (format.aspect, *format);
    }
    let s = options & 2 != 0;
    (
        if s { 4 } else { 2 },
        Format {
            bytes: if s { 1 } else { 4 },
            ..*format
        },
    )
}

unsafe fn buffer_image(
    me: Id,
    b: Id,
    off: usize,
    row: usize,
    picture: usize,
    size: Size,
    t: Id,
    slice: usize,
    level: usize,
    o: (usize, usize, usize),
    options: usize,
    into: bool,
) {
    let copy = &*data_of::<Copy>(me);
    if b == 0 || t == 0 || size.w * size.h * size.depth == 0 {
        return;
    }
    let x = &*data_of::<Tex>(t);
    let (asp, format) = aspect(&x.format, options);
    let (h, at_) = copy.buf(b, off, bytes(&format, &size, row, picture), !into);
    let x = copy.tex(t, level, 1, slice, 1, into);
    let (l, ph) = pitch(&format, row, picture, &size);
    let (mut sub, to, extent) = place(
        x,
        &Region {
            x: o.0,
            y: o.1,
            z: o.2,
            size: size,
        },
        level,
        slice,
    );
    sub.aspect = asp;
    let buffer_image_copy = vk::BufferImageCopy {
        offset: at_,
        row: l,
        height: ph,
        sub,
        at: to,
        extent,
    };
    if into {
        vk::CmdCopyBufferToImage(
            copy.command_buffer(),
            h,
            x.image,
            copy.layout(x),
            1,
            &buffer_image_copy,
        );
    } else {
        vk::CmdCopyImageToBuffer(
            copy.command_buffer(),
            x.image,
            copy.layout(x),
            h,
            1,
            &buffer_image_copy,
        );
    }
}

unsafe fn image_image(
    me: Id,
    a: Id,
    sl: usize,
    lv: usize,
    o: (usize, usize, usize),
    size: Size,
    b: Id,
    dsl: usize,
    dlv: usize,
    d: (usize, usize, usize),
) {
    let copy = &*data_of::<Copy>(me);
    if a == 0 || b == 0 {
        return;
    }
    let x = copy.tex(a, lv, 1, sl, 1, false);
    let y = copy.tex(b, dlv, 1, dsl, 1, true);
    let (src, from, extent) = place(
        x,
        &Region {
            x: o.0,
            y: o.1,
            z: o.2,
            size: size,
        },
        lv,
        sl,
    );
    let (dst, to, _) = place(
        y,
        &Region {
            x: d.0,
            y: d.1,
            z: d.2,
            size: size,
        },
        dlv,
        dsl,
    );
    let all = |mut l: vk::ImageSubresourceLayers, t: &Tex| {
        l.aspect = t.format.aspect;
        l
    };
    vk::CmdCopyImage(
        copy.command_buffer(),
        x.image,
        copy.layout(x),
        y.image,
        copy.layout(y),
        1,
        &vk::ImageCopy {
            src: all(src, x),
            from,
            dst: all(dst, y),
            to,
            extent,
        },
    );
}

type Point3 = (usize, usize, usize);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Origin(pub usize, pub usize, pub usize);

impl Origin {
    fn as_tuple(self) -> Point3 {
        (self.0, self.1, self.2)
    }
}

pub struct Compute {
    cmd: Id,
    pass: *mut Pass,
    pipe: *const Comp,
    free: bool,
    push: [u32; 64],
    bufd: u32,
    texd: u128,
    smpd: u32,
    addr: [u64; 31],
    bufs: [Id; 31],
    tex: [u64; 128],
    texs: [Id; 128],
    smp: [u32; 16],
    label: Obj,
}

impl Default for Compute {
    fn default() -> Self {
        Compute {
            push: [!0; 64],
            ..unsafe { std::mem::zeroed() }
        }
    }
}

impl Compute {
    unsafe fn command(&mut self) -> &'static mut Cmd {
        &mut *data_of::<Cmd>(self.cmd)
    }

    unsafe fn ready(&mut self, size: [u32; 3]) -> bool {
        if self.pipe.is_null() {
            once!("dispatch without a pipeline");
            return false;
        }
        let pipe = &*self.pipe;
        let commands = (*self.pass).commands;
        let vkp = pipe.sized(size);
        if vkp == 0 {
            return false;
        }
        vk::CmdBindPipeline(commands, 1, vkp);
        let lay = &pipe.lay;
        let command = self.command();

        if !self.free {
            let mut buffers = lay.bufs;
            while buffers != 0 {
                let i = buffers.trailing_zeros() as usize;
                buffers &= buffers - 1;
                let buffer = self.bufs[i];
                if buffer == 0 {
                    continue;
                }
                let b = &*data_of::<Buf>(buffer);
                let w = lay.wbufs >> i & 1 != 0;
                let o = b.off + (self.addr[i] - b.addr);
                command.touch(
                    self.pass,
                    C,
                    b.vk,
                    (o, b.off + b.len as u64),
                    (0, 1),
                    w,
                    &b.stamps,
                    std::ptr::null_mut(),
                );
                if w && b.map != 0 {
                    (*self.pass).host = true;
                }
            }
        } else {
            let mut buffers = lay.bufs;
            while buffers != 0 {
                let i = buffers.trailing_zeros() as usize;
                buffers &= buffers - 1;
                let buffer = self.bufs[i];
                if buffer != 0 {
                    let b = &*data_of::<Buf>(buffer);
                    let id = (*self.pass).id;
                    if lay.wbufs >> i & 1 != 0 {
                        let r = b.stamps.read.load(Relaxed);
                        if r != id {
                            Pass::after(&mut (*self.pass).war, r);
                        }
                        b.stamps.wrote.store(id, Relaxed);
                        (*self.pass).release |= C;
                        if b.map != 0 {
                            (*self.pass).host = true;
                        }
                    } else {
                        b.stamps.seen(id);
                    }
                }
            }
        }
        let mut textures = lay.texs;
        while textures != 0 {
            let i = textures.trailing_zeros() as usize;
            textures &= textures - 1;
            let texture = self.texs[i];
            if texture == 0 {
                continue;
            }
            let t = &*data_of::<Tex>(texture);
            let w = lay.wtexs >> i & 1 != 0;
            if self.free {
                if !t.track.is_null() {
                    let written = if w { C } else { 0 };
                    (*self.pass).touch(t.track, C, written, track::sampled(t.track));
                }
                (*t.stamps).seen((*self.pass).id);
                continue;
            }
            let (a, b) = (
                (
                    t.level as u64,
                    t.level as u64
                        + if lay.stores >> i & 1 != 0 {
                            1
                        } else {
                            t.desc.levels as u64
                        },
                ),
                (t.layer as u64, (t.layer + t.layers) as u64),
            );
            if t.texels {
                let buffer = &*data_of::<Buf>(t.buffer.0);
                command.touch(
                    self.pass,
                    C,
                    buffer.vk,
                    (buffer.off, buffer.off + buffer.len as u64),
                    (0, 1),
                    w,
                    &buffer.stamps,
                    std::ptr::null_mut(),
                );
            } else {
                command.touch(self.pass, C, t.image, a, b, w, &*t.stamps, t.track);
            }
        }
        let (mut lo, mut hi) = (64, 0);
        lay.fill(
            &mut self.push,
            (self.bufd, self.texd, self.smpd),
            &self.addr,
            &self.tex,
            &self.smp,
            &mut *command.rec,
            &mut lo,
            &mut hi,
        );
        (self.bufd, self.texd, self.smpd) = (0, 0, 0);
        if hi > lo {
            push(commands, &self.push, lo, hi);
        }
        true
    }

    unsafe fn buf(&mut self, b: Id, off: usize, i: usize) {
        if i >= 31 {
            return;
        }
        let a = if b == 0 {
            gpu().zero
        } else {
            if self.command().retain {
                self.command().hold(b);
            }
            (*data_of::<Buf>(b)).addr + off as u64
        };
        self.bufs[i] = b;
        self.addr[i] = a;
        self.bufd |= 1 << i;
    }

    unsafe fn texture(&mut self, t: Id, i: usize) {
        if i >= 128 {
            return;
        }
        if t != 0 && self.command().retain {
            self.command().hold(t);
        }
        self.texs[i] = t;
        self.tex[i] = if t == 0 {
            0
        } else {
            (*data_of::<Tex>(t)).bound()
        };
        self.texd |= 1 << i;
    }
}

#[inline(always)]
pub unsafe fn push(c: usize, p: &[u32; 64], lo: usize, hi: usize) {
    let (at_, d) = (lo as u32 * 4, p.as_ptr().add(lo));
    if let Some(k) = &gpu().heaps.classic {
        k.push(c, at_, (hi - lo) as u32 * 4, d);
        return;
    }
    vk::CmdPushDataEXT(
        c,
        &vk::PushDataInfoEXT {
            offset: at_,
            data: vk::HostAddressRangeEXT {
                at: d as usize,
                size: (hi - lo) * 4,
            },
            ..Default::default()
        },
    );
}

impl Layout {
    #[inline(always)]
    pub unsafe fn fill(
        &self,
        push: &mut [u32; 64],
        d: (u32, u128, u32),
        addr: &[u64; 31],
        tex: &[u64; 128],
        smp: &[u32; 16],
        rec: &mut Rec,
        lo: &mut usize,
        hi: &mut usize,
    ) {
        let p = push.as_mut_ptr();

        macro_rules! word {
            ($w:expr, $v:expr) => {{
                let (w, v) = ($w as usize, $v);
                if *p.add(w) != v {
                    *p.add(w) = v;
                    if w < *lo {
                        *lo = w;
                    }
                    if w >= *hi {
                        *hi = w + 1;
                    }
                }
            }};
        }
        let mut buffers = d.0 & self.bufs;
        while buffers != 0 {
            let i = buffers.trailing_zeros() as usize;
            buffers &= buffers - 1;
            let (w, a) = (self.bpos[i] as usize, addr[i]);
            word!(w, a as u32);
            word!(w + 1, (a >> 32) as u32);
        }
        let mut m = d.1 & self.near;
        while m != 0 {
            let i = m.trailing_zeros() as usize;
            m &= m - 1;
            word!(
                self.tpos[i],
                (tex[i] >> (self.stores >> i & 1) as u32 * 32) as u32
            );
        }
        let mut snear = d.2 & self.snear;
        while snear != 0 {
            let i = snear.trailing_zeros() as usize;
            snear &= snear - 1;
            word!(self.spos[i], smp[i]);
        }

        if self.table != 0 && (d.1 & self.far.0 != 0 || d.2 & self.far.1 != 0) {
            let (at_, a, _, _) = rec.room(self.over.len() * 4, 16);
            for (k, (kind, i)) in self.over.iter().enumerate() {
                write_at(
                    at_ + k * 4,
                    match kind {
                        0 => tex[*i as usize] as u32,
                        1 => (tex[*i as usize] >> 32) as u32,
                        _ => smp[*i as usize],
                    },
                );
            }
            word!(self.table, a as u32);
            word!(self.table + 1, (a >> 32) as u32);
        }
    }
}

unsafe fn dispatch(me: Id, size: Size, t: Size) {
    let compute = &mut *data_of::<Compute>(me);
    if size.w * size.h * size.depth == 0 || !compute.ready([t.w as u32, t.h as u32, t.depth as u32])
    {
        return;
    }
    vk::CmdDispatch(
        (*compute.pass).commands,
        size.w as u32,
        size.h as u32,
        size.depth as u32,
    );
}

pub unsafe fn show(me: Id, object: Id, at_: f64, after: f64) {
    if object != 0 && layer::ask(object) {
        (*data_of::<Cmd>(me))
            .presents
            .push((objc_retain(object), at_, after));
    }
}

crate::classes! {
    class YXMetalQueue: NSObject [Queue] {
        - "device" "@@:"
        fn(me: Id, s: Sel) -> Id {
            device::object()
        }

        - "label" "@@:"
        fn(me: Id, s: Sel) -> Id {
            (*data_of::<Queue>(me)).label.0
        }

        - "setLabel:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {
            (*data_of::<Queue>(me)).label = Obj(msg!(v, "copyWithZone:", (usize) -> Id, 0));
        }

        - "commandBuffer" "@@:"
        fn(me: Id, s: Sel) -> Id {
            new_cmd(me, true)
        }

        - "commandBufferWithUnretainedReferences" "@@:"
        fn(me: Id, s: Sel) -> Id {
            new_cmd(me, false)
        }

        - "commandBufferWithDescriptor:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            new_cmd(me, d == 0 || (*data_of::<desc::CmdDesc>(d)).retained != 0)
        }

        - "insertDebugCaptureBoundary" "v@:"
        fn(me: Id, s: Sel) {}
    }

    class YXMetalCommandBuffer: NSObject [Cmd] {
        - "device" "@@:"
        fn(me: Id, s: Sel) -> Id {
            device::object()
        }

        - "commandQueue" "@@:"
        fn(me: Id, s: Sel) -> Id {
            (*data_of::<Cmd>(me)).queue.0
        }

        - "retainedReferences" "c@:"
        fn(me: Id, s: Sel) -> bool {
            (*data_of::<Cmd>(me)).retain
        }

        - "label" "@@:"
        fn(me: Id, s: Sel) -> Id {
            (*data_of::<Cmd>(me)).label.0
        }

        - "setLabel:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {
            (*data_of::<Cmd>(me)).label = Obj(msg!(v, "copyWithZone:", (usize) -> Id, 0));
        }

        - "status" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            (*data_of::<Cmd>(me)).status.load(Acquire) as usize
        }

        - "errorOptions" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            0
        }

        - "error" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let mut e = 0;
            if (*data_of::<Cmd>(me)).status.load(Acquire) == 5 {
                error(&mut e, "the graphics driver stopped");
            }
            e
        }

        - "userDictionary" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let command = &mut *data_of::<Cmd>(me);
            if command.info.0 == 0 {
                command.info = Obj(msg!(class("NSMutableDictionary"), "new", () -> Id));
            }
            command.info.0
        }

        - "enqueue" "v@:"
        fn(me: Id, s: Sel) {
            let command = &mut *data_of::<Cmd>(me);
            if command.queued {
                return;
            }
            command.queued = true;
            let _ = command.status.compare_exchange(0, 1, AcqRel, Relaxed);
            (*data_of::<Queue>(command.queue.0))
                .order
                .lock()
                .unwrap()
                .push_back((objc_retain(me), false));
        }

        - "commit" "v@:"
        fn(me: Id, s: Sel) {
            let command = &mut *data_of::<Cmd>(me);
            let queue = &*data_of::<Queue>(command.queue.0);
            if !command.presents.is_empty() {
                pooled(|| layer::finish(me));
            }
            command.status.store(2, Release);
            if (*command.rec).window() || !command.presents.is_empty() {
                command.pace = pace::commit();
            }
            let mut o = queue.order.lock().unwrap();
            if !command.queued {
                if o.is_empty() {
                    sync::commit(objc_retain(me));
                    return;
                }
                o.push_back((objc_retain(me), true));
            } else if let Some(x) = o.iter_mut().find(|x| x.0 == me) {
                x.1 = true;
            }
            while o.front().is_some_and(|x| x.1) {
                sync::commit(o.pop_front().unwrap().0);
            }
        }

        - "waitUntilCompleted" "v@:"
        fn(me: Id, s: Sel) {
            let command = &*data_of::<Cmd>(me);
            pace::hurry(|| {
                let mut d = command.wait.0.lock().unwrap();
                while !*d {
                    d = command.wait.1.wait(d).unwrap();
                }
            })
        }

        - "waitUntilScheduled" "v@:"
        fn(me: Id, s: Sel) {
            let command = &*data_of::<Cmd>(me);
            let mut d = command.wait.0.lock().unwrap();
            while command.status.load(Acquire) < 3 {
                d = command.wait.1.wait(d).unwrap();
            }
        }

        - "addCompletedHandler:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            (*data_of::<Cmd>(me)).done.push(_Block_copy(b));
        }

        - "addScheduledHandler:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            (*data_of::<Cmd>(me)).sched.push(_Block_copy(b));
        }

        - "presentDrawable:" "v@:@"
        fn(me: Id, s: Sel, d: Id) {
            show(me, d, 0.0, 0.0);
        }

        - "presentDrawable:atTime:" "v@:@d"
        fn(me: Id, s: Sel, d: Id, t: f64) {
            show(me, d, t, 0.0);
        }

        - "presentDrawable:afterMinimumDuration:" "v@:@d"
        fn(me: Id, s: Sel, d: Id, t: f64) {
            show(me, d, 0.0, t);
        }

        - "renderCommandEncoderWithDescriptor:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            render::begin(me, d)
        }

        - "parallelRenderCommandEncoderWithDescriptor:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            render::begin_parallel(me, d)
        }

        - "blitCommandEncoder" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let pass = (*data_of::<Cmd>(me)).pass(T);
            objc_autorelease(make(
                "YXMetalBlitEncoder",
                Copy {
                    cmd: objc_retain(me),
                    pass: pass,
                    label: Obj(0),
                },
            ))
        }

        - "blitCommandEncoderWithDescriptor:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            msg!(me, "blitCommandEncoder", () -> Id)
        }

        - "computeCommandEncoder" "@@:"
        fn(me: Id, s: Sel) -> Id {
            msg!(
                me,
                "computeCommandEncoderWithDispatchType:",
                (usize) -> Id,
                0
            )
        }

        - "computeCommandEncoderWithDescriptor:" "@@:@"
        fn(me: Id, s: Sel, d: Id) -> Id {
            msg!(
                me,
                "computeCommandEncoderWithDispatchType:",
                (usize) -> Id,
                if d == 0 {
                    0
                } else {
                    (*data_of::<desc::DispatchPass>(d)).kind
                }
            )
        }

        - "computeCommandEncoderWithDispatchType:" "@@:Q"
        fn(me: Id, s: Sel, k: usize) -> Id {
            let pass = (*data_of::<Cmd>(me)).pass(C);
            let object = create(class("YXMetalComputeEncoder"));
            let compute = &mut *data_of::<Compute>(object);
            compute.cmd = objc_retain(me);
            compute.pass = pass;
            compute.free = k == 1;
            compute.addr = [gpu().zero; 31];
            compute.bufd = !0;
            compute.texd = !0;
            compute.smpd = !0;
            objc_autorelease(object)
        }

        - "encodeWaitForEvent:value:" "v@:@Q"
        fn(me: Id, s: Sel, e: Id, v: u64) {
            (*data_of::<Cmd>(me)).waits.push((Obj::keep(e), v));
        }

        - "encodeSignalEvent:value:" "v@:@Q"
        fn(me: Id, s: Sel, e: Id, v: u64) {
            (*data_of::<Cmd>(me)).signals.push((Obj::keep(e), v));
        }

        - "pushDebugGroup:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {}

        - "popDebugGroup" "v@:"
        fn(me: Id, s: Sel) {}

        - "logs" "@@:"
        fn(me: Id, s: Sel) -> Id {
            0
        }
    }

    class YXMetalBlitEncoder: NSObject [Copy] {
        - "device" "@@:"
        fn(me: Id, s: Sel) -> Id {
            device::object()
        }

        - "label" "@@:"
        fn(me: Id, s: Sel) -> Id {
            (*data_of::<Copy>(me)).label.0
        }

        - "setLabel:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {
            (*data_of::<Copy>(me)).label = Obj(msg!(v, "copyWithZone:", (usize) -> Id, 0));
        }

        - "endEncoding" "v@:"
        fn(me: Id, s: Sel) {
            let e = &mut *data_of::<Copy>(me);
            objc_release(std::mem::take(&mut e.cmd));
        }

        - "dealloc" "v@:"
        fn(me: Id, s: Sel) {
            objc_release(std::mem::take(&mut (*data_of::<Copy>(me)).cmd));
            super_dealloc(me);
        }

        - "copyFromBuffer:sourceOffset:toBuffer:destinationOffset:size:" "v@:@Q@QQ"
        fn(me: Id, s: Sel, a: Id, ao: usize, b: Id, bo: usize, n: usize) {
            if a == 0 || b == 0 || n == 0 {
                return;
            }
            let copy = &*data_of::<Copy>(me);
            let (x, xo) = copy.buf(a, ao, n, false);
            let (y, yo) = copy.buf(b, bo, n, true);
            vk::CmdCopyBuffer(
                copy.command_buffer(),
                x,
                y,
                1,
                &vk::BufferCopy {
                    src: xo,
                    dst: yo,
                    size: n as u64,
                },
            );
        }

        - "copyFromBuffer:sourceOffset:sourceBytesPerRow:sourceBytesPerImage:sourceSize:toTexture:destinationSlice:destinationLevel:destinationOrigin:" "v@:@QQQ{?=QQQ}@QQ{?=QQQ}"
        fn(
            me: Id,
            s: Sel,
            b: Id,
            off: usize,
            row: usize,
            pic: usize,
            z: Size,
            t: Id,
            sl: usize,
            lv: usize,
            o: Origin,
        ) {
            buffer_image(me, b, off, row, pic, z, t, sl, lv, o.as_tuple(), 0, true)
        }

        - "copyFromBuffer:sourceOffset:sourceBytesPerRow:sourceBytesPerImage:sourceSize:toTexture:destinationSlice:destinationLevel:destinationOrigin:options:" "v@:@QQQ{?=QQQ}@QQ{?=QQQ}Q"
        fn(
            me: Id,
            s: Sel,
            b: Id,
            off: usize,
            row: usize,
            pic: usize,
            z: Size,
            t: Id,
            sl: usize,
            lv: usize,
            o: Origin,
            x: usize,
        ) {
            buffer_image(me, b, off, row, pic, z, t, sl, lv, o.as_tuple(), x, true)
        }

        - "copyFromTexture:sourceSlice:sourceLevel:sourceOrigin:sourceSize:toBuffer:destinationOffset:destinationBytesPerRow:destinationBytesPerImage:" "v@:@QQ{?=QQQ}{?=QQQ}@QQQ"
        fn(
            me: Id,
            s: Sel,
            t: Id,
            sl: usize,
            lv: usize,
            o: Origin,
            z: Size,
            b: Id,
            off: usize,
            row: usize,
            pic: usize,
        ) {
            buffer_image(me, b, off, row, pic, z, t, sl, lv, o.as_tuple(), 0, false)
        }

        - "copyFromTexture:sourceSlice:sourceLevel:sourceOrigin:sourceSize:toBuffer:destinationOffset:destinationBytesPerRow:destinationBytesPerImage:options:" "v@:@QQ{?=QQQ}{?=QQQ}@QQQQ"
        fn(
            me: Id,
            s: Sel,
            t: Id,
            sl: usize,
            lv: usize,
            o: Origin,
            z: Size,
            b: Id,
            off: usize,
            row: usize,
            pic: usize,
            x: usize,
        ) {
            buffer_image(me, b, off, row, pic, z, t, sl, lv, o.as_tuple(), x, false)
        }

        - "copyFromTexture:sourceSlice:sourceLevel:sourceOrigin:sourceSize:toTexture:destinationSlice:destinationLevel:destinationOrigin:" "v@:@QQ{?=QQQ}{?=QQQ}@QQ{?=QQQ}"
        fn(
            me: Id,
            s: Sel,
            a: Id,
            sl: usize,
            lv: usize,
            o: Origin,
            z: Size,
            b: Id,
            dsl: usize,
            dlv: usize,
            d: Origin,
        ) {
            image_image(me, a, sl, lv, o.as_tuple(), z, b, dsl, dlv, d.as_tuple())
        }

        - "copyFromTexture:sourceSlice:sourceLevel:toTexture:destinationSlice:destinationLevel:sliceCount:levelCount:" "v@:@QQ@QQQQ"
        fn(
            me: Id,
            s: Sel,
            a: Id,
            sl: usize,
            lv: usize,
            b: Id,
            dsl: usize,
            dlv: usize,
            slices: usize,
            levels: usize,
        ) {
            let copy = &*data_of::<Copy>(me);
            if a == 0 || b == 0 || slices * levels == 0 {
                return;
            }
            let x = copy.tex(a, lv, levels, sl, slices, false);
            let y = copy.tex(b, dlv, levels, dsl, slices, true);
            let offset = vk::Offset3D::default();
            let image_copies: Vec<_> = (0..levels)
                .map(|k| vk::ImageCopy {
                    src: vk::ImageSubresourceLayers {
                        aspect: x.format.aspect,
                        level: x.level + (lv + k) as u32,
                        layer: x.layer + sl as u32,
                        layers: slices as u32,
                    },
                    from: offset,
                    dst: vk::ImageSubresourceLayers {
                        aspect: y.format.aspect,
                        level: y.level + (dlv + k) as u32,
                        layer: y.layer + dsl as u32,
                        layers: slices as u32,
                    },
                    to: offset,
                    extent: x.extent(lv + k),
                })
                .collect();
            vk::CmdCopyImage(
                copy.command_buffer(),
                x.image,
                copy.layout(x),
                y.image,
                copy.layout(y),
                image_copies.len() as u32,
                image_copies.as_ptr(),
            );
        }

        - "copyFromTexture:toTexture:" "v@:@@"
        fn(me: Id, s: Sel, a: Id, b: Id) {
            if a == 0 || b == 0 {
                return;
            }
            let (x, y) = (&*data_of::<Tex>(a), &*data_of::<Tex>(b));
            let first = (0..x.desc.levels)
                .find(|l| x.extent(*l).w == y.extent(0).w && x.extent(*l).h == y.extent(0).h)
                .unwrap_or(0);
            msg!(
                me,
                "copyFromTexture:sourceSlice:sourceLevel:toTexture:destinationSlice:destinationLevel:sliceCount:levelCount:",
                (Id, usize, usize, Id, usize, usize, usize, usize) -> (),
                a,
                0,
                first,
                b,
                0,
                0,
                x.layers.min(y.layers) as usize,
                (x.desc.levels - first).min(y.desc.levels)
            );
        }

        - "fillBuffer:range:value:" "v@:@{_NSRange=QQ}C"
        fn(me: Id, s: Sel, b: Id, r: Range, v: u8) {
            if b == 0 || r.count == 0 {
                return;
            }
            let copy = &*data_of::<Copy>(me);
            let (h, o) = copy.buf(b, r.at, r.count, true);
            if (o | r.count as u64) & 3 == 0 {
                vk::CmdFillBuffer(copy.command_buffer(), h, o, r.count as u64, v as u32 * 0x0101_0101);
                return;
            }
            let (at_, _, from, fo) = (*(*data_of::<Cmd>(copy.cmd)).rec).room(r.count, 4);
            std::ptr::write_bytes(at_ as *mut u8, v, r.count);
            vk::CmdCopyBuffer(
                copy.command_buffer(),
                from,
                h,
                1,
                &vk::BufferCopy {
                    src: fo,
                    dst: o,
                    size: r.count as u64,
                },
            );
        }

        - "generateMipmapsForTexture:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            if t == 0 {
                return;
            }
            let copy = &*data_of::<Copy>(me);
            let x = &*data_of::<Tex>(t);
            let layers = x.layers as usize;
            if x.format.aspect != 1 || format::abilities(x.format.vk) & 0x1000 == 0 {
                once!("mipmaps cannot be made for the pixel format {}", x.desc.format);
                return;
            }
            let end = |l: usize| {
                let extent = x.extent(l);
                [
                    vk::Offset3D::default(),
                    vk::Offset3D {
                        x: extent.w as i32,
                        y: extent.h as i32,
                        z: extent.d as i32,
                    },
                ]
            };
            let sub = |l: usize| vk::ImageSubresourceLayers {
                aspect: 1,
                level: x.level + l as u32,
                layer: x.layer,
                layers: layers as u32,
            };
            for level in 1..x.desc.levels {
                copy.tex(t, level - 1, 1, 0, layers, false);
                copy.tex(t, level, 1, 0, layers, true);
                vk::CmdBlitImage(
                    copy.command_buffer(),
                    x.image,
                    GENERAL,
                    x.image,
                    GENERAL,
                    1,
                    &vk::ImageBlit {
                        src: sub(level - 1),
                        from: end(level - 1),
                        dst: sub(level),
                        to: end(level),
                    },
                    1,
                );
            }
        }

        - "synchronizeResource:" "v@:@"
        fn(me: Id, s: Sel, r: Id) {
            if !super::objc::is_kind(r, "YXMetalBuffer") {
                return;
            }
            let buffer = &*data_of::<Buf>(r);
            if buffer.side.block.is_null() {
                return;
            }
            let copy = &*data_of::<Copy>(me);
            let (x, xo) = copy.buf(r, 0, buffer.len, false);
            vk::CmdCopyBuffer(
                copy.command_buffer(),
                x,
                buffer.side.block_of().buffer,
                1,
                &vk::BufferCopy {
                    src: xo,
                    dst: buffer.side.off,
                    size: buffer.len as u64,
                },
            );
            (*copy.pass).host = true;
        }

        - "synchronizeTexture:slice:level:" "v@:@QQ"
        fn(me: Id, s: Sel, r: Id, a: usize, b: usize) {}

        - "optimizeContentsForGPUAccess:" "v@:@"
        fn(me: Id, s: Sel, r: Id) {}

        - "optimizeContentsForGPUAccess:slice:level:" "v@:@QQ"
        fn(me: Id, s: Sel, r: Id, a: usize, b: usize) {}

        - "optimizeContentsForCPUAccess:" "v@:@"
        fn(me: Id, s: Sel, r: Id) {}

        - "optimizeContentsForCPUAccess:slice:level:" "v@:@QQ"
        fn(me: Id, s: Sel, r: Id, a: usize, b: usize) {}

        - "updateFence:" "v@:@"
        fn(me: Id, s: Sel, f: Id) {}

        - "waitForFence:" "v@:@"
        fn(me: Id, s: Sel, f: Id) {}

        - "pushDebugGroup:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {}

        - "popDebugGroup" "v@:"
        fn(me: Id, s: Sel) {}

        - "insertDebugSignpost:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {}
    }

    class YXMetalComputeEncoder: NSObject [Compute] {
        - "device" "@@:"
        fn(me: Id, s: Sel) -> Id {
            device::object()
        }

        - "label" "@@:"
        fn(me: Id, s: Sel) -> Id {
            (*data_of::<Compute>(me)).label.0
        }

        - "setLabel:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {
            (*data_of::<Compute>(me)).label = Obj(msg!(v, "copyWithZone:", (usize) -> Id, 0));
        }

        - "dispatchType" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            (*data_of::<Compute>(me)).free as usize
        }

        - "endEncoding" "v@:"
        fn(me: Id, s: Sel) {
            objc_release(std::mem::take(&mut (*data_of::<Compute>(me)).cmd));
        }

        - "dealloc" "v@:"
        fn(me: Id, s: Sel) {
            objc_release(std::mem::take(&mut (*data_of::<Compute>(me)).cmd));
            super_dealloc(me);
        }

        - "setComputePipelineState:" "v@:@"
        fn(me: Id, s: Sel, p: Id) {
            let compute = &mut *data_of::<Compute>(me);
            if compute.command().retain {
                compute.command().hold(p);
            }
            compute.pipe = if p == 0 {
                std::ptr::null()
            } else {
                data_of::<Comp>(p)
            };
            compute.bufd = !0;
            compute.texd = !0;
            compute.smpd = !0;
        }

        - "setBuffer:offset:atIndex:" "v@:@QQ"
        fn(me: Id, s: Sel, b: Id, off: usize, i: usize) {
            (*data_of::<Compute>(me)).buf(b, off, i);
        }

        - "setBufferOffset:atIndex:" "v@:QQ"
        fn(me: Id, s: Sel, off: usize, i: usize) {
            let compute = &mut *data_of::<Compute>(me);
            if i < 31 && compute.bufs[i] != 0 {
                compute.addr[i] = (*data_of::<Buf>(compute.bufs[i])).addr + off as u64;
                compute.bufd |= 1 << i;
            }
        }

        - "setBuffers:offsets:withRange:" "v@:^@^Q{_NSRange=QQ}"
        fn(me: Id, s: Sel, b: *const Id, o: *const usize, r: Range) {
            for k in 0..r.count {
                (*data_of::<Compute>(me)).buf(*b.add(k), *o.add(k), r.at + k);
            }
        }

        - "setBytes:length:atIndex:" "v@:^vQQ"
        fn(me: Id, s: Sel, p: usize, n: usize, i: usize) {
            let compute = &mut *data_of::<Compute>(me);
            if i >= 31 || p == 0 {
                return;
            }
            let (to, a, _, _) = (*compute.command().rec).room(n, 256);
            std::ptr::copy_nonoverlapping(p as *const u8, to as *mut u8, n);
            compute.bufs[i] = 0;
            compute.addr[i] = a;
            compute.bufd |= 1 << i;
        }

        - "setTexture:atIndex:" "v@:@Q"
        fn(me: Id, s: Sel, t: Id, i: usize) {
            (*data_of::<Compute>(me)).texture(t, i);
        }

        - "setTextures:withRange:" "v@:^@{_NSRange=QQ}"
        fn(me: Id, s: Sel, t: *const Id, r: Range) {
            for k in 0..r.count {
                (*data_of::<Compute>(me)).texture(*t.add(k), r.at + k);
            }
        }

        - "setSamplerState:atIndex:" "v@:@Q"
        fn(me: Id, s: Sel, x: Id, i: usize) {
            let compute = &mut *data_of::<Compute>(me);
            if i < 16 {
                compute.smp[i] = if x == 0 { 0 } else { (*data_of::<Samp>(x)).slot };
                compute.smpd |= 1 << i;
            }
        }

        - "setSamplerStates:withRange:" "v@:^@{_NSRange=QQ}"
        fn(me: Id, s: Sel, x: *const Id, r: Range) {
            for k in 0..r.count {
                msg!(
                    me,
                    "setSamplerState:atIndex:",
                    (Id, usize) -> (),
                    *x.add(k),
                    r.at + k
                );
            }
        }

        - "setThreadgroupMemoryLength:atIndex:" "v@:QQ"
        fn(me: Id, s: Sel, n: usize, i: usize) {
            if n > 0 {
                once!("threadgroup memory given from outside the shader is not written yet");
            }
        }

        - "dispatchThreadgroups:threadsPerThreadgroup:" "v@:{?=QQQ}{?=QQQ}"
        fn(me: Id, s: Sel, g: Size, t: Size) {
            dispatch(me, g, t);
        }

        - "dispatchThreads:threadsPerThreadgroup:" "v@:{?=QQQ}{?=QQQ}"
        fn(me: Id, s: Sel, g: Size, t: Size) {
            if t.w * t.h * t.depth == 0 {
                return;
            }
            if g.w % t.w + g.h % t.h + g.depth % t.depth != 0 {
                once!(
                    "dispatchThreads with a part of a threadgroup at the edge runs the whole group"
                );
            }
            dispatch(
                me,
                Size {
                    w: g.w.div_ceil(t.w),
                    h: g.h.div_ceil(t.h),
                    depth: g.depth.div_ceil(t.depth),
                },
                t,
            );
        }

        - "dispatchThreadgroupsWithIndirectBuffer:indirectBufferOffset:threadsPerThreadgroup:" "v@:@Q{?=QQQ}"
        fn(me: Id, s: Sel, b: Id, o: usize, t: Size) {
            let compute = &mut *data_of::<Compute>(me);
            if b == 0 {
                return;
            }
            let command = compute.command();
            if command.retain {
                command.hold(b);
            }
            let x = &*data_of::<Buf>(b);
            let q = x.off + o as u64;
            if !compute.free {
                command.touch(
                    compute.pass,
                    C,
                    x.vk,
                    (q, q + 12),
                    (0, 1),
                    false,
                    &x.stamps,
                    std::ptr::null_mut(),
                );
            }
            if compute.ready([t.w as u32, t.h as u32, t.depth as u32]) {
                vk::CmdDispatchIndirect((*compute.pass).commands, x.vk, q);
            }
        }

        - "memoryBarrierWithScope:" "v@:Q"
        fn(me: Id, s: Sel, k: usize) {
            sync::barrier((*(*data_of::<Compute>(me)).pass).commands, C, C);
        }

        - "memoryBarrierWithResources:count:" "v@:^@Q"
        fn(me: Id, s: Sel, r: usize, n: usize) {
            sync::barrier((*(*data_of::<Compute>(me)).pass).commands, C, C);
        }

        - "useResource:usage:" "v@:@Q"
        fn(me: Id, s: Sel, r: Id, u: usize) {}

        - "useResources:count:usage:" "v@:^@QQ"
        fn(me: Id, s: Sel, r: usize, n: usize, u: usize) {}

        - "useHeap:" "v@:@"
        fn(me: Id, s: Sel, h: Id) {}

        - "useHeaps:count:" "v@:^@Q"
        fn(me: Id, s: Sel, h: usize, n: usize) {}

        - "updateFence:" "v@:@"
        fn(me: Id, s: Sel, f: Id) {}

        - "waitForFence:" "v@:@"
        fn(me: Id, s: Sel, f: Id) {}

        - "pushDebugGroup:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {}

        - "popDebugGroup" "v@:"
        fn(me: Id, s: Sel) {}

        - "insertDebugSignpost:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {}
    }
}

pub unsafe fn super_dealloc(me: Id) {
    static F: AtomicUsize = AtomicUsize::new(0);
    let mut f = F.load(Relaxed);
    if f == 0 {
        f = method(class("NSObject"), sel("dealloc")).unwrap();
        F.store(f, Relaxed);
    }
    std::mem::transmute::<usize, unsafe extern "C" fn(Id, Sel)>(f)(me, sel("dealloc"));
}
