use std::collections::HashMap;
use std::ffi::{c_char, c_int};
use std::sync::{Mutex, OnceLock};

use super::pixels::{code, new_pixels, pixels_of, wanted_format, wants_surface, Spare};
use super::samples::{atom, block, format, sample, Format, Time, INVALID};
use crate::mac::foundation::{boolean, empty, get_str};
use crate::mac::objc::*;
use crate::msg;
use crate::util::{read_at, write_at};

type Pointer = *mut u8;

crate::dynlib! { Av "" [
    "libavcodec.so.63",
    "libavcodec.so.62",
    "libavcodec.so.61",
    "libavcodec.so.60",
    "libavcodec.so.59"
] {
    avcodec_descriptor_get_by_name: fn(*const c_char) -> *const c_int,
    avcodec_find_decoder: fn(c_int) -> Pointer,
    avcodec_alloc_context3: fn(Pointer) -> Pointer,
    avcodec_free_context: fn(*mut Pointer),
    avcodec_parameters_alloc: fn() -> Pointer,
    avcodec_parameters_free: fn(*mut Pointer),
    avcodec_parameters_to_context: fn(Pointer, Pointer) -> c_int,
    avcodec_open2: fn(Pointer, Pointer, usize) -> c_int,
    avcodec_send_packet: fn(Pointer, Pointer) -> c_int,
    avcodec_receive_frame: fn(Pointer, Pointer) -> c_int,
    avcodec_flush_buffers: fn(Pointer),
    av_packet_alloc: fn() -> Pointer,
    av_packet_free: fn(*mut Pointer),
    av_frame_alloc: fn() -> Pointer,
    av_frame_free: fn(*mut Pointer),
    av_mallocz: fn(usize) -> Pointer,
    av_opt_set_int: fn(Pointer, *const c_char, i64, c_int) -> c_int,
    av_opt_get_int: fn(Pointer, *const c_char, c_int, *mut i64) -> c_int,
} }

pub fn plays_video() -> bool {
    libav().is_some()
}

fn libav() -> Option<&'static Av> {
    static L: OnceLock<Option<Av>> = OnceLock::new();
    L.get_or_init(|| {
        let av = Av::load();
        if av.is_none() {
            eprintln!("yx: no libavcodec on this system, so VideoToolbox cannot decode video");
        }
        av
    })
    .as_ref()
}

const NO_DECODER: i32 = -12906;
const BAD_DATA: i32 = -12909;
const NOT_KNOWN: i32 = -12900;
const NO_SESSION: i32 = -12903;
const NO_ENCODER: i32 = -12908;
const DROPPED: u32 = 2;
const AGAIN: c_int = -11;

struct Asked(i64, usize, Time, Time);

struct Decoder {
    context: Pointer,
    packet: Pointer,
    frame: Pointer,
    next: i64,
    asked: Vec<Asked>,
}

unsafe impl Send for Decoder {}

impl Drop for Decoder {
    fn drop(&mut self) {
        if let Some(av) = libav() {
            unsafe {
                (av.avcodec_free_context)(&mut self.context);
                (av.av_packet_free)(&mut self.packet);
                (av.av_frame_free)(&mut self.frame);
            }
        }
    }
}

struct Session {
    decoder: Mutex<Option<Decoder>>,
    call: usize,
    ctx: usize,
    out: u32,
    shared: bool,
    format: Id,
    home: Spare,
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe { objc_release(self.format) }
    }
}

#[derive(Default)]
pub struct SessionVars(OnceLock<Session>);

crate::classes! {
    class __VTDecompressionSession: NSObject [SessionVars] {}
}

unsafe fn session(object: Id) -> Option<&'static Session> {
    if object == 0 {
        None
    } else {
        try_ivars::<SessionVars>(object).and_then(|v| v.0.get())
    }
}

