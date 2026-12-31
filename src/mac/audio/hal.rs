use crate::order::*;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::pipewire;
use super::stream::{self, Kind, List, Spec, Stamp, Stream};
use crate::mac::cpu::clock;
use crate::mac::objc::{self, cfstr};
use crate::mac::system::uptime;
use crate::util::*;

pub const fn four_letters(s: &str) -> u32 {
    let b = s.as_bytes();
    (b[0] as u32) << 24 | (b[1] as u32) << 16 | (b[2] as u32) << 8 | b[3] as u32
}

const NO_OBJECT: i32 = four_letters("!obj") as i32;
const NO_PROPERTY: i32 = four_letters("who?") as i32;
const NO_DEVICE: i32 = four_letters("!dev") as i32;
const BAD_SIZE: i32 = four_letters("!siz") as i32;
const NOT_ALLOWED: i32 = four_letters("nope") as i32;
const BAD_FORMAT: i32 = four_letters("!dat") as i32;
const OUTPUT: u32 = four_letters("outp");
const INPUT: u32 = four_letters("inpt");

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Asbd {
    pub rate: f64,
    pub id: u32,
    pub flags: u32,
    pub packet: u32,
    pub per_packet: u32,
    pub frame: u32,
    pub channels: u32,
    pub bits: u32,
    pub pad: u32,
}

impl Asbd {
    fn float(rate: u32, ch: u32) -> Asbd {
        Asbd {
            rate: rate as f64,
            id: four_letters("lpcm"),
            flags: 9,
            packet: ch * 4,
            per_packet: 1,
            frame: ch * 4,
            channels: ch,
            bits: 32,
            pad: 0,
        }
    }

    pub fn planar(&self) -> bool {
        self.flags & 32 != 0
    }

    pub fn kind(&self) -> Option<Kind> {
        if self.id != four_letters("lpcm")
            || self.flags & 2 != 0
            || self.channels == 0
            || self.channels > 32
        {
            return None;
        }
        let kind = match (self.flags & 1 != 0, self.bits) {
            (true, 32) => Kind::F32,
            (true, 64) => Kind::F64,
            (false, 16) => Kind::S16,
            (false, 24) => Kind::S24,
            (false, 32) => Kind::S32,
            (false, 8) if self.flags & 4 == 0 => Kind::U8,
            _ => return None,
        };
        (self.frame as usize
            == kind.size()
                * if self.planar() {
                    1
                } else {
                    self.channels as usize
                })
        .then_some(kind)
    }
}

#[derive(Clone, PartialEq, Default, Debug)]
pub struct Device {
    pub name: String,
    pub title: String,
    pub maker: String,
    pub input: bool,
    pub channels: u32,
    pub serial: u32,
    pub bus: u32,
}

pub fn output() -> Option<String> {
    std::env::var("YX_AUDIO")
        .ok()
        .filter(|v| !v.is_empty() && v != "pipewire")
}

fn number(name: &str) -> u32 {
    static N: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let mut n = N.lock().unwrap();
    64 + 2 * n.iter().position(|x| x == name).unwrap_or_else(|| {
        n.push(name.into());
        n.len() - 1
    }) as u32
}

#[derive(Clone, PartialEq, Default)]
struct Model {
    list: Vec<(u32, Device)>,
    out: u32,
    inp: u32,
    rate: u32,
}

fn model() -> Model {
    let Some(pipewire) = pipewire::get() else {
        let title = match output().as_deref() {
            Some("null") => "No sound".into(),
            Some(o) => o.to_string(),
            None => "ALSA default output".into(),
        };
        let device = Device {
            name: "default".into(),
            title,
            channels: 2,
            bus: four_letters("virt"),
            ..Default::default()
        };
        let n = number("default");
        let mut list = vec![(n, device)];
        let mut inp = 0;
        if output().is_none() && stream::can_record() {
            inp = number("default microphone");
            let device = Device {
                name: "default microphone".into(),
                title: "ALSA default microphone".into(),
                input: true,
                channels: 2,
                bus: four_letters("virt"),
                ..Default::default()
            };
            list.push((inp, device));
        }
        return Model {
            list,
            out: n,
            inp,
            rate: 48000,
        };
    };
    let (list, out, inp, rate) = pipewire.devices();
    let list: Vec<_> = list.into_iter().map(|d| (number(&d.name), d)).collect();
    let pick = |name: &str, input: bool| {
        list.iter()
            .find(|x| x.1.name == name)
            .or_else(|| list.iter().find(|x| x.1.input == input))
            .map_or(0, |x| x.0)
    };
    let (out, inp) = (pick(&out, false), pick(&inp, true));
    Model {
        list,
        out,
        inp,
        rate,
    }
}

