pub mod air;
pub mod appkit;
pub mod audio;
mod boost;
pub mod cpu;
pub mod cxx;
pub mod dispatch;
mod ext;
pub mod foundation;
pub mod graphics;
pub mod iokit;
pub mod media;
pub mod metal;
pub mod misc;
pub mod net;
pub mod objc;
pub mod opengl;
mod pages;
pub mod posix;
pub mod system;
pub mod trace;
mod unwind;
pub mod vk;
pub mod vr;

fn video_memory_budget(detected: u64) -> u64 {
    static LIMIT: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    let limit = LIMIT.get_or_init(|| {
        std::env::var("YX_VIDEO_MEMORY_LIMIT_MIB")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .filter(|value| *value > 0)
            .and_then(|value| value.checked_mul(1024 * 1024))
    });
    limit.map_or(detected, |limit| detected.min(limit))
}

use crate::order::*;
use crate::sys;
use std::collections::HashMap;
use std::ffi::{c_void, CString};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicUsize;
use std::sync::{Mutex, OnceLock};

use cpu::{crash, Code, MAC_PROCESSOR, NOT_FOR_US};

use crate::library::{library, symbol};
use crate::sys::*;
use crate::util::*;

pub struct Image {
    pub path: PathBuf,
    pub base: usize,
    pub slide: usize,
    pub end: usize,
    pub exports: HashMap<String, usize>,
    libs: Vec<Lib>,
    pub tls: Option<(usize, usize, usize)>,
    inits: Vec<usize>,
    entry: usize,
    name: CString,
}

#[derive(Clone)]
enum Lib {
    Own(usize),
    System,
}

static IMAGES: Mutex<Vec<&'static Image>> = Mutex::new(Vec::new());

pub fn images() -> Vec<&'static Image> {
    IMAGES.lock().unwrap().clone()
}

pub fn image_at(a: usize) -> Option<(usize, &'static Image)> {
    IMAGES
        .lock()
        .unwrap()
        .iter()
        .enumerate()
        .find(|(_, m)| a >= m.base && a < m.end)
        .map(|(i, m)| (i, *m))
}

type Fallible<T> = Result<T, String>;

pub fn is_mac(path: &Path) -> bool {
    if path.is_dir() {
        return path.join("Contents/MacOS").is_dir();
    }
    let mut b = [0u8; 4];
    std::fs::File::open(path)
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut b))
        .is_ok()
        && matches!(u32::from_le_bytes(b), 0xfeed_facf | 0xbeba_feca)
}

fn program(path: &Path) -> Fallible<PathBuf> {
    if !path.is_dir() {
        return Ok(path.into());
    }
    let d = path.join("Contents/MacOS");
    let name = std::fs::read_to_string(path.join("Contents/Info.plist"))
        .ok()
        .and_then(|text| {
            Some(
                text.split("<key>CFBundleExecutable</key>")
                    .nth(1)?
                    .split("<string>")
                    .nth(1)?
                    .split("</string>")
                    .next()?
                    .to_string(),
            )
        });
    name.or_else(|| Some(path.file_stem()?.to_string_lossy().into()))
        .map(|n| d.join(n))
        .filter(|f| f.is_file())
        .ok_or("this .app has no program inside".into())
}

struct File {
    file: std::fs::File,
    map: usize,
    len: usize,
    off: usize,
    size: usize,
}

impl Drop for File {
    fn drop(&mut self) {
        unsafe {
            munmap(self.map as *mut c_void, self.len);
        }
    }
}

impl File {
    fn open(path: &Path) -> Fallible<File> {
        let e = |e: std::io::Error| format!("{}: {e}", path.display());
        let file = std::fs::File::open(path).map_err(e)?;
        let len = file.metadata().map_err(e)?.len() as usize;
        if len == 0 {
            return Err("the file is empty".into());
        }
        let map = unsafe {
            mmap(
                std::ptr::null_mut(),
                len,
                1,
                2,
                std::os::fd::AsRawFd::as_raw_fd(&file),
                0,
            )
        };
        if map == MAP_FAILED {
            return Err(e(std::io::Error::last_os_error()));
        }
        Ok(File {
            file,
            map: map as usize,
            len,
            off: 0,
            size: len,
        })
    }

