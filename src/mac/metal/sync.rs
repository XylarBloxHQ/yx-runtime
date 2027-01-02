use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use super::encode::Cmd;
use super::format::{Format, COLOR};
use super::memory::Alloc;
use super::tape::{Real, Tape};
use super::track::{Track, Use, GENERAL};
use super::{layer, *};
use crate::mac::misc::tell;
use crate::mac::vr;
use crate::words::say;

pub const V: u8 = 1;
pub const F: u8 = 2;
pub const A: u8 = 4;
pub const C: u8 = 8;
pub const T: u8 = 16;
pub const HOST: u8 = 32;
const STAGE: [u64; 6] = [0xe, 0x80, 0x700, 0x802, 0x1000, 0x4000];
const READ: [u64; 6] = [0x2f, 0x28, 0x280, 0x29, 0x800, 0x2000];
const WRITE: [u64; 6] = [0x40, 0x40, 0x500, 0x40, 0x1000, 0];

fn mask(t: &[u64; 6], m: u8) -> u64 {
    (0..6).filter(|i| m >> i & 1 != 0).fold(0, |a, i| a | t[i])
}

pub unsafe fn barrier(c: usize, src: u8, dst: u8) {
    barrier_with(c, src, dst, &[]);
}

unsafe fn barrier_with(c: usize, src: u8, dst: u8, turns: &[vk::ImageMemoryBarrier2]) {
    let memory_barrier2 = vk::MemoryBarrier2 {
        src: mask(&STAGE, src),
        src_access: mask(&WRITE, src),
        dst: mask(&STAGE, dst),
        dst_access: mask(&READ, dst) | mask(&WRITE, dst),
        ..Default::default()
    };
    tape::CmdPipelineBarrier2(
        c,
        &vk::DependencyInfo {
            memory_count: (src != 0) as u32,
            memory: &memory_barrier2,
            image_count: turns.len() as u32,
            images: turns.as_ptr(),
            ..Default::default()
        },
    );
}

fn change_for(u: &Use, track: &Track) -> vk::ImageMemoryBarrier2 {
    let on = u.read | u.write;
    let readers = (0..5)
        .filter(|c| track.read[*c] > 0)
        .fold(0, |all, c| all | 1 << c);
    let before = match track.by | readers {
        0 => V | F | A | C | T,
        some => some,
    };
    track.turn(
        u.enter,
        [mask(&STAGE, before), mask(&WRITE, track.by)],
        [mask(&STAGE, on), mask(&READ, on) | mask(&WRITE, u.write)],
    )
}

pub fn whole(aspect: u32) -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange {
        aspect,
        level: 0,
        levels: !0,
        layer: 0,
        layers: !0,
    }
}

unsafe fn blank(c: usize, image: Handle, format: &Format, i: &vk::ImageCreateInfo) {
    if format.aspect != COLOR {
        vk::CmdClearDepthStencilImage(c, image, 1, &0, 1, &whole(format.aspect));
        return;
    }
    if (format.w, format.h) == (1, 1) {
        vk::CmdClearColorImage(c, image, 1, &[0; 4], 1, &whole(COLOR));
        return;
    }

    let g = gpu();
    let mut buffer_image_copies = vec![];
    for level in 0..i.levels {
        let s = |n: u32| (n >> level).max(1);
        let (w, h) = (s(i.extent.w), s(i.extent.h));
        let rows = (ZEROS as u32 / (w.div_ceil(format.w) * format.bytes)).max(1) * format.h;
        for layer in 0..i.layers {
            for z in 0..s(i.extent.d) {
                for y in (0..h).step_by(rows as usize) {
                    buffer_image_copies.push(vk::BufferImageCopy {
                        offset: g.zero_off + ZEROS,
                        sub: vk::ImageSubresourceLayers {
                            aspect: COLOR,
                            level,
                            layer,
                            layers: 1,
                        },
                        at: vk::Offset3D {
                            x: 0,
                            y: y as i32,
                            z: z as i32,
                        },
                        extent: vk::Extent3D {
                            w,
                            h: rows.min(h - y),
                            d: 1,
                        },
                        ..Default::default()
                    });
                }
            }
        }
    }
    vk::CmdCopyBufferToImage(
        c,
        g.zero_buffer,
        image,
        1,
        buffer_image_copies.len() as u32,
        buffer_image_copies.as_ptr(),
    );
}

pub unsafe fn layout(c: usize, image: Handle, aspect: u32, old: u32, new: u32, src: u64, dst: u64) {
    let all = |s: u64, w| if s == 0 { 0 } else { w };
    let image_memory_barrier2 = vk::ImageMemoryBarrier2 {
        src,
        src_access: all(if old == 0 { 0 } else { src }, 0x10000),
        dst,
        dst_access: all(dst, 0x18000),
        old,
        new,
        src_family: !0,
        dst_family: !0,
        image,
        range: vk::ImageSubresourceRange {
            aspect,
            level: 0,
            levels: !0,
            layer: 0,
            layers: !0,
        },
        ..Default::default()
    };
    tape::CmdPipelineBarrier2(
        c,
        &vk::DependencyInfo {
            image_count: 1,
            images: &image_memory_barrier2,
            ..Default::default()
        },
    );
}

#[derive(Default)]
pub struct Pass {
    pub id: u32,
    pub commands: usize,
    pub between: Vec<usize>,
    pub last: usize,
    pub on: u8,
    pub uses: Vec<Use>,
    pub war: u32,
    pub raw: u32,
    pub release: u8,
    pub host: bool,
    pub full: bool,
    pub size: [u32; 5],
    pub draws: u32,
}

