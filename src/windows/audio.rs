use std::ffi::{c_void, CString};
use std::io::Write;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use crate::library::{c, library, symbol};
use crate::util::*;
use crate::windows::objects::{self, Obj};
use crate::{apis, sys};

const NOT_FOUND: u32 = 0x8007_0490;
const NO_INTERFACE: u32 = 0x8000_4002;
const BAD_FORMAT: u32 = 0x8889_0008;

type Guid = [u8; 16];

const fn guid(a: u32, b: u16, letter: u16, d: [u8; 8]) -> Guid {
    let (a, b, c) = (a.to_le_bytes(), b.to_le_bytes(), letter.to_le_bytes());
    [
        a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d[0], d[1], d[2], d[3], d[4], d[5], d[6],
        d[7],
    ]
}

const UNKNOWN: Guid = guid(0, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
const ENUMERATOR: Guid = guid(
    0xBCDE0395,
    0xE52F,
    0x467C,
    [0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E],
);

const I_ENUMERATOR: Guid = guid(
    0xA95664D2,
    0x9614,
    0x4F35,
    [0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6],
);

const I_CLIENT: Guid = guid(
    0x1CB9AD4C,
    0xDBFA,
    0x4C32,
    [0xB1, 0x78, 0xC2, 0xF5, 0x68, 0xA7, 0x03, 0xB2],
);

const I_RENDER: Guid = guid(
    0xF294ACFC,
    0x3146,
    0x4483,
    [0xA7, 0xBF, 0xAD, 0xDC, 0xA7, 0xC2, 0x60, 0xE2],
);

const I_ENDPOINT: Guid = guid(
    0x1BE09788,
    0x6894,
    0x4089,
    [0x85, 0x86, 0x9A, 0x2A, 0x6C, 0x26, 0x5A, 0xC5],
);

#[derive(Default)]
struct State {
    ring: std::collections::VecDeque<u8>,
    running: bool,
    quit: bool,
    event: Option<Arc<Obj>>,
}

struct Stream {
    state: Mutex<State>,
    changed: Condvar,
    frame: usize,
    frames: usize,
    channels: u32,
    rate: u32,
    fmt: i32,
}

#[repr(C)]
struct Com {
    vtable: *const usize,
    refs: std::sync::atomic::AtomicU32,
    iid: Guid,
    stream: Mutex<Option<Arc<Stream>>>,
    scratch: Mutex<Vec<u8>>,
}

fn com(vt: &'static [usize], iid: Guid, stream: Option<Arc<Stream>>) -> usize {
    Box::into_raw(Box::new(Com {
        vtable: vt.as_ptr(),
        refs: 1.into(),
        iid,
        stream: Mutex::new(stream),
        scratch: Mutex::new(vec![]),
    })) as usize
}

unsafe fn stream(t: usize) -> Option<Arc<Stream>> {
    (*(t as *const Com)).stream.lock().unwrap().clone()
}

unsafe fn give(out: *mut usize, v: usize) -> u32 {
    *out = v;
    0
}

unsafe fn format(f: usize) -> Option<i32> {
    let tag = read_at::<u16>(f);
    let tag = if tag == 0xFFFE {
        read_at::<u16>(f + 24)
    } else {
        tag
    };
    match (tag, read_at::<u16>(f + 14)) {
        (3, 32) => Some(14),
        (1, 16) => Some(2),
        (1, 32) => Some(10),
        (1, 8) => Some(1),
        _ => None,
    }
}

fn play(stream: Arc<Stream>) {
    let dev = std::env::var("YX_AUDIO").unwrap_or("default".into());
    let part = stream.rate as usize / 100;
    let mut file = dev
        .strip_prefix("file:")
        .and_then(|p| std::fs::File::create(p).ok());
    unsafe {
        let l = library("libasound.so.2");
        let mut pcm = 0usize;
        let name = CString::new(dev).unwrap();
        let (wr_, rec) = (symbol(l, "snd_pcm_writei"), symbol(l, "snd_pcm_recover"));
        if file.is_none()
            && (l == 0
                || c!(
                    symbol(l, "snd_pcm_open"),
                    (*mut usize, *const i8, i32, i32) -> i32,
                    &mut pcm,
                    name.as_ptr(),
                    0,
                    0
                ) < 0
                || c!(
                    symbol(l, "snd_pcm_set_params"),
                    (usize, i32, i32, u32, u32, i32, u32) -> i32,
                    pcm,
                    stream.fmt,
                    3,
                    stream.channels,
                    stream.rate,
                    1,
                    30_000
                ) < 0)
        {
            eprintln!("yx: no sound device, playing silently");
            pcm = 0;
        }
        let quiet = if stream.fmt == 1 { 128u8 } else { 0 };
        let mut buf = vec![quiet; part * stream.frame];
        loop {
            {
                let mut state = stream.state.lock().unwrap();
                while !state.running && !state.quit {
                    state = stream.changed.wait(state).unwrap();
                }
                if state.quit {
                    break;
                }
                let n = buf.len().min(state.ring.len());
                for (b, v) in buf.iter_mut().zip(state.ring.drain(..n)) {
                    *b = v;
                }
                buf[n..].fill(quiet);
                if let Some(e) = &state.event {
                    e.signal();
                }
            }
            if let Some(f) = &mut file {
                let _ = f.write_all(&buf);
            }
            if pcm == 0 {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            let mut d = 0;
            while d < part {
                let result = c!(
                    wr_,
                    (usize, *const u8, u64) -> i64,
                    pcm,
                    buf.as_ptr().add(d * stream.frame),
                    (part - d) as u64
                );
                if result < 0 {
                    if c!(rec, (usize, i32, i32) -> i32, pcm, result as i32, 1) < 0 {
                        pcm = 0;
                        break;
                    }
                } else {
                    d += result as usize;
                }
            }
        }
        if pcm != 0 {
            c!(symbol(l, "snd_pcm_close"), (usize) -> i32, pcm);
        }
    }
}

macro_rules! vt {
    ($n:ident: $($f:ident),*) => {
        fn $n() -> &'static [usize] {
            static T: std::sync::OnceLock<Vec<usize>> = std::sync::OnceLock::new();
            T.get_or_init(|| vec![
                query as *const () as usize,
                add_ref as *const () as usize,
                release as *const () as usize,
                $($f as *const () as usize),*
            ])
        }
    };
}
vt!(enumerator: en_list, en_default, en_get, ok2, ok2);
vt!(collection: col_count, col_item);
vt!(device: dev_activate, dev_store, dev_id, dev_state);
vt!(endpoint: ep_flow);
vt!(store: col_count, ok3, st_get, ok3, ok1);
vt!(
    client: cl_init, cl_size, cl_latency, cl_padding, cl_supported, cl_mix, cl_period, cl_start,
    cl_stop, cl_reset, cl_event, cl_service
);
vt!(render: rn_get, rn_release);

unsafe extern "win64" fn query(pointer: usize, iid: *const Guid, out: *mut usize) -> u32 {
    let (object, i) = (&*(pointer as *const Com), iid.read_unaligned());
    if i == UNKNOWN || i == object.iid {
        add_ref(pointer);
        return give(out, pointer);
    }
    if i == I_ENDPOINT && object.vtable == device().as_ptr() {
        return give(out, com(endpoint(), I_ENDPOINT, None));
    }
    *out = 0;
    NO_INTERFACE
}

unsafe extern "win64" fn add_ref(pointer: usize) -> u32 {
    (*(pointer as *const Com))
        .refs
        .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        + 1
}

unsafe extern "win64" fn release(pointer: usize) -> u32 {
    let object = pointer as *mut Com;
    let number = (*object)
        .refs
        .fetch_sub(1, std::sync::atomic::Ordering::SeqCst)
        - 1;
    if number == 0 {
        if (*object).vtable == client().as_ptr() {
            if let Some(s) = stream(pointer) {
                s.state.lock().unwrap().quit = true;
                s.changed.notify_all();
            }
        }
        drop(Box::from_raw(object));
    }
    number
}

unsafe extern "win64" fn ok1(_: usize) -> u32 {
    0
}

unsafe extern "win64" fn ok2(_: usize, _: usize) -> u32 {
    0
}

unsafe extern "win64" fn ok3(_: usize, _: usize, _: usize) -> u32 {
    0
}

unsafe extern "win64" fn en_list(_: usize, _flow: u32, _mask: u32, out: *mut usize) -> u32 {
    give(out, com(collection(), UNKNOWN, None))
}

unsafe extern "win64" fn en_default(_: usize, flow: u32, _role: u32, out: *mut usize) -> u32 {
    if flow == 1 {
        *out = 0;
        return NOT_FOUND;
    }
    give(out, com(device(), UNKNOWN, None))
}

unsafe extern "win64" fn en_get(_: usize, _id: usize, out: *mut usize) -> u32 {
    give(out, com(device(), UNKNOWN, None))
}

unsafe extern "win64" fn col_count(_: usize, n: *mut u32) -> u32 {
    *n = 1;
    0
}

unsafe extern "win64" fn col_item(_: usize, i: u32, out: *mut usize) -> u32 {
    if i > 0 {
        return 0x8007_0057;
    }
    give(out, com(device(), UNKNOWN, None))
}

unsafe extern "win64" fn ep_flow(_: usize, f: *mut u32) -> u32 {
    *f = 0;
    0
}

unsafe extern "win64" fn dev_activate(
    _: usize,
    iid: *const Guid,
    _ctx: u32,
    _p: usize,
    out: *mut usize,
) -> u32 {
    if iid.read_unaligned() != I_CLIENT {
        *out = 0;
        return NO_INTERFACE;
    }
    give(out, com(client(), I_CLIENT, None))
}

unsafe extern "win64" fn dev_store(_: usize, _a: u32, out: *mut usize) -> u32 {
    give(out, com(store(), UNKNOWN, None))
}

unsafe extern "win64" fn dev_id(_: usize, out: *mut usize) -> u32 {
    give(out, text("{yx}"))
}

unsafe extern "win64" fn dev_state(_: usize, s: *mut u32) -> u32 {
    *s = 1;
    0
}

unsafe fn text(text: &str) -> usize {
    let p = sys::malloc(text.len() * 2 + 2) as usize;
    put_wide(text, p as *mut u16, text.len() as u32 + 1);
    p
}

unsafe extern "win64" fn st_get(_: usize, key: usize, v: usize) -> u32 {
    write_at(v, [0u64; 3]);
    if read_at::<u32>(key + 16) == 14 {
        write_at(v, 31u16);
        write_at(v + 8, text("yx speakers"));
    } else if read_at::<u32>(key) == 0xF19F064D {
        write_at(v, 65u16);
        write_at(v + 8, 40u32);
        cl_mix(0, (v + 16) as *mut usize);
    }
    0
}

unsafe extern "win64" fn cl_init(
    pointer: usize,
    share: u32,
    _flags: u32,
    dur: i64,
    _per: i64,
    f: usize,
    _s: usize,
) -> u32 {
    if share != 0 {
        return BAD_FORMAT;
    }
    let Some(fmt) = format(f) else {
        return BAD_FORMAT;
    };
    let (ch, rate) = (read_at::<u16>(f + 2) as u32, read_at::<u32>(f + 4));
    let mut stream = (*(pointer as *const Com)).stream.lock().unwrap();
    if stream.is_some() {
        return 0x8889_0002;
    }
    let s = Arc::new(Stream {
        state: Default::default(),
        changed: Condvar::new(),
        frame: read_at::<u16>(f + 12) as usize,
        frames: ((dur.max(200_000) as u64 * rate as u64) / 10_000_000) as usize,
        channels: ch,
        rate,
        fmt,
    });
    *stream = Some(s.clone());
    std::thread::spawn(move || play(s));
    0
}

macro_rules! st {
    ($t:expr) => {
        match stream($t) {
            Some(s) => s,
            None => return 0x8889_0001,
        }
    };
}

unsafe extern "win64" fn cl_size(t: usize, n: *mut u32) -> u32 {
    *n = st!(t).frames as u32;
    0
}

unsafe extern "win64" fn cl_latency(_: usize, l: *mut i64) -> u32 {
    *l = 300_000;
    0
}

unsafe extern "win64" fn cl_padding(t: usize, count: *mut u32) -> u32 {
    let s = st!(t);
    *count = (s.state.lock().unwrap().ring.len() / s.frame) as u32;
    0
}

unsafe extern "win64" fn cl_supported(_: usize, share: u32, f: usize, close: *mut usize) -> u32 {
    if !close.is_null() {
        *close = 0;
    }
    if share == 0 && format(f).is_some() {
        0
    } else {
        BAD_FORMAT
    }
}

unsafe extern "win64" fn cl_mix(_: usize, out: *mut usize) -> u32 {
    let p = sys::calloc(1, 40) as usize;
    write_at(p, 0xFFFEu16);
    write_at(p + 2, 2u16);
    write_at(p + 4, 48000u32);
    write_at(p + 8, 384000u32);
    write_at(p + 12, 8u16);
    write_at(p + 14, 32u16);
    write_at(p + 16, 22u16);
    write_at(p + 18, 32u16);
    write_at(p + 20, 3u32);
    write_at(
        p + 24,
        guid(3, 0, 0x10, [0x80, 0, 0, 0xAA, 0, 0x38, 0x9B, 0x71]),
    );
    give(out, p)
}

unsafe extern "win64" fn cl_period(_: usize, a: *mut i64, b: *mut i64) -> u32 {
    if !a.is_null() {
        *a = 100_000;
    }
    if !b.is_null() {
        *b = 100_000;
    }
    0
}

unsafe extern "win64" fn cl_start(t: usize) -> u32 {
    let stream = st!(t);
    stream.state.lock().unwrap().running = true;
    stream.changed.notify_all();
    0
}

unsafe extern "win64" fn cl_stop(t: usize) -> u32 {
    st!(t).state.lock().unwrap().running = false;
    0
}

unsafe extern "win64" fn cl_reset(t: usize) -> u32 {
    st!(t).state.lock().unwrap().ring.clear();
    0
}

unsafe extern "win64" fn cl_event(t: usize, h: usize) -> u32 {
    st!(t).state.lock().unwrap().event = objects::get(h);
    0
}

unsafe extern "win64" fn cl_service(t: usize, iid: *const Guid, out: *mut usize) -> u32 {
    if iid.read_unaligned() != I_RENDER {
        *out = 0;
        return NO_INTERFACE;
    }
    give(out, com(render(), I_RENDER, Some(st!(t))))
}

unsafe extern "win64" fn rn_get(pointer: usize, count: u32, out: *mut usize) -> u32 {
    let stream = st!(pointer);
    if count as usize + stream.state.lock().unwrap().ring.len() / stream.frame > stream.frames {
        *out = 0;
        return 0x8889_0006;
    }
    let mut b = (*(pointer as *const Com)).scratch.lock().unwrap();
    b.resize(stream.frames * stream.frame, 0);
    give(out, b.as_mut_ptr() as usize)
}

unsafe extern "win64" fn rn_release(pointer: usize, count: u32, flags: u32) -> u32 {
    let stream = st!(pointer);
    let mut scratch = (*(pointer as *const Com)).scratch.lock().unwrap();
    let frame = (count as usize * stream.frame).min(scratch.len());
    if flags & 2 != 0 {
        scratch[..frame].fill(if stream.fmt == 1 { 128 } else { 0 });
    }
    stream.state.lock().unwrap().ring.extend(&scratch[..frame]);
    0
}

apis! {
    fn CoInitialize(r: usize) -> u32 {
        0
    }

    fn CoInitializeEx(r: usize, f: u32) -> u32 {
        0
    }

    fn CoUninitialize() {}

    fn CoCreateInstance(
        cls: *const Guid,
        outer: usize,
        ctx: u32,
        iid: *const Guid,
        out: *mut usize,
    ) -> u32 {
        *out = 0;
        if cls.read_unaligned() == ENUMERATOR {
            give(out, com(enumerator(), I_ENUMERATOR, None))
        } else {
            0x8004_0154
        }
    }

    fn CoTaskMemAlloc(n: usize) -> *mut c_void {
        sys::malloc(n.max(1))
    }

    fn CoTaskMemFree(p: *mut c_void) {
        sys::free(p)
    }

    fn PropVariantClear(v: usize) -> u32 {
        if read_at::<u16>(v) == 31 {
            sys::free(read_at::<usize>(v + 8) as *mut c_void);
        } else if read_at::<u16>(v) == 65 {
            sys::free(read_at::<usize>(v + 16) as *mut c_void);
        }
        write_at(v, [0u64; 3]);
        0
    }

    fn AvSetMmThreadCharacteristicsW(n: usize, i: *mut u32) -> usize {
        1
    }

    fn AvSetMmThreadCharacteristicsA(n: usize, i: *mut u32) -> usize {
        1
    }

    fn AvRevertMmThreadCharacteristics(h: usize) -> i32 {
        1
    }
}