    fn all(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts((self.map + self.off) as *const u8, self.size) }
    }

    unsafe fn place(&self, segment: &Segment, to: usize) -> Fallible<()> {
        let file_size = segment.file_size.min(segment.memory_size);
        let bytes = self.slice_at(segment.file_offset, file_size)?;
        if file_size == 0 {
            return Ok(());
        }
        let at = self.off + segment.file_offset;
        let page = sys::page_size();
        if (to | at) & (page - 1) != 0
            || mmap(
                to as *mut c_void,
                file_size,
                PROT_RW,
                0x12,
                std::os::fd::AsRawFd::as_raw_fd(&self.file),
                at as i64,
            ) as usize
                != to
        {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), to as *mut u8, file_size);
            cpu::code_changed(to, file_size);
            return Ok(());
        }
        let rest = sys::whole_pages(file_size) - file_size;
        if segment.memory_size > file_size && rest > 0 {
            std::ptr::write_bytes((to + file_size) as *mut u8, 0, rest);
        }
        Ok(())
    }

    fn slice_at(&self, o: usize, count: usize) -> Fallible<&[u8]> {
        self.all()
            .get(o..o.checked_add(count).ok_or("file is damaged")?)
            .ok_or("file is cut off".into())
    }

    fn u32_at(&self, o: usize) -> Fallible<usize> {
        Ok(u32::from_le_bytes(self.slice_at(o, 4)?.try_into().unwrap()) as usize)
    }

    fn u64_at(&self, o: usize) -> Fallible<usize> {
        Ok(u64::from_le_bytes(self.slice_at(o, 8)?.try_into().unwrap()) as usize)
    }

    fn name(&self, o: usize, n: usize) -> Fallible<String> {
        let b = self.slice_at(o, n)?;
        Ok(String::from_utf8_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(n)]).into())
    }

    fn text(&self, o: usize) -> Fallible<String> {
        let bytes = self.all().get(o..).ok_or("file is cut off")?;
        Ok(String::from_utf8_lossy(
            &bytes[..bytes
                .iter()
                .position(|c| *c == 0)
                .ok_or("file is cut off")?],
        )
        .into())
    }
}

#[derive(Default)]
struct Segment {
    address: usize,
    memory_size: usize,
    file_offset: usize,
    file_size: usize,
    prot: i32,
}

struct Section {
    name: String,
    addr: usize,
    size: usize,
    kind: usize,
}

#[derive(Default)]
struct Info {
    segs: Vec<Segment>,
    sects: Vec<Section>,
    libs: Vec<(String, bool)>,
    rpaths: Vec<String>,
    dyld: [usize; 10],
    fixups: (usize, usize),
    trie: (usize, usize),
    syms: [usize; 4],
    entry: usize,
}

fn parse(path: &Path) -> Fallible<(File, Info)> {
    let mut file = File::open(path)?;
    if file.u32_at(0)? == 0xbeba_feca {
        let be = |o: usize| {
            file.slice_at(o, 4)
                .map(|b| u32::from_be_bytes(b.try_into().unwrap()) as usize)
        };
        let i = (0..be(4)?.min(64))
            .find(|i| be(8 + i * 20) == Ok(MAC_PROCESSOR))
            .ok_or(NOT_FOR_US)?;
        let (o, n) = (be(16 + i * 20)?, be(20 + i * 20)?);
        file.slice_at(o, n)?;
        file.off = o;
        file.size = n;
    }
    if file.u32_at(0)? != 0xfeed_facf {
        return Err("not a 64-bit Mac program".into());
    }
    if file.u32_at(4)? != MAC_PROCESSOR {
        return Err(NOT_FOR_US.into());
    }
    let mut i = Info::default();
    let mut o = 32;
    for _ in 0..file.u32_at(16)? {
        let (c, n) = (file.u32_at(o)?, file.u32_at(o + 4)?);
        if n < 8 {
            return Err("file is damaged".into());
        }
        match c & 0x7fff_ffff {
            0x19 => {
                i.segs.push(Segment {
                    address: file.u64_at(o + 24)?,
                    memory_size: file.u64_at(o + 32)?,
                    file_offset: file.u64_at(o + 40)?,
                    file_size: file.u64_at(o + 48)?,
                    prot: file.u32_at(o + 60)? as i32,
                });
                for s in 0..file.u32_at(o + 64)? {
                    let s = o + 72 + s * 80;
                    i.sects.push(Section {
                        name: file.name(s, 16)?,
                        addr: file.u64_at(s + 32)?,
                        size: file.u64_at(s + 40)?,
                        kind: file.u32_at(s + 64)? & 0xff,
                    });
                }
            }
            0xc | 0x18 | 0x1f | 0x20 | 0x23 => i
                .libs
                .push((file.text(o + file.u32_at(o + 8)?)?, c & 0x7fff_ffff == 0x18)),
            0x1c => i.rpaths.push(file.text(o + file.u32_at(o + 8)?)?),
            0x22 => {
                for k in 0..10 {
                    i.dyld[k] = file.u32_at(o + 8 + k * 4)?;
                }
            }
            0x34 => i.fixups = (file.u32_at(o + 8)?, file.u32_at(o + 12)?),
            0x33 => i.trie = (file.u32_at(o + 8)?, file.u32_at(o + 12)?),
            0x2 => {
                for k in 0..4 {
                    i.syms[k] = file.u32_at(o + 8 + k * 4)?;
                }
            }
            0x28 => i.entry = file.u64_at(o + 8)?,
            _ => {}
        }
        o += n;
    }
    Ok((file, i))
}