impl Pass {
    pub fn touch(&mut self, track: *mut Track, read: u8, write: u8, layout: u32) -> &mut Use {
        let i = self.uses.iter().position(|u| u.track == track);
        let i = i.unwrap_or_else(|| {
            self.uses.push(Use {
                track,
                read,
                write,
                enter: layout,
                leave: layout,
            });
            self.uses.len() - 1
        });
        let u = &mut self.uses[i];
        u.read |= read;
        u.write |= write;
        u
    }

    pub fn after(a: &mut u32, id: u32) {
        if id != 0 && (*a == 0 || id.wrapping_sub(*a) as i32 > 0) {
            *a = id;
        }
    }
}

static IDS: AtomicU32 = AtomicU32::new(1);

pub fn new_id() -> u32 {
    loop {
        let i = IDS.fetch_add(1, Relaxed);
        if i != 0 {
            return i;
        }
    }
}

pub struct Rec {
    real: *mut Real,
    tapes: Vec<*mut Tape>,
    used_tapes: usize,
    started_early: bool,
    chunks: Vec<Alloc>,
    chunk: usize,
    at: u64,
    passes: Vec<Box<Pass>>,
    used_passes: usize,
    joined: Vec<Box<Rec>>,
    queries: Vec<(Handle, u32)>,
    held: Vec<Alloc>,
    look: Option<stats::Look>,
}

unsafe impl Send for Rec {}

const CHUNK: u64 = 256 << 10;
const KEPT_COMPLETIONS: usize = 64;
pub const QUERIES: u32 = 256;

static RECS: Mutex<Vec<Box<Rec>>> = Mutex::new(vec![]);

impl Rec {
    pub unsafe fn get() -> Box<Rec> {
        if let Some(r) = RECS.lock().unwrap().pop() {
            return r;
        }
        Box::new(Rec {
            real: Real::new(),
            tapes: vec![],
            used_tapes: 0,
            started_early: false,
            chunks: vec![],
            chunk: 0,
            at: 0,
            passes: vec![],
            used_passes: 0,
            joined: vec![],
            queries: vec![],
            held: vec![],
            look: None,
        })
    }

    pub fn join(&mut self, r: Box<Rec>) {
        self.joined.push(r);
    }

    pub unsafe fn give(mut self: Box<Self>) {
        for r in self.joined.drain(..) {
            r.give();
        }
        self.joined.shrink_to(KEPT_COMPLETIONS);
        (*self.real).reset();
        for tape in &self.tapes[..self.used_tapes] {
            (**tape).reset();
        }
        self.used_tapes = 0;
        self.started_early = false;
        self.chunk = 0;
        self.at = 0;
        for c in self.chunks.drain(4.min(self.chunks.len())..) {
            memory::free(c);
        }
        for a in self.held.drain(..) {
            memory::free(a);
        }
        for pass in &mut self.passes[..self.used_passes] {
            pass.uses.clear();
            pass.between.clear();
            (
                pass.commands,
                pass.last,
                pass.on,
                pass.war,
                pass.raw,
                pass.release,
                pass.host,
                pass.full,
                pass.size,
                pass.draws,
            ) = (0, 0, 0, 0, 0, 0, false, false, [0; 5], 0);
        }
        self.used_passes = 0;
        if let Some(l) = self.look.take() {
            l.say();
        }
        for query in &mut self.queries {
            if query.1 > 0 {
                vk::ResetQueryPool(gpu().dev, query.0, 0, query.1);
                query.1 = 0;
            }
        }
        RECS.lock().unwrap().push(self);
    }

    unsafe fn tape(&mut self, heaps: bool) -> usize {
        if self.used_tapes == self.tapes.len() {
            self.tapes.push(Tape::new(self.real));
        }
        let tape = self.tapes[self.used_tapes];
        self.used_tapes += 1;
        (*tape).start(heaps)
    }

    pub unsafe fn begin(&mut self) -> usize {
        if tape::wanted() {
            self.tape(false)
        } else {
            self.begin_now()
        }
    }

    pub unsafe fn begin_with_heaps(&mut self) -> usize {
        if tape::wanted() {
            self.tape(true)
        } else {
            (*self.real).begin_with_heaps()
        }
    }

    unsafe fn begin_now(&mut self) -> usize {
        (*self.real).begin()
    }

    pub fn start_early(&mut self, commands: usize) {
        if tape::is_tape(commands) {
            self.started_early = true;
            send(Job::Play(commands));
        }
    }

    pub fn pass(&mut self, on: u8) -> *mut Pass {
        if self.used_passes == self.passes.len() {
            self.passes.push(Box::default());
        }
        let pass = &mut *self.passes[self.used_passes];
        self.used_passes += 1;
        pass.id = new_id();
        pass.on = on;
        pass
    }

    pub unsafe fn window(&self) -> bool {
        self.passes[..self.used_passes]
            .iter()
            .any(|p| p.uses.iter().any(|u| (*u.track).swap != 0))
    }

    pub fn latest(&mut self) -> Option<&mut Pass> {
        self.passes[..self.used_passes].last_mut().map(|p| &mut **p)
    }

    #[inline]
    pub unsafe fn room(&mut self, count: usize, align: u64) -> (usize, u64, Handle, u64) {
        let a = self.at.next_multiple_of(align);
        if self.chunk < self.chunks.len() && a + count as u64 <= self.chunks[self.chunk].size {
            let chunk = &self.chunks[self.chunk];
            self.at = a + count as u64;
            return (
                chunk.map() + a as usize,
                chunk.addr() + a,
                chunk.block_of().buffer,
                chunk.off + a,
            );
        }
        let kind = if gpu().bar {
            memory::Kind::Bar
        } else {
            memory::Kind::Window
        };
        if count as u64 > CHUNK {
            let c = memory::buffer(kind, count as u64, 256).expect("no memory for shader data");
            self.held.push(c);
            return (c.map(), c.addr(), c.block_of().buffer, c.off);
        }
        if self.chunk < self.chunks.len() {
            self.chunk += 1;
        }
        if self.chunk == self.chunks.len() {
            self.chunks
                .push(memory::buffer(kind, CHUNK, 256).expect("no memory for shader data"));
        }
        self.at = 0;
        self.room(count, align)
    }