unsafe fn open(format: &Format) -> Option<Decoder> {
    let (name, extra) = match &format.codec.to_be_bytes() {
        b"avc1" | b"avc3" => (c"h264", atom(format, "avcC")),
        b"hvc1" | b"hev1" => (c"hevc", atom(format, "hvcC")),
        b"vp09" => (c"vp9", vec![]),
        b"av01" => (c"av1", atom(format, "av1C")),
        _ => return None,
    };
    let av = libav()?;
    let id = (av.avcodec_descriptor_get_by_name)(name.as_ptr());
    if id.is_null() {
        return None;
    }
    let id = *id;
    let codec = (av.avcodec_find_decoder)(id);
    if codec.is_null() {
        return None;
    }
    let decoder = Decoder {
        context: (av.avcodec_alloc_context3)(codec),
        packet: (av.av_packet_alloc)(),
        frame: (av.av_frame_alloc)(),
        next: 0,
        asked: vec![],
    };
    let mut p = (av.avcodec_parameters_alloc)();
    if decoder.context.is_null()
        || decoder.packet.is_null()
        || decoder.frame.is_null()
        || p.is_null()
    {
        return None;
    }
    write_at(p as usize, 0i32);
    write_at(p as usize + 4, id);
    if !extra.is_empty() {
        let e = (av.av_mallocz)(extra.len() + 64);
        std::ptr::copy_nonoverlapping(extra.as_ptr(), e, extra.len());
        write_at(p as usize + 16, e as usize);
        write_at(p as usize + 24, extra.len() as i32);
    }
    let result = (av.avcodec_parameters_to_context)(decoder.context, p);
    (av.avcodec_parameters_free)(&mut p);

    (av.av_opt_set_int)(decoder.context, c"threads".as_ptr(), 4, 0);
    (av.av_opt_set_int)(decoder.context, c"thread_type".as_ptr(), 2, 0);
    if result < 0 || (av.avcodec_open2)(decoder.context, codec, 0) < 0 {
        return None;
    }
    Some(decoder)
}

unsafe fn picture(session: &Session, decoder: &Decoder) -> Result<Id, i32> {
    let av = libav().unwrap();
    let frame = decoder.frame as usize;
    let (w, h, kind): (i32, i32, i32) = (
        read_at(frame + 104),
        read_at(frame + 108),
        read_at(frame + 116),
    );
    let (w, h) = (w as usize, h as usize);
    let src: [usize; 3] = read_at(frame);
    let row: [i32; 3] = read_at(frame + 64);
    let nv = kind == 23;
    if !matches!(kind, 0 | 12 | 23) {
        crate::partly!("video with pixel format {kind} of libavcodec is not supported");
        return Err(NO_DECODER);
    }
    let ask = |name: &std::ffi::CStr| {
        let mut v = 0i64;
        (av.av_opt_get_int)(decoder.context, name.as_ptr(), 0, &mut v);
        v
    };
    let full = kind == 12 || ask(c"color_range") == 2;
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let line = |p: usize, y: usize, n: usize| {
        std::slice::from_raw_parts(
            (src[p] as isize + row[p] as isize * y as isize) as *const u8,
            n,
        )
    };
    let pixels = new_pixels(
        w,
        h,
        session.out,
        session.shared,
        Some(session.home.clone()),
    )?;
    let b = pixels_of(pixels);
    let to = |p: usize, y: usize, n: usize| {
        std::slice::from_raw_parts_mut((b.planes[p].at + b.planes[p].row * y) as *mut u8, n)
    };
    let chroma = |y: usize, x: usize| {
        if nv {
            let c = line(1, y, cw * 2);
            (c[x * 2], c[x * 2 + 1])
        } else {
            (line(1, y, cw)[x], line(2, y, cw)[x])
        }
    };
    if session.out == code(b"BGRA") {
        let hd = match ask(c"colorspace") {
            1 => true,
            5 | 6 => false,
            _ => h >= 720,
        };
        let (k, rv, gu, gv, bu) = match (hd, full) {
            (true, false) => (76309, 117504, 13954, 34903, 138453),
            (true, true) => (65536, 103206, 12276, 30679, 121609),
            (false, false) => (76309, 104597, 25675, 53279, 132201),
            (false, true) => (65536, 91881, 22554, 46802, 116130),
        };
        let off = if full { 0 } else { 16 };
        for y in 0..h {
            let (bytes, data) = (line(0, y, w), to(0, y, w * 4));
            for x in 0..cw {
                let (u, value) = chroma(y / 2, x);
                let (u, v) = (u as i32 - 128, value as i32 - 128);
                let (result, g, b) = (rv * v + 32768, -gu * u - gv * v + 32768, bu * u + 32768);
                for i in x * 2..(x * 2 + 2).min(w) {
                    let c = (bytes[i] as i32 - off) * k;
                    let q = |n: i32| ((c + n) >> 16).clamp(0, 255) as u8;
                    data[i * 4..i * 4 + 4].copy_from_slice(&[q(b), q(g), q(result), 255]);
                }
            }
        }
        return Ok(pixels);
    }
    if full != (session.out == code(b"420f") || session.out == code(b"f420")) {
        crate::partly!("the video uses another range of brightness than the program asked for");
    }
    for y in 0..h {
        to(0, y, w).copy_from_slice(line(0, y, w));
    }
    for y in 0..ch {
        if b.planes.len() == 3 {
            if nv {
                let bytes = line(1, y, cw * 2);
                let (data, list) = (to(1, y, cw), to(2, y, cw));
                for x in 0..cw {
                    data[x] = bytes[x * 2];
                    list[x] = bytes[x * 2 + 1];
                }
            } else {
                to(1, y, cw).copy_from_slice(line(1, y, cw));
                to(2, y, cw).copy_from_slice(line(2, y, cw));
            }
        } else if nv {
            to(1, y, cw * 2).copy_from_slice(line(1, y, cw * 2));
        } else {
            let (bytes, data, t) = (line(1, y, cw), line(2, y, cw), to(1, y, cw * 2));
            for (t, (u, v)) in t.chunks_exact_mut(2).zip(bytes.iter().zip(data)) {
                t[0] = *u;
                t[1] = *v;
            }
        }
    }
    Ok(pixels)
}