fn uleb(bytes: &[u8], p: &mut usize) -> Fallible<usize> {
    let (mut v, mut s) = (0usize, 0);
    loop {
        let letter = *bytes.get(*p).ok_or("bad number in file")?;
        *p += 1;
        if s < 64 {
            v |= ((letter & 0x7f) as usize) << s;
        }
        s += 7;
        if letter & 0x80 == 0 {
            return Ok(v);
        }
    }
}

fn sleb(bytes: &[u8], p: &mut usize) -> Fallible<isize> {
    let (mut value, mut s) = (0isize, 0);
    loop {
        let letter = *bytes.get(*p).ok_or("bad number in file")?;
        *p += 1;
        if s < 64 {
            value |= ((letter & 0x7f) as isize) << s;
        }
        s += 7;
        if letter & 0x80 == 0 {
            if s < 64 && letter & 0x40 != 0 {
                value |= -1isize << s;
            }
            return Ok(value);
        }
    }
}

fn cstr(bytes: &[u8], place: &mut usize) -> Fallible<String> {
    let e = bytes[*place..]
        .iter()
        .position(|c| *c == 0)
        .ok_or("bad name in file")?;
    let s = String::from_utf8_lossy(&bytes[*place..*place + e]).into();
    *place += e + 1;
    Ok(s)
}

struct Bind {
    seg: usize,
    off: usize,
    ord: isize,
    name: String,
    add: isize,
    weak: bool,
    coalesce: bool,
}

fn binds(file: &File, i: &Info) -> Fallible<Vec<Bind>> {
    let mut binds = vec![];
    for (index, kind) in [(2, 0), (4, 1), (6, 2)] {
        let bytes = file.slice_at(i.dyld[index], i.dyld[index + 1])?;
        let mut place = 0;
        let (mut seg, mut off, mut ord, mut name, mut add, mut weak) =
            (0, 0usize, 0isize, String::new(), 0isize, false);
        while place < bytes.len() {
            let (op, im) = (bytes[place] >> 4, bytes[place] & 15);
            place += 1;
            let mut count = 0;
            let mut step = 8usize;
            match op {
                0 => {
                    if kind != 2 {
                        break;
                    }
                }
                1 => ord = im as isize,
                2 => ord = uleb(bytes, &mut place)? as isize,
                3 => {
                    ord = if im == 0 {
                        0
                    } else {
                        (im | 0xf0) as i8 as isize
                    }
                }
                4 => {
                    weak = im & 1 != 0;
                    name = cstr(bytes, &mut place)?;
                    if im & 8 != 0 {
                        name.clear();
                    }
                }
                5 => {}
                6 => add = sleb(bytes, &mut place)?,
                7 => {
                    seg = im as usize;
                    off = uleb(bytes, &mut place)?;
                }
                8 => off = off.wrapping_add(uleb(bytes, &mut place)?),
                9 => count = 1,
                10 => {
                    count = 1;
                    step = 8usize.wrapping_add(uleb(bytes, &mut place)?);
                }
                11 => {
                    count = 1;
                    step = 8 + im as usize * 8;
                }
                12 => {
                    count = uleb(bytes, &mut place)?;
                    step = 8usize.wrapping_add(uleb(bytes, &mut place)?);
                }
                _ => return Err("unknown link instruction".into()),
            }
            for _ in 0..count {
                if !name.is_empty() {
                    binds.push(Bind {
                        seg,
                        off,
                        ord,
                        name: name.clone(),
                        add,
                        weak,
                        coalesce: kind == 1,
                    });
                }
                off = off.wrapping_add(step);
            }
        }
    }
    Ok(binds)
}

fn chained_imports(file: &File, i: &Info) -> Fallible<Vec<(isize, String, isize, bool)>> {
    let b = i.fixups.0;
    let (imp, sym, count, form) = (
        b + file.u32_at(b + 8)?,
        b + file.u32_at(b + 12)?,
        file.u32_at(b + 16)?,
        file.u32_at(b + 20)?,
    );
    (0..count)
        .map(|k| {
            Ok(match form {
                1 | 2 => {
                    let s = if form == 1 { 4 } else { 8 };
                    let v = file.u32_at(imp + k * s)?;
                    (
                        (v & 0xff) as i8 as isize,
                        file.text(sym + (v >> 9))?,
                        if form == 2 {
                            file.u32_at(imp + k * s + 4)? as i32 as isize
                        } else {
                            0
                        },
                        v >> 8 & 1 != 0,
                    )
                }
                _ => {
                    let v = file.u64_at(imp + k * 16)?;
                    (
                        (v & 0xffff) as i16 as isize,
                        file.text(sym + (v >> 32))?,
                        file.u64_at(imp + k * 16 + 8)? as isize,
                        v >> 16 & 1 != 0,
                    )
                }
            })
        })
        .collect()
}

fn is_system(n: &str) -> bool {
    n.starts_with("/usr/lib/") || n.starts_with("/System/")
}

fn missing_report(n: &str) -> String {
    n.strip_prefix('_').unwrap_or(n).to_string()
}

