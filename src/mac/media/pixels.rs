use crate::order::*;
use std::collections::HashMap;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex, OnceLock, Weak};

use crate::mac::net::cookies::items;
use crate::mac::objc::*;
use crate::{msg, sys};

pub const fn code(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

fn planes(flags: u32) -> &'static [(usize, u32, u32)] {
    match &flags.to_be_bytes() {
        b"BGRA"
        | b"RGBA"
        | b"ARGB"
        | b"ABGR"
        | b"L00f"
        | b"fdep"
        | b"2C0h"
        | b"l10r"
        | b"w30r"
        | [0, 0, 0, 32] => &[(4, 0, 0)],
        b"24BG" | [0, 0, 0, 24] => &[(3, 0, 0)],
        b"L008" | b"y408" => &[(1, 0, 0)],
        b"L016" | b"L00h" | b"2C08" | b"hdep" | b"2vuy" | b"yuvs" | b"yuvf" => &[(2, 0, 0)],
        b"RGhA" | b"2C0f" => &[(8, 0, 0)],
        b"RGfA" => &[(16, 0, 0)],
        b"420v" | b"420f" => &[(1, 0, 0), (2, 1, 1)],
        b"422v" | b"422f" => &[(1, 0, 0), (2, 1, 0)],
        b"444v" | b"444f" => &[(1, 0, 0), (2, 0, 0)],
        b"x420" | b"xf20" => &[(2, 0, 0), (4, 1, 1)],
        b"y420" | b"f420" => &[(1, 0, 0), (1, 1, 1), (1, 1, 1)],
        _ => &[],
    }
}

#[derive(Clone, Copy, Default)]
pub struct Plane {
    pub at: usize,
    pub row: usize,
    pub w: usize,
    pub h: usize,
}

struct Memory(usize, usize, Weak<Mutex<Free>>);

#[derive(Default)]
pub struct Free(Vec<(usize, usize)>);

pub type Spare = Arc<Mutex<Free>>;

impl Drop for Memory {
    fn drop(&mut self) {
        if let Some(h) = self.2.upgrade() {
            let list = &mut h.lock().unwrap().0;
            if list.len() < 16 {
                return list.push((self.0, self.1));
            }
        }
        unsafe {
            sys::free(self.0 as *mut _);
        }
    }
}

impl Drop for Free {
    fn drop(&mut self) {
        for b in &self.0 {
            unsafe {
                sys::free(b.0 as *mut _);
            }
        }
    }
}

fn memory(count: usize, home: Option<&Spare>) -> Option<Arc<Memory>> {
    let old = home.and_then(|h| {
        let l = &mut h.lock().unwrap().0;
        l.iter()
            .position(|b| b.1 == count)
            .map(|i| l.swap_remove(i).0)
    });
    let a = old.unwrap_or_else(|| unsafe {
        sys::aligned_alloc(sys::page_size(), sys::whole_pages(count)) as usize
    });
    if a == 0 {
        None
    } else {
        Some(Arc::new(Memory(
            a,
            count,
            home.map(Arc::downgrade).unwrap_or_default(),
        )))
    }
}

#[cfg(test)]
#[test]
fn live_frame_does_not_keep_the_idle_pool_alive() {
    let pool = Spare::default();
    let size = sys::page_size();
    let last = memory(size, Some(&pool)).unwrap();
    let idle = memory(size, Some(&pool)).unwrap();
    let address = idle.0;
    drop(idle);
    let reused = memory(size, Some(&pool)).unwrap();
    assert_eq!(reused.0, address);
    drop(reused);
    assert_eq!(pool.lock().unwrap().0.len(), 1);
    drop(pool);
    assert!(last.2.upgrade().is_none());
}

#[derive(Default)]
pub struct Pixels {
    pub w: usize,
    pub h: usize,
    pub format: u32,
    pub planes: Vec<Plane>,
    pub size: usize,
    block: Option<Arc<Memory>>,
    _outside: Option<Outside>,
    shared: bool,
    surface: OnceLock<Kept>,
}

#[derive(Default)]
pub struct PixelVars(OnceLock<Pixels>);
struct Outside([usize; 3]);
struct Kept(Id);