    pub unsafe fn queries(&mut self) -> &mut (Handle, u32) {
        if self.queries.last().is_none_or(|q| q.1 == QUERIES) {
            let spare = self.queries.iter().position(|q| q.1 == 0);
            if let Some(i) = spare {
                let q = self.queries.remove(i);
                self.queries.push(q);
            } else {
                let mut h = 0;
                vk::CreateQueryPool(
                    gpu().dev,
                    &vk::QueryPoolCreateInfo {
                        kind: 0,
                        count: QUERIES,
                        ..Default::default()
                    },
                    0,
                    &mut h,
                );
                vk::ResetQueryPool(gpu().dev, h, 0, QUERIES);
                self.queries.push((h, 0));
            }
        }
        self.queries.last_mut().unwrap()
    }
}

pub enum Trash {
    Mem(Alloc),
    Tex {
        image: Handle,
        views: Vec<Handle>,
        mem: Alloc,
        slots: u64,
        track: *mut Track,
    },
    Foreign(Handle, Handle, Id, usize, usize),
    Pipes(Vec<Handle>),
    Call(Box<dyn FnOnce()>),
}

unsafe impl Send for Trash {}

struct Life {
    next: u64,
    live: VecDeque<(u64, bool)>,
    trash: VecDeque<(u64, Trash)>,
}

static LIFE: Mutex<Life> = Mutex::new(Life {
    next: 0,
    live: VecDeque::new(),
    trash: VecDeque::new(),
});

pub fn born() -> u64 {
    let mut life = LIFE.lock().unwrap();
    life.next += 1;
    let n = life.next;
    life.live.push_back((n, false));
    n
}

pub unsafe fn died(count: u64) {
    let mut out = vec![];
    {
        let mut life = LIFE.lock().unwrap();
        if let Ok(i) = life.live.binary_search_by_key(&count, |x| x.0) {
            life.live[i].1 = true;
        }
        while life.live.front().is_some_and(|x| x.1) {
            life.live.pop_front();
        }
        let first = life.live.front().map_or(u64::MAX, |x| x.0);
        while life.trash.front().is_some_and(|x| x.0 < first) {
            out.push(life.trash.pop_front().unwrap().1);
        }
    }
    for t in out {
        gone(t);
    }
}

pub unsafe fn trash(trash: Trash) {
    if WAITING.load(Acquire) != 0 {
        let (image, at) = match &trash {
            Trash::Tex { image, .. } => (*image, (std::ptr::null(), 0)),
            Trash::Mem(a) => (0, (a.block, a.off)),
            _ => (0, (std::ptr::null(), 0)),
        };
        FRESH.lock().unwrap().retain(|fresh| match fresh {
            Fresh::Image(i, ..) => *i != image,
            Fresh::Buffer(a) => (a.block, a.off) != at,
            Fresh::Upload(i, _, alloc, _) => {
                if *i == image {
                    memory::free(*alloc);
                }
                *i != image
            }
            Fresh::Changed { to, from, .. } => {
                (to.block, to.off) != at && (from.block, from.off) != at
            }
        });
    }
    {
        let mut life = LIFE.lock().unwrap();
        if !life.live.is_empty() {
            let n = life.next;
            life.trash.push_back((n, trash));
            return;
        }
    }
    gone(trash);
}

unsafe fn gone(trash: Trash) {
    let g = gpu();
    match trash {
        Trash::Mem(a) => memory::free(a),
        Trash::Call(f) => f(),
        Trash::Pipes(p) => {
            for p in p {
                vk::DestroyPipeline(g.dev, p, 0);
            }
        }
        Trash::Tex {
            image,
            views,
            mem,
            slots,
            track,
        } => {
            for v in views {
                vk::DestroyImageView(g.dev, v, 0);
            }
            g.heaps.give_back(slots);
            if image != 0 {
                vk::DestroyImage(g.dev, image, 0);
            }
            memory::free(mem);
            if !track.is_null() {
                drop(Box::from_raw(track));
            }
        }
        Trash::Foreign(b, m, done, p, n) => {
            vk::DestroyBuffer(g.dev, b, 0);
            vk::FreeMemory(g.dev, m, 0);
            if done != 0 {
                call_block!(done, (usize, usize) -> (), p, n);
                objc_release(done);
            }
        }
    }
}

#[derive(Default)]
struct Uploads(HashMap<(Handle, u32, u32), Vec<[i32; 6]>>);

impl Uploads {
    const MOST: usize = 64;

    fn covers_an_earlier_one(&mut self, image: Handle, copy: &vk::BufferImageCopy) -> bool {
        let (at, size) = (&copy.at, &copy.extent);
        let place = [
            at.x,
            at.y,
            at.z,
            at.x + size.w as i32,
            at.y + size.h as i32,
            at.z + size.d as i32,
        ];
        let part = (image, copy.sub.level, copy.sub.layer);
        let earlier = self.0.entry(part).or_default();
        let covers = |other: &[i32; 6]| {
            (0..3).all(|axis| place[axis] < other[axis + 3] && other[axis] < place[axis + 3])
        };
        let covered = earlier.len() == Uploads::MOST || earlier.iter().any(covers);
        if covered {
            self.0.clear();
        }
        self.0.entry(part).or_default().push(place);
        covered
    }
}

