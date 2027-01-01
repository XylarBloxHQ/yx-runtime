use crate::order::*;
use std::ffi::{c_char, CString};
use std::sync::atomic::{AtomicBool, AtomicU32};
use std::sync::{Arc, Mutex, OnceLock};

use super::hal::Device;
use super::stream::{enter, Kind, Stream};
use crate::library::{c, library, symbol};
use crate::mac::system::uptime;
use crate::util::*;

macro_rules! fns {
    ($($n:ident)*) => {
        #[derive(Default)]
        struct Fns { $($n: usize),* }

        impl Fns {
            fn load(l: usize) -> Option<Fns> {
                Some(Fns {
                    $($n: Some(symbol(l, concat!("pw_", stringify!($n)))).filter(|a| *a != 0)?),*
                })
            }
        }
    };
}

fns!(
    init thread_loop_new thread_loop_start thread_loop_lock thread_loop_unlock
    thread_loop_timed_wait thread_loop_signal thread_loop_get_loop context_new context_connect
    properties_new properties_set stream_new stream_add_listener stream_connect stream_set_active
    stream_destroy stream_dequeue_buffer stream_queue_buffer stream_get_time_n proxy_destroy
);

type Hook = [usize; 6];

pub struct PipeWire {
    functions: Fns,
    thread_loop: usize,
    core: usize,
    registry: usize,
    pub alive: AtomicBool,
    seen: AtomicU32,
}

struct Known {
    id: u32,
    proxy: usize,
    node: Box<Node>,
    dev: Device,
}

struct Node {
    hook: Hook,
    id: u32,
}

#[derive(Default)]
struct State {
    nodes: Vec<Known>,
    out: String,
    inp: String,
    rate: u32,
    ready: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    nodes: Vec::new(),
    out: String::new(),
    inp: String::new(),
    rate: 48000,
    ready: false,
});

#[repr(C)]
struct Iface {
    kind: *const c_char,
    version: u32,
    funcs: *const usize,
    data: usize,
}

macro_rules! call {
    ($o:expr, $n:expr, ($($t:ty),*) -> $r:ty $(, $a:expr)*) => {{
        let i = &*($o as *const Iface);
        c!(*i.funcs.add($n), (usize, $($t),*) -> $r, i.data $(, $a)*)
    }};
}

unsafe fn look(d: usize, key: &str) -> Option<String> {
    if d == 0 {
        return None;
    }
    let (n, items) = (read_at::<u32>(d + 4) as usize, read_at::<usize>(d + 8));
    (0..n)
        .map(|i| items + i * 16)
        .find(|a| astr(read_at(*a)) == key)
        .map(|a| astr(read_at(a + 8)))
}

fn named(value: &str) -> String {
    value
        .split("\"name\"")
        .nth(1)
        .and_then(|s| s.split('"').nth(1))
        .unwrap_or("")
        .into()
}