impl Drop for Outside {
    fn drop(&mut self) {
        let [f, ctx, base] = self.0;
        if f != 0 {
            unsafe {
                std::mem::transmute::<usize, unsafe extern "C" fn(usize, usize)>(f)(ctx, base)
            }
        }
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        unsafe { objc_release(self.0) }
    }
}

pub unsafe fn pixels_of(object: Id) -> &'static Pixels {
    static NONE: OnceLock<Pixels> = OnceLock::new();
    try_ivars::<PixelVars>(object)
        .and_then(|v| v.0.get())
        .unwrap_or_else(|| NONE.get_or_init(Default::default))
}

pub fn new_pixels(
    w: usize,
    h: usize,
    format: u32,
    shared: bool,
    home: Option<&Spare>,
) -> Result<Id, i32> {
    let p = planes(format);
    if w == 0 || h == 0 || w > 32768 || h > 32768 {
        return Err(-6681);
    }
    if p.is_empty() {
        return Err(-6680);
    }
    let mut at = 0;
    let planes: Vec<Plane> = p
        .iter()
        .map(|(n, x, y)| {
            let (w, h) = ((w + (1 << x) - 1) >> x, (h + (1 << y) - 1) >> y);
            let row = (w * n + 63) & !63;
            let r = Plane { at, row, w, h };
            at += row * h;
            r
        })
        .collect();
    let Some(b) = memory(at, home) else {
        return Err(-6662);
    };
    let base = b.0;
    unsafe {
        let o = create(class("__CVPixelBuffer"));
        ivars::<PixelVars>(o)
            .0
            .set(Pixels {
                w,
                h,
                format,
                planes: planes
                    .into_iter()
                    .map(|p| Plane {
                        at: p.at + base,
                        ..p
                    })
                    .collect(),
                size: at,
                block: Some(b),
                shared,
                ..Default::default()
            })
            .ok();
        Ok(o)
    }
}

unsafe fn get(object: Id, key: &str) -> Id {
    if object == 0 {
        0
    } else {
        msg!(object, "objectForKey:", (Id) -> Id, cfstr(key))
    }
}

unsafe fn int(d: Id, key: &str) -> usize {
    let object = get(d, key);
    if object == 0 {
        0
    } else {
        msg!(object, "unsignedIntegerValue", () -> usize)
    }
}

pub unsafe fn wanted_format(d: Id) -> Option<u32> {
    let object = get(d, "PixelFormatType");
    if object == 0 {
        return None;
    }
    let list = if is_kind(object, "NSArray") {
        items(object)
    } else {
        vec![object]
    };
    let l: Vec<u32> = list
        .into_iter()
        .map(|n| msg!(n, "unsignedIntValue", () -> u32))
        .collect();
    l.iter()
        .copied()
        .find(|f| !planes(*f).is_empty())
        .or(l.first().copied())
}

pub unsafe fn wants_surface(d: Id) -> bool {
    get(d, "IOSurfaceProperties") != 0 || get(d, "MetalCompatibility") != 0
}

unsafe fn surface(pixels: Pixels) -> Id {
    let s = create(class("IOSurface"));
    ivars::<PixelVars>(s).0.set(pixels).ok();
    s
}

fn plane(o: Id, i: usize) -> Plane {
    unsafe { pixels_of(o).planes.get(i).copied().unwrap_or_default() }
}

#[derive(Default)]
struct PoolVars(OnceLock<(usize, usize, u32, bool, Spare)>);

#[derive(Default)]
struct CacheVars(AtomicUsize);