pub fn microphones() -> (Vec<Device>, String) {
    let model = model();
    let usual = model.list.iter().find(|x| x.0 == model.inp);
    let usual = usual.map_or(String::new(), |x| x.1.name.clone());
    let all = model.list.into_iter().map(|x| x.1);
    (all.filter(|device| device.input).collect(), usual)
}

static BLOCK: Mutex<Option<HashMap<u32, u32>>> = Mutex::new(None);

fn block(d: u32) -> u32 {
    BLOCK
        .lock()
        .unwrap()
        .get_or_insert_default()
        .get(&d)
        .copied()
        .unwrap_or(256)
}

const BLOCKS: (u32, u32) = (32, 4096);

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Address {
    sel: u32,
    scope: u32,
    elem: u32,
}

struct Listener {
    obj: u32,
    address: Address,
    function: usize,
    ctx: usize,
}

static LISTENERS: Mutex<Vec<Listener>> = Mutex::new(Vec::new());

fn tell(obj: u32, sel: u32) {
    let listeners: Vec<_> = LISTENERS
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.obj == obj && (l.address.sel == sel || l.address.sel == four_letters("****")))
        .map(|l| (l.function, l.ctx, l.address))
        .collect();
    for (f, ctx, mut address) in listeners {
        address.sel = sel;
        unsafe {
            std::mem::transmute::<
                usize,
                unsafe extern "C" fn(u32, u32, *const Address, usize) -> i32,
            >(f)(obj, 1, &address, ctx);
        }
    }
}

static LAST: Mutex<Option<Model>> = Mutex::new(None);

pub fn changed() {
    static COMING: AtomicBool = AtomicBool::new(false);
    static ONE: Mutex<()> = Mutex::new(());
    if LISTENERS.lock().unwrap().is_empty() || COMING.swap(true, Relaxed) {
        return;
    }
    std::thread::Builder::new()
        .name("sound events".into())
        .spawn(|| {
            stream::enter();
            std::thread::sleep(Duration::from_millis(20));
            COMING.store(false, Relaxed);
            let _g = ONE.lock().unwrap();
            compare();
        })
        .ok();
}