unsafe extern "C" fn missing(name: *const u8) -> ! {
    fflush_all();
    eprintln!(
        "yx: the program called {}, which is not written yet",
        missing_report(&astr(name))
    );
    _exit(127)
}

fn fflush_all() {
    extern "C" {
        fn fflush(f: usize) -> i32;
    }
    unsafe {
        fflush(0);
    }
}

fn stub(name: &str) -> usize {
    static CODE: Mutex<Code> = Mutex::new(Code::new());
    static STUBS: Mutex<Option<HashMap<String, usize>>> = Mutex::new(None);
    let mut stubs = STUBS.lock().unwrap();
    let stubs = stubs.get_or_insert_default();
    if let Some(address) = stubs.get(name) {
        return *address;
    }
    if std::env::var_os("YX_STRICT").is_some() {
        eprintln!("yx: {} is not written yet", missing_report(name));
    }
    let text = CString::new(name).unwrap().into_raw() as usize;
    let code = cpu::stubs::missing(text, missing as *const () as usize);
    let address = unsafe { CODE.lock().unwrap().add(code) };
    stubs.insert(name.into(), address);
    address
}

type List = fn(&mut HashMap<&'static str, usize>);

const LISTS: &[List] = &[
    objc::functions,
    cxx::list,
    posix::list,
    dispatch::list,
    foundation::list,
    appkit::list,
    graphics::list,
    opengl::list,
    audio::list,
    metal::list,
    net::list,
    iokit::list,
    media::list,
    misc::list,
    cpu::names::list,
];

fn boot() {
    static B: std::sync::Once = std::sync::Once::new();
    B.call_once(|| {
        for f in [
            objc::register,
            foundation::register,
            dispatch::register,
            graphics::register,
            appkit::register,
            opengl::register,
            audio::register,
            metal::register,
            net::register,
            iokit::register,
            media::register,
            misc::register,
        ] {
            f();
        }
    })
}

fn missing_constant(name: &str) -> Option<usize> {
    let n = name.strip_prefix('_')?;
    let bytes = n.as_bytes();
    let k = bytes.len() > 1 && bytes[0] == b'k' && bytes[1].is_ascii_uppercase();
    let ns = n.starts_with("NS")
        && [
            "Notification",
            "Key",
            "Domain",
            "Name",
            "Mode",
            "Identifier",
            "Attribute",
        ]
        .iter()
        .any(|e| n.ends_with(e));
    if !k && !ns {
        return None;
    }
    eprintln!("yx: the constant {n} is not written yet");
    Some(objc::cell(objc::cfstr(n)))
}

pub fn api(name: &str) -> Option<usize> {
    static T: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    let n = name.strip_prefix('_')?;
    T.get_or_init(|| {
        let mut map = system::table();
        for f in LISTS {
            f(&mut map);
        }
        map
    })
    .get(n)
    .copied()
    .or_else(|| objc::symbol(n))
    .or_else(|| opengl::symbol(n))
}

static SWAPS: std::sync::RwLock<Option<HashMap<usize, usize>>> = std::sync::RwLock::new(None);

pub fn swapped(a: usize) -> usize {
    SWAPS
        .read()
        .unwrap()
        .as_ref()
        .and_then(|m| m.get(&a).copied())
        .unwrap_or(a)
}

static MEMORY: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];

unsafe fn read_swaps(a: usize, size: usize) {
    {
        let mut swaps = SWAPS.write().unwrap();
        let map = swaps.get_or_insert_default();
        for p in (a..a + size).step_by(16) {
            let (new, old): (usize, usize) = read_at(p);
            if new != 0 && old != 0 {
                map.insert(old, new);
            }
        }
    }
    for (index, name) in ["_malloc", "_free", "_realloc", "_posix_memalign"]
        .iter()
        .enumerate()
    {
        if let Some(f) = api(name) {
            let s = swapped(f);
            if s != f {
                MEMORY[index].store(s, Release);
            }
        }
    }
}

pub unsafe fn malloc(count: usize) -> usize {
    match MEMORY[0].load(Relaxed) {
        0 => crate::sys::malloc(count) as usize,
        f => std::mem::transmute::<usize, extern "C" fn(usize) -> usize>(f)(count),
    }
}

pub unsafe fn free(pointer: usize) {
    match MEMORY[1].load(Relaxed) {
        0 => crate::sys::free(pointer as *mut c_void),
        f => std::mem::transmute::<usize, extern "C" fn(usize)>(f)(pointer),
    }
}

pub unsafe fn realloc(pointer: usize, count: usize) -> usize {
    match MEMORY[2].load(Relaxed) {
        0 => crate::sys::realloc(pointer as *mut c_void, count) as usize,
        f => std::mem::transmute::<usize, extern "C" fn(usize, usize) -> usize>(f)(pointer, count),
    }
}

pub unsafe fn aligned(align: usize, count: usize) -> usize {
    let align = align.max(16);
    match MEMORY[3].load(Relaxed) {
        0 => crate::sys::aligned_alloc(align, (count + align - 1) & !(align - 1)) as usize,
        f => {
            let mut p = 0usize;
            std::mem::transmute::<usize, extern "C" fn(*mut usize, usize, usize) -> i32>(f)(
                &mut p, align, count,
            );
            p
        }
    }
}