pub fn get() -> Option<&'static PipeWire> {
    static P: OnceLock<Option<&'static PipeWire>> = OnceLock::new();
    P.get_or_init(|| unsafe {
        if super::hal::output().is_some() {
            return None;
        }
        let functions = Fns::load(library("libpipewire-0.3.so.0"))?;
        c!(functions.init, (usize, usize) -> (), 0, 0);
        let tl = c!(
            functions.thread_loop_new,
            (*const c_char, usize) -> usize,
            c"sound events".as_ptr(),
            0
        );
        if tl == 0 {
            return None;
        }
        let cx = c!(
            functions.context_new,
            (usize, usize, usize) -> usize,
            c!(functions.thread_loop_get_loop, (usize) -> usize, tl),
            0,
            0
        );
        if cx == 0 {
            return None;
        }
        let core = c!(functions.context_connect, (usize, usize, usize) -> usize, cx, 0, 0);
        if core == 0 {
            return None;
        }
        let pipewire: &'static PipeWire = Box::leak(Box::new(PipeWire {
            registry: call!(core, 6, (u32, usize) -> usize, 3, 0),
            functions: functions,
            thread_loop: tl,
            core,
            alive: AtomicBool::new(true),
            seen: AtomicU32::new(0),
        }));
        let hook = || Box::leak(Box::new([0usize; 6])).as_mut_ptr();
        static CORE: OnceLock<[usize; 10]> = OnceLock::new();
        let ev = CORE.get_or_init(|| {
            [
                0,
                0,
                core_done as *const () as usize,
                0,
                core_error as *const () as usize,
                0,
                0,
                0,
                0,
                0,
            ]
        });
        call!(
            core,
            1,
            (*mut usize, *const usize, usize) -> i32,
            hook(),
            ev.as_ptr(),
            pipewire as *const _ as usize
        );

        static REG: OnceLock<[usize; 3]> = OnceLock::new();
        let reg = REG.get_or_init(|| {
            [
                0,
                appeared as *const () as usize,
                gone as *const () as usize,
            ]
        });
        call!(
            pipewire.registry,
            1,
            (*mut usize, *const usize, usize) -> i32,
            hook(),
            reg.as_ptr(),
            pipewire as *const _ as usize
        );
        c!(pipewire.functions.thread_loop_start, (usize) -> i32, tl);
        pipewire.lock();
        for n in 1..=2u32 {
            call!(core, 3, (u32, i32) -> i32, 0, n as i32);
            while pipewire.seen.load(Relaxed) < n && pipewire.alive.load(Relaxed) {
                if c!(pipewire.functions.thread_loop_timed_wait, (usize, i32) -> i32, tl, 2) != 0 {
                    break;
                }
            }
        }
        pipewire.unlock();
        STATE.lock().unwrap().ready = true;
        Some(pipewire)
    })
    .filter(|p| p.alive.load(Relaxed))
}

impl PipeWire {
    fn lock(&self) {
        unsafe { c!(self.functions.thread_loop_lock, (usize) -> (), self.thread_loop) }
    }

    fn unlock(&self) {
        unsafe { c!(self.functions.thread_loop_unlock, (usize) -> (), self.thread_loop) }
    }

    pub fn devices(&self) -> (Vec<Device>, String, String, u32) {
        let state = STATE.lock().unwrap();
        (
            state.nodes.iter().map(|n| n.dev.clone()).collect(),
            state.out.clone(),
            state.inp.clone(),
            state.rate,
        )
    }

    pub fn stream(&'static self, stream: &Arc<Stream>, target: Option<u32>) -> Option<Out> {
        let spec = stream.spec;
        let prop = |p: usize, key: &str, value: &str| unsafe {
            let (k, v) = (CString::new(key).unwrap(), CString::new(value).unwrap());
            c!(
                self.functions.properties_set,
                (usize, *const c_char, *const c_char) -> i32,
                p,
                k.as_ptr(),
                v.as_ptr()
            );
        };
        unsafe {
            self.lock();
            let p = std::mem::transmute::<usize, unsafe extern "C" fn(usize, ...) -> usize>(
                self.functions.properties_new,
            )(0);
            for (key, value) in [
                ("media.type", "Audio"),
                (
                    "media.category",
                    if spec.input { "Capture" } else { "Playback" },
                ),
                ("media.role", "Game"),
                ("node.latency", &format!("{}/{}", spec.block, spec.rate)),
                ("application.name", "yx"),
            ] {
                prop(p, key, value);
            }
            if let Some(t) = target {
                prop(p, "target.object", &t.to_string());
            }
            let st = c!(
                self.functions.stream_new,
                (usize, *const c_char, usize) -> usize,
                self.core,
                c"Game sound".as_ptr(),
                p
            );
            if st == 0 {
                self.unlock();
                return None;
            }
            let data = Box::new(Data {
                hook: [0; 6],
                pipewire: self,
                handle: st,
                stream: stream.clone(),
                step: spec.step(),
            });

            static EV: OnceLock<[usize; 12]> = OnceLock::new();
            let ev = EV.get_or_init(|| {
                let mut e = [0usize; 12];
                e[0] = 2;
                e[2] = changed as *const () as usize;
                e[8] = process as *const () as usize;
                e
            });
            c!(
                self.functions.stream_add_listener,
                (usize, *const usize, *const usize, *const Data) -> (),
                st,
                data.hook.as_ptr(),
                ev.as_ptr(),
                &*data
            );
            let pod = format(spec.kind, spec.planar, spec.rate, spec.channels);
            let params = [pod.as_ptr()];

            let result = c!(
                self.functions.stream_connect,
                (usize, i32, u32, u32, *const *const u32, u32) -> i32,
                st,
                if spec.input { 0 } else { 1 },
                u32::MAX,
                1 | 4 | 16,
                params.as_ptr(),
                1
            );
            if result < 0 {
                c!(self.functions.stream_destroy, (usize) -> (), st);
            }
            self.unlock();
            (result >= 0).then_some(Out(data))
        }
    }
}

