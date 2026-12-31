use crate::order::*;
use std::cell::Cell;
use std::ffi::{c_char, CString};
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::pipewire;
use crate::library::{c, library, symbol};
use crate::mac::cpu::clock;
use crate::mac::media::microphone;
use crate::mac::system::{thread_start, uptime};
use crate::sys;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    U8,
    S16,
    S24,
    S32,
    F32,
    F64,
}

impl Kind {
    pub fn size(self) -> usize {
        match self {
            Kind::U8 => 1,
            Kind::S16 => 2,
            Kind::S24 => 3,
            Kind::S32 | Kind::F32 => 4,
            Kind::F64 => 8,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub rate: u32,
    pub channels: u32,
    pub kind: Kind,
    pub planar: bool,
    pub block: u32,
    pub input: bool,
}

impl Spec {
    pub fn planes(&self) -> usize {
        if self.planar {
            self.channels as usize
        } else {
            1
        }
    }

    pub fn step(&self) -> usize {
        self.kind.size()
            * if self.planar {
                1
            } else {
                self.channels as usize
            }
    }
}

#[repr(C)]
pub struct List {
    pub count: u32,
    pub pad: u32,
    pub buffers: [Buf; 32],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Buf {
    pub channels: u32,
    pub size: u32,
    pub data: usize,
}

impl List {
    pub fn new(spec: &Spec) -> List {
        let mut list = List {
            count: spec.planes().min(32) as u32,
            pad: 0,
            buffers: [Buf::default(); 32],
        };
        for b in &mut list.buffers[..spec.planes().min(32)] {
            b.channels = if spec.planar { 1 } else { spec.channels };
        }
        list
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Stamp {
    pub sample: f64,
    pub host: u64,
    pub scale: f64,
    pub word: u64,
    pub smpte: [u32; 6],
    pub flags: u32,
    pub pad: u32,
}

impl Stamp {
    pub fn stamp_at(sample: f64, host: u64) -> Stamp {
        Stamp {
            sample,
            host: clock::from_uptime(host),
            scale: 1.0,
            flags: 7,
            ..Default::default()
        }
    }
}

type Call = Box<dyn Fn(u32, &mut List, &Stamp) + Send + Sync>;

struct Work {
    list: List,
    spill: Vec<Vec<u8>>,
    from: usize,
    to: usize,
    sample: f64,
}

pub struct Stream {
    pub spec: Spec,
    call: Call,
    on: AtomicBool,
    inside: AtomicU32,
    work: Mutex<Work>,
    end: Mutex<End>,
    pub late: AtomicUsize,
}

#[derive(Default)]
pub enum End {
    #[default]
    None,
    Pipe(pipewire::Out),
    Thread(Arc<AtomicBool>),
}

pub fn enter() {
    thread_local! {
        static T: Cell<bool> = const { Cell::new(false) };
    }
    if !T.replace(true) {
        unsafe {
            thread_start();
        }
    }
}

impl Stream {
    pub fn new(spec: Spec, call: Call) -> Arc<Stream> {
        let n = spec.block as usize * spec.step();
        let work = Work {
            list: List::new(&spec),
            spill: vec![vec![0; n]; spec.planes()],
            from: 0,
            to: 0,
            sample: 0.0,
        };
        Arc::new(Stream {
            spec,
            call,
            on: AtomicBool::new(false),
            inside: AtomicU32::new(0),
            work: Mutex::new(work),
            end: Mutex::new(End::None),
            late: AtomicUsize::new(0),
        })
    }

    pub fn running(&self) -> bool {
        self.on.load(Relaxed)
    }

    pub unsafe fn cycle(&self, planes: &[usize], frames: usize, host: u64) {
        let step = self.spec.step();
        let silence = |from: usize| {
            if !self.spec.input {
                for plane in planes {
                    std::ptr::write_bytes(
                        (*plane + from * step) as *mut u8,
                        if self.spec.kind == Kind::U8 { 128 } else { 0 },
                        (frames - from) * step,
                    );
                }
            }
        };
        let mut w = self.work.lock().unwrap();
        if !self.running() || planes.len() < self.spec.planes() {
            drop(w);
            silence(0);
            return;
        }
        self.inside.store(sys::gettid(), Relaxed);
        let w = &mut *w;
        let block = self.spec.block as usize;
        let ns = |f: usize| f as u64 * 1_000_000_000 / self.spec.rate as u64;
        let mut at = 0;
        let run = |w: &mut Work, data: &dyn Fn(usize) -> usize, host: u64| {
            for i in 0..w.list.count as usize {
                let b = &mut w.list.buffers[i];
                b.size = (block * step) as u32;
                b.data = data(i);
            }
            (self.call)(block as u32, &mut w.list, &Stamp::stamp_at(w.sample, host));
            w.sample += block as f64;
        };
        while at < frames {
            if !self.running() {
                silence(at);
                break;
            }
            if self.spec.input {
                if w.to == 0 && frames - at >= block {
                    run(w, &|i| planes[i] + at * step, host + ns(at));
                    at += block;
                    continue;
                }
                let n = (block - w.to).min(frames - at);
                for (bytes, p) in w.spill.iter_mut().zip(planes) {
                    std::ptr::copy_nonoverlapping(
                        (*p + at * step) as *const u8,
                        bytes.as_mut_ptr().add(w.to * step),
                        n * step,
                    );
                }
                w.to += n;
                at += n;
                if w.to == block {
                    let s: Vec<usize> = w.spill.iter().map(|s| s.as_ptr() as usize).collect();
                    run(w, &|i| s[i], host.saturating_sub(ns(block - n)));
                    w.to = 0;
                }
            } else if w.from < w.to {
                let n = (w.to - w.from).min(frames - at);
                for (bytes, p) in w.spill.iter().zip(planes) {
                    std::ptr::copy_nonoverlapping(
                        bytes.as_ptr().add(w.from * step),
                        (*p + at * step) as *mut u8,
                        n * step,
                    );
                }
                w.from += n;
                at += n;
            } else if frames - at >= block {
                run(w, &|i| planes[i] + at * step, host + ns(at));
                at += block;
            } else {
                let mut s = [0usize; 32];
                for (s, v) in s.iter_mut().zip(&w.spill) {
                    *s = v.as_ptr() as usize;
                }
                run(w, &|i| s[i], host + ns(at));
                (w.from, w.to) = (0, block);
            }
        }
        self.inside.store(0, Relaxed);
    }

    pub fn start(self: &Arc<Self>, target: Option<u32>) {
        if self.on.swap(true, SeqCst) {
            return;
        }
        let mut end = self.end.lock().unwrap();
        {
            let mut w = self.work.lock().unwrap();
            (w.from, w.to) = (0, 0);
        }
        match &*end {
            End::Pipe(p) => return p.active(true),
            End::Thread(_) => return,
            End::None => {}
        }
        if !self.spec.input || microphone::is_allowed() {
            *end = self.connected(target);
            return;
        }
        let quit = self.thread("null".into());
        *end = End::Thread(quit.clone());
        drop(end);
        if microphone::is_open() {
            let stream = Arc::downgrade(self);
            let then = move |allowed: bool| {
                let Some(stream) = stream.upgrade().filter(|_| allowed) else {
                    return;
                };
                let mut end = stream.end.lock().unwrap();
                if !quit.swap(true, SeqCst) {
                    *end = stream.connected(target);
                }
            };
            unsafe { microphone::ask(then) };
        }
    }

    fn connected(self: &Arc<Self>, target: Option<u32>) -> End {
        let device = super::hal::output();
        if let (None, Some(pipewire)) = (&device, pipewire::get()) {
            return pipewire.stream(self, target).map_or(End::None, End::Pipe);
        }
        End::Thread(self.thread(device.unwrap_or("default".into())))
    }

    fn thread(self: &Arc<Self>, device: String) -> Arc<AtomicBool> {
        let quit = Arc::new(AtomicBool::new(false));
        let (stream, asked_to_quit) = (self.clone(), quit.clone());
        std::thread::Builder::new()
            .name("sound".into())
            .spawn(move || unsafe {
                thread_start();
                if stream.spec.input {
                    source(&stream, &asked_to_quit, &device);
                } else {
                    sink(&stream, &asked_to_quit, &device);
                }
            })
            .ok();
        quit
    }

    pub fn stop(self: &Arc<Self>) {
        if !self.on.swap(false, SeqCst) {
            return;
        }
        if self.inside.load(Relaxed) == sys::gettid() {
            let s = self.clone();
            std::thread::spawn(move || s.rest());
            return;
        }
        drop(self.work.lock().unwrap());
        self.rest();
    }

    fn rest(&self) {
        let mut end = self.end.lock().unwrap();
        if self.running() {
            return;
        }
        match &*end {
            End::Pipe(p) => p.active(false),
            End::Thread(q) => {
                q.store(true, Relaxed);
                *end = End::None;
            }
            End::None => {}
        }
    }

    pub fn close(self: &Arc<Self>) {
        self.stop();
        if self.inside.load(Relaxed) == sys::gettid() {
            let s = self.clone();
            std::thread::spawn(move || s.close());
            return;
        }
        let end = std::mem::take(&mut *self.end.lock().unwrap());
        if let End::Thread(q) = end {
            q.store(true, Relaxed);
        }
    }
}

pub fn can_record() -> bool {
    std::fs::read_to_string("/proc/asound/pcm").is_ok_and(|list| list.contains("capture"))
}

unsafe fn open_alsa(alsa: usize, name: &str, spec: &Spec, time: u32) -> Option<usize> {
    const TO_PLAY: i32 = 0;
    const TO_RECORD: i32 = 1;
    const TAKES_TURNS: i32 = 3;
    let format = match spec.kind {
        Kind::U8 => 1,
        Kind::S16 => 2,
        Kind::S24 => 32,
        Kind::S32 => 10,
        Kind::F32 => 14,
        Kind::F64 => 16,
    };
    let (mut pcm, name) = (0usize, CString::new(name).unwrap());
    let opened = c!(
        symbol(alsa, "snd_pcm_open"),
        (*mut usize, *const c_char, i32, i32) -> i32,
        &mut pcm,
        name.as_ptr(),
        if spec.input { TO_RECORD } else { TO_PLAY },
        0
    );
    if opened < 0 {
        return None;
    }
    let ready = c!(
        symbol(alsa, "snd_pcm_set_params"),
        (usize, i32, i32, u32, u32, i32, u32) -> i32,
        pcm,
        format,
        TAKES_TURNS,
        spec.channels,
        spec.rate,
        1,
        time
    );
    if ready < 0 {
        c!(symbol(alsa, "snd_pcm_close"), (usize) -> i32, pcm);
        return None;
    }
    Some(pcm)
}

unsafe fn silence(stream: &Arc<Stream>, quit: &AtomicBool) {
    let spec = stream.spec;
    let count = spec.block as usize;
    let middle = if spec.kind == Kind::U8 { 128 } else { 0 };
    let planes: Vec<Vec<u8>> = vec![vec![middle; count * spec.step()]; spec.planes()];
    let at: Vec<usize> = planes.iter().map(|plane| plane.as_ptr() as usize).collect();
    let time = count as u64 * 1_000_000_000 / spec.rate as u64;
    let mut due = uptime() + time;
    while !quit.load(Relaxed) {
        let now = uptime();
        if now < due {
            std::thread::sleep(Duration::from_nanos(due - now));
        }
        stream.cycle(&at, count, due - time);
        due = (due + time).max(now);
    }
}

unsafe fn source(stream: &Arc<Stream>, quit: &AtomicBool, device: &str) {
    let spec = stream.spec;
    let count = spec.block as usize;
    let size = spec.kind.size();
    let frame = size * spec.channels as usize;
    let time = count as u64 * 1_000_000_000 / spec.rate as u64;
    let alsa = library("libasound.so.2");
    if device != "default" || alsa == 0 {
        return silence(stream, quit);
    }
    let Some(pcm) = open_alsa(alsa, device, &spec, (time / 500) as u32) else {
        eprintln!("yx: no microphone, recording silence");
        return silence(stream, quit);
    };
    let read = symbol(alsa, "snd_pcm_readi");
    let recover = symbol(alsa, "snd_pcm_recover");
    let mut flat = vec![0u8; count * frame];
    let mut planes: Vec<Vec<u8>> = vec![vec![0; count * spec.step()]; spec.planes()];
    while !quit.load(Relaxed) {
        let mut done = 0;
        while done < count && !quit.load(Relaxed) {
            let result = c!(
                read,
                (usize, *mut u8, u64) -> i64,
                pcm,
                flat.as_mut_ptr().add(done * frame),
                (count - done) as u64
            );
            if result >= 0 {
                done += result as usize;
                continue;
            }
            stream.late.fetch_add(1, Relaxed);
            if c!(recover, (usize, i32, i32) -> i32, pcm, result as i32, 1) < 0 {
                c!(symbol(alsa, "snd_pcm_close"), (usize) -> i32, pcm);
                eprintln!("yx: the microphone is gone, recording silence");
                return silence(stream, quit);
            }
        }
        if done < count {
            break;
        }
        if spec.planar {
            for (channel, plane) in planes.iter_mut().enumerate() {
                for (to, from) in plane.chunks_exact_mut(size).zip(flat.chunks_exact(frame)) {
                    to.copy_from_slice(&from[channel * size..][..size]);
                }
            }
        } else {
            planes[0].copy_from_slice(&flat);
        }
        let at: Vec<usize> = planes.iter().map(|plane| plane.as_ptr() as usize).collect();
        stream.cycle(&at, count, uptime().saturating_sub(time));
    }
    c!(symbol(alsa, "snd_pcm_close"), (usize) -> i32, pcm);
}

unsafe fn sink(stream: &Arc<Stream>, quit: &AtomicBool, dev: &str) {
    let spec = stream.spec;
    let count = spec.block as usize;
    let mut planes: Vec<Vec<u8>> = vec![vec![0; count * spec.step()]; spec.planes()];
    let at: Vec<usize> = planes.iter_mut().map(|p| p.as_mut_ptr() as usize).collect();
    let frame = spec.kind.size() * spec.channels as usize;
    let mut flat = vec![0u8; if spec.planar { count * frame } else { 0 }];
    let pack = |flat: &mut [u8]| {
        if spec.planar {
            let size = spec.kind.size();
            for f in 0..count {
                for (c, p) in planes.iter().enumerate() {
                    flat[f * frame + c * size..][..size].copy_from_slice(&p[f * size..][..size]);
                }
            }
        }
    };
    let whole = if spec.planar {
        flat.as_ptr()
    } else {
        at[0] as *const u8
    };
    let ns = count as u64 * 1_000_000_000 / spec.rate as u64;
    if dev == "null" || dev.starts_with("file:") {
        let mut file = dev
            .strip_prefix("file:")
            .and_then(|p| std::fs::File::create(p).ok());
        let mut due = uptime();
        while !quit.load(Relaxed) {
            stream.cycle(&at, count, due + ns);
            if let Some(f) = &mut file {
                pack(&mut flat);
                let _ = f.write_all(std::slice::from_raw_parts(whole, count * frame));
            }
            due += ns;
            let now = uptime();
            if now < due {
                std::thread::sleep(Duration::from_nanos(due - now));
            } else {
                if now > due + ns {
                    due = now;
                }
                stream.late.fetch_add(1, Relaxed);
            }
        }
        return;
    }
    let l = library("libasound.so.2");
    let without_a_default = dev == "default" && sys::freebsd_below().is_some();
    let other = without_a_default.then_some("oss");
    let names = [Some(dev), other].into_iter().flatten();
    let time = (ns / 500) as u32;
    let Some(pcm) = names
        .filter(|_| l != 0)
        .find_map(|name| open_alsa(l, name, &spec, time))
    else {
        eprintln!("yx: no sound device, playing silently");
        return sink(stream, quit, "null");
    };
    let (put, fix, delay) = (
        symbol(l, "snd_pcm_writei"),
        symbol(l, "snd_pcm_recover"),
        symbol(l, "snd_pcm_delay"),
    );
    while !quit.load(Relaxed) {
        let mut wait = 0i64;
        if c!(delay, (usize, *mut i64) -> i32, pcm, &mut wait) < 0 {
            wait = 0;
        }
        stream.cycle(
            &at,
            count,
            uptime() + wait.max(0) as u64 * 1_000_000_000 / spec.rate as u64,
        );
        pack(&mut flat);
        let mut d = 0;
        while d < count && !quit.load(Relaxed) {
            let result = c!(
                put,
                (usize, *const u8, u64) -> i64,
                pcm,
                whole.add(d * frame),
                (count - d) as u64
            );
            if result < 0 {
                stream.late.fetch_add(1, Relaxed);
                if c!(fix, (usize, i32, i32) -> i32, pcm, result as i32, 1) < 0 {
                    c!(symbol(l, "snd_pcm_close"), (usize) -> i32, pcm);
                    eprintln!("yx: the sound device is gone, playing silently");
                    return sink(stream, quit, "null");
                }
            } else {
                d += result as usize;
            }
        }
    }
    c!(symbol(l, "snd_pcm_close"), (usize) -> i32, pcm);
}