pub fn find(name: &str) -> Option<usize> {
    images()
        .iter()
        .find_map(|m| m.exports.get(name).copied())
        .or_else(|| api(name))
}

fn locate(name: &str, from: &Path, rpaths: &[String]) -> Option<PathBuf> {
    let here = from.parent()?;
    let exe = images()
        .first()
        .map(|m| m.path.parent().unwrap().to_path_buf())
        .unwrap_or(here.into());
    let put = |text: &str| {
        if let Some(r) = text.strip_prefix("@executable_path/") {
            exe.join(r)
        } else if let Some(r) = text.strip_prefix("@loader_path/") {
            here.join(r)
        } else {
            PathBuf::from(text)
        }
    };
    if let Some(rest) = name.strip_prefix("@rpath/") {
        return rpaths
            .iter()
            .map(|p| put(&format!("{p}/")).join(rest))
            .chain([here.join(rest)])
            .find(|p| p.is_file());
    }
    Some(put(name)).filter(|p| p.is_file())
}

pub fn load(path: &Path) -> Fallible<usize> {
    let path = path
        .canonicalize()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if let Some(i) = images().iter().position(|m| m.path == path) {
        return Ok(i);
    }
    let (file, i) = parse(&path)?;
    let segs: Vec<&Segment> = i
        .segs
        .iter()
        .filter(|s| s.prot != 0 || s.file_size > 0)
        .collect();
    let lo = segs
        .iter()
        .map(|s| s.address)
        .min()
        .ok_or("empty program")?;
    let hi = segs
        .iter()
        .map(|s| s.address + s.memory_size)
        .max()
        .unwrap();
    let size = sys::whole_pages(hi - lo);
    unsafe {
        let base = crate::host::map_image_at_or_anywhere(lo, size);
        if base == MAP_FAILED {
            return Err("out of memory".into());
        }
        let base = base as usize;
        let slide = base.wrapping_sub(lo);
        let inside = |a: usize| {
            if a >= base && a + 8 <= base + size {
                Ok(a)
            } else {
                Err("the file points outside itself".to_string())
            }
        };
        for s in &segs {
            file.place(s, s.address + slide)?;
        }
        let seg = |n: usize, off: usize| {
            i.segs
                .get(n)
                .ok_or("bad segment number".to_string())
                .and_then(|s| inside(s.address.wrapping_add(slide).wrapping_add(off)))
        };

        let bytes = file.slice_at(i.dyld[0], i.dyld[1])?;
        let (mut place, mut sg, mut off) = (0, 0, 0usize);
        while place < bytes.len() {
            let (op, im) = (bytes[place] >> 4, (bytes[place] & 15) as usize);
            place += 1;
            let (mut count, mut step) = (0, 8usize);
            match op {
                0 => break,
                1 => {}
                2 => {
                    sg = im;
                    off = uleb(bytes, &mut place)?;
                }
                3 => off = off.wrapping_add(uleb(bytes, &mut place)?),
                4 => off += im * 8,
                5 => count = im,
                6 => count = uleb(bytes, &mut place)?,
                7 => {
                    count = 1;
                    step = 8usize.wrapping_add(uleb(bytes, &mut place)?);
                }
                8 => {
                    count = uleb(bytes, &mut place)?;
                    step = 8usize.wrapping_add(uleb(bytes, &mut place)?);
                }
                _ => return Err("unknown move instruction".into()),
            }
            for _ in 0..count {
                let a = seg(sg, off)?;
                write_at(a, read_at::<usize>(a).wrapping_add(slide));
                off = off.wrapping_add(step);
            }
        }

        let mut exports = HashMap::new();
        let [so, sn, st, _] = i.syms;
        for k in 0..sn {
            let s = so + k * 16;
            let t = file.slice_at(s + 4, 1)?[0];
            if t & 0xe0 == 0 && t & 1 != 0 && t & 0xe == 0xe {
                exports.insert(
                    file.text(st + file.u32_at(s)?)?,
                    file.u64_at(s + 8)?.wrapping_add(slide),
                );
            }
        }

        let id = {
            let mut images = IMAGES.lock().unwrap();
            images.push(Box::leak(Box::new(Image {
                path: path.clone(),
                base,
                slide,
                end: base + size,
                exports: exports.clone(),
                libs: vec![],
                tls: None,
                inits: vec![],
                entry: 0,
                name: CString::new(path.to_string_lossy().as_bytes()).unwrap(),
            })));
            images.len() - 1
        };
        let mut libs = vec![];
        for (name, weak) in &i.libs {
            libs.push(match locate(name, &path, &i.rpaths) {
                Some(p) if !is_system(name) => Lib::Own(load(&p)?),
                _ if is_system(name) || *weak => Lib::System,
                _ => {
                    return Err(format!(
                        "{} needs {name}, which was not found",
                        path.display()
                    ))
                }
            });
        }
        let replaces = i
            .sects
            .iter()
            .find(|s| s.name == "__interpose" && s.size > 0)
            .map(|s| (s.addr + slide, s.size));
        let resolve = |ord: isize, name: &str, weak: bool, coalesce: bool| -> usize {
            let own = || exports.get(name).copied();
            let r = if coalesce || ord < 0 && ord != -1 {
                find(name).or_else(own)
            } else if ord == 0 {
                own()
            } else if ord == -1 {
                images()[0].exports.get(name).copied().or_else(own)
            } else {
                match libs.get(ord as usize - 1) {
                    Some(Lib::Own(l)) => images()[*l].exports.get(name).copied(),
                    _ => api(name),
                }
            };
            let a = r
                .or_else(|| {
                    if weak {
                        Some(0)
                    } else {
                        objc::missing_class(name.strip_prefix('_').unwrap_or(name))
                    }
                })
                .or_else(|| missing_constant(name))
                .unwrap_or_else(|| stub(name));
            if replaces.is_some() {
                a
            } else {
                trace::gate(name, swapped(a))
            }
        };
        for bind in binds(&file, &i)? {
            let a = seg(bind.seg, bind.off)?;
            if bind.coalesce && find(&bind.name).is_none() {
                continue;
            }
            write_at(
                a,
                resolve(bind.ord, &bind.name, bind.weak, bind.coalesce)
                    .wrapping_add_signed(bind.add),
            );
        }
        if i.fixups.1 != 0 {
            let imp = chained_imports(&file, &i)?
                .into_iter()
                .map(|(o, n, add, w)| resolve(o, &n, w, o == -3).wrapping_add_signed(add))
                .collect::<Vec<_>>();
            let st = i.fixups.0 + file.u32_at(i.fixups.0 + 4)?;
            for s in 0..file.u32_at(st)? {
                let o = file.u32_at(st + 4 + s * 4)?;
                if o == 0 {
                    continue;
                }
                let o = st + o;
                let h = |k: usize| file.u32_at(o + k).map(|v| v & 0xffff);
                let (page, form, start, count) = (h(4)?, h(6)?, file.u64_at(o + 8)?, h(20)?);
                if form != 2 && form != 6 {
                    return Err("this kind of Mac program is not supported yet".into());
                }
                for pg in 0..count {
                    let p0 = h(22 + pg * 2)?;
                    if p0 == 0xffff {
                        continue;
                    }
                    let mut a = base + start + pg * page + p0;
                    loop {
                        let v: usize = read_at(inside(a)?);
                        let next = v >> 51 & 0xfff;
                        let to = if v >> 63 != 0 {
                            imp.get(v & 0xff_ffff)
                                .ok_or("bad import number")?
                                .wrapping_add(v >> 24 & 0xff)
                        } else {
                            (v & 0xf_ffff_ffff).wrapping_add(if form == 2 { slide } else { base })
                                | (v >> 36 & 0xff) << 56
                        };
                        write_at(a, to);
                        if next == 0 {
                            break;
                        }
                        a += next * 4;
                    }
                }
            }
        }

        let area = |range: std::ops::RangeInclusive<usize>| {
            let sections: Vec<_> = i
                .sects
                .iter()
                .filter(|s| range.contains(&s.kind) && s.size > 0)
                .collect();
            Some((
                sections.iter().map(|s| s.addr).min()?,
                sections.iter().map(|s| s.addr + s.size).max()?,
            ))
        };
        let data = i
            .sects
            .iter()
            .filter(|s| s.kind == 0x11)
            .map(|s| s.addr + s.size)
            .max();
        let tls = area(0x11..=0x12).map(|(a, e)| (a + slide, data.unwrap_or(a) - a, e - a));
        for section in i.sects.iter().filter(|s| s.kind == 0x13) {
            for a in (section.addr + slide..section.addr + slide + section.size).step_by(24) {
                write_at(a, cpu::block::variable as *const () as usize);
                write_at(a + 8, id);
            }
        }
        let mut inits = vec![];
        for section in &i.sects {
            if section.kind == 9 {
                for a in (section.addr..section.addr + section.size).step_by(8) {
                    inits.push(read_at(a + slide));
                }
            } else if section.kind == 0x16 {
                for a in (section.addr..section.addr + section.size).step_by(4) {
                    inits.push(base + read_at::<u32>(a + slide) as usize);
                }
            }
        }
        let sect = |name: &str| {
            i.sects
                .iter()
                .find(|s| s.name == name && s.size > 0)
                .map(|s| (s.addr + slide, s.size))
        };
        if let Some((a, n)) = replaces {
            read_swaps(a, n);
        }
        unwind::register(base, base + size, sect("__unwind_info"), sect("__eh_frame"));
        objc::load_image(&sect);
        for segment in &segs {
            mprotect(
                (segment.address + slide) as *mut c_void,
                sys::whole_pages(segment.memory_size),
                segment.prot & 7,
            );
            if segment.prot & PROT_EXEC != 0 {
                pages::large_for_code(segment.address + slide, segment.memory_size);
            }
        }
        let name = CString::new(path.to_string_lossy().as_bytes()).unwrap();
        IMAGES.lock().unwrap()[id] = Box::leak(Box::new(Image {
            path,
            base,
            slide,
            end: base + size,
            exports,
            libs,
            tls,
            inits,
            entry: if i.entry != 0 { base + i.entry } else { 0 },
            name,
        }));
        Ok(id)
    }
}