type Done = Vec<(Asked, Result<Id, i32>, u32)>;

unsafe fn collect(session: &Session, decoder: &mut Decoder, done: &mut Done) {
    let av = libav().unwrap();
    while (av.avcodec_receive_frame)(decoder.context, decoder.frame) >= 0 {
        let n: i64 = read_at(decoder.frame as usize + 136);
        if let Some(i) = decoder.asked.iter().position(|a| a.0 == n) {
            let a = decoder.asked.remove(i);
            let p = picture(session, decoder);
            done.push((a, p, 0));
        }
    }
}

unsafe fn drain(session: &Session, decoder: &mut Decoder, done: &mut Done) {
    if decoder.asked.is_empty() {
        return;
    }
    let av = libav().unwrap();
    (av.avcodec_send_packet)(decoder.context, std::ptr::null_mut());
    collect(session, decoder, done);
    (av.avcodec_flush_buffers)(decoder.context);
    for a in decoder.asked.drain(..) {
        done.push((a, Err(0), DROPPED));
    }
}

unsafe fn tell(session: &Session, done: Done) {
    for (asked, p, flags) in done {
        let (object, error) = match p {
            Ok(o) => (o, 0),
            Err(e) => (0, e),
        };
        if session.call != 0 {
            std::mem::transmute::<
                usize,
                unsafe extern "C" fn(usize, usize, i32, u32, Id, Time, Time),
            >(session.call)(
                session.ctx, asked.1, error, flags, object, asked.2, asked.3
            );
        }
        objc_release(object);
    }
}

unsafe fn finish(object: Id) -> i32 {
    let Some(s) = session(object) else {
        return NO_SESSION;
    };
    let mut done = vec![];
    {
        let mut decoder = s.decoder.lock().unwrap();
        let Some(d) = decoder.as_mut() else {
            return NO_SESSION;
        };
        drain(s, d, &mut done);
    }
    tell(s, done);
    0
}