enum Fresh {
    Image(Handle, Format, vk::ImageCreateInfo),
    Buffer(Alloc),
    Upload(Handle, *mut Track, Alloc, vk::BufferImageCopy),
    Changed {
        to: Alloc,
        from: Alloc,
        at: u64,
        n: u64,
    },
}

unsafe impl Send for Fresh {}

static FRESH: Mutex<Vec<Fresh>> = Mutex::new(vec![]);
static WAITING: AtomicUsize = AtomicUsize::new(0);

fn soon(f: Fresh) {
    FRESH.lock().unwrap().push(f);
    WAITING.store(1, Release);
}

pub fn fresh(image: Handle, f: Format, i: vk::ImageCreateInfo) {
    soon(Fresh::Image(image, f, i));
}

pub fn empty(a: Alloc) {
    soon(Fresh::Buffer(a));
}

pub fn upload(image: Handle, track: *mut Track, from: Alloc, r: vk::BufferImageCopy) {
    soon(Fresh::Upload(image, track, from, r));
}

pub fn changed(to: Alloc, from: Alloc, at: u64, count: u64) {
    if count == 0 {
        return;
    }
    {
        let mut fresh = FRESH.lock().unwrap();
        if let Some(Fresh::Changed {
            to: alloc,
            at: a,
            n: m,
            ..
        }) = fresh.last_mut()
        {
            if (alloc.block, alloc.off) == (to.block, to.off) && at <= *a + *m && *a <= at + count {
                let end = (*a + *m).max(at + count);
                *a = at.min(*a);
                *m = end - *a;
                return;
            }
        }
    }
    soon(Fresh::Changed {
        to,
        from,
        at,
        n: count,
    });
}

enum Job {
    Play(usize),
    Forget(Box<Rec>, u64),
    Cmd(Id),
    Present(Id, f64, f64),
    Wake,
    Now(Box<Rec>, usize, *mut Track, &'static (Mutex<u64>, Condvar)),
}

unsafe impl Send for Job {}

struct Jobs {
    queue: VecDeque<Job>,
    started: bool,
    busy: bool,
}

static JOBS: (Mutex<Jobs>, Condvar) = (
    Mutex::new(Jobs {
        queue: VecDeque::new(),
        started: false,
        busy: false,
    }),
    Condvar::new(),
);

fn send(j: Job) {
    let mut jobs = JOBS.0.lock().unwrap();
    jobs.queue.push_back(j);
    if !jobs.started {
        jobs.started = true;
        thread("Metal submit", || unsafe { submit_loop() });
    }
    if !jobs.busy {
        JOBS.1.notify_one();
    }
}

pub fn thread(name: &str, f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .name(name.into())
        .stack_size(512 << 10)
        .spawn(move || {
            unsafe { crate::mac::system::thread_start() };
            f()
        })
        .expect("no more threads");
}

pub unsafe fn never_committed(record: Box<Rec>, seq: u64) {
    if record.started_early {
        send(Job::Forget(record, seq));
    } else {
        record.give();
        died(seq);
    }
}

pub fn commit(cmd: Id) {
    send(Job::Cmd(cmd));
}

pub fn present(drawable: Id, at: f64, after: f64) {
    send(Job::Present(unsafe { objc_retain(drawable) }, at, after));
}

pub unsafe fn now(track: *mut Track, f: impl FnOnce(usize)) {
    let mut record = Rec::get();
    let c = record.begin_now();
    f(c);
    let w: &'static (Mutex<u64>, Condvar) = Box::leak(Box::default());
    let seq = born();
    send(Job::Now(record, c, track, w));
    let mut v = w.0.lock().unwrap();
    while *v == 0 {
        v = w.1.wait(v).unwrap();
    }
    let (s, number) = (TIMELINE.load(Relaxed), *v);
    drop(v);
    const NOT_YET: i32 = 2;
    const A_MOMENT: u64 = 250_000_000;
    let wait = vk::SemaphoreWaitInfo {
        count: 1,
        semaphores: &s,
        values: &number,
        ..Default::default()
    };
    while !LOST.load(Acquire) && vk::WaitSemaphores(gpu().dev, &wait, A_MOMENT) == NOT_YET {}
    drop(Box::from_raw(w as *const _ as *mut (Mutex<u64>, Condvar)));
    died(seq);
}

static TIMELINE: AtomicU64 = AtomicU64::new(0);
static FINISHED: AtomicU64 = AtomicU64::new(0);

static PLACES: [AtomicU64; 65536] = [const { AtomicU64::new(0) }; 65536];

#[derive(Default)]
struct State {
    number: u64,
    seen: [[u64; 6]; 6],
    last: [u64; 6],
    released: [u64; 6],
    newest: u32,
    swapped: u64,
    value: u64,
    lost: bool,
    waits: Vec<vk::SemaphoreSubmitInfo>,
    cbs: Vec<vk::CommandBufferSubmitInfo>,
    signals: Vec<vk::SemaphoreSubmitInfo>,
    batches: Vec<[usize; 6]>,
    shown: Vec<(usize, f64, f64)>,
    done: Vec<(u64, Done)>,
    parked: Vec<Id>,
    turns: Vec<vk::ImageMemoryBarrier2>,
    since: f64,
}

impl State {
    unsafe fn unpark(&mut self) {
        loop {
            let mut held = vec![];
            let i = self.parked.iter().position(|c| {
                let command = &*data_of::<Cmd>(*c);
                if held.contains(&command.queue()) {
                    return false;
                }
                let go = command
                    .waits
                    .iter()
                    .all(|(e, v)| (*data_of::<Event>(e.0)).promised.load(Acquire) >= *v);
                if !go {
                    held.push(command.queue());
                }
                go
            });
            let Some(i) = i else { return };
            let parked = self.parked.remove(i);
            for (e, v) in &(*data_of::<Cmd>(parked)).signals {
                (*data_of::<Event>(e.0)).promised.fetch_max(*v, AcqRel);
            }
            self.cmd(parked);
            if !self.shown.is_empty() {
                self.flush();
            }
        }
    }