unsafe fn start(id: usize, seen: &mut Vec<usize>, a: &[usize; 4]) {
    if seen.contains(&id) {
        return;
    }
    seen.push(id);
    let image = images()[id];
    for lib in &image.libs {
        if let Lib::Own(l) = lib {
            start(*l, seen, a);
        }
    }
    for f in &image.inits {
        std::mem::transmute::<usize, extern "C" fn(usize, usize, usize, usize, usize)>(*f)(
            a[0], a[1], a[2], a[3], 0,
        );
    }
}

#[cfg(target_os = "linux")]
fn pread_self(a: usize, bytes: &mut [u8]) -> usize {
    use std::os::unix::fs::FileExt;
    let Ok(file) = std::fs::File::open("/proc/self/mem") else {
        return 0;
    };
    for n in [bytes.len(), bytes.len().min(4096 - a % 4096)] {
        if file.read_exact_at(&mut bytes[..n], a as u64).is_ok() {
            return n;
        }
    }
    0
}

#[cfg(target_os = "freebsd")]
fn pread_self(a: usize, bytes: &mut [u8]) -> usize {
    let edge = crate::sys::page_size() - a % crate::sys::page_size();
    [bytes.len(), bytes.len().min(edge)]
        .into_iter()
        .find(|&len| unsafe { crate::sys::read_carefully(a, len, bytes.as_mut_ptr() as usize) })
        .unwrap_or(0)
}