struct Data {
    hook: Hook,
    pipewire: &'static PipeWire,
    handle: usize,
    stream: Arc<Stream>,
    step: usize,
}

pub struct Out(Box<Data>);

unsafe impl Send for Out {}

impl Out {
    pub fn active(&self, on: bool) {
        let pipewire = self.0.pipewire;
        pipewire.lock();
        unsafe {
            c!(pipewire.functions.stream_set_active, (usize, bool) -> i32, self.0.handle, on);
        }
        pipewire.unlock();
    }
}

impl Drop for Out {
    fn drop(&mut self) {
        let pipewire = self.0.pipewire;
        pipewire.lock();
        unsafe {
            c!(pipewire.functions.stream_destroy, (usize) -> (), self.0.handle);
        }
        pipewire.unlock();
    }
}

fn format(kind: Kind, planar: bool, rate: u32, ch: u32) -> Vec<u32> {
    let f = match (kind, planar) {
        (Kind::U8, false) => 0x102,
        (Kind::S16, false) => 0x103,
        (Kind::S24, false) => 0x10F,
        (Kind::S32, false) => 0x10B,
        (Kind::F32, false) => 0x11B,
        (Kind::F64, false) => 0x11D,
        (Kind::U8, _) => 0x201,
        (Kind::S16, _) => 0x202,
        (Kind::S24, _) => 0x205,
        (Kind::S32, _) => 0x204,
        (Kind::F32, _) => 0x206,
        (Kind::F64, _) => 0x207,
    };
    let mut list = vec![0, 15, 0x40003, 3];
    for (k, t, x) in [
        (1, 3, 1),
        (2, 3, 1),
        (0x10001, 3, f),
        (0x10003, 4, rate),
        (0x10004, 4, ch),
    ] {
        list.extend([k, 0, 4, t, x, 0]);
    }

    let pos: &[u32] = match ch {
        1 => &[2],
        2 => &[3, 4],
        3 => &[3, 4, 5],
        4 => &[3, 4, 12, 13],
        5 => &[3, 4, 5, 12, 13],
        6 => &[3, 4, 5, 6, 12, 13],
        7 => &[3, 4, 5, 6, 12, 13, 11],
        8 => &[3, 4, 5, 6, 7, 8, 12, 13],
        _ => &[],
    };
    if !pos.is_empty() {
        list.extend([0x10005, 0, 8 + ch * 4, 13, 4, 3]);
        list.extend(pos);
        if ch & 1 != 0 {
            list.push(0);
        }
    }
    list[0] = (list.len() as u32 - 2) * 4;
    list
}