    fn place(&self, id: u32) -> Option<u64> {
        let place = PLACES[id as usize & 0xffff].load(Relaxed);
        if place == 0 {
            return None;
        }
        (((place >> 48) as u16).wrapping_sub((id >> 16) as u16) as i16 >= 0)
            .then_some((place & 0xffff_ffff_ffff).max(self.swapped))
    }

    fn need(&self, src: u8, upto: u64, dst: u8, s: &mut u8, d: &mut u8) {
        for a in 0..6 {
            if src >> a & 1 != 0 {
                let upto = upto.min(self.last[a]);
                for b in 0..6 {
                    if dst >> b & 1 != 0 && upto > self.seen[a][b] {
                        *s |= 1 << a;
                        *d |= 1 << b;
                    }
                }
            }
        }
    }

    fn passed(&mut self, s: u8, d: u8) {
        for a in 0..6 {
            if s >> a & 1 != 0 {
                for b in 0..6 {
                    if d >> b & 1 != 0 {
                        self.seen[a][b] = self.number;
                    }
                }
            }
        }
    }

    unsafe fn before(&mut self, pass: &Pass) -> (u8, u8) {
        let (mut s, mut d) = (0, 0);
        const ALL: u8 = V | F | A | C | T;
        self.turns.clear();
        for u in &pass.uses {
            let track = &*u.track;
            let on = u.read | u.write;
            if track.layout != u.enter {
                self.turns.push(change_for(u, track));
                continue;
            }
            if track.wrote > 0 {
                let waiting = on & !track.settled;
                self.need(track.by, track.wrote, waiting, &mut s, &mut d);
            }
            if u.write != 0 {
                for c in 0..5 {
                    if track.read[c] > 0 {
                        self.need(1 << c, track.read[c], u.write, &mut s, &mut d);
                    }
                }
            }
        }
        let writer = if pass.on & T != 0 {
            T
        } else if pass.on & C != 0 {
            C
        } else {
            V | F | pass.release & T
        };
        if pass.war != 0 {
            self.need(
                V | F | C | T,
                self.place(pass.war).unwrap_or(self.number),
                writer,
                &mut s,
                &mut d,
            );
        }
        if pass.raw != 0 {
            let to = self.place(pass.raw).unwrap_or(self.number);
            for c in 0..5 {
                self.need(1 << c, to.min(self.released[c]), writer, &mut s, &mut d);
            }
        }

        if pass.on & T == 0 {
            let (mut a, mut byte) = (0, 0);
            for c in 0..5 {
                self.need(1 << c, self.released[c], pass.on & !A, &mut a, &mut byte);
            }
            if a != 0 {
                s |= a;
                d |= V | F | C | T;
            }
        }
        if pass.full {
            s = ALL;
            d = ALL;
        }
        self.passed(s, d);
        self.number += 1;
        let number = self.number;
        if pass.id.wrapping_sub(self.newest) as i32 > 0 || self.newest == 0 {
            self.newest = pass.id;
        } else {
            self.swapped = number;
        }
        PLACES[pass.id as usize & 0xffff].store((pass.id as u64 >> 16) << 48 | number, Relaxed);
        for u in &pass.uses {
            let track = &mut *u.track;
            if track.layout != u.enter {
                track.wrote = number;
                track.by = u.read | u.write;
                track.settled = track.by;
                track.read = [0; 5];
            }
            track.layout = u.leave;
            if u.write != 0 {
                track.wrote = number;
                track.by = u.write;
                track.settled = 0;
                track.read = [0; 5];
            }
            for c in 0..5 {
                if u.read >> c & 1 != 0 {
                    track.read[c] = number;
                }
            }
        }
        for c in 0..6 {
            if pass.on >> c & 1 != 0 {
                self.last[c] = number;
            }
            if pass.release >> c & 1 != 0 {
                self.released[c] = number;
                self.last[c] = number;
            }
        }
        (s, d)
    }