unsafe extern "C" fn on_signal(s: i32, info: *const u8, uc: *const u8) {
    #[cfg(target_os = "freebsd")]
    let s = sys::linux_signal(s);
    #[cfg(target_os = "freebsd")]
    let address = (*(info as *const libc::siginfo_t)).si_addr() as usize;
    #[cfg(target_os = "linux")]
    let address = read_at::<usize>(info as usize + 16);
    let context = uc as usize;
    if cpu::signals::repair(s, info as usize, context) {
        return;
    }
    let pc = crash::program_counter(context);
    let place = |pc: usize| {
        image_at(pc).map_or_else(
            || {
                let mut i = [0usize; 4];
                if ext::dladdr(pc, i.as_mut_ptr()) == 0 {
                    return format!("{pc:#x}");
                }
                format!(
                    "{} {}+{:#x} (host)",
                    astr(i[0] as *const u8),
                    astr(i[2] as *const u8),
                    pc - if i[2] != 0 { i[3] } else { i[1] }
                )
            },
            |(_, image)| {
                format!(
                    "{}+{:#x}",
                    image.path.file_name().unwrap().to_string_lossy(),
                    pc - image.base
                )
            },
        )
    };
    let at = place(pc);
    let sp = crash::stack_pointer(context);
    let registers: Vec<String> = crash::registers(context)
        .iter()
        .map(|(name, value)| format!("{name} {value:x}"))
        .collect();
    eprintln!("yx: {}", registers.join(", "));

    let sending = cpu::message::objc_msgSend as *const () as usize;
    if (sending..sending + 512).contains(&pc) {
        let (object, message) = crash::object_and_message(context);
        let mut b = [0u8; 80];
        let peek = |a: usize, b: &mut [u8]| pread_self(a, b);
        let count = peek(message, &mut b);
        let end = b[..count].iter().position(|c| *c == 0).unwrap_or(count);
        let mut w = [0u8; 40];
        let k = peek(object, &mut w);
        eprintln!(
            "yx: message {:?} to {:#x}, which holds {:x?}",
            String::from_utf8_lossy(&b[..end]),
            object,
            w[..k]
                .chunks(8)
                .map(|c| usize::from_le_bytes(c.try_into().unwrap_or_default()))
                .collect::<Vec<_>>()
        );
    }

    let called = |a: &usize| {
        image_at(*a - crash::LONGEST_CALL).is_some()
            && image_at(*a).is_some()
            && crash::follows_a_call(*a)
    };
    let mut stack = vec![0u8; 16384];
    let count = pread_self(sp, &mut stack);
    let trail: Vec<_> = stack[..count]
        .chunks_exact(8)
        .map(|c| usize::from_le_bytes(c.try_into().unwrap()))
        .filter(|a| *a > crash::LONGEST_CALL && called(a))
        .take(12)
        .map(place)
        .collect();
    eprintln!("yx: possibly called from {}", trail.join(", "));
    eprintln!(
        "yx: the program crashed: {} at {at}, address {:#x}",
        match s {
            11 | 7 => "bad memory access",
            8 => "bad calculation",
            4 => "illegal instruction",
            _ => "stopped itself",
        },
        address
    );
    _exit(128 + s)
}