impl Drop for CacheVars {
    fn drop(&mut self) {
        unsafe {
            objc_release(self.0.load(Relaxed));
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Size {
    w: f64,
    h: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Region {
    origin: [usize; 3],
    size: [usize; 3],
}

crate::apis_c! {
    fn CVPixelBufferCreate(z: usize, w: usize, h: usize, f: u32, a: Id, out: *mut Id) -> i32 {
        if out.is_null() {
            return -6661;
        }
        *out = 0;
        match new_pixels(w, h, f, wants_surface(a), None) {
            Ok(pixels) => {
                *out = pixels;
                0
            }
            Err(e) => e,
        }
    }

    fn CVPixelBufferCreateWithBytes(
        z: usize,
        w: usize,
        h: usize,
        f: u32,
        base: usize,
        row: usize,
        free: usize,
        ctx: usize,
        a: Id,
        out: *mut Id,
    ) -> i32 {
        if out.is_null() || base == 0 {
            return -6661;
        }
        *out = 0;
        if planes(f).len() != 1 {
            return -6680;
        }
        let o = create(class("__CVPixelBuffer"));
        ivars::<PixelVars>(o)
            .0
            .set(Pixels {
                w,
                h,
                format: f,
                planes: vec![Plane {
                    at: base,
                    row,
                    w,
                    h,
                }],
                size: row * h,
                _outside: Some(Outside([free, ctx, base])),
                ..Default::default()
            })
            .ok();
        *out = o;
        0
    }

    fn CVPixelBufferRetain(o: Id) -> Id {
        objc_retain(o)
    }

    fn CVPixelBufferRelease(o: Id) {
        objc_release(o)
    }

    fn CVBufferRetain(o: Id) -> Id {
        objc_retain(o)
    }

    fn CVBufferRelease(o: Id) {
        objc_release(o)
    }

    fn CVPixelBufferLockBaseAddress(o: Id, f: u64) -> i32 {
        if pixels_of(o).size == 0 {
            -6661
        } else {
            0
        }
    }

    fn CVPixelBufferUnlockBaseAddress(o: Id, f: u64) -> i32 {
        if pixels_of(o).size == 0 {
            -6661
        } else {
            0
        }
    }

    fn CVPixelBufferGetBaseAddress(o: Id) -> usize {
        plane(o, 0).at
    }

    fn CVPixelBufferGetBytesPerRow(o: Id) -> usize {
        plane(o, 0).row
    }

    fn CVPixelBufferGetWidth(o: Id) -> usize {
        pixels_of(o).w
    }

    fn CVPixelBufferGetHeight(o: Id) -> usize {
        pixels_of(o).h
    }

    fn CVPixelBufferGetDataSize(o: Id) -> usize {
        pixels_of(o).size
    }

    fn CVPixelBufferGetPixelFormatType(o: Id) -> u32 {
        pixels_of(o).format
    }

    fn CVPixelBufferIsPlanar(o: Id) -> bool {
        pixels_of(o).planes.len() > 1
    }

    fn CVPixelBufferGetPlaneCount(o: Id) -> usize {
        let n = pixels_of(o).planes.len();
        if n > 1 {
            n
        } else {
            0
        }
    }

    fn CVPixelBufferGetBaseAddressOfPlane(o: Id, i: usize) -> usize {
        plane(o, i).at
    }

    fn CVPixelBufferGetBytesPerRowOfPlane(o: Id, i: usize) -> usize {
        plane(o, i).row
    }

    fn CVPixelBufferGetWidthOfPlane(o: Id, i: usize) -> usize {
        plane(o, i).w
    }

    fn CVPixelBufferGetHeightOfPlane(o: Id, i: usize) -> usize {
        plane(o, i).h
    }

    fn CVImageBufferGetEncodedSize(o: Id) -> Size {
        Size {
            w: pixels_of(o).w as f64,
            h: pixels_of(o).h as f64,
        }
    }

    fn CVImageBufferGetDisplaySize(o: Id) -> Size {
        CVImageBufferGetEncodedSize(o)
    }

    fn CVPixelBufferGetIOSurface(o: Id) -> Id {
        let pixels = pixels_of(o);
        if !pixels.shared {
            return 0;
        }
        pixels.surface
            .get_or_init(|| {
                Kept(surface(Pixels {
                    w: pixels.w,
                    h: pixels.h,
                    format: pixels.format,
                    planes: pixels.planes.clone(),
                    size: pixels.size,
                    block: pixels.block.clone(),
                    ..Default::default()
                }))
            })
            .0
    }

    fn CVPixelBufferPoolCreate(z: usize, pool: Id, a: Id, out: *mut Id) -> i32 {
        let Some(f) = wanted_format(a) else {
            return -6661;
        };
        if planes(f).is_empty() {
            return -6680;
        }
        let o = create(class("__CVPixelBufferPool"));
        ivars::<PoolVars>(o)
            .0
            .set((
                int(a, "Width"),
                int(a, "Height"),
                f,
                wants_surface(a),
                Default::default(),
            ))
            .ok();
        *out = o;
        0
    }

    fn CVPixelBufferPoolCreatePixelBuffer(z: usize, p: Id, out: *mut Id) -> i32 {
        if p == 0 || out.is_null() {
            return -6661;
        }
        *out = 0;
        let Some((w, h, f, s, home)) = ivars::<PoolVars>(p).0.get() else {
            return -6661;
        };
        match new_pixels(*w, *h, *f, *s, Some(home)) {
            Ok(pixels) => {
                *out = pixels;
                0
            }
            Err(e) => e,
        }
    }

    fn CVPixelBufferPoolRetain(o: Id) -> Id {
        objc_retain(o)
    }

    fn CVPixelBufferPoolRelease(o: Id) {
        objc_release(o)
    }

    fn CVPixelBufferPoolFlush(o: Id, f: u64) {
        if let Some(p) = ivars::<PoolVars>(o).0.get() {
            *p.4.lock().unwrap() = Free::default();
        }
    }

    fn CVMetalTextureCacheCreate(z: usize, a: Id, device: Id, t: Id, out: *mut Id) -> i32 {
        if device == 0 || out.is_null() {
            return -6661;
        }
        let o = create(class("__CVMetalTextureCache"));
        ivars::<CacheVars>(o).0.store(objc_retain(device), Release);
        *out = o;
        0
    }

    fn CVMetalTextureCacheCreateTextureFromImage(
        z: usize,
        cache: Id,
        image: Id,
        a: Id,
        format: usize,
        w: usize,
        h: usize,
        i: usize,
        out: *mut Id,
    ) -> i32 {
        if out.is_null() {
            return -6661;
        }
        *out = 0;
        let p = plane(image, i);
        if cache == 0 || p.at == 0 {
            return -6661;
        }
        if w > p.w || h > p.h {
            return -6681;
        }
        let d = msg!(
            class("MTLTextureDescriptor"),
            "texture2DDescriptorWithPixelFormat:width:height:mipmapped:",
            (usize, usize, usize, bool) -> Id,
            format,
            w,
            h,
            false
        );
        let object = msg!(
            ivars::<CacheVars>(cache).0.load(Acquire),
            "newTextureWithDescriptor:",
            (Id) -> Id,
            d
        );
        if object == 0 {
            return -6660;
        }
        msg!(
            object,
            "replaceRegion:mipmapLevel:withBytes:bytesPerRow:",
            (Region, usize, usize, usize) -> (),
            Region {
                origin: [0; 3],
                size: [w, h, 1]
            },
            0,
            p.at,
            p.row
        );
        let o = create(class("__CVMetalTexture"));
        ivars::<CacheVars>(o).0.store(object, Release);
        *out = o;
        0
    }

    fn CVMetalTextureGetTexture(o: Id) -> Id {
        if o == 0 {
            0
        } else {
            ivars::<CacheVars>(o).0.load(Acquire)
        }
    }

    fn CVMetalTextureIsFlipped(o: Id) -> bool {
        false
    }

    fn CVMetalTextureCacheFlush(o: Id, f: u64) {}

    fn IOSurfaceCreate(d: Id) -> Id {
        let (w, h, f) = (
            int(d, "IOSurfaceWidth"),
            int(d, "IOSurfaceHeight"),
            int(d, "IOSurfacePixelFormat") as u32,
        );
        let (n, row, all) = (
            int(d, "IOSurfaceBytesPerElement").max(1),
            int(d, "IOSurfaceBytesPerRow"),
            int(d, "IOSurfaceAllocSize"),
        );
        let mut list: Vec<Plane> = planes(f)
            .iter()
            .map(|(n, x, y)| Plane {
                at: 0,
                row: ((w >> x) * n + 63) & !63,
                w: w >> x,
                h: h >> y,
            })
            .collect();
        if list.is_empty() {
            list.push(Plane {
                at: 0,
                row: (w * n + 63) & !63,
                w,
                h,
            });
        }
        if list.len() == 1 && row >= list[0].w {
            list[0].row = row;
        }
        let mut at = 0;
        for p in &mut list {
            p.at = at;
            at += p.row * p.h;
        }
        let size = at.max(all);
        if size == 0 || size > 1 << 32 {
            return 0;
        }
        let Some(b) = memory(size, None) else {
            return 0;
        };
        std::ptr::write_bytes(b.0 as *mut u8, 0, size);
        for p in &mut list {
            p.at += b.0;
        }
        surface(Pixels {
            w,
            h,
            format: f,
            planes: list,
            size,
            block: Some(b),
            ..Default::default()
        })
    }

    fn IOSurfaceGetAllocSize(o: Id) -> usize {
        if o == 0 {
            0
        } else {
            pixels_of(o).size
        }
    }

    fn IOSurfaceGetWidth(o: Id) -> usize {
        pixels_of(o).w
    }

    fn IOSurfaceGetHeight(o: Id) -> usize {
        pixels_of(o).h
    }

    fn IOSurfaceGetPixelFormat(o: Id) -> u32 {
        pixels_of(o).format
    }

    fn IOSurfaceGetBaseAddress(o: Id) -> usize {
        pixels_of(o).planes.first().map_or(0, |p| p.at)
    }

    fn IOSurfaceGetBytesPerRow(o: Id) -> usize {
        pixels_of(o).planes.first().map_or(0, |p| p.row)
    }

    fn IOSurfaceGetPlaneCount(o: Id) -> usize {
        let n = pixels_of(o).planes.len();
        if n > 1 {
            n
        } else {
            0
        }
    }

    fn IOSurfaceGetBaseAddressOfPlane(o: Id, i: usize) -> usize {
        pixels_of(o).planes.get(i).map_or(0, |p| p.at)
    }

    fn IOSurfaceGetBytesPerRowOfPlane(o: Id, i: usize) -> usize {
        pixels_of(o).planes.get(i).map_or(0, |p| p.row)
    }

    fn IOSurfaceLock(o: Id, f: u32, s: *mut u32) -> i32 {
        0
    }

    fn IOSurfaceUnlock(o: Id, f: u32, s: *mut u32) -> i32 {
        0
    }
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    string_constants(
        map,
        "kCVPixelBufferPixelFormatTypeKey=PixelFormatType kCVPixelBufferWidthKey=Width \
         kCVPixelBufferHeightKey=Height kCVPixelBufferIOSurfacePropertiesKey=IOSurfaceProperties \
         kCVPixelBufferMetalCompatibilityKey=MetalCompatibility \
         kCVPixelBufferCGImageCompatibilityKey=CGImageCompatibility \
         kCVPixelBufferCGBitmapContextCompatibilityKey=CGBitmapContextCompatibility \
         kCVPixelBufferBytesPerRowAlignmentKey=BytesPerRowAlignment \
         kCVPixelBufferOpenGLCompatibilityKey=OpenGLCompatibility \
         kCVPixelBufferPoolMinimumBufferCountKey=MinimumBufferCount",
    );
    string_constants(
        map,
        "kIOSurfaceWidth=IOSurfaceWidth kIOSurfaceHeight=IOSurfaceHeight \
         kIOSurfaceBytesPerRow=IOSurfaceBytesPerRow \
         kIOSurfaceBytesPerElement=IOSurfaceBytesPerElement \
         kIOSurfacePixelFormat=IOSurfacePixelFormat kIOSurfaceAllocSize=IOSurfaceAllocSize",
    );
}

crate::classes! {
    class __CVPixelBuffer: NSObject [PixelVars] {}

    class __CVPixelBufferPool: NSObject [PoolVars] {}

    class __CVMetalTextureCache: NSObject [CacheVars] {}

    class __CVMetalTexture: NSObject [CacheVars] {}

    class IOSurface: NSObject [PixelVars] {}
}