unsafe extern "C" fn process(data: *const Data) {
    let d = &*data;
    enter();
    let functions = &d.pipewire.functions;
    let b = c!(functions.stream_dequeue_buffer, (usize) -> usize, d.handle);
    if b == 0 {
        d.stream.late.fetch_add(1, Relaxed);
        return;
    }
    let sb: usize = read_at(b);
    let (n, datas) = (read_at::<u32>(sb + 4) as usize, read_at::<usize>(sb + 16));
    let mut planes = [0usize; 32];
    let count = n.min(32);
    let mut frames = usize::MAX;

    for (i, p) in planes[..count].iter_mut().enumerate() {
        let a = datas + i * 40;
        let (max, chunk) = (read_at::<u32>(a + 20) as usize, read_at::<usize>(a + 32));
        *p = read_at(a + 24);
        if d.stream.spec.input {
            let o = read_at::<u32>(chunk) as usize % max.max(1);
            *p += o;
            frames = frames.min((read_at::<u32>(chunk + 4) as usize).min(max - o) / d.step);
        } else {
            frames = frames.min(max / d.step);
        }
    }
    if count > 0 && planes[..count].iter().all(|p| *p > 4096) {
        let want: u64 = read_at(b + 24);
        if !d.stream.spec.input && want > 0 {
            frames = frames.min(want as usize);
        }

        let mut t = [0i64; 10];
        c!(
            functions.stream_get_time_n,
            (usize, *mut i64, usize) -> i32,
            d.handle,
            t.as_mut_ptr(),
            80
        );
        let (num, den) = (t[1] as u32 as u64, (t[1] as u64) >> 32);
        let ns = if den > 0 {
            (t[3].max(0) as u64 * num * 1_000_000_000) / den
        } else {
            0
        };
        let start = if t[0] > 0 { t[0] as u64 } else { uptime() };

        d.stream.cycle(
            &planes[..count],
            frames,
            if d.stream.spec.input {
                start.saturating_sub(ns)
            } else {
                start + ns.max(frames as u64 * 1_000_000_000 / d.stream.spec.rate as u64)
            },
        );
        if !d.stream.spec.input {
            for i in 0..count {
                let chunk: usize = read_at(datas + i * 40 + 32);
                write_at(chunk, 0u32);
                write_at(chunk + 4, (frames * d.step) as u32);
                write_at(chunk + 8, d.step as i32);
                write_at(chunk + 12, 0i32);
            }
            write_at(b + 16, frames as u64);
        }
    }
    c!(functions.stream_queue_buffer, (usize, usize) -> i32, d.handle, b);
}

unsafe extern "C" fn changed(_: *const Data, _: i32, now: i32, e: *const u8) {
    if now < 0 {
        eprintln!("yx: sound stream stopped: {}", astr(e));
    }
}

unsafe extern "C" fn core_done(pipewire: &'static PipeWire, id: u32, _: i32) {
    if id == 0 {
        pipewire.seen.fetch_add(1, Relaxed);
        c!(pipewire.functions.thread_loop_signal, (usize, bool) -> (), pipewire.thread_loop, false);
    }
}

unsafe extern "C" fn core_error(
    pipewire: &'static PipeWire,
    id: u32,
    _: i32,
    res: i32,
    m: *const u8,
) {
    if id != 0 || res != -32 {
        return;
    }
    eprintln!("yx: PipeWire has ended: {}", astr(m));
    pipewire.alive.store(false, Relaxed);
    c!(pipewire.functions.thread_loop_signal, (usize, bool) -> (), pipewire.thread_loop, false);
    {
        let mut state = STATE.lock().unwrap();
        state.nodes.clear();
        state.out.clear();
        state.inp.clear();
    }
    enter();
    super::hal::changed();
}

fn tell() {
    if STATE.lock().unwrap().ready {
        super::hal::changed();
    }
}