pub fn run(args: &[String]) -> ! {
    cxx::except::bottom(|| run_here(args))
}

fn run_here(args: &[String]) -> ! {
    let fail = |e: String| -> ! {
        eprintln!("yx: {e}");
        std::process::exit(1)
    };
    const LARGEST_PAGE: usize = 1 << 14;
    if sys::page_size() > LARGEST_PAGE {
        fail(format!(
            "this Linux kernel uses memory pages of {} KB, Mac programs need 16 KB or less",
            sys::page_size() / 1024
        ));
    }
    if let Some(missing) = cpu::facts::missing(posix::info::cpu()) {
        fail(format!(
            "this processor is too old for Roblox's ARM app, it lacks {missing}: \
             a Cortex-A55, Cortex-A76, Neoverse N1, Apple M1 or newer is needed"
        ));
    }
    let path = program(Path::new(&args[0])).unwrap_or_else(|e| fail(e));
    crate::files::use_own_temporary();
    unsafe {
        appkit::door::prepare();
        metal::drivers::only_for_these_cards();
        boost::start();
        system::thread_start();
        boot();
        posix::write_whole_lines();
        let action = SigAction {
            handler: on_signal as *const () as usize,
            mask: [0; 16],
            flags: 0x0800_0004,
            restorer: 0,
        };
        for s in [4, 5, 7, 8, 11] {
            sigaction(s, &action, std::ptr::null_mut());
        }
        let id = load(&path).unwrap_or_else(|e| fail(e));
        let image = images()[id];
        let own = |s: String| CString::new(s).unwrap().into_raw() as usize;
        let mut list: Vec<usize> = [image.path.to_string_lossy().into_owned()]
            .into_iter()
            .chain(args[1..].iter().cloned())
            .map(own)
            .collect();
        let count = list.len();
        list.push(0);
        let mut vars: Vec<usize> = std::env::vars()
            .map(|(k, v)| own(format!("{k}={v}")))
            .collect();
        vars.push(0);
        let ap = Box::leak(Box::new([
            own(format!("executable_path={}", image.path.display())),
            0,
        ]));
        let a = [
            count,
            list.leak().as_ptr() as usize,
            vars.leak().as_ptr() as usize,
            ap.as_ptr() as usize,
        ];
        system::ARGS.set(a).ok();
        objc::run_loads();
        start(id, &mut vec![], &a);
        if image.entry == 0 {
            fail("this is a library, not a program".into());
        }
        let result = std::mem::transmute::<usize, extern "C" fn(usize, usize, usize, usize) -> i32>(
            image.entry,
        )(a[0], a[1], a[2], a[3]);
        system::quit(result)
    }
}

pub fn check(path: &Path) -> Fallible<Vec<(String, String, bool)>> {
    boot();
    let p = program(path)?;
    let (file, i) = parse(&p)?;
    let mut list: Vec<(isize, String, bool)> = binds(&file, &i)?
        .into_iter()
        .map(|b| (b.ord, b.name, b.coalesce))
        .collect();
    if i.fixups.1 != 0 {
        list.extend(
            chained_imports(&file, &i)?
                .into_iter()
                .map(|x| (x.0, x.1, x.0 == -3)),
        );
    }
    let lib = |o: isize| {
        if o <= 0 {
            "macOS".into()
        } else {
            i.libs
                .get(o as usize - 1)
                .map_or("?".into(), |n| n.0.rsplit('/').next().unwrap().to_string())
        }
    };
    let mut own = std::collections::HashSet::new();
    for (name, _) in &i.libs {
        if let (false, Some(q)) = (is_system(name), locate(name, &p, &i.rpaths)) {
            let (f, i) = parse(&q)?;
            for k in 0..i.syms[1] {
                own.insert(f.text(i.syms[2] + f.u32_at(i.syms[0] + k * 16)?)?);
            }
        }
    }
    let mut o: Vec<_> = list
        .into_iter()
        .filter(|x| !x.2 && x.0 != 0)
        .map(|(o, n, _)| {
            let ok = api(&n).is_some() || own.contains(&n);
            (lib(o), missing_report(&n), ok)
        })
        .collect();
    o.sort();
    o.dedup();
    Ok(o)
}

pub fn native(name: &str) -> usize {
    #[cfg(target_os = "linux")]
    const LIBRARIES: [&str; 3] = ["libc.so.6", "libm.so.6", "libgcc_s.so.1"];
    #[cfg(target_os = "freebsd")]
    const LIBRARIES: [&str; 3] = ["libc.so.7", "libm.so.5", "libgcc_s.so.1"];

    static L: OnceLock<[usize; 3]> = OnceLock::new();
    L.get_or_init(|| LIBRARIES.map(library))
        .iter()
        .map(|l| symbol(*l, name))
        .find(|a| *a != 0)
        .unwrap_or(0)
}