fn compare() {
    let new = model();
    let Some(old) = LAST.lock().unwrap().replace(new.clone()) else {
        return;
    };
    let ids = |m: &Model| m.list.iter().map(|x| x.0).collect::<Vec<_>>();
    for d in &old.list {
        match new.list.iter().find(|x| x.0 == d.0) {
            None => tell(d.0, four_letters("livn")),
            Some(n) if *n != *d || new.rate != old.rate => {
                for s in ["sfmt", "nsrt", "slay"] {
                    tell(d.0, four_letters(s));
                }
                tell(d.0 + 1, four_letters("sfmt"));
            }
            _ => {}
        }
    }
    if ids(&old) != ids(&new) {
        tell(1, four_letters("dev#"));
    }
    if old.out != new.out {
        tell(1, four_letters("dOut"));
        tell(1, four_letters("sOut"));
    }
    if old.inp != new.inp {
        tell(1, four_letters("dIn "));
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Ranged(Asbd, f64, f64);

enum Value {
    B(Vec<u8>),
    S(String),
}

fn bytes_of<T: Copy>(v: T) -> Value {
    Value::B(
        unsafe {
            std::slice::from_raw_parts(&v as *const T as *const u8, std::mem::size_of::<T>())
        }
        .to_vec(),
    )
}

fn many<T: Copy>(list: &[T]) -> Value {
    Value::B(
        unsafe {
            std::slice::from_raw_parts(list.as_ptr() as *const u8, std::mem::size_of_val(list))
        }
        .to_vec(),
    )
}

fn speakers(count: u32) -> &'static [u32] {
    match count {
        1 => &[42],
        2 => &[1, 2],
        3 => &[1, 2, 3],
        4 => &[1, 2, 5, 6],
        5 => &[1, 2, 3, 5, 6],
        6 => &[1, 2, 3, 4, 5, 6],
        7 => &[1, 2, 3, 4, 5, 6, 9],
        8 => &[1, 2, 3, 4, 5, 6, 33, 34],
        _ => &[],
    }
}

fn layout(count: u32) -> Value {
    let s = speakers(count);
    let mut list = vec![0, 0, count];
    for i in 0..count as usize {
        list.extend([s.get(i).copied().unwrap_or(0x10000 | i as u32), 0, 0, 0, 0]);
    }
    many(&list)
}

unsafe fn property(obj: u32, address: &Address, qual: usize) -> Result<Value, i32> {
    let m = model();
    let selection = address.sel.to_be_bytes();
    let text = std::str::from_utf8(&selection).unwrap_or("");
    if obj == 1 {
        return Ok(match text {
            "dev#" => many(&m.list.iter().map(|x| x.0).collect::<Vec<_>>()),
            "dOut" | "sOut" => bytes_of(m.out),
            "dIn " => bytes_of(m.inp),
            "bcls" => bytes_of(four_letters("aobj")),
            "clas" => bytes_of(four_letters("asys")),
            "lnam" => Value::S("CoreAudio".into()),

            "uidd" => {
                let u = if qual == 0 { 0 } else { read_at::<usize>(qual) };
                let u = objc::text(u);
                bytes_of(m.list.iter().find(|x| x.1.name == u).map_or(0, |x| x.0))
            }
            "ownd" => many(&m.list.iter().map(|x| x.0).collect::<Vec<_>>()),
            _ => return Err(NO_PROPERTY),
        });
    }
    if obj < 64 {
        return Err(NO_OBJECT);
    }
    let Some((id, device)) = m.list.iter().find(|x| x.0 == obj & !1) else {
        return Err(NO_DEVICE);
    };
    let float = Asbd::float(m.rate, device.channels);
    let range = |a: f64, b: f64| [a, b];
    if obj & 1 != 0 {
        return Ok(match text {
            "bcls" => bytes_of(four_letters("aobj")),
            "clas" => bytes_of(four_letters("astr")),
            "stdv" => bytes_of(*id),
            "sact" => bytes_of(1u32),
            "sdir" => bytes_of(device.input as u32),
            "term" => bytes_of(match device.bus {
                0x68646d69 => four_letters("hdmi"),
                _ if device.input => four_letters("micr"),
                _ => four_letters("spkr"),
            }),
            "schn" => bytes_of(1u32),
            "ltnc" => bytes_of(0u32),
            "sfmt" | "pft " => bytes_of(float),
            "sfma" | "pfta" => bytes_of(Ranged(float, m.rate as f64, m.rate as f64)),
            "lnam" => Value::S(device.title.clone()),
            _ => return Err(NO_PROPERTY),
        });
    }

    let other = address.scope == if device.input { OUTPUT } else { INPUT };
    let bytes = if other { 0 } else { device.channels * 4 };
    Ok(match text {
        "bcls" => bytes_of(four_letters("aobj")),
        "clas" => bytes_of(four_letters("adev")),
        "ownd" | "stm#" => {
            if other {
                many::<u32>(&[])
            } else {
                bytes_of(id + 1)
            }
        }
        "lnam" => Value::S(device.title.clone()),
        "uid " => Value::S(device.name.clone()),
        "muid" => Value::S(device.title.clone()),
        "lmak" => Value::S(device.maker.clone()),
        "name" => many(format!("{}\0", device.title).as_bytes()),
        "makr" => many(format!("{}\0", device.maker).as_bytes()),
        "tran" => bytes_of(device.bus),
        "livn" => bytes_of(1u32),
        "goin" | "gone" => bytes_of(
            PROCS
                .lock()
                .unwrap()
                .iter()
                .any(|p| p.dev == *id && p.stream.running()) as u32,
        ),
        "dflt" | "sflt" => bytes_of(!other as u32),
        "ltnc" | "saft" => bytes_of(0u32),
        "oink" => bytes_of(-1i32),
        "rela" | "clkd" => bytes_of(0u32),
        "slay" => {
            if other {
                bytes_of(0u64)
            } else {
                bytes_of([
                    1u64,
                    device.channels as u64 | ((block(*id) * device.channels * 4) as u64) << 32,
                    0,
                ])
            }
        }
        "nsrt" => bytes_of(m.rate as f64),
        "nsr#" => bytes_of(range(m.rate as f64, m.rate as f64)),
        "srnd" if !other => layout(device.channels),
        "dch2" if !other => bytes_of([1u32, 2.min(device.channels)]),
        "sfmt" if !other => bytes_of(float),
        "sfm#" if !other => bytes_of(float),
        "fsiz" => bytes_of(block(*id)),
        "fsz#" => bytes_of(range(BLOCKS.0 as f64, BLOCKS.1 as f64)),
        "bsiz" => bytes_of(block(*id) * bytes),
        "bsz#" => bytes_of(range((BLOCKS.0 * bytes) as f64, (BLOCKS.1 * bytes) as f64)),
        _ => return Err(NO_PROPERTY),
    })
}

fn settable(obj: u32, address: &Address) -> bool {
    obj == 1 && address.sel == four_letters("rnlp")
        || obj >= 64
            && obj & 1 == 0
            && [
                four_letters("fsiz"),
                four_letters("bsiz"),
                four_letters("nsrt"),
                four_letters("sfmt"),
            ]
            .contains(&address.sel)
}

struct Proc {
    dev: u32,
    stream: Arc<Stream>,
}

static PROCS: Mutex<Vec<Arc<Proc>>> = Mutex::new(Vec::new());

fn proc_at(id: usize) -> Option<Arc<Proc>> {
    PROCS
        .lock()
        .unwrap()
        .iter()
        .find(|p| Arc::as_ptr(p) as usize == id)
        .cloned()
}

fn target(dev: u32) -> Option<u32> {
    let m = model();
    if dev == 0 || dev == m.out || dev == m.inp {
        return None;
    }
    m.list.iter().find(|x| x.0 == dev).map(|x| x.1.serial)
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Callback {
    function: usize,
    ctx: usize,
}

pub struct Unit {
    kind: u32,
    settings: Mutex<Settings>,
    render: Mutex<Callback>,
    input: Mutex<Callback>,
    out: Mutex<Option<Arc<Stream>>>,
    inp: Mutex<Option<Arc<Stream>>>,
    heard: AtomicUsize,
}

pub struct Settings {
    dev: u32,
    on: [bool; 2],
    client: [Option<Asbd>; 2],
    most: u32,
    ready: bool,
    layout: Vec<u8>,
}

const KINDS: [u32; 3] = [
    four_letters("ahal"),
    four_letters("def "),
    four_letters("sys "),
];

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Desc {
    kind: u32,
    sub: u32,
    maker: u32,
    flags: u32,
    mask: u32,
}

static COMPONENTS: [u32; 3] = KINDS;

impl Unit {
    fn device(&self, settings: &Settings, input: bool) -> u32 {
        if settings.dev != 0 {
            return settings.dev;
        }
        let m = model();
        if input {
            m.inp
        } else {
            m.out
        }
    }

    fn hardware(&self, settings: &Settings, input: bool) -> Option<Asbd> {
        let m = model();
        let device = self.device(settings, input);
        m.list
            .iter()
            .find(|x| x.0 == device && x.1.input == input)
            .map(|x| Asbd::float(m.rate, x.1.channels))
    }

    unsafe fn open(self: &Arc<Self>, input: bool) -> Result<Arc<Stream>, i32> {
        let settings = self.settings.lock().unwrap();
        let asbd = settings.client[input as usize]
            .or_else(|| self.hardware(&settings, input))
            .ok_or(NO_DEVICE)?;
        let kind = asbd.kind().ok_or(-10868)?;
        let dev = self.device(&settings, input);
        let spec = Spec {
            rate: asbd.rate as u32,
            channels: asbd.channels,
            kind,
            planar: asbd.planar(),
            block: block(dev).min(settings.most),
            input,
        };

        type Render =
            unsafe extern "C" fn(usize, *mut u32, *const Stamp, u32, u32, *mut List) -> i32;
        let me = Arc::downgrade(self);
        drop(settings);
        Ok(Stream::new(
            spec,
            Box::new(move |number, list, stamp| {
                let quiet = |l: &List| {
                    for buffer in &l.buffers[..l.count as usize] {
                        std::ptr::write_bytes(
                            buffer.data as *mut u8,
                            if kind == Kind::U8 { 128 } else { 0 },
                            buffer.size as usize,
                        );
                    }
                };
                let Some(me) = me.upgrade() else { return };
                let callback = *if input { &me.input } else { &me.render }.lock().unwrap();
                if callback.function == 0 {
                    if !input {
                        quiet(list);
                    }
                    return;
                }
                let mut flags = 0u32;
                let f = std::mem::transmute::<usize, Render>(callback.function);
                if input {
                    me.heard.store(list as *const List as usize, Relaxed);
                    f(
                        callback.ctx,
                        &mut flags,
                        stamp,
                        1,
                        number,
                        std::ptr::null_mut(),
                    );
                    me.heard.store(0, Relaxed);
                } else if f(callback.ctx, &mut flags, stamp, 0, number, list) != 0 {
                    quiet(list);
                }
            }),
        ))
    }

    fn running(&self) -> bool {
        [&self.out, &self.inp]
            .iter()
            .any(|x| x.lock().unwrap().as_ref().is_some_and(|s| s.running()))
    }

    fn close(&self) {
        for stream in [&self.out, &self.inp] {
            if let Some(s) = stream.lock().unwrap().take() {
                s.close();
            }
        }
    }
}

unsafe fn unit(unit: *const Unit) -> Option<Arc<Unit>> {
    if unit.is_null() {
        return None;
    }
    Arc::increment_strong_count(unit);
    Some(Arc::from_raw(unit))
}

macro_rules! unit {
    ($p:expr) => {
        match unit($p) {
            Some(u) => u,
            None => return -50,
        }
    };
}

unsafe fn copy_out(bytes: &[u8], size: *mut u32, out: usize) {
    let n = bytes.len().min(*size as usize);
    if out != 0 {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out as *mut u8, n);
    }
    *size = n as u32;
}

crate::apis_c! {
    fn AudioGetCurrentHostTime() -> u64 {
        clock::now()
    }

    fn AudioConvertHostTimeToNanos(t: u64) -> u64 {
        clock::nanoseconds(t)
    }

    fn AudioConvertNanosToHostTime(t: u64) -> u64 {
        clock::ticks(t as i64) as u64
    }

    fn AudioGetHostClockFrequency() -> f64 {
        clock::frequency()
    }

    fn AudioHardwareUnload() -> i32 {
        0
    }

    fn AudioObjectHasProperty(o: u32, a: *const Address) -> u32 {
        (settable(o, &*a) || property(o, &*a, 0).is_ok()) as u8 as u32
    }

    fn AudioObjectIsPropertySettable(o: u32, a: *const Address, r: *mut u8) -> i32 {
        *r = settable(o, &*a) as u8;
        if *r != 0 {
            0
        } else {
            property(o, &*a, 0).err().unwrap_or(0)
        }
    }

    fn AudioObjectGetPropertyDataSize(
        o: u32,
        a: *const Address,
        nq: u32,
        q: usize,
        n: *mut u32,
    ) -> i32 {
        match property(o, &*a, if nq >= 8 { q } else { 0 }) {
            Ok(Value::B(bytes)) => {
                *n = bytes.len() as u32;
                0
            }
            Ok(Value::S(_)) => {
                *n = 8;
                0
            }
            Err(e) => e,
        }
    }

    fn AudioObjectGetPropertyData(
        o: u32,
        a: *const Address,
        nq: u32,
        q: usize,
        n: *mut u32,
        out: usize,
    ) -> i32 {
        if o == 1 && (*a).sel == four_letters("uidd") {
            if nq < 8 {
                return BAD_SIZE;
            }
        }
        match property(o, &*a, if nq >= 8 { q } else { 0 }) {
            Ok(Value::B(bytes)) => {
                if (*n as usize) < bytes.len().min(4) {
                    return BAD_SIZE;
                }
                copy_out(&bytes, n, out);
                0
            }
            Ok(Value::S(text)) => {
                if *n < 8 {
                    return BAD_SIZE;
                }
                write_at(out, cfstr(&text));
                *n = 8;
                0
            }
            Err(e) => e,
        }
    }

    fn AudioObjectSetPropertyData(
        o: u32,
        a: *const Address,
        nq: u32,
        q: usize,
        n: u32,
        v: usize,
    ) -> i32 {
        let sel = (*a).sel;
        if !settable(o, &*a) {
            return property(o, &*a, 0).err().unwrap_or(NOT_ALLOWED);
        }
        if o == 1 {
            return 0;
        }
        let m = model();
        let Some(device) = m.list.iter().find(|x| x.0 == o).map(|x| &x.1) else {
            return NO_DEVICE;
        };
        if n < 4 {
            return BAD_SIZE;
        }

        if sel == four_letters("nsrt") {
            return if n >= 8 && read_at::<f64>(v) == m.rate as f64 {
                0
            } else {
                BAD_FORMAT
            };
        }
        if sel == four_letters("sfmt") {
            return if n >= 40 && {
                let f: Asbd = read_at(v);
                f.rate == m.rate as f64 && f.channels == device.channels && f.kind() == Some(Kind::F32)
            } {
                0
            } else {
                BAD_FORMAT
            };
        }
        let f = (if sel == four_letters("bsiz") {
            read_at::<u32>(v) / (device.channels * 4)
        } else {
            read_at(v)
        })
        .clamp(BLOCKS.0, BLOCKS.1);
        let old = BLOCK.lock().unwrap().get_or_insert_default().insert(o, f);
        if old != Some(f) {
            tell(o, four_letters("fsiz"));
            tell(o, four_letters("bsiz"));
        }
        0
    }

    fn AudioObjectAddPropertyListener(o: u32, a: *const Address, f: usize, ctx: usize) -> i32 {
        if LAST.lock().unwrap().is_none() {
            let m = model();
            LAST.lock().unwrap().get_or_insert(m);
        }
        LISTENERS.lock().unwrap().push(Listener {
            obj: o,
            address: *a,
            function: f,
            ctx,
        });
        0
    }

    fn AudioObjectRemovePropertyListener(o: u32, address: *const Address, f: usize, ctx: usize) -> i32 {
        let mut listeners = LISTENERS.lock().unwrap();
        if let Some(i) = listeners
            .iter()
            .position(|l| l.obj == o && l.address == *address && l.function == f && l.ctx == ctx)
        {
            listeners.remove(i);
        }
        0
    }

    fn AudioDeviceCreateIOProcID(dev: u32, f: usize, ctx: usize, out: *mut usize) -> i32 {
        let m = model();
        let Some((_, device)) = m.list.iter().find(|x| x.0 == dev) else {
            return NO_DEVICE;
        };
        let spec = Spec {
            rate: m.rate,
            channels: device.channels,
            kind: Kind::F32,
            planar: false,
            block: block(dev),
            input: device.input,
        };

        type IoProc = unsafe extern "C" fn(
            u32,
            *const Stamp,
            *const List,
            *const Stamp,
            *const List,
            *const Stamp,
            usize,
        ) -> i32;
        let f = std::mem::transmute::<usize, IoProc>(f);
        let input = device.input;
        let empty = [0u64; 3];
        let stream = Stream::new(
            spec,
            Box::new(move |_, list, stamp| {
                let now = Stamp::stamp_at(stamp.sample, uptime());
                let none = empty.as_ptr() as *const List;
                if input {
                    f(dev, &now, list, stamp, none, stamp, ctx);
                } else {
                    for b in &list.buffers[..list.count as usize] {
                        std::ptr::write_bytes(b.data as *mut u8, 0, b.size as usize);
                    }
                    f(dev, &now, none, stamp, list, stamp, ctx);
                }
            }),
        );
        let proc = Arc::new(Proc { dev, stream });
        *out = Arc::as_ptr(&proc) as usize;
        PROCS.lock().unwrap().push(proc);
        0
    }

    fn AudioDeviceDestroyIOProcID(dev: u32, id: usize) -> i32 {
        let proc = {
            let mut procs = PROCS.lock().unwrap();
            procs.iter()
                .position(|p| Arc::as_ptr(p) as usize == id)
                .map(|i| procs.remove(i))
        };
        match proc {
            Some(p) => {
                p.stream.close();
                0
            }
            None => NO_OBJECT,
        }
    }

    fn AudioDeviceStart(dev: u32, id: usize) -> i32 {
        let Some(proc) = proc_at(id) else {
            return NO_OBJECT;
        };
        if !model().list.iter().any(|x| x.0 == dev) {
            return NO_DEVICE;
        }
        proc.stream.start(target(dev));
        tell(dev, four_letters("goin"));
        0
    }

    fn AudioDeviceStop(dev: u32, id: usize) -> i32 {
        let Some(proc) = proc_at(id) else {
            return NO_OBJECT;
        };
        proc.stream.stop();
        tell(dev, four_letters("goin"));
        0
    }

    fn AudioComponentFindNext(after: *const u32, d: *const Desc) -> *const u32 {
        let desc = *d;
        let from = COMPONENTS
            .iter()
            .position(|c| std::ptr::eq(c, after))
            .map_or(0, |i| i + 1);
        if desc.kind != 0 && desc.kind != four_letters("auou") || desc.maker != 0 && desc.maker != four_letters("appl") {
            return std::ptr::null();
        }
        COMPONENTS[from..]
            .iter()
            .find(|c| desc.sub == 0 || **c == desc.sub)
            .map_or(std::ptr::null(), |c| c as *const u32)
    }

    fn AudioComponentGetDescription(c: *const u32, d: *mut Desc) -> i32 {
        *d = Desc {
            kind: four_letters("auou"),
            sub: *c,
            maker: four_letters("appl"),
            flags: 0,
            mask: 0,
        };
        0
    }

    fn AudioComponentInstanceNew(c: *const u32, out: *mut *const Unit) -> i32 {
        let Some(k) = c.as_ref() else { return -50 };
        *out = Arc::into_raw(Arc::new(Unit {
            kind: *k,
            settings: Mutex::new(Settings {
                dev: 0,
                on: [true, false],
                client: [None; 2],
                most: 4096,
                ready: false,
                layout: vec![],
            }),
            render: Mutex::default(),
            input: Mutex::default(),
            out: Mutex::new(None),
            inp: Mutex::new(None),
            heard: AtomicUsize::new(0),
        }));
        0
    }

    fn AudioComponentInstanceDispose(u: *const Unit) -> i32 {
        let x = unit!(u);
        x.close();
        Arc::decrement_strong_count(u);
        0
    }

    fn AudioUnitInitialize(u: *const Unit) -> i32 {
        let unit = unit!(u);
        if unit.settings.lock().unwrap().ready {
            return 0;
        }
        let on = unit.settings.lock().unwrap().on;
        for input in [false, true] {
            if on[input as usize] {
                match unit.open(input) {
                    Ok(s) => *if input { &unit.inp } else { &unit.out }.lock().unwrap() = Some(s),
                    Err(error) => {
                        unit.close();
                        return error;
                    }
                }
            }
        }
        unit.settings.lock().unwrap().ready = true;
        0
    }

    fn AudioUnitUninitialize(u: *const Unit) -> i32 {
        let unit = unit!(u);
        unit.close();
        unit.settings.lock().unwrap().ready = false;
        0
    }

    fn AudioOutputUnitStart(u: *const Unit) -> i32 {
        let unit = unit!(u);
        if !unit.settings.lock().unwrap().ready {
            return -10867;
        }
        let device = unit.settings.lock().unwrap().dev;
        for stream in [&unit.out, &unit.inp] {
            let s = stream.lock().unwrap().clone();
            if let Some(s) = s {
                s.start(target(device));
            }
        }
        0
    }

    fn AudioOutputUnitStop(u: *const Unit) -> i32 {
        let unit = unit!(u);
        for stream in [&unit.out, &unit.inp] {
            let s = stream.lock().unwrap().clone();
            if let Some(s) = s {
                s.stop();
            }
        }
        0
    }

    fn AudioUnitReset(u: *const Unit, scope: u32, e: u32) -> i32 {
        0
    }

    fn AudioUnitRender(
        u: *const Unit,
        flags: *mut u32,
        t: *const Stamp,
        bus: u32,
        n: u32,
        out: *mut List,
    ) -> i32 {
        let unit = unit!(u);
        let list = unit.heard.load(Relaxed) as *const List;
        if list.is_null() || bus != 1 || out.is_null() {
            return -10863;
        }
        let (l, o) = (&*list, &mut *out);
        for i in 0..o.count.min(l.count) as usize {
            let (from, to) = (
                l.buffers[i],
                &mut *(out as *mut u8).add(8 + i * 16).cast::<stream::Buf>(),
            );
            if to.data == 0 {
                to.data = from.data;
                to.size = from.size;
            } else {
                let size = from.size.min(to.size);
                std::ptr::copy_nonoverlapping(
                    from.data as *const u8,
                    to.data as *mut u8,
                    size as usize,
                );
                to.size = size;
            }
        }
        0
    }

    fn AudioUnitSetProperty(
        u: *const Unit,
        id: u32,
        scope: u32,
        elem: u32,
        v: usize,
        n: u32,
    ) -> i32 {
        let unit = unit!(u);
        let mut settings = unit.settings.lock().unwrap();
        if v == 0 && n > 0 {
            return -50;
        }
        let input = elem == 1;
        match id {
            8 => {
                if n < 40 {
                    return -50;
                }
                let asbd: Asbd = read_at(v);
                if asbd.kind().is_none() {
                    return -10868;
                }
                if scope != if input { 2 } else { 1 } {
                    return -10866;
                }
                if settings.ready {
                    return -10849;
                }
                settings.client[input as usize] = Some(asbd);
            }
            14 => {
                if settings.ready {
                    return -10849;
                }
                settings.most = read_at::<u32>(v).max(1);
            }
            19 => settings.layout = std::slice::from_raw_parts(v as *const u8, n as usize).to_vec(),
            23 => *unit.render.lock().unwrap() = read_at(v),
            2000 => {
                if unit.kind != KINDS[0] {
                    return -10851;
                }
                let d: u32 = read_at(v);
                if d != 0 && !model().list.iter().any(|x| x.0 == d) {
                    return NO_DEVICE;
                }
                settings.dev = d;
                if settings.ready {
                    drop(settings);
                    let run = unit.running();
                    AudioUnitUninitialize(&*unit);
                    let result = AudioUnitInitialize(&*unit);
                    return if result == 0 && run {
                        AudioOutputUnitStart(&*unit)
                    } else {
                        result
                    };
                }
            }
            2003 => {
                if unit.kind != KINDS[0] {
                    return -10851;
                }
                if settings.ready {
                    return -10849;
                }
                settings.on[input as usize] = read_at::<u32>(v) != 0;
            }
            2005 => *unit.input.lock().unwrap() = read_at(v),
            51 => {}
            _ => return -10879,
        }
        0
    }

    fn AudioUnitGetPropertyInfo(
        u: *const Unit,
        id: u32,
        scope: u32,
        elem: u32,
        n: *mut u32,
        w: *mut u8,
    ) -> i32 {
        let mut b = [0u8; 4096];
        let mut k = 4096u32;
        let result = AudioUnitGetProperty(u, id, scope, elem, b.as_mut_ptr() as usize, &mut k);
        if result == 0 {
            if !n.is_null() {
                *n = k;
            }
            if !w.is_null() {
                *w = !matches!(id, 12 | 2001 | 2006) as u8;
            }
        }
        result
    }

    fn AudioUnitGetProperty(
        u: *const Unit,
        id: u32,
        scope: u32,
        elem: u32,
        out: usize,
        n: *mut u32,
    ) -> i32 {
        let unit = unit!(u);
        let settings = unit.settings.lock().unwrap();
        let input = elem == 1;
        let value = match id {
            8 => {
                let hw = scope == if input { 1 } else { 2 };
                match if hw {
                    unit.hardware(&settings, input)
                } else {
                    settings.client[input as usize].or_else(|| unit.hardware(&settings, input))
                } {
                    Some(f) => bytes_of(f),
                    None => bytes_of(Asbd::default()),
                }
            }
            12 => bytes_of(0f64),
            14 => bytes_of(settings.most),
            19 if !settings.layout.is_empty() => many(&settings.layout),
            19 => layout(unit.hardware(&settings, input).map_or(2, |f| f.channels)),
            2000 => bytes_of(unit.device(&settings, settings.on[1] && !settings.on[0])),
            2001 => bytes_of(unit.running() as u32),
            2003 => bytes_of(settings.on[input as usize] as u32),
            2006 => bytes_of((scope == if input { 1 } else { 2 }) as u32),
            23 => bytes_of(*unit.render.lock().unwrap()),
            2005 => bytes_of(*unit.input.lock().unwrap()),
            _ => return -10879,
        };
        if let Value::B(v) = value {
            copy_out(&v, n, out);
        }
        0
    }
}