unsafe extern "C" fn appeared(
    pipewire: &'static PipeWire,
    id: u32,
    _perm: u32,
    kind: *const u8,
    _v: u32,
    props: usize,
) {
    match astr(kind).as_str() {
        "PipeWire:Interface:Node" => {
            let class = look(props, "media.class").unwrap_or_default();
            let input = match class.as_str() {
                "Audio/Sink" | "Audio/Duplex" => false,
                "Audio/Source" | "Audio/Source/Virtual" => true,
                _ => return,
            };
            let name = look(props, "node.name").unwrap_or_default();
            let title = ["node.description", "node.nick"]
                .iter()
                .find_map(|k| look(props, k))
                .unwrap_or(name.clone());
            let serial = look(props, "object.serial")
                .and_then(|s| s.parse().ok())
                .unwrap_or(id);
            let proxy = call!(
                pipewire.registry,
                2,
                (u32, *const u8, u32, usize) -> usize,
                id,
                kind,
                3,
                0
            );
            let node = Box::new(Node { hook: [0; 6], id });
            if proxy != 0 {
                static EV: OnceLock<[usize; 3]> = OnceLock::new();
                let ev = EV.get_or_init(|| [0, node_info as *const () as usize, 0]);
                call!(
                    proxy,
                    1,
                    (*const usize, *const usize, *const Node) -> i32,
                    node.hook.as_ptr(),
                    ev.as_ptr(),
                    &*node
                );
            }
            STATE.lock().unwrap().nodes.push(Known {
                id,
                proxy,
                node,
                dev: Device {
                    name,
                    title,
                    maker: String::new(),
                    input,
                    channels: 2,
                    serial,
                    bus: 0,
                },
            });
            tell();
        }
        "PipeWire:Interface:Metadata"
            if matches!(
                look(props, "metadata.name").as_deref(),
                Some("default" | "settings")
            ) =>
        {
            let m = call!(
                pipewire.registry,
                2,
                (u32, *const u8, u32, usize) -> usize,
                id,
                kind,
                3,
                0
            );
            if m == 0 {
                return;
            }

            static EV: OnceLock<[usize; 2]> = OnceLock::new();
            let ev = EV.get_or_init(|| [0, property as *const () as usize]);
            call!(
                m,
                1,
                (*mut usize, *const usize, usize) -> i32,
                Box::leak(Box::new([0usize; 6])).as_mut_ptr(),
                ev.as_ptr(),
                0
            );
        }
        _ => {}
    }
}

unsafe extern "C" fn gone(pipewire: &'static PipeWire, id: u32) {
    let known = {
        let mut state = STATE.lock().unwrap();
        state
            .nodes
            .iter()
            .position(|n| n.id == id)
            .map(|i| state.nodes.remove(i))
    };
    if let Some(k) = known {
        if k.proxy != 0 {
            c!(pipewire.functions.proxy_destroy, (usize) -> (), k.proxy);
        }
        drop(k.node);
        tell();
    }
}

unsafe extern "C" fn node_info(node: *const Node, info: usize) {
    let props: usize = read_at(info + 48);
    if read_at::<u64>(info + 16) & 8 == 0 || props == 0 {
        return;
    }
    let mut state = STATE.lock().unwrap();
    let Some(nodes) = state.nodes.iter_mut().find(|k| k.id == (*node).id) else {
        return;
    };
    let old = nodes.dev.clone();
    if let Some(c) = look(props, "audio.channels")
        .and_then(|c| c.parse().ok())
        .or_else(|| {
            look(props, "audio.position").map(|path| {
                path.split([' ', ',', '[', ']'])
                    .filter(|w| !w.is_empty())
                    .count() as u32
            })
        })
        .filter(|c| (1..=32).contains(c))
    {
        nodes.dev.channels = c;
    }
    nodes.dev.maker = look(props, "device.vendor.name")
        .or_else(|| look(props, "alsa.card_name"))
        .unwrap_or_default();
    nodes.dev.bus = match (
        look(props, "device.bus").as_deref(),
        nodes.dev.name.as_str(),
    ) {
        (_, node) if node.contains("hdmi") => 0x68646d69,
        (Some("usb"), _) => 0x75736220,
        (Some("bluetooth"), _) => 0x626c7565,
        (Some("pci"), _) => 0x626c746e,
        (_, node) if node.contains("bluez") => 0x626c7565,
        _ => 0x76697274,
    };
    let new = nodes.dev != old;
    drop(state);
    if new {
        tell();
    }
}

unsafe extern "C" fn property(
    _: usize,
    subject: u32,
    key: *const u8,
    _kind: *const u8,
    value: *const u8,
) -> i32 {
    if subject != 0 || key.is_null() {
        return 0;
    }
    let v = astr(value);
    {
        let mut state = STATE.lock().unwrap();
        match astr(key).as_str() {
            "default.audio.sink" => state.out = named(&v),
            "default.audio.source" => state.inp = named(&v),
            "clock.rate" => state.rate = v.parse().unwrap_or(48000),
            _ => return 0,
        }
    }
    tell();
    0
}