    unsafe fn cmd(&mut self, id: Id) {
        let command = &mut *data_of::<Cmd>(id);
        let record = &mut *command.rec;
        let from = [self.waits.len(), self.cbs.len(), self.signals.len()];
        let mut pre = 0;
        let put = |state: &mut State, c: usize| {
            state.cbs.push(vk::CommandBufferSubmitInfo {
                buffer: c,
                ..Default::default()
            })
        };
        if WAITING.swap(0, AcqRel) != 0 {
            let freshes = std::mem::take(&mut *FRESH.lock().unwrap());
            if !freshes.is_empty() {
                pre = record.begin_now();
                self.fresh(pre, freshes, &mut record.held);
            }
        }

        for i in 0..record.used_passes {
            for k in 0..record.passes[i].uses.len() {
                let u = record.passes[i].uses[k];
                let w = (*u.track).swap;
                if w != 0 {
                    if let Some(sem) = layer::first_use(w) {
                        if pre == 0 {
                            pre = record.begin_now();
                        }
                        self.first(pre, w, sem, u.enter);
                    }
                }
            }
        }
        for present in &command.presents {
            if let Some(sem) = layer::first_use(layer::picture(present.0)) {
                if pre == 0 {
                    pre = record.begin_now();
                }
                self.first(pre, layer::picture(present.0), sem, GENERAL);
            }
        }
        let mut open = pre;
        let mut host = false;
        let mut wrote = 0;
        let mut look = if command.pace != 0 {
            stats::Look::wanted()
        } else {
            None
        };
        for i in 0..record.used_passes {
            if let Some(l) = &mut look {
                if open == 0 {
                    open = record.begin_now();
                }
                l.mark(open, Some(&record.passes[i]));
            }
            let (s, d) = self.before(&record.passes[i]);
            if s != 0 || !self.turns.is_empty() {
                if open == 0 {
                    open = record.begin_now();
                }
                barrier_with(open, s, d, &self.turns);
            }
            if open != 0 {
                vk::EndCommandBuffer(open);
                put(self, open);
            }
            let pass = &record.passes[i];
            open = tape::play(pass.commands);
            host |= pass.host;
            wrote |= pass.release | pass.on & T;
            if pass.last != 0 {
                vk::EndCommandBuffer(open);
                put(self, open);
                for between in &pass.between {
                    put(self, tape::play(*between));
                }
                open = tape::play(pass.last);
            }
        }
        if let Some(mut l) = look {
            if open == 0 {
                open = record.begin_now();
            }
            l.mark(open, None);
            record.look = Some(l);
        }
        if host && open != 0 {
            barrier(open, wrote, HOST);
        }
        for present in &command.presents {
            let w = layer::picture(present.0);
            if open == 0 {
                open = record.begin_now();
            }
            let sem = layer::last_use(open, w);
            self.signals.push(vk::SemaphoreSubmitInfo {
                semaphore: sem,
                stages: 0x10000,
                ..Default::default()
            });
        }
        if open != 0 {
            vk::EndCommandBuffer(open);
            put(self, open);
        }
        self.batch(from);
        for p in std::mem::take(&mut command.presents) {
            self.shown.push(p);
        }
        self.done.push((self.value, Done::Cmd(id)));
    }

    unsafe fn first(&mut self, pre: usize, w: usize, sem: Handle, to: u32) {
        let on = 0x1f80;
        layout(pre, layer::image(w), 1, 0, to, on, on);
        (*layer::track(w)).layout = to;
        self.waits.push(vk::SemaphoreSubmitInfo {
            semaphore: sem,
            stages: on,
            ..Default::default()
        });
    }

    unsafe fn fresh(&mut self, c: usize, freshes: Vec<Fresh>, held: &mut Vec<Alloc>) {
        let image_memory_barrier2s: Vec<_> = freshes
            .iter()
            .filter_map(|fresh| {
                if let Fresh::Image(image, format, _) = fresh {
                    Some(vk::ImageMemoryBarrier2 {
                        dst: STAGE[4],
                        dst_access: WRITE[4],
                        new: 1,
                        src_family: !0,
                        dst_family: !0,
                        image: *image,
                        range: whole(format.aspect),
                        ..Default::default()
                    })
                } else {
                    None
                }
            })
            .collect();
        if !image_memory_barrier2s.is_empty() {
            vk::CmdPipelineBarrier2(
                c,
                &vk::DependencyInfo {
                    image_count: image_memory_barrier2s.len() as u32,
                    images: image_memory_barrier2s.as_ptr(),
                    ..Default::default()
                },
            );
        }
        let mut up = false;
        for fresh in &freshes {
            match fresh {
                Fresh::Image(image, f, i) => blank(c, *image, f, i),
                Fresh::Buffer(a) => {
                    vk::CmdFillBuffer(c, a.block_of().buffer, a.off, a.size.next_multiple_of(4), 0)
                }
                Fresh::Upload(..) | Fresh::Changed { .. } => up = true,
            }
        }
        if up {
            barrier(c, V | F | A | C | T, T);
            let mut uploads = Uploads::default();
            for fresh in &freshes {
                match fresh {
                    Fresh::Upload(image, track, alloc, buffer_image_copy) => {
                        if uploads.covers_an_earlier_one(*image, buffer_image_copy) {
                            barrier(c, T, T);
                        }
                        if !track.is_null() {
                            (**track).change(c, GENERAL, STAGE[4], STAGE[4]);
                        }
                        vk::CmdCopyBufferToImage(
                            c,
                            alloc.block_of().buffer,
                            *image,
                            1,
                            1,
                            buffer_image_copy,
                        );
                        held.push(*alloc);
                    }
                    Fresh::Changed {
                        to,
                        from,
                        at,
                        n: number,
                    } => vk::CmdCopyBuffer(
                        c,
                        from.block_of().buffer,
                        to.block_of().buffer,
                        1,
                        &vk::BufferCopy {
                            src: from.off + at,
                            dst: to.off + at,
                            size: *number,
                        },
                    ),
                    _ => {}
                }
            }
        }
        barrier(c, T, V | F | A | C | T);
    }

    fn batch(&mut self, from: [usize; 3]) {
        self.value += 1;
        self.signals.push(vk::SemaphoreSubmitInfo {
            semaphore: TIMELINE.load(Relaxed),
            value: self.value,
            stages: 0x10000,
            ..Default::default()
        });
        self.batches.push([
            from[0],
            self.waits.len(),
            from[1],
            self.cbs.len(),
            from[2],
            self.signals.len(),
        ]);
    }