unsafe fn yes(d: Id, k: &str) -> bool {
    let v = get_str(d, k);
    v != 0 && msg!(v, "boolValue", () -> i8) != 0
}

unsafe fn put(o: usize, v: usize) {
    if o != 0 {
        write_at(o, v);
    }
}

crate::apis_c! {
    fn VTDecompressionSessionCreate(
        z: usize,
        f: Id,
        spec: Id,
        want: Id,
        call: usize,
        out: usize,
    ) -> i32 {
        put(out, 0);
        let Some(v) = format(f) else { return -12902 };
        if out == 0 {
            return -12902;
        }
        if spec != 0 && yes(spec, "RequireHardwareAcceleratedVideoDecoder") {
            return NO_DECODER;
        }
        let kind = match if want == 0 {
            Some(0)
        } else {
            wanted_format(want)
        } {
            Some(0) | None => code(b"420v"),
            Some(k) => k,
        };
        if ![b"420v", b"420f", b"y420", b"f420", b"BGRA"]
            .iter()
            .any(|k| code(k) == kind)
        {
            crate::partly!(
                "VideoToolbox: output format {:?} is not supported",
                String::from_utf8_lossy(&kind.to_be_bytes())
            );
            return -12905;
        }
        let Some(decoder) = open(v) else { return NO_DECODER };
        let c: [usize; 2] = if call == 0 { [0; 2] } else { read_at(call) };
        let o = create(class("__VTDecompressionSession"));
        ivars::<SessionVars>(o)
            .0
            .set(Session {
                decoder: Mutex::new(Some(decoder)),
                call: c[0],
                ctx: c[1],
                out: kind,
                shared: want != 0 && wants_surface(want),
                format: objc_retain(f),
                home: Default::default(),
            })
            .ok();
        write_at(out, o);
        0
    }

    fn VTDecompressionSessionDecodeFrame(
        o: Id,
        b: Id,
        flags: u32,
        source: usize,
        info: usize,
    ) -> i32 {
        if info != 0 {
            write_at(info, 0u32);
        }
        let Some(s) = session(o) else {
            return NO_SESSION;
        };
        let Some(m) = sample(b) else { return -12902 };
        let Some(k) = block(m.block) else {
            return -12902;
        };
        let mut done = vec![];
        let result = {
            let mut decoder = s.decoder.lock().unwrap();
            let Some(d) = decoder.as_mut() else {
                return NO_SESSION;
            };
            let av = libav().unwrap();
            d.next += 1;
            let packet = d.packet as usize;
            write_at(packet + 8, d.next);
            write_at(packet + 16, i64::MIN);
            write_at(packet + 24, k.at);
            write_at(packet + 32, k.length as i32);
            let mut r = (av.avcodec_send_packet)(d.context, d.packet);
            if r == AGAIN {
                collect(s, d, &mut done);
                r = (av.avcodec_send_packet)(d.context, d.packet);
            }
            write_at(packet + 24, 0usize);
            write_at(packet + 32, 0i32);
            let asked = Asked(
                d.next,
                source,
                if m.times.is_empty() {
                    INVALID
                } else {
                    m.shown()
                },
                if m.times.is_empty() {
                    INVALID
                } else {
                    m.length()
                },
            );
            if r < 0 {
                done.push((asked, Err(BAD_DATA), 0));
            } else {
                d.asked.push(asked);
                collect(s, d, &mut done);
            }

            if flags & 8 == 0 && flags & 1 == 0 && d.asked.len() > 16 {
                drain(s, d, &mut done);
            }
            r
        };
        tell(s, done);
        if result < 0 {
            BAD_DATA
        } else {
            0
        }
    }

    fn VTDecompressionSessionFinishDelayedFrames(o: Id) -> i32 {
        finish(o)
    }

    fn VTDecompressionSessionWaitForAsynchronousFrames(o: Id) -> i32 {
        finish(o)
    }

    fn VTDecompressionSessionInvalidate(o: Id) {
        finish(o);
        if let Some(s) = session(o) {
            *s.decoder.lock().unwrap() = None;
        }
    }

    fn VTDecompressionSessionCanAcceptFormatDescription(o: Id, f: Id) -> bool {
        let (Some(s), Some(n)) = (session(o), format(f)) else {
            return false;
        };
        let Some(a) = format(s.format) else {
            return false;
        };
        a.codec == n.codec
            && (a.w, a.h) == (n.w, n.h)
            && a.sets == n.sets
            && ["avcC", "hvcC"].iter().all(|k| atom(a, k) == atom(n, k))
    }

    fn VTIsHardwareDecodeSupported(c: u32) -> bool {
        false
    }

    fn VTRegisterSupplementalVideoDecoderIfAvailable(c: u32) {}

    fn VTSessionCopyProperty(o: Id, k: Id, z: usize, out: usize) -> i32 {
        put(out, 0);
        if session(o).is_none() {
            return NO_SESSION;
        }
        if text(k) == "UsingHardwareAcceleratedVideoDecoder" {
            put(out, objc_retain(boolean(false)));
            0
        } else {
            NOT_KNOWN
        }
    }

    fn VTSessionSetProperty(o: Id, k: Id, v: Id) -> i32 {
        if session(o).is_none() {
            NO_SESSION
        } else if text(k) == "RealTime" {
            0
        } else {
            NOT_KNOWN
        }
    }

    fn VTCopyVideoEncoderList(o: Id, out: usize) -> i32 {
        put(out, objc_retain(empty()));
        0
    }

    fn VTCompressionSessionCreate(
        z: usize,
        w: i32,
        h: i32,
        c: u32,
        spec: Id,
        attr: Id,
        dz: usize,
        call: usize,
        ctx: usize,
        out: usize,
    ) -> i32 {
        crate::partly!("video cannot be encoded: VideoToolbox has no encoder here");
        put(out, 0);
        NO_ENCODER
    }

    fn VTCompressionSessionPrepareToEncodeFrames(o: Id) -> i32 {
        NO_SESSION
    }

    fn VTCompressionSessionEncodeFrame(
        o: Id,
        b: Id,
        t: Time,
        d: Time,
        p: Id,
        c: usize,
        i: usize,
    ) -> i32 {
        NO_SESSION
    }

    fn VTCompressionSessionCompleteFrames(o: Id, t: Time) -> i32 {
        NO_SESSION
    }

    fn VTCompressionSessionGetPixelBufferPool(o: Id) -> Id {
        0
    }

    fn VTCompressionSessionInvalidate(o: Id) {}
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    string_constants(
        map,
        "kVTCompressionPropertyKey_AllowFrameReordering=AllowFrameReordering \
         kVTCompressionPropertyKey_AverageBitRate=AverageBitRate \
         kVTCompressionPropertyKey_MaxKeyFrameInterval=MaxKeyFrameInterval \
         kVTCompressionPropertyKey_RealTime=RealTime \
         kVTCompressionPropertyKey_UsingHardwareAcceleratedVideoEncoder=UsingHardwareAcceleratedVideoEncoder \
         kVTDecompressionPropertyKey_RealTime=RealTime \
         kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder=UsingHardwareAcceleratedVideoDecoder \
         kVTVideoDecoderSpecification_EnableHardwareAcceleratedVideoDecoder=EnableHardwareAcceleratedVideoDecoder \
         kVTVideoDecoderSpecification_RequireHardwareAcceleratedVideoDecoder=RequireHardwareAcceleratedVideoDecoder \
         kVTVideoEncoderList_CodecType=CodecType kVTVideoEncoderList_EncoderName=EncoderName \
         kVTVideoEncoderList_IsHardwareAccelerated=IsHardwareAccelerated \
         kVTVideoEncoderSpecification_EnableHardwareAcceleratedVideoEncoder=EnableHardwareAcceleratedVideoEncoder \
         kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder=RequireHardwareAcceleratedVideoEncoder",
    );
}