    unsafe fn flush(&mut self) {
        if !self.batches.is_empty() {
            let submit_info = |b: &[usize; 6]| vk::SubmitInfo2 {
                wait_count: (b[1] - b[0]) as u32,
                waits: self.waits.as_ptr().add(b[0]),
                count: (b[3] - b[2]) as u32,
                buffers: self.cbs.as_ptr().add(b[2]),
                signal_count: (b[5] - b[4]) as u32,
                signals: self.signals.as_ptr().add(b[4]),
                ..Default::default()
            };
            let single;
            let multiple;
            let submissions = match self.batches.as_slice() {
                [batch] => {
                    single = submit_info(batch);
                    std::slice::from_ref(&single)
                }
                batches => {
                    multiple = batches.iter().map(submit_info).collect::<Vec<_>>();
                    &multiple
                }
            };
            let error = if self.lost {
                -4
            } else {
                let _turn = vr::queue();
                vk::QueueSubmit2(
                    gpu().queue,
                    submissions.len() as u32,
                    submissions.as_ptr(),
                    0,
                )
            };
            vr::submitted();
            if error != 0 && !self.lost {
                self.lost = true;
                lost("the graphics driver refused the work", error);
            }
            let now = crate::mac::appkit::ui::now();
            let before = self.value - self.batches.len() as u64;
            let card_was_idle = FINISHED.load(Acquire) >= before;
            if (self.since == 0.0 || card_was_idle)
                && self.done.iter().any(|d| matches!(d.1, Done::Cmd(_)))
            {
                self.since = now;
            }
            for (_, done) in &self.done {
                if let Done::Cmd(c) = done {
                    let n = (*data_of::<Cmd>(*c)).pace;
                    if n != 0 {
                        pace::given(n, self.since, now);
                        self.since = 0.0;
                    }
                }
            }
            self.batches.clear();
            self.waits.clear();
            self.cbs.clear();
            self.signals.clear();
        }
        for (_, d) in &self.done {
            if let Done::Cmd(c) = d {
                (*data_of::<Cmd>(*c)).scheduled(*c);
            }
        }
        if !self.done.is_empty() {
            finish(&mut self.done);
            self.done.shrink_to(KEPT_COMPLETIONS);
        }
        for (object, at, after) in self.shown.drain(..) {
            if !self.lost {
                layer::show(object, at, after);
            }
            objc_release(object);
        }
        self.shown.shrink_to(KEPT_COMPLETIONS);
    }
}

unsafe fn submit_loop() {
    let mut state = Box::new(State::default());
    let kind = vk::SemaphoreTypeCreateInfo {
        kind: 1,
        ..Default::default()
    };
    let mut t = 0;
    vk::CreateSemaphore(
        gpu().dev,
        &vk::SemaphoreCreateInfo {
            next: &raw const kind as usize,
            ..Default::default()
        },
        0,
        &mut t,
    );
    TIMELINE.store(t, Release);
    let mut jobs = VecDeque::new();
    loop {
        {
            let mut j = JOBS.0.lock().unwrap();
            j.busy = false;
            while j.queue.is_empty() {
                j = JOBS.1.wait(j).unwrap();
            }
            j.busy = true;
            std::mem::swap(&mut jobs, &mut j.queue);
        }
        pooled(|| {
            while let Some(j) = jobs.pop_front() {
                match j {
                    Job::Cmd(c) => {
                        state.parked.push(c);
                        state.unpark();
                    }
                    Job::Wake => state.unpark(),
                    Job::Play(commands) => {
                        tape::play(commands);
                    }
                    Job::Forget(record, seq) => {
                        record.give();
                        died(seq);
                    }

                    Job::Present(d, at, after) => {
                        let from = [state.waits.len(), state.cbs.len(), state.signals.len()];
                        let w = layer::picture(d);
                        let mut record = Rec::get();
                        let c = record.begin_now();
                        if let Some(sem) = layer::first_use(w) {
                            state.first(c, w, sem, GENERAL);
                        }
                        let sem = layer::last_use(c, w);
                        vk::EndCommandBuffer(c);
                        state.cbs.push(vk::CommandBufferSubmitInfo {
                            buffer: c,
                            ..Default::default()
                        });
                        state.signals.push(vk::SemaphoreSubmitInfo {
                            semaphore: sem,
                            stages: 0x10000,
                            ..Default::default()
                        });
                        state.batch(from);
                        state.done.push((state.value, Done::Rec(record, born())));
                        state.shown.push((d, at, after));
                        state.flush();
                    }
                    Job::Now(record, c, track, w) => {
                        let from = [state.waits.len(), state.cbs.len(), state.signals.len()];
                        let mut r = record;
                        let pre = r.begin_now();
                        if WAITING.swap(0, AcqRel) != 0 {
                            let l = std::mem::take(&mut *FRESH.lock().unwrap());
                            state.fresh(pre, l, &mut r.held);
                        }
                        barrier(pre, V | F | A | C | T, T);
                        if !track.is_null() {
                            (*track).change(pre, GENERAL, STAGE[4], STAGE[4]);
                        }
                        vk::EndCommandBuffer(pre);
                        barrier(c, T, V | F | A | C | T | HOST);
                        vk::EndCommandBuffer(c);
                        for c in [pre, c] {
                            state.cbs.push(vk::CommandBufferSubmitInfo {
                                buffer: c,
                                ..Default::default()
                            });
                        }
                        state.number += 1;
                        state.last = [state.number; 6];
                        state.passed(V | F | A | C | T, V | F | A | C | T);
                        state.batch(from);
                        state.done.push((state.value, Done::Rec(r, born())));
                        let value = state.value;
                        state.flush();
                        *w.0.lock().unwrap() = value;
                        w.1.notify_one();
                    }
                }
            }
            state.flush();
        });
        jobs.shrink_to(KEPT_COMPLETIONS);
    }
}

pub static LOST: AtomicBool = AtomicBool::new(false);

fn lost(what: &str, error: i32) {
    if !LOST.swap(true, AcqRel) {
        eprintln!("yx: Vulkan: {what} ({error})");
        tell(
            &say!("The graphics card stopped"),
            &say!(
                "Its driver gave up, so the picture stands still. Please close Roblox and start it \
                 again."
            ),
        );
    }
}

enum Done {
    Cmd(Id),
    Rec(Box<Rec>, u64),
}

unsafe impl Send for Done {}

struct Completions {
    queue: VecDeque<(u64, Done)>,
    running: bool,
    reclaim_at: Option<f64>,
}

impl Completions {
    fn wake(&mut self) {
        if !self.running {
            self.running = true;
            thread("Metal done", || unsafe { done_loop() });
        }
        DONE.1.notify_one();
    }
}

static DONE: (Mutex<Completions>, Condvar) = (
    Mutex::new(Completions {
        queue: VecDeque::new(),
        running: false,
        reclaim_at: None,
    }),
    Condvar::new(),
);

fn finish(done: &mut Vec<(u64, Done)>) {
    let mut s = DONE.0.lock().unwrap();
    s.queue.extend(done.drain(..));
    s.wake();
}

pub(super) fn reclaim_after(at: f64) {
    let mut state = DONE.0.lock().unwrap();
    if state.reclaim_at.is_none_or(|old| at < old) {
        state.reclaim_at = Some(at);
        state.wake();
    }
}

unsafe fn next_completion() -> (u64, Done) {
    let mut state = DONE.0.lock().unwrap();
    loop {
        let reclaim = state
            .reclaim_at
            .map(|at| (at, crate::mac::appkit::ui::now()));
        if let Some((_, now)) = reclaim.filter(|(at, now)| at <= now) {
            state.reclaim_at = None;
            drop(state);
            memory::give_back_unused(now);
            state = DONE.0.lock().unwrap();
            continue;
        }
        if let Some(done) = state.queue.pop_front() {
            return done;
        }
        state = match reclaim {
            Some((at, now)) => {
                DONE.1
                    .wait_timeout(state, Duration::from_secs_f64(at - now))
                    .unwrap()
                    .0
            }
            None => DONE.1.wait(state).unwrap(),
        };
    }
}

unsafe fn done_loop() {
    let g = gpu();
    let mut reached = 0;
    loop {
        let (value, done) = next_completion();
        if value > reached && !LOST.load(Acquire) {
            let sem = TIMELINE.load(Acquire);
            let error = vk::WaitSemaphores(
                g.dev,
                &vk::SemaphoreWaitInfo {
                    count: 1,
                    semaphores: &sem,
                    values: &value,
                    ..Default::default()
                },
                !0,
            );
            if error != 0 {
                lost("the graphics card stopped working", error);
            } else {
                vk::GetSemaphoreCounterValue(g.dev, sem, &mut reached);
                FINISHED.store(reached, Release);
            }
        }
        let now = crate::mac::appkit::ui::now();
        match done {
            Done::Cmd(c) => {
                let n = (*data_of::<Cmd>(c)).pace;
                pooled(|| Cmd::clean(c));
                if n != 0 {
                    pace::ended(n, c, now);
                } else {
                    pace::other(c);
                }
            }
            Done::Rec(r, n) => pooled(|| {
                r.give();
                died(n);
            }),
        }
    }
}

#[derive(Default)]
pub struct Event {
    promised: AtomicU64,
    value: Mutex<u64>,
    wake: Condvar,
    listen: Mutex<Vec<(u64, Id)>>,
    label: Obj,
}

pub unsafe fn signal(e: Id, value: u64) {
    let x = &*data_of::<Event>(e);
    {
        let mut c = x.value.lock().unwrap();
        if value > *c {
            *c = value;
        }
    }
    x.wake.notify_all();
    let due: Vec<_> = {
        let mut listen = x.listen.lock().unwrap();
        let (a, b) = listen.drain(..).partition(|b| b.0 <= value);
        *listen = b;
        a
    };
    for (_, b) in due {
        call_block!(b, (Id, u64) -> (), e, value);
        objc_release(b);
    }
}

crate::classes! {
    class YXMetalFence: NSObject [()] {
        - "device" "@@:"
        fn(me: Id, s: Sel) -> Id {
            device::object()
        }

        - "label" "@@:"
        fn(me: Id, s: Sel) -> Id {
            0
        }

        - "setLabel:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {}
    }

    class YXMetalEvent: NSObject [Event] {
        - "device" "@@:"
        fn(me: Id, s: Sel) -> Id {
            device::object()
        }

        - "label" "@@:"
        fn(me: Id, s: Sel) -> Id {
            (*data_of::<Event>(me)).label.0
        }

        - "setLabel:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {
            (*data_of::<Event>(me)).label = Obj(msg!(v, "copyWithZone:", (usize) -> Id, 0));
        }

        - "signaledValue" "Q@:"
        fn(me: Id, s: Sel) -> u64 {
            *(*data_of::<Event>(me)).value.lock().unwrap()
        }

        - "setSignaledValue:" "v@:Q"
        fn(me: Id, s: Sel, v: u64) {
            (*data_of::<Event>(me)).promised.fetch_max(v, AcqRel);
            signal(me, v);
            send(Job::Wake);
        }

        - "notifyListener:atValue:block:" "v@:@Q@?"
        fn(me: Id, s: Sel, l: Id, v: u64, b: Id) {
            let event = &*data_of::<Event>(me);
            let value = event.value.lock().unwrap();
            if *value >= v {
                let c2 = *value;
                drop(value);
                call_block!(b, (Id, u64) -> (), me, c2);
            } else {
                event.listen.lock().unwrap().push((v, _Block_copy(b)));
            }
        }

        - "waitUntilSignaledValue:timeoutMS:" "c@:QQ"
        fn(me: Id, s: Sel, value: u64, ms: u64) -> bool {
            let event = &*data_of::<Event>(me);
            let c = event.value.lock().unwrap();
            let (c, _) = event
                .wake
                .wait_timeout_while(c, std::time::Duration::from_millis(ms), |c| *c < value)
                .unwrap();
            *c >= value
        }
    }
}
