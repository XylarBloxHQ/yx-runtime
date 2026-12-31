use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::Ordering::*;
use std::sync::atomic::{AtomicI32, AtomicU64, AtomicUsize};
use std::sync::{Mutex, OnceLock};

use super::{gui, wgl};
use crate::apis;
use crate::util::*;
use crate::windows::dxbc::{self, Slot};
use crate::windows::wgl::fns::*;
include!("d3d_list.rs");
type HResult = i32;

const FAIL: HResult = 0x8000_4005u32 as i32;
const BADARG: HResult = 0x8007_0057u32 as i32;
const NOIFACE: HResult = 0x8000_4002u32 as i32;
const NOTFOUND: HResult = 0x887A_0002u32 as i32;

#[repr(C)]
struct Obj {
    vtable: usize,
    refs: AtomicI32,
    desc: Vec<u8>,
    gl: u32,
    uid: u64,
    data: Data,
}

enum Data {
    None,
    Buffer(Buf),
    Tex(Tex),
    View(View),
    Shader(Box<Shader>),
    Layout(Vec<Attr>),
    Query { kind: u32 },
    Swap(Box<Swap>),
    Fence(usize),
}

struct Buf {
    size: usize,
    stride: u32,
    shadow: Vec<u8>,
}

struct Tex {
    target: u32,
    w: i32,
    h: i32,
    depth: i32,
    mips: u32,
    layers: u32,
    format: Fmt,
    staging: bool,
    shadow: Vec<u8>,
}

struct View {
    res: Ref,
    target: u32,
    first: i32,
    whole: bool,
    off: usize,
    size: usize,
    counter: u32,
    is_depth: bool,
    format: Fmt,
}

struct Shader {
    code: dxbc::Shader,
}

struct Attr {
    loc: u32,
    slot: u32,
    off: u32,
    format: Fmt,
    rate: u32,
}

struct Swap {
    win: Handle,
    back: Ref,
    w: u32,
    h: u32,
    framebuffer: u32,
    count: u32,
}

struct Ref(usize);

impl Clone for Ref {
    fn clone(&self) -> Ref {
        if self.0 != 0 {
            unsafe { &*(self.0 as *const Obj) }
                .refs
                .fetch_add(1, SeqCst);
        }
        Ref(self.0)
    }
}

impl Drop for Ref {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                release(self.0);
            }
        }
    }
}

impl Default for Ref {
    fn default() -> Ref {
        Ref(0)
    }
}

impl Ref {
    fn from(p: usize) -> Ref {
        let r = std::mem::ManuallyDrop::new(Ref(p));
        (*r).clone()
    }

    fn get(&self) -> Option<&'static mut Obj> {
        if self.0 == 0 {
            None
        } else {
            Some(unsafe { obj(self.0) })
        }
    }
}

unsafe fn obj(p: usize) -> &'static mut Obj {
    &mut *(p as *mut Obj)
}

static UID: AtomicU64 = AtomicU64::new(1);

macro_rules! stages {
    ($t:expr, $($i:literal $p:literal)*) => {
        $(
            for (n, f) in [
                ("SetConstantBuffers", set_cb::<$i> as *const () as usize),
                ("SetConstantBuffers1", set_cb1::<$i> as *const () as usize),
                ("SetShaderResources", set_srv::<$i> as *const () as usize),
                ("SetSamplers", set_samp::<$i> as *const () as usize),
                ("SetShader", set_shader::<$i> as *const () as usize),
                ("GetConstantBuffers", get_cb::<$i> as *const () as usize),
                ("GetShaderResources", get_srv::<$i> as *const () as usize),
                ("GetSamplers", get_samp::<$i> as *const () as usize),
                ("GetShader", get_shader::<$i> as *const () as usize)
            ] {
                $t.insert(Box::leak(format!("{}{n}", $p).into_boxed_str()), f);
            }
        )*
    };
}

fn vtable(name: &str) -> usize {
    static V: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    V.get_or_init(|| {
        let mut parts: HashMap<&str, HashMap<&'static str, usize>> = HashMap::new();
        let mut all = HashMap::new();
        common::table(&mut all);
        for (key, f) in [
            ("ID3D11Device1", device::table as fn(&mut HashMap<_, _>)),
            ("ID3D11DeviceContext1", context::table),
            ("IDXGIFactory2", factory::table),
            ("IDXGISwapChain1", swap::table),
            ("IDXGIAdapter1", adapter::table),
            ("IDXGIOutput", output::table),
            ("IDXGIDevice1", dxgidev::table),
        ] {
            let mut t = HashMap::new();
            f(&mut t);
            parts.insert(key, t);
        }

        let context = parts.get_mut("ID3D11DeviceContext1").unwrap();
        stages!(context, 0 "VS" 1 "PS" 2 "GS" 3 "HS" 4 "DS" 5 "CS");

        let address = |i: &str, message: &str| {
            parts
                .get(i)
                .and_then(|p| p.get(message))
                .or_else(|| all.get(message))
                .copied()
                .unwrap_or_else(|| crate::windows::pe::stub(format!("{i}::{message}")))
        };
        LISTS
            .iter()
            .map(|(i, l)| {
                let v: Vec<usize> = l.split(' ').map(|m| address(i, m)).collect();
                (*i, v.leak().as_ptr() as usize)
            })
            .collect()
    })[name]
}

fn make(vt: &str, desc: Vec<u8>, gl: u32, data: Data) -> usize {
    Box::into_raw(Box::new(Obj {
        vtable: vtable(vt),
        refs: AtomicI32::new(1),
        desc,
        gl,
        uid: UID.fetch_add(1, Relaxed),
        data,
    })) as usize
}

unsafe fn release(pointer: usize) -> u32 {
    let number = obj(pointer).refs.fetch_sub(1, SeqCst) - 1;
    if number > 0 {
        return number as u32;
    }
    if pointer == DEVICE.load(SeqCst)
        || pointer == CONTEXT.load(SeqCst)
        || SINGLES.get().is_some_and(|s| s.contains(&pointer))
    {
        obj(pointer).refs.store(0, SeqCst);
        return 0;
    }
    let object = Box::from_raw(pointer as *mut Obj);
    here();
    let id = &object.gl as *const u32 as usize;
    match &object.data {
        Data::Buffer(_) => glDeleteBuffers(1, id),
        Data::Tex(texture) => {
            if texture.staging {
                glDeleteBuffers(1, id)
            } else {
                glDeleteTextures(1, id)
            }
        }
        Data::View(view) => {
            DEAD.lock().unwrap().push(object.uid);
            if object.gl != 0 {
                glDeleteTextures(1, id);
            }
            if view.counter != 0 {
                glDeleteBuffers(1, &view.counter as *const u32 as usize);
            }
        }
        Data::Query { .. } => {
            if object.gl != 0 {
                glDeleteQueries(1, id)
            }
        }
        Data::Fence(f) => {
            if *f != 0 {
                glDeleteSync(*f)
            }
        }
        Data::None if object.vtable == vtable("ID3D11SamplerState") => glDeleteSamplers(1, id),
        _ => {}
    }
    drop(object);
    0
}

static DEVICE: AtomicUsize = AtomicUsize::new(0);
static CONTEXT: AtomicUsize = AtomicUsize::new(0);
static SHARE: Mutex<usize> = Mutex::new(0);
static DEAD: Mutex<Vec<u64>> = Mutex::new(Vec::new());

static SINGLES: OnceLock<[usize; 4]> = OnceLock::new();

fn single(i: usize) -> usize {
    let p = SINGLES.get_or_init(|| {
        [
            "IDXGIFactory2",
            "IDXGIAdapter1",
            "IDXGIOutput",
            "IDXGIDevice1",
        ]
        .map(|n| make(n, vec![], 0, Data::None))
    })[i];
    std::mem::forget(Ref::from(p));
    p
}

#[derive(Default)]
struct Local {
    fbos: HashMap<Vec<u64>, (u32, Vec<u64>)>,
    vao: u32,
    dead: usize,
}

thread_local! {
    static HERE: Cell<usize> = const { Cell::new(0) };
    static LOCAL: RefCell<Local> = RefCell::new(Local::default());
}

unsafe fn here() -> bool {
    if HERE.get() != 0 {
        return true;
    }
    let mut s = SHARE.lock().unwrap();
    let hidden = wgl::hidden(*s);
    if hidden == 0 {
        return false;
    }
    if *s == 0 {
        *s = hidden;
    }
    HERE.set(hidden);
    glClipControl(0x8CA2, 0x935F);
    for e in [0x8DB9, 0x884F, 0x8D69] {
        glEnable(e);
    }
    let mut pointer = 0u32;
    glCreateVertexArrays(1, &mut pointer as *mut u32 as usize);
    glBindVertexArray(pointer);
    LOCAL.with(|l| l.borrow_mut().vao = pointer);
    for (p, n) in [(0x0CF5, 1), (0x0D05, 1)] {
        glPixelStorei(p, n);
    }
    if std::env::var_os("YX_GLDEBUG").is_some() {
        glEnable(0x92E0);
        glEnable(0x8242);

        extern "C" fn say(_: u32, ty: u32, _: u32, sev: u32, _: i32, m: *const u8, _: usize) {
            if ty == 0x824C || sev == 0x9146 {
                eprintln!("yx: graphics driver: {}", unsafe { astr(m) });
            }
        }
        let f = wgl::driver("glDebugMessageCallback");
        if f != 0 {
            std::mem::transmute::<usize, extern "C" fn(usize, usize)>(f)(
                say as *const () as usize,
                0,
            );
        }
    }
    true
}

unsafe fn made() {
    if OWNER.load(Relaxed) != crate::sys::gettid() as usize {
        glFlush();
    }
}

static OWNER: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Fmt {
    int: u32,
    fmt: u32,
    ty: u32,
    bytes: u32,
    block: bool,
    swz: u8,
}

fn fmt(f: u32) -> Option<Fmt> {
    let (int, fmt, ty, bytes, swz) = match f {
        1 | 2 => (0x8814, 0x1908, 0x1406, 16, 0),
        3 => (0x8D70, 0x8D99, 0x1405, 16, 0),
        4 => (0x8D82, 0x8D99, 0x1404, 16, 0),
        5 | 6 => (0x8815, 0x1907, 0x1406, 12, 0),
        7 => (0x8D71, 0x8D98, 0x1405, 12, 0),
        8 => (0x8D83, 0x8D98, 0x1404, 12, 0),
        9 | 10 => (0x881A, 0x1908, 0x140B, 8, 0),
        11 => (0x805B, 0x1908, 0x1403, 8, 0),
        12 => (0x8D76, 0x8D99, 0x1403, 8, 0),
        13 => (0x8F9B, 0x1908, 0x1402, 8, 0),
        14 => (0x8D88, 0x8D99, 0x1402, 8, 0),
        15 | 16 => (0x8230, 0x8227, 0x1406, 8, 0),
        17 => (0x823C, 0x8228, 0x1405, 8, 0),
        18 => (0x823B, 0x8228, 0x1404, 8, 0),
        19..=21 => (0x8CAD, 0x84F9, 0x8DAD, 8, 0),
        22 => (0x8CAD, 0x84F9, 0x8DAD, 8, 2),
        23 | 24 => (0x8059, 0x1908, 0x8368, 4, 0),
        25 => (0x906F, 0x8D99, 0x8368, 4, 0),
        26 => (0x8C3A, 0x1907, 0x8C3B, 4, 0),
        27 | 28 => (0x8058, 0x1908, 0x1401, 4, 0),
        29 => (0x8C43, 0x1908, 0x1401, 4, 0),
        30 => (0x8D7C, 0x8D99, 0x1401, 4, 0),
        31 => (0x8F97, 0x1908, 0x1400, 4, 0),
        32 => (0x8D8E, 0x8D99, 0x1400, 4, 0),
        33 | 34 => (0x822F, 0x8227, 0x140B, 4, 0),
        35 => (0x822C, 0x8227, 0x1403, 4, 0),
        36 => (0x823A, 0x8228, 0x1403, 4, 0),
        37 => (0x8F99, 0x8227, 0x1402, 4, 0),
        38 => (0x8239, 0x8228, 0x1402, 4, 0),
        39 | 41 => (0x822E, 0x1903, 0x1406, 4, 0),
        40 => (0x8CAC, 0x1902, 0x1406, 4, 0),
        42 => (0x8236, 0x8D94, 0x1405, 4, 0),
        43 => (0x8235, 0x8D94, 0x1404, 4, 0),
        44..=46 => (0x88F0, 0x84F9, 0x84FA, 4, 0),
        47 => (0x88F0, 0x84F9, 0x84FA, 4, 2),
        48 | 49 => (0x822B, 0x8227, 0x1401, 2, 0),
        50 => (0x8238, 0x8228, 0x1401, 2, 0),
        51 => (0x8F95, 0x8227, 0x1400, 2, 0),
        52 => (0x8237, 0x8228, 0x1400, 2, 0),
        54 => (0x822D, 0x1903, 0x140B, 2, 0),
        55 => (0x81A5, 0x1902, 0x1403, 2, 0),
        53 | 56 => (0x822A, 0x1903, 0x1403, 2, 0),
        57 => (0x8234, 0x8D94, 0x1403, 2, 0),
        58 => (0x8F98, 0x1903, 0x1402, 2, 0),
        59 => (0x8233, 0x8D94, 0x1402, 2, 0),
        60 | 61 => (0x8229, 0x1903, 0x1401, 1, 0),
        62 => (0x8232, 0x8D94, 0x1401, 1, 0),
        63 => (0x8F94, 0x1903, 0x1400, 1, 0),
        64 => (0x8231, 0x8D94, 0x1400, 1, 0),
        65 => (0x8229, 0x1903, 0x1401, 1, 3),
        67 => (0x8C3D, 0x1907, 0x8C3E, 4, 0),
        85 => (0x8D62, 0x1907, 0x8363, 2, 0),
        86 => (0x8057, 0x80E1, 0x8366, 2, 0),
        115 => (0x8056, 0x80E1, 0x8365, 2, 0),
        87 | 90 => (0x8058, 0x80E1, 0x1401, 4, 0),
        91 => (0x8C43, 0x80E1, 0x1401, 4, 0),
        88 | 92 => (0x8058, 0x80E1, 0x1401, 4, 1),
        93 => (0x8C43, 0x80E1, 0x1401, 4, 1),
        _ => {
            let (i, number) = match f {
                70 | 71 => (0x83F1, 8),
                72 => (0x8C4D, 8),
                73 | 74 => (0x83F2, 16),
                75 => (0x8C4E, 16),
                76 | 77 => (0x83F3, 16),
                78 => (0x8C4F, 16),
                79 | 80 => (0x8DBB, 8),
                81 => (0x8DBC, 8),
                82 | 83 => (0x8DBD, 16),
                84 => (0x8DBE, 16),
                94 | 95 => (0x8E8F, 16),
                96 => (0x8E8E, 16),
                97 | 98 => (0x8E8C, 16),
                99 => (0x8E8D, 16),
                _ => return None,
            };
            return Some(Fmt {
                int: i,
                fmt: i,
                ty: 0,
                bytes: number,
                block: true,
                swz: 0,
            });
        }
    };
    Some(Fmt {
        int,
        fmt,
        ty,
        bytes,
        block: false,
        swz,
    })
}

fn depth_fmt(f: u32) -> u32 {
    match f {
        39 => 40,
        53 => 55,
        44 => 45,
        19 => 20,
        f => f,
    }
}

impl Fmt {
    fn is_depth(&self) -> bool {
        matches!(self.int, 0x8CAC | 0x81A5 | 0x88F0 | 0x8CAD)
    }

    fn row(&self, w: i32) -> usize {
        (if self.block { (w + 3) / 4 } else { w }) as usize * self.bytes as usize
    }

    fn rows(&self, h: i32) -> usize {
        (if self.block { (h + 3) / 4 } else { h }) as usize
    }
}

impl Tex {
    fn size(&self, m: u32) -> (i32, i32, i32) {
        (
            (self.w >> m).max(1),
            (self.h >> m).max(1),
            (self.depth >> m).max(1),
        )
    }

    fn bytes(&self, m: u32) -> usize {
        let (w, h, d) = self.size(m);
        self.format.row(w) * self.format.rows(h) * d as usize
    }

    fn offset(&self, sub: u32) -> usize {
        let all: usize = (0..self.mips).map(|m| self.bytes(m)).sum();
        all * (sub / self.mips) as usize
            + (0..sub % self.mips).map(|m| self.bytes(m)).sum::<usize>()
    }
}

fn split(t: &Tex, sub: u32) -> (u32, i32) {
    (sub % t.mips, (sub / t.mips) as i32)
}

unsafe fn tight(format: Fmt, b: [i32; 3], p: usize, row: usize, slice: usize) -> Vec<u8> {
    let (r, count) = (format.row(b[0]), format.rows(b[1]));
    let mut bytes = Vec::with_capacity(r * count * b[2] as usize);
    for z in 0..b[2] as usize {
        for y in 0..count {
            bytes.extend_from_slice(std::slice::from_raw_parts(
                (p + z * slice + y * row) as *const u8,
                r,
            ));
        }
    }
    bytes
}

unsafe fn upload(id: u32, texture: &Tex, sub: u32, at: [i32; 3], b: [i32; 3], data: usize) {
    let (m, l) = split(texture, sub);
    let m = m as i32;
    let z = if texture.target == 0x806F { at[2] } else { l };
    let number = (texture.format.row(b[0]) * texture.format.rows(b[1]) * b[2] as usize) as i32;
    match texture.target {
        0x0DE0 => glTextureSubImage1D(
            id,
            m,
            at[0],
            b[0],
            texture.format.fmt,
            texture.format.ty,
            data,
        ),
        0x8C18 => glTextureSubImage2D(
            id,
            m,
            at[0],
            l,
            b[0],
            1,
            texture.format.fmt,
            texture.format.ty,
            data,
        ),
        0x0DE1 => {
            if texture.format.block {
                glCompressedTextureSubImage2D(
                    id,
                    m,
                    at[0],
                    at[1],
                    b[0],
                    b[1],
                    texture.format.fmt,
                    number,
                    data,
                )
            } else {
                glTextureSubImage2D(
                    id,
                    m,
                    at[0],
                    at[1],
                    b[0],
                    b[1],
                    texture.format.fmt,
                    texture.format.ty,
                    data,
                )
            }
        }
        _ => {
            if texture.format.block {
                glCompressedTextureSubImage3D(
                    id,
                    m,
                    at[0],
                    at[1],
                    z,
                    b[0],
                    b[1],
                    b[2],
                    texture.format.fmt,
                    number,
                    data,
                )
            } else {
                glTextureSubImage3D(
                    id,
                    m,
                    at[0],
                    at[1],
                    z,
                    b[0],
                    b[1],
                    b[2],
                    texture.format.fmt,
                    texture.format.ty,
                    data,
                )
            }
        }
    }
}

#[derive(Default, Clone)]
struct ConstBuffer {
    buffer: Ref,
    off: isize,
    size: isize,
}

struct Ctx {
    shaders: [Ref; 6],
    const_buffers: [[ConstBuffer; 14]; 6],
    srv: Vec<Vec<Ref>>,
    samp: Vec<Vec<Ref>>,
    cuav: Vec<Ref>,
    ouav: Vec<Ref>,
    rtv: [Ref; 8],
    dsv: Ref,
    blend: Ref,
    factor: [f32; 4],
    mask: u32,
    depth_state: Ref,
    sref: i32,
    raster_state: Ref,
    viewports: Vec<[f32; 6]>,
    scissors: Vec<[i32; 4]>,
    layout: Ref,
    vertex_buffers: Vec<(Ref, u32, u32)>,
    index_buffer: (Ref, u32, u32),
    topo: u32,
    dirty: u32,
    prog: u32,
    progs: HashMap<[u64; 3], (u32, Vec<(usize, Vec<Slot>)>)>,
    key: [u64; 3],
    attrs: u32,
    clears: u32,
}

const FB: u32 = 1;
const BLEND: u32 = 2;
const DEPTH: u32 = 4;
const RASTER: u32 = 8;
const VIEWS: u32 = 16;
const INPUT: u32 = 32;
const PROG: u32 = 64;
const CBS: u32 = 128;
const TEX: u32 = 256;
const ALL: u32 = !0;

fn refs(n: usize) -> Vec<Ref> {
    (0..n).map(|_| Ref(0)).collect()
}

fn fresh() -> Ctx {
    Ctx {
        shaders: Default::default(),
        const_buffers: Default::default(),
        srv: (0..6).map(|_| refs(128)).collect(),
        samp: (0..6).map(|_| refs(16)).collect(),
        cuav: refs(8),
        ouav: refs(8),
        rtv: Default::default(),
        dsv: Ref(0),
        blend: Ref(0),
        factor: [1.0; 4],
        mask: !0,
        depth_state: Ref(0),
        sref: 0,
        raster_state: Ref(0),
        viewports: vec![],
        scissors: vec![],
        layout: Ref(0),
        vertex_buffers: (0..32).map(|_| (Ref(0), 0, 0)).collect(),
        index_buffer: (Ref(0), 0, 0),
        topo: 0,
        dirty: ALL,
        prog: 0,
        progs: HashMap::new(),
        key: [0; 3],
        attrs: 0,
        clears: 0,
    }
}

struct Slotted(std::cell::UnsafeCell<Option<Ctx>>);

unsafe impl Sync for Slotted {}

static CTX: Slotted = Slotted(std::cell::UnsafeCell::new(None));

unsafe fn context() -> &'static mut Ctx {
    let context = (*CTX.0.get()).get_or_insert_with(fresh);
    here();
    let me = crate::sys::gettid() as usize;
    if OWNER.load(Relaxed) != me {
        OWNER.store(me, Relaxed);
        context.dirty = ALL;
        context.prog = 0;
        context.attrs = !0;
        for i in 0..16 {
            glDisableVertexAttribArray(i);
        }
        context.attrs = 0;
    }
    context
}

unsafe fn take(p: *const usize, count: usize, i: usize) -> Ref {
    let _ = count;
    if p.is_null() {
        Ref(0)
    } else {
        Ref::from(*p.add(i))
    }
}

unsafe fn give(o: *mut usize, link: &Ref) {
    if !o.is_null() {
        *o = std::mem::ManuallyDrop::new(link.clone()).0;
    }
}

type ComPointer = *const usize;

unsafe extern "win64" fn set_cb<const S: usize>(
    _t: usize,
    s: u32,
    count: u32,
    pointer: ComPointer,
) {
    let c = context();
    for i in 0..count as usize {
        if let Some(x) = c.const_buffers[S].get_mut(s as usize + i) {
            *x = ConstBuffer {
                buffer: take(pointer, 0, i),
                off: 0,
                size: 0,
            };
        }
    }
    c.dirty |= CBS;
}

unsafe extern "win64" fn set_cb1<const S: usize>(
    _t: usize,
    s: u32,
    count: u32,
    pointer: ComPointer,
    f: *const u32,
    k: *const u32,
) {
    let c = context();
    for i in 0..count as usize {
        if let Some(x) = c.const_buffers[S].get_mut(s as usize + i) {
            *x = ConstBuffer {
                buffer: take(pointer, 0, i),
                off: if f.is_null() {
                    0
                } else {
                    *f.add(i) as isize * 16
                },
                size: if k.is_null() {
                    0
                } else {
                    *k.add(i) as isize * 16
                },
            };
        }
    }
    c.dirty |= CBS;
}

unsafe extern "win64" fn set_srv<const S: usize>(
    _t: usize,
    s: u32,
    count: u32,
    pointer: ComPointer,
) {
    let c = context();
    for i in 0..count as usize {
        if let Some(x) = c.srv[S].get_mut(s as usize + i) {
            *x = take(pointer, 0, i);
        }
    }
    c.dirty |= TEX;
}

unsafe extern "win64" fn set_samp<const S: usize>(
    _t: usize,
    s: u32,
    count: u32,
    pointer: ComPointer,
) {
    let c = context();
    for i in 0..count as usize {
        if let Some(x) = c.samp[S].get_mut(s as usize + i) {
            *x = take(pointer, 0, i);
        }
    }
    c.dirty |= TEX;
}

unsafe extern "win64" fn set_shader<const S: usize>(_t: usize, sh: usize, _l: ComPointer, _n: u32) {
    let c = context();
    if c.shaders[S].0 != sh {
        c.shaders[S] = Ref::from(sh);
        c.dirty |= PROG;
    }
}

unsafe extern "win64" fn get_cb<const S: usize>(_t: usize, s: u32, count: u32, o: *mut usize) {
    let c = context();
    for i in 0..count as usize {
        give(o.add(i), &c.const_buffers[S][s as usize + i].buffer);
    }
}

unsafe extern "win64" fn get_srv<const S: usize>(_t: usize, s: u32, count: u32, o: *mut usize) {
    let c = context();
    for i in 0..count as usize {
        give(o.add(i), &c.srv[S][s as usize + i]);
    }
}

unsafe extern "win64" fn get_samp<const S: usize>(_t: usize, s: u32, count: u32, o: *mut usize) {
    let c = context();
    for i in 0..count as usize {
        give(o.add(i), &c.samp[S][s as usize + i]);
    }
}

unsafe extern "win64" fn get_shader<const S: usize>(
    _t: usize,
    o: *mut usize,
    _i: usize,
    count: *mut u32,
) {
    give(o, &context().shaders[S]);
    if !count.is_null() {
        *count = 0;
    }
}

unsafe fn fbo(links: &[Ref], link: &Ref) -> u32 {
    let mut key: Vec<u64> = links.iter().map(|r| r.get().map_or(0, |o| o.uid)).collect();
    while key.last() == Some(&0) {
        key.pop();
    }
    key.push(!0);
    key.push(link.get().map_or(0, |o| o.uid));
    LOCAL.with(|local| {
        let mut l = local.borrow_mut();
        {
            let dead = DEAD.lock().unwrap();
            if l.dead < dead.len() {
                let new = &dead[l.dead..];
                l.fbos.retain(|k, f| {
                    let gone = k.iter().any(|u| new.contains(u));
                    if gone {
                        glDeleteFramebuffers(1, &f.0 as *const u32 as usize);
                    }
                    !gone
                });
                l.dead = dead.len();
            }
        }
        if let Some(f) = l.fbos.get(&key) {
            return f.0;
        }
        let mut f = 0u32;
        glCreateFramebuffers(1, &mut f as *mut u32 as usize);
        let mut bufs = [0u32; 8];
        let put = |at: u32, object: &Obj| {
            if let Data::View(view) = &object.data {
                if view.target == 0x806F && !view.whole {
                    glNamedFramebufferTextureLayer(f, at, object.gl, 0, view.first)
                } else {
                    glNamedFramebufferTexture(f, at, object.gl, 0)
                }
            }
        };
        for (i, r) in links.iter().enumerate() {
            if let Some(o) = r.get() {
                put(0x8CE0 + i as u32, o);
                bufs[i] = 0x8CE0 + i as u32;
            }
        }
        if let Some(object) = link.get() {
            put(
                if matches!(&object.data, Data::View(v) if v.is_depth) {
                    0x821A
                } else {
                    0x8D00
                },
                object,
            );
        }
        glNamedFramebufferDrawBuffers(f, 8, bufs.as_ptr() as usize);
        let s = glCheckNamedFramebufferStatus(f, 0x8D40);
        if s != 0x8CD5 {
            eprintln!("yx: DirectX render target is not usable ({s:#x})");
        }
        l.fbos.insert(key, (f, vec![]));
        f
    })
}

fn field<T: Copy>(b: &[u8], o: usize) -> T {
    unsafe { read_at(b.as_ptr() as usize + o) }
}

fn func(f: u32) -> u32 {
    0x0200 + f.clamp(1, 8) - 1
}

unsafe fn onoff(e: u32, on: bool) {
    if on {
        glEnable(e)
    } else {
        glDisable(e)
    }
}

unsafe fn compile(src: &str, kind: u32) -> Result<u32, String> {
    let s = glCreateShader(kind);
    let p = [src.as_ptr() as usize];
    let n = [src.len() as i32];
    glShaderSource(s, 1, p.as_ptr() as usize, n.as_ptr() as usize);
    glCompileShader(s);
    let mut ok = 0i32;
    glGetShaderiv(s, 0x8B81, &mut ok as *mut i32 as usize);
    if ok == 0 {
        let mut b = [0u8; 2048];
        glGetShaderInfoLog(s, 2048, 0, b.as_mut_ptr() as usize);
        return Err(astr(b.as_ptr()));
    }
    Ok(s)
}

fn dump() -> bool {
    static D: OnceLock<bool> = OnceLock::new();
    *D.get_or_init(|| std::env::var_os("YX_SHADERS").is_some())
}

unsafe fn program(links: &[&Ref]) -> (u32, Vec<(usize, Vec<Slot>)>) {
    let p = glCreateProgram();
    let mut slots = vec![];
    let mut before: Vec<u32> = vec![];
    let mut made = vec![];
    for link in links {
        let Some(Obj {
            data: Data::Shader(shader),
            ..
        }) = link.get()
        else {
            continue;
        };
        let s = &shader.code;
        let mut src = String::from(
            "#version 460\n#extension GL_ARB_shader_viewport_layer_array : enable\n#extension \
             GL_EXT_shader_image_load_formatted : enable\n",
        );
        for o in &before {
            src += &format!("#define OUT{o}\n");
        }
        src += &s.glsl;
        before = s
            .outputs
            .iter()
            .filter(|o| o.reg < 64 && !matches!(o.system_value, 1 | 2 | 4 | 5))
            .map(|o| o.reg)
            .collect();
        before.dedup();
        if dump() {
            eprintln!("==== shader stage {}\n{src}", s.stage);
        }
        match compile(&src, [0x8B31, 0x8B30, 0x8DD9, 0, 0, 0x91B9][s.stage]) {
            Ok(x) => {
                glAttachShader(p, x);
                made.push(x);
            }
            Err(error) => {
                eprintln!("yx: a translated shader was refused: {}", error.trim());
                return (0, vec![]);
            }
        }
        slots.push((s.stage, s.slots.clone()));
    }
    glLinkProgram(p);
    let mut ok = 0i32;
    glGetProgramiv(p, 0x8B82, &mut ok as *mut i32 as usize);
    for x in made {
        glDeleteShader(x);
    }
    if ok == 0 {
        let mut b = [0u8; 2048];
        glGetProgramInfoLog(p, 2048, 0, b.as_mut_ptr() as usize);
        eprintln!(
            "yx: shaders do not fit together: {}",
            astr(b.as_ptr()).trim()
        );
        return (0, vec![]);
    }
    (p, slots)
}

unsafe fn bind_slots(context: &Ctx, slots: &[(usize, Vec<Slot>)]) {
    for (st, list) in slots {
        for slot in list {
            match slot {
                Slot::Texture { t, s, unit } => {
                    glBindTextureUnit(
                        *unit,
                        context.srv[*st][*t as usize].get().map_or(0, |o| o.gl),
                    );
                    glBindSampler(
                        *unit,
                        match s {
                            Some(s) => context.samp[*st][*s as usize]
                                .get()
                                .map_or_else(|| default_sampler(false), |o| o.gl),
                            None => default_sampler(true),
                        },
                    );
                }
                Slot::BufferRead { t, at } => storage(*at, &context.srv[*st][*t as usize]),
                Slot::BufferWrite { u, at } => storage(*at, uav(context, *st, *u)),
                Slot::Counter { u, at } => glBindBufferBase(
                    0x90D2,
                    *at,
                    uav(context, *st, *u).get().map_or(0, |object| {
                        if let Data::View(v) = &object.data {
                            v.counter
                        } else {
                            0
                        }
                    }),
                ),
                Slot::Image { u, at } => {
                    if let Some(Obj {
                        gl,
                        data: Data::View(view),
                        ..
                    }) = uav(context, *st, *u).get()
                    {
                        glBindImageTexture(
                            *at,
                            *gl,
                            0,
                            view.whole as u8,
                            view.first,
                            0x88BA,
                            view.format.int,
                        );
                    }
                }
            }
        }
    }
}

fn uav(context: &Ctx, st: usize, u: u32) -> &Ref {
    if st == 5 {
        &context.cuav[u as usize & 7]
    } else {
        &context.ouav[u as usize & 7]
    }
}

unsafe fn storage(at: u32, link: &Ref) {
    if let Some(Obj {
        data: Data::View(view),
        ..
    }) = link.get()
    {
        let Some(res) = view.res.get() else { return };
        if view.size == 0 {
            glBindBufferBase(0x90D2, at, res.gl)
        } else {
            glBindBufferRange(0x90D2, at, res.gl, view.off as isize, view.size as isize)
        }
    } else {
        glBindBufferBase(0x90D2, at, 0)
    }
}

unsafe fn default_sampler(nearest: bool) -> u32 {
    static S: OnceLock<[u32; 2]> = OnceLock::new();
    S.get_or_init(|| {
        let mut s = [0u32; 2];
        glCreateSamplers(2, s.as_mut_ptr() as usize);
        for w in [0x2802, 0x2803, 0x8072] {
            glSamplerParameteri(s[0], w, 0x812F);
        }
        glSamplerParameteri(s[1], 0x2801, 0x2700);
        glSamplerParameteri(s[1], 0x2800, 0x2600);
        s
    })[nearest as usize]
}

unsafe fn bind_cbs(context: &Ctx, st: usize) {
    if let Some(Obj {
        data: Data::Shader(shader),
        ..
    }) = context.shaders[st].get()
    {
        for n in &shader.code.cbs {
            let const_buffer = &context.const_buffers[st][*n as usize % 14];
            let at = (st * 14) as u32 + n;
            match const_buffer.buffer.get() {
                Some(o) if const_buffer.size > 0 => {
                    glBindBufferRange(0x8A11, at, o.gl, const_buffer.off, const_buffer.size)
                }
                Some(o) => glBindBufferBase(0x8A11, at, o.gl),
                None => glBindBufferBase(0x8A11, at, 0),
            }
        }
    }
}

unsafe fn ready(context: &mut Ctx) -> bool {
    let flags = std::mem::take(&mut context.dirty);
    if flags & FB != 0 {
        glBindFramebuffer(0x8D40, fbo(&context.rtv, &context.dsv));
    }
    if flags & PROG != 0 {
        let k = [0, 2, 1].map(|i: usize| context.shaders[i].get().map_or(0, |o| o.uid));
        if k != context.key || context.prog == 0 {
            if !context.progs.contains_key(&k) {
                let p = program(&[
                    &context.shaders[0],
                    &context.shaders[2],
                    &context.shaders[1],
                ]);
                context.progs.insert(k, p);
            }
            context.key = k;
            context.prog = context.progs[&k].0;
        }
        glUseProgram(context.prog);
    }
    if context.prog == 0 {
        context.dirty |= flags & !(FB | PROG);
        return false;
    }
    if flags & (PROG | TEX) != 0 {
        bind_slots(context, &context.progs[&context.key].1);
    }
    if flags & (PROG | CBS) != 0 {
        for st in 0..3 {
            bind_cbs(context, st);
        }
    }
    if flags & INPUT != 0 {
        let mut on = 0u32;
        if let Some(Obj {
            data: Data::Layout(attributes),
            ..
        }) = context.layout.get()
        {
            for attribute in attributes {
                on |= 1 << attribute.loc;
                if context.attrs >> attribute.loc & 1 == 0 {
                    glEnableVertexAttribArray(attribute.loc);
                }
                let i = matches!(attribute.format.fmt, 0x8D94 | 0x8228 | 0x8D98 | 0x8D99);
                let number = match attribute.format.fmt {
                    0x1903 | 0x8D94 => 1,
                    0x8227 | 0x8228 => 2,
                    0x1907 | 0x8D98 => 3,
                    _ => 4,
                };
                let ty = if attribute.format.ty == 0x140B {
                    0x140B
                } else {
                    attribute.format.ty
                };
                if i && ty != 0x8368 {
                    glVertexAttribIFormat(attribute.loc, number, ty, attribute.off)
                } else {
                    glVertexAttribFormat(
                        attribute.loc,
                        if attribute.format.fmt == 0x80E1 {
                            0x80E1
                        } else {
                            number
                        },
                        ty,
                        (ty != 0x1406 && ty != 0x140B && ty != 0x8C3B) as u8,
                        attribute.off,
                    )
                }
                glVertexAttribBinding(attribute.loc, attribute.slot);
                glVertexBindingDivisor(attribute.slot, attribute.rate);
            }
        }
        for i in 0..16 {
            if context.attrs & !on & 1 << i != 0 {
                glDisableVertexAttribArray(i);
            }
        }
        context.attrs = on;
        for (i, (link, s, o)) in context.vertex_buffers.iter().enumerate().take(16) {
            glBindVertexBuffer(
                i as u32,
                link.get().map_or(0, |b| b.gl),
                *o as isize,
                *s as i32,
            );
        }
        glBindBuffer(0x8893, context.index_buffer.0.get().map_or(0, |b| b.gl));
    }
    if flags & BLEND != 0 {
        let blend = context.blend.get().map(|o| &o.desc);
        onoff(0x809E, blend.is_some_and(|b| field::<u32>(b, 0) != 0));
        let ind = blend.is_some_and(|b| field::<u32>(b, 4) != 0);
        let op = |x: u32| [0x8006, 0x800A, 0x800B, 0x8007, 0x8008][(x.clamp(1, 5) - 1) as usize];
        let fa = |x: u32| match x {
            1 => 0,
            2 => 1,
            3 => 0x300,
            4 => 0x301,
            5 => 0x302,
            6 => 0x303,
            7 => 0x304,
            8 => 0x305,
            9 => 0x306,
            10 => 0x307,
            11 => 0x308,
            14 => 0x8001,
            15 => 0x8002,
            16 => 0x88F9,
            17 => 0x88FA,
            18 => 0x8589,
            19 => 0x88FB,
            _ => 1,
        };
        for i in 0..8u32 {
            let Some(bytes) = blend else {
                glDisablei(0x0BE2, i);
                glColorMaski(i, 1, 1, 1, 1);
                continue;
            };
            let at = 8 + if ind { i as usize * 32 } else { 0 };
            let list: [u32; 7] = field(bytes, at);
            let mask: u8 = field(bytes, at + 28);
            if list[0] != 0 {
                glEnablei(0x0BE2, i);
                glBlendFuncSeparatei(i, fa(list[1]), fa(list[2]), fa(list[4]), fa(list[5]));
                glBlendEquationSeparatei(i, op(list[3]), op(list[6]));
            } else {
                glDisablei(0x0BE2, i);
            }
            glColorMaski(i, mask & 1, mask >> 1 & 1, mask >> 2 & 1, mask >> 3 & 1);
        }
        glBlendColor(
            context.factor[0],
            context.factor[1],
            context.factor[2],
            context.factor[3],
        );
        onoff(0x8E51, context.mask != !0);
        glSampleMaski(0, context.mask);
    }
    if flags & DEPTH != 0 {
        let depth_state = context.depth_state.get().map(|o| &o.desc);
        onoff(0x0B71, depth_state.is_none_or(|b| field::<u32>(b, 0) != 0));
        glDepthMask(depth_state.is_none_or(|b| field::<u32>(b, 4) != 0) as u8);
        glDepthFunc(func(depth_state.map_or(2, |b| field(b, 8))));
        onoff(
            0x0B90,
            depth_state.is_some_and(|b| field::<u32>(b, 12) != 0),
        );
        if let Some(bytes) = depth_state {
            let op = |x: u32| {
                [0x1E00, 0, 0x1E01, 0x1E02, 0x1E03, 0x150A, 0x8507, 0x8508]
                    [(x.clamp(1, 8) - 1) as usize]
            };
            let (r, w): (u8, u8) = (field(bytes, 16), field(bytes, 17));
            for (face, o) in [(0x404, 20), (0x405, 36)] {
                let list: [u32; 4] = field(bytes, o);
                glStencilOpSeparate(face, op(list[0]), op(list[1]), op(list[2]));
                glStencilFuncSeparate(face, func(list[3]), context.sref, r as u32);
                glStencilMaskSeparate(face, w as u32);
            }
        }
    }
    if flags & RASTER != 0 {
        let raster_state = context.raster_state.get().map(|o| &o.desc);
        let list: [u32; 10] = raster_state.map_or([3, 3, 0, 0, 0, 0, 1, 0, 0, 0], |b| field(b, 0));
        glPolygonMode(0x408, if list[0] == 2 { 0x1B01 } else { 0x1B02 });
        onoff(0x0B44, list[1] != 1);
        glCullFace(if list[1] == 2 { 0x404 } else { 0x405 });
        glFrontFace(if list[2] != 0 { 0x901 } else { 0x900 });
        let (bias, clamp, slope) = (
            list[3] as i32 as f32,
            f32::from_bits(list[4]),
            f32::from_bits(list[5]),
        );
        for e in [0x8037, 0x2A02] {
            onoff(e, bias != 0.0 || slope != 0.0);
        }
        glPolygonOffsetClamp(slope, bias, clamp);
        onoff(0x864F, list[6] == 0);
        onoff(0x0C11, list[7] != 0);
    }
    if flags & VIEWS != 0 {
        if !context.viewports.is_empty() {
            let viewports: Vec<[f32; 4]> = context
                .viewports
                .iter()
                .map(|v| [v[0], v[1], v[2], v[3]])
                .collect();
            let r: Vec<[f64; 2]> = context
                .viewports
                .iter()
                .map(|v| [v[4] as f64, v[5] as f64])
                .collect();
            glViewportArrayv(0, viewports.len() as i32, viewports.as_ptr() as usize);
            glDepthRangeArrayv(0, r.len() as i32, r.as_ptr() as usize);
        }
        if !context.scissors.is_empty() {
            let scissors: Vec<[i32; 4]> = context
                .scissors
                .iter()
                .map(|r| [r[0], r[1], (r[2] - r[0]).max(0), (r[3] - r[1]).max(0)])
                .collect();
            glScissorArrayv(0, scissors.len() as i32, scissors.as_ptr() as usize);
        }
    }
    true
}

fn prim(t: u32) -> u32 {
    match t {
        1 => 0,
        2 => 1,
        3 => 3,
        5 => 5,
        10 => 10,
        11 => 11,
        12 => 12,
        13 => 13,
        _ => 4,
    }
}

unsafe fn draw(count: u32, inst: u32, first: u32, base: u32) {
    let c = context();
    if count > 0 && inst > 0 && ready(c) {
        glDrawArraysInstancedBaseInstance(
            prim(c.topo),
            first as i32,
            count as i32,
            inst as i32,
            base,
        );
        after(c);
    }
}

unsafe fn draw_ix(count: u32, inst: u32, first: u32, vtx: i32, base: u32) {
    let c = context();
    if count > 0 && inst > 0 && ready(c) {
        let (ty, s) = if c.index_buffer.1 == 57 {
            (0x1403, 2)
        } else {
            (0x1405, 4)
        };
        glDrawElementsInstancedBaseVertexBaseInstance(
            prim(c.topo),
            count as i32,
            ty,
            c.index_buffer.2 as usize + first as usize * s,
            inst as i32,
            vtx,
            base,
        );
        after(c);
    }
}

unsafe fn after(context: &Ctx) {
    if context.ouav.iter().any(|u| u.0 != 0) {
        glMemoryBarrier(!0);
    }
}

unsafe fn dispatch(f: impl Fn()) {
    let c = context();
    let k = [c.shaders[5].get().map_or(0, |o| o.uid), 0, !0];
    if k[0] == 0 {
        return;
    }
    if !c.progs.contains_key(&k) {
        let p = program(&[&c.shaders[5]]);
        c.progs.insert(k, p);
    }
    let (p, slots) = &c.progs[&k];
    if *p == 0 {
        return;
    }
    glUseProgram(*p);
    bind_slots(c, slots);
    bind_cbs(c, 5);
    f();
    glMemoryBarrier(!0);
    c.dirty |= PROG | TEX | CBS;
}

unsafe fn tex(p: usize) -> Option<(&'static mut Obj, &'static mut Tex)> {
    if p == 0 {
        return None;
    }
    let object = obj(p);
    let texture = if let Data::Tex(t) = &mut object.data {
        t as *mut Tex
    } else {
        return None;
    };
    Some((object, &mut *texture))
}

unsafe fn copy_box(dst: usize, ds: u32, at: [i32; 3], src: usize, ss: u32, b: Option<[i32; 6]>) {
    here();
    if let (Data::Buffer(x), Data::Buffer(y)) = (&obj(dst).data, &obj(src).data) {
        let (o, n) = b.map_or((0, y.size.min(x.size)), |b| {
            (b[0] as usize, (b[3] - b[0]).max(0) as usize)
        });
        if n > 0 {
            glCopyNamedBufferSubData(
                obj(src).gl,
                obj(dst).gl,
                o as isize,
                at[0] as isize,
                n as isize,
            );
        }
        return;
    }
    let (Some((object, texture)), Some((s, st))) = (tex(dst), tex(src)) else {
        return;
    };
    let (m, l) = split(st, ss);
    let (w, h, z) = st.size(m);
    let b = b.unwrap_or([0, 0, 0, w, h, z]);
    let n = [b[3] - b[0], b[4] - b[1], b[5] - b[2]];
    if n.iter().any(|v| *v <= 0) {
        return;
    }
    let off = |t: &Tex, sub: u32, p: [i32; 3]| {
        let (w, h, _) = t.size(sub % t.mips);
        let k = if t.format.block { 4 } else { 1 };
        (
            t.offset(sub)
                + p[2] as usize * t.format.row(w) * t.format.rows(h)
                + (p[1] / k) as usize * t.format.row(w)
                + (p[0] / k) as usize * t.format.bytes as usize,
            w,
        )
    };
    let sp = [b[0], b[1], b[2]];
    match (texture.staging, st.staging) {
        (false, false) => {
            let (dm, dl) = split(texture, ds);
            let lay = |t: &Tex, l: i32, z: i32| if t.target == 0x806F { z } else { l };
            glCopyImageSubData(
                s.gl,
                st.target,
                m as i32,
                sp[0],
                sp[1],
                lay(st, l, sp[2]),
                object.gl,
                texture.target,
                dm as i32,
                at[0],
                at[1],
                lay(texture, dl, at[2]),
                n[0],
                n[1],
                n[2],
            );
        }
        (true, false) => {
            let (o, w) = off(texture, ds, at);
            let dh = texture.size(ds % texture.mips).1;
            glBindBuffer(0x88EB, object.gl);
            glPixelStorei(0x0D02, w);
            glPixelStorei(0x806C, dh);
            let z = if st.target == 0x806F { sp[2] } else { l };
            let size = texture
                .offset(texture.mips * texture.layers)
                .saturating_sub(o) as i32;
            if st.format.block {
                for (p, value) in [
                    (0x912B, 4),
                    (0x912C, 4),
                    (0x912D, 1),
                    (0x912E, st.format.bytes as i32),
                ] {
                    glPixelStorei(p, value);
                }
                glGetCompressedTextureSubImage(
                    s.gl, m as i32, sp[0], sp[1], z, n[0], n[1], n[2], size, o,
                );
                for p in [0x912B, 0x912C, 0x912D, 0x912E] {
                    glPixelStorei(p, 0);
                }
            } else {
                glGetTextureSubImage(
                    s.gl,
                    m as i32,
                    sp[0],
                    sp[1],
                    z,
                    n[0],
                    n[1],
                    n[2],
                    st.format.fmt,
                    st.format.ty,
                    size,
                    o,
                );
            }
            glPixelStorei(0x0D02, 0);
            glPixelStorei(0x806C, 0);
            glBindBuffer(0x88EB, 0);
        }
        (false, true) => {
            let (o, w) = off(st, ss, sp);
            let sh = st.size(m).1;
            glBindBuffer(0x88EC, s.gl);
            glPixelStorei(0x0CF2, w);
            glPixelStorei(0x806E, sh);
            if texture.format.block {
                for (p, value) in [
                    (0x9127, 4),
                    (0x9128, 4),
                    (0x9129, 1),
                    (0x912A, texture.format.bytes as i32),
                ] {
                    glPixelStorei(p, value);
                }
            }
            upload(object.gl, texture, ds, at, n, o);
            if texture.format.block {
                for p in [0x9127, 0x9128, 0x9129, 0x912A] {
                    glPixelStorei(p, 0);
                }
            }
            glPixelStorei(0x0CF2, 0);
            glPixelStorei(0x806E, 0);
            glBindBuffer(0x88EC, 0);
        }
        (true, true) => {
            let rows = st.format.rows(n[1]);
            let row = st.format.row(n[0]);
            let kk = if st.format.block { 4 } else { 1 };
            for z in 0..n[2] {
                for y in 0..rows as i32 {
                    let (a, _) = off(st, ss, [sp[0], sp[1] + y * kk, sp[2] + z]);
                    let (e, _) = off(texture, ds, [at[0], at[1] + y * kk, at[2] + z]);
                    glCopyNamedBufferSubData(s.gl, object.gl, a as isize, e as isize, row as isize);
                }
            }
        }
    }
}

unsafe fn make_tex(
    desc: Vec<u8>,
    vt: &str,
    dims: [u32; 3],
    mips: u32,
    layers: u32,
    f: u32,
    samples: u32,
    usage: u32,
    bind: u32,
    misc: u32,
    init: usize,
    out: *mut usize,
) -> HResult {
    here();
    let Some(format) = fmt(if bind & 0x40 != 0 { depth_fmt(f) } else { f }) else {
        eprintln!("yx: picture format {f} is not supported");
        return BADARG;
    };
    let [w, h, dp] = dims.map(|v| v as i32);
    let full = 32 - (w.max(h).max(dp) as u32).leading_zeros();
    let mips = if mips == 0 { full } else { mips.min(full) };
    let staging = usage == 3;
    let target = match vt {
        "ID3D11Texture1D" => {
            if layers > 1 {
                0x8C18
            } else {
                0x0DE0
            }
        }
        "ID3D11Texture3D" => 0x806F,
        _ => match (samples > 1, layers > 1) {
            (true, true) => 0x9102,
            (true, false) => 0x9100,
            (false, true) => 0x8C1A,
            _ => 0x0DE1,
        },
    };
    let cube = misc & 4 != 0;
    let target = if cube {
        if layers > 6 {
            0x9009
        } else {
            0x8513
        }
    } else {
        target
    };
    let mut texture = Tex {
        target,
        w,
        h,
        depth: dp,
        mips,
        layers,
        format: format,
        staging,
        shadow: vec![],
    };
    let mut id = 0u32;
    let subs = mips * layers;
    if out.is_null() {
        return 1;
    }
    let all = texture.offset(subs);
    if usage == 2 {
        texture.shadow = vec![0; all];
    }
    if staging {
        glCreateBuffers(1, &mut id as *mut u32 as usize);
        glNamedBufferData(id, all as isize, 0, 0x88E9);
    } else {
        glCreateTextures(target, 1, &mut id as *mut u32 as usize);
        let m = mips as i32;
        match target {
            0x0DE0 => glTextureStorage1D(id, m, format.int, w),
            0x8C18 => glTextureStorage2D(id, m, format.int, w, layers as i32),
            0x0DE1 | 0x8513 => glTextureStorage2D(id, m, format.int, w, h),
            0x9100 => glTextureStorage2DMultisample(id, samples as i32, format.int, w, h, 1),
            0x9102 => glTextureStorage3DMultisample(
                id,
                samples as i32,
                format.int,
                w,
                h,
                layers as i32,
                1,
            ),
            0x806F => glTextureStorage3D(id, m, format.int, w, h, dp),
            _ => glTextureStorage3D(id, m, format.int, w, h, layers as i32),
        }
    }
    if init != 0 && samples <= 1 {
        for s in 0..subs {
            let (p, r, sl): (usize, u32, u32) = (
                read_at(init + s as usize * 16),
                read_at(init + s as usize * 16 + 8),
                read_at(init + s as usize * 16 + 12),
            );
            let (w, h, z) = texture.size(s % mips);
            let bytes = tight(format, [w, h, z], p, r as usize, sl as usize);
            if staging {
                glNamedBufferSubData(
                    id,
                    texture.offset(s) as isize,
                    bytes.len() as isize,
                    bytes.as_ptr() as usize,
                );
            } else {
                upload(id, &texture, s, [0; 3], [w, h, z], bytes.as_ptr() as usize);
            }
        }
    }
    let mut desc = desc;
    let at = if vt == "ID3D11Texture3D" {
        12
    } else if vt == "ID3D11Texture2D" {
        8
    } else {
        4
    };
    desc[at..at + 4].copy_from_slice(&mips.to_le_bytes());
    made();
    *out = make(vt, desc, id, Data::Tex(texture));
    0
}

unsafe fn bytes(p: usize, n: usize) -> Vec<u8> {
    std::slice::from_raw_parts(p as *const u8, n).to_vec()
}

unsafe fn tex_view(
    vt: &str,
    res: usize,
    desc: Vec<u8>,
    f: u32,
    dim: u32,
    mip: (u32, u32),
    lay: (u32, u32),
    out: *mut usize,
) -> HResult {
    let Some((object, texture)) = tex(res) else {
        return BADARG;
    };
    let Some(mut format) = fmt(f) else {
        eprintln!("yx: view format {f} is not supported");
        return BADARG;
    };
    if texture.format.is_depth() {
        format.int = texture.format.int;
    }
    let target = [
        0u32, 0x0DE0, 0x8C18, 0x0DE1, 0x8C1A, 0x9100, 0x9102, 0x806F, 0x8513, 0x9009,
    ][dim as usize];
    let mips = mip.1.min(texture.mips - mip.0.min(texture.mips - 1));
    let (first, number) = if dim == 7 {
        (0, 1)
    } else {
        (
            lay.0,
            lay.1.min(texture.layers - lay.0.min(texture.layers - 1)),
        )
    };
    if out.is_null() {
        return 1;
    }
    let mut id = 0u32;
    glGenTextures(1, &mut id as *mut u32 as usize);
    glTextureView(
        id, target, object.gl, format.int, mip.0, mips, first, number,
    );
    let swz: [i32; 4] = match format.swz {
        1 => [0x1903, 0x1904, 0x1905, 1],
        2 => [0, 0x1903, 0, 1],
        3 => [0, 0, 0, 0x1903],
        _ => [0x1903, 0x1904, 0x1905, 0x1906],
    };
    if vt == "ID3D11ShaderResourceView" {
        if format.swz != 0 {
            glTextureParameteriv(id, 0x8E46, swz.as_ptr() as usize);
        }
        if format.swz == 2 {
            glTextureParameteri(id, 0x90EA, 0x1901);
        }
    }
    let z = texture.size(mip.0).2;
    let count = if dim == 7 {
        (z - lay.0 as i32).min(lay.1.min(1 << 20) as i32)
    } else {
        number as i32
    };
    let whole = if dim == 7 { count == z } else { count > 1 };
    made();
    *out = make(
        vt,
        desc,
        id,
        Data::View(View {
            res: Ref::from(res),
            target,
            first: if dim == 7 { lay.0 as i32 } else { 0 },
            whole,
            off: 0,
            size: 0,
            counter: 0,
            is_depth: matches!(texture.format.int, 0x88F0 | 0x8CAD),
            format: format,
        }),
    );
    0
}

unsafe fn buf_view(
    vt: &str,
    res: usize,
    desc: Vec<u8>,
    f: u32,
    first: u32,
    count: u32,
    flags: u32,
    out: *mut usize,
) -> HResult {
    let object = obj(res);
    let Data::Buffer(buffer) = &object.data else {
        return BADARG;
    };
    if out.is_null() {
        return 1;
    }
    let raw = flags & 1 != 0 && f == 39;
    let unit = if raw {
        4
    } else if f == 0 {
        buffer.stride.max(4)
    } else {
        fmt(f).map_or(4, |f| f.bytes)
    } as usize;
    let (off, size) = (
        first as usize * unit,
        (count as usize * unit).min(buffer.size.saturating_sub(first as usize * unit)),
    );
    let mut id = 0u32;
    let mut counter = 0u32;
    let mut format = Fmt::default();
    if f != 0 && !raw {
        let Some(x) = fmt(f) else { return BADARG };
        format = x;
        glCreateTextures(0x8C2A, 1, &mut id as *mut u32 as usize);
        glTextureBufferRange(id, format.int, object.gl, off as isize, size as isize);
    }
    if vt == "ID3D11UnorderedAccessView" && flags & 6 != 0 {
        glCreateBuffers(1, &mut counter as *mut u32 as usize);
        glNamedBufferData(counter, 4, &0u32 as *const u32 as usize, 0x88EA);
    }
    made();
    *out = make(
        vt,
        desc,
        id,
        Data::View(View {
            res: Ref::from(res),
            target: 0x8C2A,
            first: 0,
            whole: false,
            off,
            size: if off == 0 && size == buffer.size {
                0
            } else {
                size
            },
            counter,
            is_depth: false,
            format: format,
        }),
    );
    0
}

unsafe fn res_format(r: usize) -> u32 {
    let object = obj(r);
    field(
        &object.desc,
        if object.vtable == vtable("ID3D11Texture1D") {
            12
        } else if object.vtable == vtable("ID3D11Buffer") {
            return 0;
        } else {
            16
        },
    )
}

unsafe fn default_dim(r: usize) -> u32 {
    let Some((_, texture)) = tex(r) else { return 0 };
    match texture.target {
        0x0DE0 => 1,
        0x8C18 => 2,
        0x0DE1 => 3,
        0x9100 => 5,
        0x9102 => 6,
        0x806F => 7,
        0x8513 => 8,
        0x9009 => 9,
        _ => 4,
    }
}

unsafe fn new_shader(pointer: usize, count: usize, stage: usize, out: *mut usize) -> HResult {
    if pointer == 0 {
        return BADARG;
    }
    match dxbc::translate(std::slice::from_raw_parts(pointer as *const u8, count)) {
        Ok(shader) if shader.stage == stage => {
            if !out.is_null() {
                *out = make(
                    "ID3D11DeviceChild",
                    vec![],
                    0,
                    Data::Shader(Box::new(Shader { code: shader })),
                );
            }
            0
        }
        Ok(_) => BADARG,
        Err(error) => {
            eprintln!("yx: cannot translate a shader: {error}");
            BADARG
        }
    }
}

mod common {
    use super::*;

    apis! {
        fn QueryInterface(t: usize, iid: *const [u32; 4], o: *mut usize) -> HResult {
            if o.is_null() {
                return BADARG;
            }
            *o = 0;
            let k = (*iid)[0];
            let vt = obj(t).vtable;
            let is = |n: &str| vt == vtable(n);
            let to = |p: usize| {
                *o = p;
                0
            };
            let me = k == 0
                || if is("ID3D11Device1") {
                    matches!(k, 0xdb6f6ddb | 0xa04bfb29)
                } else if is("ID3D11DeviceContext1") {
                    matches!(k, 0xc0bfa96c | 0xbb2c6faa | 0x1841e5c8)
                } else if is("IDXGIFactory2") {
                    matches!(k, 0x7b7166ec | 0x770aae78 | 0x50c83a1c | 0xaec22fb8)
                } else if is("IDXGISwapChain1") {
                    matches!(k, 0x310d36a0 | 0x790a45f7 | 0x3d3e0379 | 0xaec22fb8)
                } else if is("IDXGIAdapter1") {
                    matches!(k, 0x2411e7e1 | 0x29038f61 | 0xaec22fb8)
                } else if is("IDXGIOutput") {
                    matches!(k, 0xae02eedb | 0xaec22fb8)
                } else if is("IDXGIDevice1") {
                    matches!(k, 0x54ec77fa | 0x77db970f | 0xaec22fb8)
                } else {
                    let own: &[u32] = if is("ID3D11Buffer") {
                        &[0x48570b85, 0xdc8e63f3]
                    } else if is("ID3D11Texture1D") {
                        &[0xf8fb5c27, 0xdc8e63f3]
                    } else if is("ID3D11Texture2D") {
                        &[0x6f15aaf2, 0xdc8e63f3]
                    } else if is("ID3D11Texture3D") {
                        &[0x037e866e, 0xdc8e63f3]
                    } else if is("ID3D11ShaderResourceView") {
                        &[0xb0e06fe0, 0x839d1216]
                    } else if is("ID3D11RenderTargetView") {
                        &[0xdfdba067, 0x839d1216]
                    } else if is("ID3D11DepthStencilView") {
                        &[0x9fdac92a, 0x839d1216]
                    } else if is("ID3D11UnorderedAccessView") {
                        &[0x28acf509, 0x839d1216]
                    } else if is("ID3D11BlendState") {
                        &[0x75b68faa]
                    } else if is("ID3D11DepthStencilState") {
                        &[0x03823efb]
                    } else if is("ID3D11RasterizerState") {
                        &[0x9bb4ab81]
                    } else if is("ID3D11SamplerState") {
                        &[0xda6fea51]
                    } else if is("ID3D11Query") {
                        &[0xd6c00747, 0x4b35d0cd, 0x9eb576dd]
                    } else {
                        &[0x3b301d64, 0xea82e40d, 0x38325b96, 0x4f5b196e, 0xe4819ddc]
                    };
                    k == 0x1841e5c8 || own.contains(&k)
                };
            if me {
                std::mem::forget(Ref::from(t));
                return to(t);
            }
            if is("ID3D11Device1") && matches!(k, 0x54ec77fa | 0x77db970f) {
                return to(single(3));
            }
            if is("IDXGIDevice1") && matches!(k, 0xdb6f6ddb | 0xa04bfb29) {
                let p = DEVICE.load(SeqCst);
                std::mem::forget(Ref::from(p));
                return to(p);
            }
            NOIFACE
        }

        fn AddRef(t: usize) -> u32 {
            obj(t).refs.fetch_add(1, SeqCst) as u32 + 1
        }

        fn Release(t: usize) -> u32 {
            release(t)
        }

        fn GetDevice(t: usize, o: *mut usize) {
            let p = DEVICE.load(SeqCst);
            std::mem::forget(Ref::from(p));
            *o = p;
        }

        fn GetPrivateData(t: usize, g: usize, n: *mut u32, p: usize) -> HResult {
            if !n.is_null() {
                *n = 0;
            }
            NOTFOUND
        }

        fn SetPrivateData(t: usize, g: usize, n: u32, p: usize) -> HResult {
            0
        }

        fn SetPrivateDataInterface(t: usize, g: usize, p: usize) -> HResult {
            0
        }

        fn GetType(t: usize, o: *mut u32) {
            let v = obj(t).vtable;
            *o = [
                "ID3D11Buffer",
                "ID3D11Texture1D",
                "ID3D11Texture2D",
                "ID3D11Texture3D",
            ]
            .iter()
            .position(|n| vtable(n) == v)
            .map_or(0, |i| i as u32 + 1);
        }

        fn SetEvictionPriority(t: usize, p: u32) {}

        fn GetEvictionPriority(t: usize) -> u32 {
            0x7800_0000
        }

        fn GetResource(t: usize, o: *mut usize) {
            if let Data::View(v) = &obj(t).data {
                give(o, &v.res);
            }
        }

        fn GetDesc(t: usize, o: *mut u8) {
            let s = &obj(t).desc;
            std::ptr::copy_nonoverlapping(s.as_ptr(), o, s.len());
        }

        fn GetDataSize(t: usize) -> u32 {
            if let Data::Query { kind } = obj(t).data {
                query_size(kind)
            } else {
                4
            }
        }
    }
}

fn query_size(k: u32) -> u32 {
    match k {
        0 | 5 => 4,
        3 => 16,
        4 => 88,
        _ => 8,
    }
}

mod device {
    use super::*;

    apis! {
        fn CreateBuffer(t: usize, p: usize, init: usize, out: *mut usize) -> HResult {
            here();
            let list: [u32; 6] = read_at(p);
            if list[0] == 0 {
                return BADARG;
            }
            if out.is_null() {
                return 1;
            }
            let size = list[0] as usize;
            let mut id = 0u32;
            glCreateBuffers(1, &mut id as *mut u32 as usize);
            glNamedBufferData(
                id,
                size.next_multiple_of(16) as isize,
                0,
                if list[1] == 2 {
                    0x88E0
                } else if list[1] == 3 {
                    0x88E9
                } else {
                    0x88E4
                },
            );
            if init != 0 {
                glNamedBufferSubData(id, 0, size as isize, read_at(init));
            }
            made();
            *out = make(
                "ID3D11Buffer",
                bytes(p, 24),
                id,
                Data::Buffer(Buf {
                    size,
                    stride: list[5],
                    shadow: if list[1] == 2 && list[2] == 4 {
                        vec![0; size]
                    } else {
                        vec![]
                    },
                }),
            );
            0
        }

        fn CreateTexture1D(t: usize, p: usize, init: usize, out: *mut usize) -> HResult {
            let list: [u32; 8] = read_at(p);
            make_tex(
                bytes(p, 32),
                "ID3D11Texture1D",
                [list[0], 1, 1],
                list[1],
                list[2],
                list[3],
                1,
                list[4],
                list[5],
                list[7],
                init,
                out,
            )
        }

        fn CreateTexture2D(t: usize, p: usize, init: usize, out: *mut usize) -> HResult {
            let list: [u32; 11] = read_at(p);
            make_tex(
                bytes(p, 44),
                "ID3D11Texture2D",
                [list[0], list[1], 1],
                list[2],
                list[3],
                list[4],
                list[5],
                list[7],
                list[8],
                list[10],
                init,
                out,
            )
        }

        fn CreateTexture3D(t: usize, p: usize, init: usize, out: *mut usize) -> HResult {
            let list: [u32; 9] = read_at(p);
            make_tex(
                bytes(p, 36),
                "ID3D11Texture3D",
                [list[0], list[1], list[2]],
                list[3],
                1,
                list[4],
                1,
                list[5],
                list[6],
                list[8],
                init,
                out,
            )
        }

        fn CreateShaderResourceView(t: usize, r: usize, p: usize, out: *mut usize) -> HResult {
            here();
            if r == 0 {
                return BADARG;
            }
            let mut list: [u32; 6] = if p != 0 {
                read_at(p)
            } else {
                let k = default_dim(r);
                if k == 0 {
                    let n = if let Data::Buffer(b) = &obj(r).data {
                        b.size as u32 / b.stride.max(4)
                    } else {
                        0
                    };
                    [0, 1, 0, n, 0, 0]
                } else {
                    let d = k + 1;
                    match d {
                        3 | 5 | 10 => [0, d, 0, !0, 0, !0],
                        7 => [0, d, 0, !0, 0, 0],
                        _ => [0, d, 0, !0, 0, 0],
                    }
                }
            };
            if list[0] == 0 {
                list[0] = res_format(r);
            }
            let desc = bytes(list.as_ptr() as usize, 24);
            let name = "ID3D11ShaderResourceView";
            match list[1] {
                1 => buf_view(name, r, desc, list[0], list[2], list[3], 0, out),
                11 => buf_view(name, r, desc, list[0], list[2], list[3], list[4], out),
                3 | 5 => tex_view(name, r, desc, list[0], list[1] - 1, (list[2], list[3]), (list[4], list[5]), out),
                6 => tex_view(name, r, desc, list[0], 5, (0, 1), (0, 1), out),
                7 => tex_view(name, r, desc, list[0], 6, (0, 1), (list[2], list[3]), out),
                9 => tex_view(name, r, desc, list[0], 8, (list[2], list[3]), (0, 6), out),
                10 => tex_view(
                    name,
                    r,
                    desc,
                    list[0],
                    9,
                    (list[2], list[3]),
                    (list[4], list[5].saturating_mul(6)),
                    out,
                ),
                2 | 4 | 8 => tex_view(
                    name,
                    r,
                    desc,
                    list[0],
                    list[1] - 1,
                    (list[2], list[3]),
                    (0, if list[1] == 8 { !0 } else { 1 }),
                    out,
                ),
                _ => BADARG,
            }
        }

        fn CreateUnorderedAccessView(t: usize, r: usize, p: usize, out: *mut usize) -> HResult {
            here();
            if r == 0 {
                return BADARG;
            }
            let mut list: [u32; 5] = if p != 0 {
                read_at(p)
            } else {
                match default_dim(r) {
                    0 => {
                        let n = if let Data::Buffer(b) = &obj(r).data {
                            b.size as u32 / b.stride.max(4)
                        } else {
                            0
                        };
                        [0, 1, 0, n, 0]
                    }
                    1 => [0, 2, 0, 0, 0],
                    2 => [0, 3, 0, 0, !0],
                    3 => [0, 4, 0, 0, 0],
                    7 => [0, 8, 0, 0, !0],
                    _ => [0, 5, 0, 0, !0],
                }
            };
            if list[0] == 0 {
                list[0] = res_format(r);
            }
            let desc = bytes(list.as_ptr() as usize, 20);
            let name = "ID3D11UnorderedAccessView";
            match list[1] {
                1 => buf_view(name, r, desc, list[0], list[2], list[3], list[4], out),
                2 | 4 => tex_view(name, r, desc, list[0], list[1] - 1, (list[2], 1), (0, 1), out),
                3 | 5 => tex_view(name, r, desc, list[0], list[1] - 1, (list[2], 1), (list[3], list[4]), out),
                8 => tex_view(name, r, desc, list[0], 7, (list[2], 1), (list[3], list[4]), out),
                _ => BADARG,
            }
        }

        fn CreateRenderTargetView(t: usize, r: usize, p: usize, out: *mut usize) -> HResult {
            here();
            if r == 0 {
                return BADARG;
            }
            let mut list: [u32; 5] = if p != 0 {
                read_at(p)
            } else {
                match default_dim(r) {
                    1 => [0, 2, 0, 0, 0],
                    2 => [0, 3, 0, 0, !0],
                    3 => [0, 4, 0, 0, 0],
                    5 => [0, 6, 0, 0, 0],
                    6 => [0, 7, 0, !0, 0],
                    7 => [0, 8, 0, 0, !0],
                    _ => [0, 5, 0, 0, !0],
                }
            };
            if list[0] == 0 {
                list[0] = res_format(r);
            }
            let desc = bytes(list.as_ptr() as usize, 20);
            let name = "ID3D11RenderTargetView";
            match list[1] {
                2 | 4 => tex_view(name, r, desc, list[0], list[1] - 1, (list[2], 1), (0, 1), out),
                3 | 5 => tex_view(
                    name,
                    r,
                    desc,
                    list[0],
                    if list[4] == 1 { list[1] - 2 } else { list[1] - 1 },
                    (list[2], 1),
                    (list[3], list[4]),
                    out,
                ),
                6 => tex_view(name, r, desc, list[0], 5, (0, 1), (0, 1), out),
                7 => tex_view(name, r, desc, list[0], 6, (0, 1), (list[2], list[3]), out),
                8 => tex_view(name, r, desc, list[0], 7, (list[2], 1), (list[3], list[4]), out),
                _ => BADARG,
            }
        }

        fn CreateDepthStencilView(t: usize, r: usize, p: usize, out: *mut usize) -> HResult {
            here();
            if r == 0 {
                return BADARG;
            }
            let mut list: [u32; 6] = if p != 0 {
                read_at(p)
            } else {
                match default_dim(r) {
                    1 => [0, 1, 0, 0, 0, 0],
                    3 => [0, 3, 0, 0, 0, 0],
                    5 => [0, 5, 0, 0, 0, 0],
                    6 => [0, 6, 0, 0, !0, 0],
                    _ => [0, 4, 0, 0, 0, !0],
                }
            };
            if list[0] == 0 {
                list[0] = depth_fmt(res_format(r));
            }
            let desc = bytes(list.as_ptr() as usize, 24);
            let name = "ID3D11DepthStencilView";
            match list[1] {
                1 | 3 => tex_view(name, r, desc, list[0], list[1], (list[3], 1), (0, 1), out),
                2 | 4 => tex_view(
                    name,
                    r,
                    desc,
                    list[0],
                    if list[5] == 1 { list[1] - 1 } else { list[1] },
                    (list[3], 1),
                    (list[4], list[5]),
                    out,
                ),
                5 => tex_view(name, r, desc, list[0], 5, (0, 1), (0, 1), out),
                6 => tex_view(name, r, desc, list[0], 6, (0, 1), (list[3], list[4]), out),
                _ => BADARG,
            }
        }

        fn CreateInputLayout(
            t: usize,
            e: usize,
            n: u32,
            code: usize,
            len: usize,
            out: *mut usize,
        ) -> HResult {
            let Ok(sig) = dxbc::inputs(std::slice::from_raw_parts(code as *const u8, len)) else {
                return BADARG;
            };
            let mut at = [0u32; 32];
            let mut attributes = vec![];
            for i in 0..n as usize {
                let p = e + i * 32;
                let name = astr(read_at(p)).to_uppercase();
                let list: [u32; 6] = read_at(p + 8);
                let Some(format) = fmt(list[1]) else { return BADARG };
                let s = &mut at[list[2] as usize & 31];
                let off = if list[3] == !0 {
                    s.next_multiple_of(format.bytes.min(4))
                } else {
                    list[3]
                };
                *s = off + format.bytes;
                if let Some(x) = sig.iter().find(|x| x.name == name && x.idx == list[0]) {
                    if x.reg < 16 {
                        attributes.push(Attr {
                            loc: x.reg,
                            slot: list[2],
                            off,
                            format: format,
                            rate: if list[4] == 1 { list[5].max(1) } else { 0 },
                        });
                    }
                }
            }
            if !out.is_null() {
                *out = make("ID3D11DeviceChild", vec![], 0, Data::Layout(attributes));
            }
            0
        }

        fn CreateVertexShader(t: usize, p: usize, n: usize, l: usize, o: *mut usize) -> HResult {
            new_shader(p, n, 0, o)
        }

        fn CreatePixelShader(t: usize, p: usize, n: usize, l: usize, o: *mut usize) -> HResult {
            new_shader(p, n, 1, o)
        }

        fn CreateGeometryShader(t: usize, p: usize, n: usize, l: usize, o: *mut usize) -> HResult {
            new_shader(p, n, 2, o)
        }

        fn CreateHullShader(t: usize, p: usize, n: usize, l: usize, o: *mut usize) -> HResult {
            new_shader(p, n, 3, o)
        }

        fn CreateDomainShader(t: usize, p: usize, n: usize, l: usize, o: *mut usize) -> HResult {
            new_shader(p, n, 4, o)
        }

        fn CreateComputeShader(t: usize, p: usize, n: usize, l: usize, o: *mut usize) -> HResult {
            new_shader(p, n, 5, o)
        }

        fn CreateBlendState(t: usize, p: usize, o: *mut usize) -> HResult {
            if !o.is_null() {
                *o = make("ID3D11BlendState", bytes(p, 264), 0, Data::None);
            }
            0
        }

        fn CreateDepthStencilState(t: usize, p: usize, o: *mut usize) -> HResult {
            if !o.is_null() {
                *o = make("ID3D11DepthStencilState", bytes(p, 52), 0, Data::None);
            }
            0
        }

        fn CreateRasterizerState(t: usize, p: usize, o: *mut usize) -> HResult {
            if !o.is_null() {
                *o = make("ID3D11RasterizerState", bytes(p, 40), 0, Data::None);
            }
            0
        }

        fn CreateSamplerState(t: usize, p: usize, o: *mut usize) -> HResult {
            here();
            if o.is_null() {
                return 1;
            }
            let list: [u32; 13] = read_at(p);
            let f = |i: usize| f32::from_bits(list[i]);
            let mut pointer = 0u32;
            glCreateSamplers(1, &mut pointer as *mut u32 as usize);
            let k = list[0];
            let aniso = k & 0x40 != 0;
            let (mip, mag, min) = (
                k & 1 != 0 || aniso,
                k & 4 != 0 || aniso,
                k & 16 != 0 || aniso,
            );
            glSamplerParameteri(pointer, 0x2800, if mag { 0x2601 } else { 0x2600 });
            glSamplerParameteri(
                pointer,
                0x2801,
                match (min, mip) {
                    (false, false) => 0x2700,
                    (true, false) => 0x2701,
                    (false, true) => 0x2702,
                    _ => 0x2703,
                },
            );
            for (i, w) in [0x2802, 0x2803, 0x8072].iter().enumerate() {
                glSamplerParameteri(
                    pointer,
                    *w,
                    match list[1 + i] {
                        2 => 0x8370,
                        3 => 0x812F,
                        4 => 0x812D,
                        5 => 0x8743,
                        _ => 0x2901,
                    },
                );
            }
            glSamplerParameterf(pointer, 0x8501, f(4));
            if aniso {
                glSamplerParameterf(pointer, 0x84FE, list[5].clamp(1, 16) as f32);
            }
            if k >> 7 & 3 == 1 {
                glSamplerParameteri(pointer, 0x884C, 0x884E);
                glSamplerParameteri(pointer, 0x884D, func(list[6]) as i32);
            }
            glSamplerParameterfv(pointer, 0x1004, &list[7] as *const u32 as usize);
            glSamplerParameterf(pointer, 0x813A, f(11));
            glSamplerParameterf(pointer, 0x813B, f(12));
            made();
            *o = make("ID3D11SamplerState", bytes(p, 52), pointer, Data::None);
            0
        }

        fn CreateQuery(t: usize, p: usize, o: *mut usize) -> HResult {
            here();
            if o.is_null() {
                return 1;
            }
            let k: u32 = read_at(p);
            let mut q = 0u32;
            if k == 0 {
                *o = make("ID3D11Query", bytes(p, 8), 0, Data::Fence(0));
                return 0;
            }
            let g = match k {
                1 => 0x8914,
                2 => 0x8E28,
                5 => 0x8C2F,
                _ => 0,
            };
            if g != 0 {
                glCreateQueries(g, 1, &mut q as *mut u32 as usize);
            }
            *o = make("ID3D11Query", bytes(p, 8), q, Data::Query { kind: k });
            0
        }

        fn CreatePredicate(t: usize, p: usize, o: *mut usize) -> HResult {
            CreateQuery(t, p, o)
        }

        fn CreateDeferredContext(t: usize, f: u32, o: *mut usize) -> HResult {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| {
                eprintln!("yx: recording draw commands on other threads is not supported yet")
            });
            if !o.is_null() {
                *o = 0;
            }
            FAIL
        }

        fn CheckFormatSupport(t: usize, f: u32, o: *mut u32) -> HResult {
            let Some(x) = fmt(f) else {
                *o = 0;
                return FAIL;
            };
            *o = if x.is_depth() {
                0x10000 | 0x20 | 0x20_0000 | 0x300
            } else if x.block {
                0x20 | 0x40 | 0x80 | 0x300 | 0x1000
            } else {
                0x3 | 0x70
                    | 0x80
                    | 0x300
                    | 0x1000
                    | 0x4000
                    | 0x8000
                    | 0x40_0000
                    | 0x20_0000
                    | 0x200_0000
            } | if matches!(f, 42 | 57) { 4 } else { 0 };
            0
        }

        fn CheckMultisampleQualityLevels(t: usize, f: u32, n: u32, o: *mut u32) -> HResult {
            *o = (matches!(n, 1 | 2 | 4 | 8) && fmt(f).is_some_and(|f| !f.block)) as u32;
            0
        }

        fn CheckFeatureSupport(t: usize, f: u32, p: usize, n: u32) -> HResult {
            if matches!(f, 2) {
                let mut value = 0;
                let r = CheckFormatSupport(t, read_at(p), &mut value);
                write_at(p + 4, value);
                return r;
            }
            std::ptr::write_bytes(p as *mut u8, 0, n as usize);
            if f == 4 {
                write_at(p, 1u32);
            }
            0
        }

        fn CheckCounterInfo(t: usize, o: usize) {
            write_at(o, [0u32; 3]);
        }

        fn GetFeatureLevel(t: usize) -> u32 {
            0xb000
        }

        fn GetCreationFlags(t: usize) -> u32 {
            0
        }

        fn GetDeviceRemovedReason(t: usize) -> HResult {
            0
        }

        fn GetImmediateContext(t: usize, o: *mut usize) {
            let p = CONTEXT.load(SeqCst);
            std::mem::forget(Ref::from(p));
            *o = p;
        }

        fn GetImmediateContext1(t: usize, o: *mut usize) {
            GetImmediateContext(t, o)
        }

        fn SetExceptionMode(t: usize, f: u32) -> HResult {
            0
        }

        fn GetExceptionMode(t: usize) -> u32 {
            0
        }
    }
}

mod context {
    use super::*;

    apis! {
        fn IASetInputLayout(t: usize, l: usize) {
            let c = context();
            if c.layout.0 != l {
                c.layout = Ref::from(l);
                c.dirty |= INPUT;
            }
        }

        fn IASetVertexBuffers(t: usize, s: u32, n: u32, b: ComPointer, st: *const u32, of: *const u32) {
            let c = context();
            for i in 0..n as usize {
                if let Some(x) = c.vertex_buffers.get_mut(s as usize + i) {
                    *x = (
                        take(b, 0, i),
                        if st.is_null() { 0 } else { *st.add(i) },
                        if of.is_null() { 0 } else { *of.add(i) },
                    );
                }
            }
            c.dirty |= INPUT;
        }

        fn IASetIndexBuffer(t: usize, b: usize, f: u32, o: u32) {
            let c = context();
            c.index_buffer = (Ref::from(b), f, o);
            c.dirty |= INPUT;
        }

        fn IASetPrimitiveTopology(t: usize, k: u32) {
            context().topo = k;
        }

        fn IAGetInputLayout(t: usize, o: *mut usize) {
            give(o, &context().layout)
        }

        fn IAGetPrimitiveTopology(t: usize, o: *mut u32) {
            *o = context().topo;
        }

        fn IAGetVertexBuffers(t: usize, s: u32, n: u32, b: *mut usize, st: *mut u32, of: *mut u32) {
            let c = context();
            for i in 0..n as usize {
                let vertex_buffer = &c.vertex_buffers[s as usize + i];
                if !b.is_null() {
                    give(b.add(i), &vertex_buffer.0);
                }
                if !st.is_null() {
                    *st.add(i) = vertex_buffer.1;
                }
                if !of.is_null() {
                    *of.add(i) = vertex_buffer.2;
                }
            }
        }

        fn IAGetIndexBuffer(t: usize, b: *mut usize, f: *mut u32, o: *mut u32) {
            let c = context();
            give(b, &c.index_buffer.0);
            if !f.is_null() {
                *f = c.index_buffer.1;
            }
            if !o.is_null() {
                *o = c.index_buffer.2;
            }
        }

        fn Draw(t: usize, n: u32, f: u32) {
            draw(n, 1, f, 0)
        }

        fn DrawIndexed(t: usize, n: u32, f: u32, b: i32) {
            draw_ix(n, 1, f, b, 0)
        }

        fn DrawInstanced(t: usize, n: u32, i: u32, f: u32, b: u32) {
            draw(n, i, f, b)
        }

        fn DrawIndexedInstanced(t: usize, n: u32, i: u32, f: u32, v: i32, b: u32) {
            draw_ix(n, i, f, v, b)
        }

        fn DrawInstancedIndirect(t: usize, b: usize, o: u32) {
            let c = context();
            if ready(c) {
                glBindBuffer(0x8F3F, obj(b).gl);
                glDrawArraysIndirect(prim(c.topo), o as usize);
                after(c);
            }
        }

        fn DrawIndexedInstancedIndirect(t: usize, b: usize, o: u32) {
            let c = context();
            if ready(c) {
                glBindBuffer(0x8F3F, obj(b).gl);
                glDrawElementsIndirect(
                    prim(c.topo),
                    if c.index_buffer.1 == 57 { 0x1403 } else { 0x1405 },
                    o as usize,
                );
                after(c);
            }
        }

        fn Dispatch(t: usize, x: u32, y: u32, z: u32) {
            dispatch(|| glDispatchCompute(x, y, z))
        }

        fn DispatchIndirect(t: usize, b: usize, o: u32) {
            dispatch(|| {
                glBindBuffer(0x90EE, obj(b).gl);
                glDispatchComputeIndirect(o as isize)
            })
        }

        fn OMSetRenderTargets(t: usize, n: u32, r: ComPointer, d: usize) {
            let c = context();
            for i in 0..8 {
                c.rtv[i] = if i < n as usize {
                    take(r, 0, i)
                } else {
                    Ref(0)
                };
            }
            c.dsv = Ref::from(d);
            c.ouav = refs(8);
            c.dirty |= FB;
        }

        fn OMSetRenderTargetsAndUnorderedAccessViews(
            t: usize,
            n: u32,
            r: ComPointer,
            d: usize,
            s: u32,
            k: u32,
            u: ComPointer,
            cnt: *const u32,
        ) {
            let c = context();
            if n != !0 {
                for i in 0..8 {
                    c.rtv[i] = if i < n as usize {
                        take(r, 0, i)
                    } else {
                        Ref(0)
                    };
                }
                c.dsv = Ref::from(d);
            }
            if k != !0 {
                c.ouav = refs(8);
                for i in 0..k as usize {
                    if s as usize + i < 8 {
                        c.ouav[s as usize + i] = take(u, 0, i);
                        counter(&c.ouav[s as usize + i], cnt, i);
                    }
                }
            }
            c.dirty |= FB | TEX;
        }

        fn OMGetRenderTargets(t: usize, n: u32, r: *mut usize, d: *mut usize) {
            let c = context();
            if !r.is_null() {
                for i in 0..n as usize {
                    give(r.add(i), &c.rtv[i]);
                }
            }
            give(d, &c.dsv);
        }

        fn OMSetBlendState(t: usize, b: usize, f: *const [f32; 4], m: u32) {
            let c = context();
            c.blend = Ref::from(b);
            c.factor = if f.is_null() { [1.0; 4] } else { *f };
            c.mask = m;
            c.dirty |= BLEND;
        }

        fn OMGetBlendState(t: usize, b: *mut usize, f: *mut [f32; 4], m: *mut u32) {
            let c = context();
            give(b, &c.blend);
            if !f.is_null() {
                *f = c.factor;
            }
            if !m.is_null() {
                *m = c.mask;
            }
        }

        fn OMSetDepthStencilState(t: usize, s: usize, r: u32) {
            let c = context();
            c.depth_state = Ref::from(s);
            c.sref = r as i32;
            c.dirty |= DEPTH;
        }

        fn OMGetDepthStencilState(t: usize, s: *mut usize, r: *mut u32) {
            let c = context();
            give(s, &c.depth_state);
            if !r.is_null() {
                *r = c.sref as u32;
            }
        }

        fn RSSetState(t: usize, s: usize) {
            let c = context();
            if c.raster_state.0 != s {
                c.raster_state = Ref::from(s);
                c.dirty |= RASTER;
            }
        }

        fn RSGetState(t: usize, o: *mut usize) {
            give(o, &context().raster_state)
        }

        fn RSSetViewports(t: usize, n: u32, list: *const [f32; 6]) {
            let c = context();
            c.viewports = (0..n.min(16) as usize).map(|i| *list.add(i)).collect();
            c.dirty |= VIEWS;
        }

        fn RSGetViewports(t: usize, n: *mut u32, v: *mut [f32; 6]) {
            let c = context();
            if !v.is_null() {
                for i in 0..*n as usize {
                    *v.add(i) = c.viewports.get(i).copied().unwrap_or_default();
                }
            }
            *n = c.viewports.len() as u32;
        }

        fn RSSetScissorRects(t: usize, n: u32, list: *const [i32; 4]) {
            let c = context();
            c.scissors = (0..n.min(16) as usize).map(|i| *list.add(i)).collect();
            c.dirty |= VIEWS;
        }

        fn RSGetScissorRects(t: usize, n: *mut u32, v: *mut [i32; 4]) {
            let c = context();
            if !v.is_null() {
                for i in 0..*n as usize {
                    *v.add(i) = c.scissors.get(i).copied().unwrap_or_default();
                }
            }
            *n = c.scissors.len() as u32;
        }

        fn CSSetUnorderedAccessViews(t: usize, s: u32, n: u32, u: ComPointer, cnt: *const u32) {
            let c = context();
            for i in 0..n as usize {
                if let Some(x) = c.cuav.get_mut(s as usize + i) {
                    *x = take(u, 0, i);
                    counter(x, cnt, i);
                }
            }
        }

        fn CSGetUnorderedAccessViews(t: usize, s: u32, n: u32, o: *mut usize) {
            let c = context();
            for i in 0..n as usize {
                give(o.add(i), &c.cuav[s as usize + i]);
            }
        }

        fn ClearRenderTargetView(t: usize, v: usize, col: usize) {
            let c = context();
            if v == 0 {
                return;
            }
            let links = [Ref::from(v)];
            let f = fbo(&links, &Ref(0));
            clear_state(c);
            if let Data::View(x) = &obj(v).data {
                let k: [f32; 4] = read_at(col);
                match x.format.fmt {
                    0x8D94 | 0x8228 | 0x8D98 | 0x8D99 => {
                        if matches!(x.format.ty, 0x1400 | 0x1402 | 0x1404) {
                            let i = k.map(|v| v as i32);
                            glClearNamedFramebufferiv(f, 0x1800, 0, i.as_ptr() as usize)
                        } else {
                            let i = k.map(|v| v as u32);
                            glClearNamedFramebufferuiv(f, 0x1800, 0, i.as_ptr() as usize)
                        }
                    }
                    _ => glClearNamedFramebufferfv(f, 0x1800, 0, col),
                }
            }
        }

        fn ClearDepthStencilView(t: usize, v: usize, fl: u32, z: f32, s: u8) {
            let c = context();
            if v == 0 {
                return;
            }
            let f = fbo(&[], &Ref::from(v));
            clear_state(c);
            let ds = matches!(&obj(v).data, Data::View(x) if x.is_depth);
            let pointer = s as i32;
            if fl & 3 == 3 && ds {
                glClearNamedFramebufferfi(f, 0x84F9, 0, z, pointer)
            } else if fl & 1 != 0 {
                glClearNamedFramebufferfv(f, 0x1801, 0, &z as *const f32 as usize)
            } else if ds {
                glClearNamedFramebufferiv(f, 0x1802, 0, &pointer as *const i32 as usize)
            }
        }

        fn ClearUnorderedAccessViewUint(t: usize, v: usize, k: *const [u32; 4]) {
            context();
            let Data::View(x) = &obj(v).data else { return };
            let k = *k;
            if x.target == 0x8C2A {
                let res = x.res.get().unwrap();
                let Data::Buffer(buffer) = &res.data else { return };
                let n = if x.size == 0 { buffer.size } else { x.size };
                glClearNamedBufferSubData(
                    res.gl,
                    0x8236,
                    x.off as isize,
                    (n & !3) as isize,
                    0x8D94,
                    0x1405,
                    k.as_ptr() as usize,
                )
            } else {
                let int = matches!(x.format.fmt, 0x8D94 | 0x8228 | 0x8D98 | 0x8D99);
                if int {
                    glClearTexImage(obj(v).gl, 0, 0x8D99, 0x1405, k.as_ptr() as usize)
                } else if k == [0; 4] {
                    glClearTexImage(obj(v).gl, 0, 0x1908, 0x1406, k.as_ptr() as usize)
                } else {
                    let f = k.map(f32::from_bits);
                    glClearTexImage(obj(v).gl, 0, 0x1908, 0x1406, f.as_ptr() as usize)
                }
            }
        }

        fn ClearUnorderedAccessViewFloat(t: usize, v: usize, k: usize) {
            context();
            if let Data::View(x) = &obj(v).data {
                if x.target != 0x8C2A {
                    glClearTexImage(obj(v).gl, 0, 0x1908, 0x1406, k)
                } else {
                    ClearUnorderedAccessViewUint(t, v, k as *const _)
                }
            }
        }

        fn Map(t: usize, r: usize, sub: u32, k: u32, fl: u32, o: usize) -> HResult {
            context();
            let object = obj(r);
            let gl_ = object.gl;
            let out = |p: usize, a: usize, b: usize| {
                if o != 0 {
                    write_at(o, p);
                    write_at(o + 8, a as u32);
                    write_at(o + 12, b as u32);
                }
                0
            };
            let bits = match k {
                1 => 1,
                2 => 2,
                3 => 3,
                4 => 2 | 8,
                _ => 2 | 32,
            };
            match &mut object.data {
                Data::Buffer(buffer) => {
                    if !buffer.shadow.is_empty() {
                        return out(buffer.shadow.as_ptr() as usize, buffer.size, buffer.size);
                    }
                    let p = glMapNamedBufferRange(gl_, 0, buffer.size as isize, bits);
                    if p == 0 {
                        return FAIL;
                    }
                    out(p, buffer.size, buffer.size)
                }
                Data::Tex(x) => {
                    let (w, h, _) = x.size(sub % x.mips);
                    let (a, b) = (x.format.row(w), x.format.row(w) * x.format.rows(h));
                    let at = x.offset(sub);
                    if !x.shadow.is_empty() {
                        return out(x.shadow.as_ptr() as usize + at, a, b);
                    }
                    if !x.staging {
                        return BADARG;
                    }

                    let mut maps = MAPS.lock().unwrap();
                    if let Some(e) = maps.iter_mut().find(|e| e.0 == r) {
                        e.2 += 1;
                        return out(e.1 + at, a, b);
                    }
                    let p = glMapNamedBufferRange(gl_, 0, x.offset(x.mips * x.layers) as isize, 3);
                    if p == 0 {
                        return FAIL;
                    }
                    maps.push((r, p, 1));
                    out(p + at, a, b)
                }
                _ => BADARG,
            }
        }

        fn Unmap(t: usize, r: usize, sub: u32) {
            context();
            let object = obj(r);
            let id = object.gl;
            match &object.data {
                Data::Buffer(buffer) => {
                    if buffer.shadow.is_empty() {
                        glUnmapNamedBuffer(id);
                    } else {
                        glNamedBufferSubData(id, 0, buffer.size as isize, buffer.shadow.as_ptr() as usize)
                    }
                }
                Data::Tex(x) => {
                    if x.staging {
                        let mut maps = MAPS.lock().unwrap();
                        if let Some(i) = maps.iter().position(|e| e.0 == r) {
                            maps[i].2 -= 1;
                            if maps[i].2 == 0 {
                                maps.remove(i);
                                glUnmapNamedBuffer(id);
                            }
                        }
                    } else if !x.shadow.is_empty() {
                        let (w, h, z) = x.size(sub % x.mips);
                        upload(
                            id,
                            x,
                            sub,
                            [0; 3],
                            [w, h, z],
                            x.shadow.as_ptr() as usize + x.offset(sub),
                        )
                    }
                }
                _ => {}
            }
        }

        fn UpdateSubresource(
            t: usize,
            r: usize,
            sub: u32,
            b: *const [i32; 6],
            p: usize,
            row: u32,
            sl: u32,
        ) {
            context();
            let object = obj(r);
            let bx = if b.is_null() { None } else { Some(*b) };
            match &mut object.data {
                Data::Buffer(buffer) => {
                    let (o, n) = bx.map_or((0, buffer.size), |b| {
                        (b[0] as usize, (b[3] - b[0]).max(0) as usize)
                    });
                    if n > 0 && o + n <= buffer.size {
                        glNamedBufferSubData(object.gl, o as isize, n as isize, p);
                        if !buffer.shadow.is_empty() {
                            std::ptr::copy_nonoverlapping(
                                p as *const u8,
                                buffer.shadow.as_mut_ptr().add(o),
                                n,
                            );
                        }
                    }
                }
                Data::Tex(x) => {
                    let (w, h, z) = x.size(sub % x.mips);
                    let b = bx.unwrap_or([0, 0, 0, w, h, z]);
                    let n = [b[3] - b[0], b[4] - b[1], b[5] - b[2]];
                    if n.iter().any(|v| *v <= 0) || x.staging {
                        return;
                    }
                    let v = tight(x.format, n, p, row as usize, sl as usize);
                    upload(object.gl, x, sub, [b[0], b[1], b[2]], n, v.as_ptr() as usize)
                }
                _ => {}
            }
        }

        fn UpdateSubresource1(
            t: usize,
            r: usize,
            sub: u32,
            b: *const [i32; 6],
            p: usize,
            row: u32,
            sl: u32,
            f: u32,
        ) {
            UpdateSubresource(t, r, sub, b, p, row, sl)
        }

        fn CopyResource(t: usize, d: usize, s: usize) {
            context();
            if let Some((_, x)) = tex(s) {
                for i in 0..x.mips * x.layers {
                    copy_box(d, i, [0; 3], s, i, None);
                }
            } else {
                copy_box(d, 0, [0; 3], s, 0, None);
            }
        }

        fn CopySubresourceRegion(
            t: usize,
            d: usize,
            ds: u32,
            x: u32,
            y: u32,
            z: u32,
            s: usize,
            ss: u32,
            b: *const [i32; 6],
        ) {
            context();
            copy_box(
                d,
                ds,
                [x as i32, y as i32, z as i32],
                s,
                ss,
                if b.is_null() { None } else { Some(*b) },
            )
        }

        fn CopySubresourceRegion1(
            t: usize,
            d: usize,
            ds: u32,
            x: u32,
            y: u32,
            z: u32,
            s: usize,
            ss: u32,
            b: *const [i32; 6],
            f: u32,
        ) {
            CopySubresourceRegion(t, d, ds, x, y, z, s, ss, b)
        }

        fn CopyStructureCount(t: usize, b: usize, o: u32, v: usize) {
            context();
            if let Data::View(x) = &obj(v).data {
                glCopyNamedBufferSubData(x.counter, obj(b).gl, 0, o as isize, 4)
            }
        }

        fn ResolveSubresource(t: usize, dr: usize, ds: u32, s: usize, ss: u32, f: u32) {
            let c = context();
            let (Some((object, x)), Some((so, sx))) = (tex(dr), tex(s)) else {
                return;
            };
            let mut fb = [0u32; 2];
            glCreateFramebuffers(2, fb.as_mut_ptr() as usize);
            for (f, o, texture, sub) in [(fb[0], so, sx, ss), (fb[1], object, &mut *x, ds)] {
                let (m, l) = split(texture, sub);
                if texture.layers > 1 {
                    glNamedFramebufferTextureLayer(f, 0x8CE0, o.gl, m as i32, l)
                } else {
                    glNamedFramebufferTexture(f, 0x8CE0, o.gl, m as i32)
                }
            }
            glDisable(0x0C11);
            let (w, h, _) = x.size(ds % x.mips);
            glBlitNamedFramebuffer(fb[0], fb[1], 0, 0, w, h, 0, 0, w, h, 0x4000, 0x2600);
            glDeleteFramebuffers(2, fb.as_ptr() as usize);
            c.dirty |= RASTER;
        }

        fn GenerateMips(t: usize, v: usize) {
            context();
            if v != 0 {
                glGenerateTextureMipmap(obj(v).gl)
            }
        }

        fn SetResourceMinLOD(t: usize, r: usize, l: f32) {}

        fn GetResourceMinLOD(t: usize, r: usize) -> f32 {
            0.0
        }

        fn DiscardResource(t: usize, r: usize) {}

        fn DiscardView(t: usize, r: usize) {}

        fn DiscardView1(t: usize, r: usize, a: usize, n: u32) {}

        fn SetPredication(t: usize, p: usize, v: i32) {}

        fn SOSetTargets(t: usize, n: u32, p: usize, o: usize) {
            if n > 0 && p != 0 && read_at::<usize>(p) != 0 {
                static ONCE: std::sync::Once = std::sync::Once::new();
                ONCE.call_once(|| eprintln!("yx: stream output is not supported yet"));
            }
        }

        fn Begin(t: usize, q: usize) {
            context();
            if let Data::Query { kind } = obj(q).data {
                if let Some(g) = match kind {
                    1 => Some(0x8914),
                    5 => Some(0x8C2F),
                    _ => None,
                } {
                    glBeginQuery(g, obj(q).gl)
                }
            }
        }

        fn End(t: usize, q: usize) {
            context();
            let object = obj(q);
            match &mut object.data {
                Data::Query { kind: 1 } => glEndQuery(0x8914),
                Data::Query { kind: 5 } => glEndQuery(0x8C2F),
                Data::Query { kind: 2 } => glQueryCounter(object.gl, 0x8E28),
                Data::Fence(f) => {
                    if *f != 0 {
                        glDeleteSync(*f);
                    }
                    *f = glFenceSync(0x9117, 0);
                }
                _ => {}
            }
        }

        fn GetData(t: usize, q: usize, p: usize, n: u32, fl: u32) -> HResult {
            context();
            let object = obj(q);
            match &object.data {
                Data::Fence(f) => {
                    let r = if *f == 0 {
                        0x911A
                    } else {
                        glClientWaitSync(*f, if fl & 1 == 0 { 1 } else { 0 }, 0)
                    };
                    if r == 0x911B {
                        return 1;
                    }
                    if p != 0 {
                        write_at(p, 1u32);
                    }
                    0
                }
                Data::Query { kind } => {
                    if object.gl == 0 {
                        if p != 0 && n > 0 {
                            std::ptr::write_bytes(p as *mut u8, 0, n as usize);
                            if *kind == 3 && n >= 16 {
                                write_at(p, 1_000_000_000u64);
                            }
                        }
                        return 0;
                    }
                    let mut ok = 0u32;
                    glGetQueryObjectuiv(object.gl, 0x8867, &mut ok as *mut u32 as usize);
                    if ok == 0 {
                        if fl & 1 == 0 {
                            glFlush();
                        }
                        return 1;
                    }
                    let mut pointer = 0u64;
                    glGetQueryObjectui64v(object.gl, 0x8866, &mut pointer as *mut u64 as usize);
                    if p != 0 {
                        if *kind == 5 {
                            write_at(p, (pointer != 0) as u32)
                        } else if n >= 8 {
                            write_at(p, pointer)
                        }
                    }
                    0
                }
                _ => BADARG,
            }
        }

        fn Flush(t: usize) {
            context();
            glFlush()
        }

        fn ClearState(t: usize) {
            let c = context();
            let map = std::mem::take(&mut c.progs);
            let attrs = c.attrs;
            *c = fresh();
            c.progs = map;
            c.attrs = attrs;
        }

        fn GetType(t: usize) -> u32 {
            0
        }

        fn GetContextFlags(t: usize) -> u32 {
            0
        }
    }
}

static MAPS: Mutex<Vec<(usize, usize, u32)>> = Mutex::new(Vec::new());

unsafe fn counter(link: &Ref, c: *const u32, i: usize) {
    if c.is_null() || *c.add(i) == !0 {
        return;
    }
    if let Some(Obj {
        data: Data::View(view),
        ..
    }) = link.get()
    {
        if view.counter != 0 {
            glNamedBufferSubData(view.counter, 0, 4, c.add(i) as usize);
        }
    }
}

unsafe fn clear_state(context: &mut Ctx) {
    glDisable(0x0C11);
    glColorMask(1, 1, 1, 1);
    glDepthMask(1);
    glStencilMask(255);
    context.dirty |= RASTER | BLEND | DEPTH;
}

mod factory {
    use super::*;

    apis! {
        fn GetParent(t: usize, i: usize, o: *mut usize) -> HResult {
            NOIFACE
        }

        fn EnumAdapters(t: usize, i: u32, o: *mut usize) -> HResult {
            if i > 0 {
                *o = 0;
                return NOTFOUND;
            }
            *o = single(1);
            0
        }

        fn EnumAdapters1(t: usize, i: u32, o: *mut usize) -> HResult {
            EnumAdapters(t, i, o)
        }

        fn MakeWindowAssociation(t: usize, w: usize, f: u32) -> HResult {
            0
        }

        fn GetWindowAssociation(t: usize, o: *mut usize) -> HResult {
            *o = 0;
            0
        }

        fn IsCurrent(t: usize) -> i32 {
            1
        }

        fn IsWindowedStereoEnabled(t: usize) -> i32 {
            0
        }

        fn CreateSwapChain(t: usize, dev: usize, p: usize, o: *mut usize) -> HResult {
            let v: [u32; 5] = read_at(p);
            new_swap(read_at(p + 48), v[0], v[1], v[4], read_at(p + 40), o)
        }

        fn CreateSwapChainForHwnd(
            t: usize,
            dev: usize,
            w: usize,
            p: usize,
            f: usize,
            out: usize,
            o: *mut usize,
        ) -> HResult {
            let v: [u32; 3] = read_at(p);
            new_swap(w, v[0], v[1], v[2], read_at(p + 24), o)
        }
    }
}

unsafe fn client(w: Handle) -> (u32, u32) {
    let mut r = [0i32; 4];
    gui::GetClientRect(w, r.as_mut_ptr() as usize);
    (r[2].max(1) as u32, r[3].max(1) as u32)
}

unsafe fn backbuffer(w: u32, h: u32, f: u32) -> usize {
    let desc = [w, h, 1, 1, f, 1, 0, 0, 0x28, 0, 0];
    let mut o = 0;
    if make_tex(
        bytes(desc.as_ptr() as usize, 44),
        "ID3D11Texture2D",
        [w, h, 1],
        1,
        1,
        f,
        1,
        0,
        0x28,
        0,
        0,
        &mut o,
    ) == 0
    {
        o
    } else {
        0
    }
}

unsafe fn new_swap(win: Handle, w: u32, h: u32, f: u32, count: u32, o: *mut usize) -> HResult {
    let c = client(win);
    let (w, h) = (if w == 0 { c.0 } else { w }, if h == 0 { c.1 } else { h });
    let f = if f == 0 { 28 } else { f };
    let b = backbuffer(w, h, f);
    if b == 0 {
        return BADARG;
    }
    *o = make(
        "IDXGISwapChain1",
        vec![],
        0,
        Data::Swap(Box::new(Swap {
            win,
            back: Ref(b),
            w,
            h,
            framebuffer: f,
            count,
        })),
    );
    0
}

unsafe fn swap_chain(t: usize) -> &'static mut Swap {
    if let Data::Swap(s) = &mut obj(t).data {
        s
    } else {
        unreachable!()
    }
}

mod swap {
    use super::*;

    apis! {
        fn GetParent(t: usize, i: usize, o: *mut usize) -> HResult {
            *o = single(0);
            0
        }

        fn GetDevice(t: usize, i: usize, o: *mut usize) -> HResult {
            let p = DEVICE.load(SeqCst);
            common::QueryInterface(p, i as *const _, o)
        }

        fn Present(t: usize, sync: u32, fl: u32) -> HResult {
            if fl & 1 != 0 {
                return 0;
            }
            let c = context();
            let swap = swap_chain(t);
            let (cw, ch) = client(swap.win);
            let object = swap.back.get().unwrap();
            let (w, h) = (cw as i32, ch as i32);
            LOCAL.with(|_| {
                static F: Mutex<Option<(u32, u32, usize, i32, i32)>> = Mutex::new(None);
                let mut f = F.lock().unwrap();
                let me = HERE.get();
                if f.is_none_or(|x| x.2 != me || (x.3, x.4) != (w, h)) {
                    if let Some(x) = f.take() {
                        if x.2 == me {
                            glDeleteFramebuffers(1, &x.0 as *const u32 as usize);
                            glDeleteTextures(1, &x.1 as *const u32 as usize);
                        }
                    }
                    let (mut address, mut r) = (0u32, 0u32);
                    glCreateFramebuffers(1, &mut address as *mut u32 as usize);
                    glCreateTextures(0x0DE1, 1, &mut r as *mut u32 as usize);
                    glTextureStorage2D(r, 1, 0x8058, w, h);
                    glNamedFramebufferTexture(address, 0x8CE0, r, 0);
                    *f = Some((address, r, me, w, h));
                }

                let x = f.unwrap();
                let mut src = 0u32;
                glCreateFramebuffers(1, &mut src as *mut u32 as usize);
                glNamedFramebufferTexture(src, 0x8CE0, object.gl, 0);
                glDisable(0x0C11);
                glDisable(0x8DB9);
                glColorMask(1, 1, 1, 1);
                glBlitNamedFramebuffer(
                    src,
                    x.0,
                    0,
                    0,
                    swap.w as i32,
                    swap.h as i32,
                    0,
                    h,
                    w,
                    0,
                    0x4000,
                    if (swap.w, swap.h) == (cw, ch) {
                        0x2600
                    } else {
                        0x2601
                    },
                );
                glEnable(0x8DB9);
                glDeleteFramebuffers(1, &src as *const u32 as usize);
                let mut px = vec![0u32; (w * h) as usize];
                glBindFramebuffer(0x8CA8, x.0);
                glReadPixels(0, 0, w, h, 0x80E1, 0x8367, px.as_mut_ptr() as usize);
                c.dirty |= FB | RASTER | BLEND;
                for p in &mut px {
                    *p |= 0xff00_0000;
                }
                gui::present(swap.win, &px, w, h, sync > 0);
            });
            swap.count = swap.count.max(1);
            c.clears += 1;
            0
        }

        fn Present1(t: usize, sync: u32, fl: u32, p: usize) -> HResult {
            Present(t, sync, fl)
        }

        fn GetBuffer(t: usize, i: u32, iid: *const [u32; 4], o: *mut usize) -> HResult {
            common::QueryInterface(swap_chain(t).back.0, iid, o)
        }

        fn SetFullscreenState(t: usize, on: i32, o: usize) -> HResult {
            0
        }

        fn GetFullscreenState(t: usize, on: *mut i32, o: *mut usize) -> HResult {
            if !on.is_null() {
                *on = 0;
            }
            if !o.is_null() {
                *o = 0;
            }
            0
        }

        fn GetDesc(t: usize, o: usize) -> HResult {
            let swap = swap_chain(t);
            std::ptr::write_bytes(o as *mut u8, 0, 72);
            write_at(o, [swap.w, swap.h, 60, 1, swap.framebuffer, 0, 0, 1, 0, 0x20, swap.count]);
            write_at(o + 48, swap.win);
            write_at(o + 56, 1i32);
            0
        }

        fn GetDesc1(t: usize, o: usize) -> HResult {
            let s = swap_chain(t);
            write_at(o, [s.w, s.h, s.framebuffer, 0, 1, 0, 0x20, s.count, 0, 0, 0, 0]);
            0
        }

        fn GetHwnd(t: usize, o: *mut usize) -> HResult {
            *o = swap_chain(t).win;
            0
        }

        fn ResizeBuffers(t: usize, n: u32, w: u32, h: u32, f: u32, fl: u32) -> HResult {
            context();
            let swap = swap_chain(t);
            let c = client(swap.win);
            swap.w = if w == 0 { c.0 } else { w };
            swap.h = if h == 0 { c.1 } else { h };
            if f != 0 {
                swap.framebuffer = f;
            }
            if n != 0 {
                swap.count = n;
            }
            let b = backbuffer(swap.w, swap.h, swap.framebuffer);
            if b == 0 {
                return BADARG;
            }
            swap.back = Ref(b);
            0
        }

        fn ResizeTarget(t: usize, m: *const [u32; 2]) -> HResult {
            gui::SetWindowPos(swap_chain(t).win, 0, 0, 0, (*m)[0] as i32, (*m)[1] as i32, 0x16);
            0
        }

        fn GetContainingOutput(t: usize, o: *mut usize) -> HResult {
            *o = single(2);
            0
        }

        fn GetLastPresentCount(t: usize, o: *mut u32) -> HResult {
            *o = context().clears;
            0
        }

        fn GetFrameStatistics(t: usize, o: usize) -> HResult {
            std::ptr::write_bytes(o as *mut u8, 0, 32);
            0
        }

        fn IsTemporaryMonoSupported(t: usize) -> i32 {
            0
        }
    }
}

mod adapter {
    use super::*;

    apis! {
        fn GetParent(t: usize, i: usize, o: *mut usize) -> HResult {
            *o = single(0);
            0
        }

        fn EnumOutputs(t: usize, i: u32, o: *mut usize) -> HResult {
            if i > 0 {
                *o = 0;
                return NOTFOUND;
            }
            *o = single(2);
            0
        }

        fn GetDesc(t: usize, o: usize) -> HResult {
            here();
            std::ptr::write_bytes(o as *mut u8, 0, 304);
            let name = astr(glGetString(0x1F01) as *const u8);
            let name = name.split('/').next().unwrap().to_string();
            for (i, c) in wide(&name).iter().take(127).enumerate() {
                write_at(o + i * 2, *c);
            }
            let value = astr(glGetString(0x1F00) as *const u8);
            let vendor = if value.contains("NVIDIA") {
                0x10DEu32
            } else if value.contains("Intel") {
                0x8086
            } else {
                0x1002
            };
            let mut kb = 0i32;
            if vendor == 0x10DE {
                glGetIntegerv(0x9047, &mut kb as *mut i32 as usize);
            }
            let mem = if kb > 0 { kb as u64 * 1024 } else { 4 << 30 };
            write_at(o + 256, [vendor, 0, 0, 0]);
            write_at(o + 272, [mem, 0, 8u64 << 30]);
            write_at(o + 296, 1u64);
            0
        }

        fn GetDesc1(t: usize, o: usize) -> HResult {
            std::ptr::write_bytes(o as *mut u8, 0, 312);
            GetDesc(t, o)
        }

        fn CheckInterfaceSupport(t: usize, i: usize, v: *mut u64) -> HResult {
            if !v.is_null() {
                *v = 0x001f_0000_0000_0000;
            }
            0
        }
    }
}

unsafe fn screen() -> (u32, u32) {
    (
        gui::GetSystemMetrics(0).max(1) as u32,
        gui::GetSystemMetrics(1).max(1) as u32,
    )
}

mod output {
    use super::*;

    apis! {
        fn GetParent(t: usize, i: usize, o: *mut usize) -> HResult {
            *o = single(1);
            0
        }

        fn GetDesc(t: usize, o: usize) -> HResult {
            std::ptr::write_bytes(o as *mut u8, 0, 96);
            for (i, c) in wide("\\\\.\\DISPLAY1").iter().enumerate() {
                write_at(o + i * 2, *c);
            }
            let s = screen();
            write_at(o + 64, [0u32, 0, s.0, s.1, 1, 1]);
            write_at(o + 88, 1usize);
            0
        }

        fn GetDisplayModeList(t: usize, f: u32, fl: u32, n: *mut u32, o: usize) -> HResult {
            let s = screen();
            let list: Vec<(u32, u32)> = [(1280, 720), (1600, 900), (1920, 1080), (2560, 1440)]
                .into_iter()
                .filter(|m| m.0 < s.0)
                .chain([s])
                .collect();
            if o != 0 {
                if (*n as usize) < list.len() {
                    return 0x887A_0003u32 as i32;
                }
                for (i, m) in list.iter().enumerate() {
                    write_at(o + i * 28, [m.0, m.1, 60, 1, f, 1, 1]);
                }
            }
            *n = list.len() as u32;
            0
        }

        fn FindClosestMatchingMode(t: usize, m: *const [u32; 7], o: *mut [u32; 7], d: usize) -> HResult {
            let s = screen();
            let mut list = *m;
            if list[0] == 0 {
                list[0] = s.0;
                list[1] = s.1;
            }
            if list[2] == 0 {
                list[2] = 60;
                list[3] = 1;
            }
            if list[4] == 0 {
                list[4] = 28;
            }
            *o = list;
            0
        }

        fn WaitForVBlank(t: usize) -> HResult {
            std::thread::sleep(std::time::Duration::from_millis(4));
            0
        }

        fn TakeOwnership(t: usize, d: usize, e: i32) -> HResult {
            0
        }

        fn ReleaseOwnership(t: usize) {}

        fn SetGammaControl(t: usize, g: usize) -> HResult {
            0
        }
    }
}

mod dxgidev {
    use super::*;

    apis! {
        fn GetParent(t: usize, i: usize, o: *mut usize) -> HResult {
            *o = single(1);
            0
        }

        fn GetAdapter(t: usize, o: *mut usize) -> HResult {
            *o = single(1);
            0
        }

        fn SetGPUThreadPriority(t: usize, p: i32) -> HResult {
            0
        }

        fn GetGPUThreadPriority(t: usize, p: *mut i32) -> HResult {
            *p = 0;
            0
        }

        fn SetMaximumFrameLatency(t: usize, n: u32) -> HResult {
            0
        }

        fn GetMaximumFrameLatency(t: usize, n: *mut u32) -> HResult {
            *n = 3;
            0
        }
    }
}

mod entry {
    use super::*;

    apis! {
        fn D3D11CreateDevice(
            a: usize,
            ty: u32,
            sw: usize,
            fl: u32,
            lv: *const u32,
            n: u32,
            sdk: u32,
            dev: *mut usize,
            got: *mut u32,
            ctx: *mut usize,
        ) -> HResult {
            if !lv.is_null() && n > 0 && !(0..n as usize).any(|i| *lv.add(i) <= 0xb000) {
                return BADARG;
            }
            if !here() {
                return 0x887A_0004u32 as i32;
            }

            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| {
                DEVICE.store(make("ID3D11Device1", vec![], 0, Data::None), SeqCst);
                CONTEXT.store(make("ID3D11DeviceContext1", vec![], 0, Data::None), SeqCst);
            });
            let (d, c) = (DEVICE.load(SeqCst), CONTEXT.load(SeqCst));
            if !got.is_null() {
                *got = if lv.is_null() || n == 0 {
                    0xb000
                } else {
                    (0..n as usize)
                        .map(|i| *lv.add(i))
                        .find(|l| *l <= 0xb000)
                        .unwrap()
                };
            }
            if !dev.is_null() {
                std::mem::forget(Ref::from(d));
                *dev = d;
            }
            if !ctx.is_null() {
                std::mem::forget(Ref::from(c));
                *ctx = c;
            }
            0
        }

        fn D3D11CreateDeviceAndSwapChain(
            a: usize,
            ty: u32,
            s: usize,
            fl: u32,
            lv: *const u32,
            n: u32,
            sdk: u32,
            p: usize,
            sc: *mut usize,
            dev: *mut usize,
            got: *mut u32,
            ctx: *mut usize,
        ) -> HResult {
            let result = D3D11CreateDevice(a, ty, s, fl, lv, n, sdk, dev, got, ctx);
            if result != 0 || p == 0 || sc.is_null() {
                return result;
            }
            factory::CreateSwapChain(0, 0, p, sc)
        }

        fn CreateDXGIFactory(i: usize, o: *mut usize) -> HResult {
            *o = single(0);
            0
        }

        fn CreateDXGIFactory1(i: usize, o: *mut usize) -> HResult {
            *o = single(0);
            0
        }

        fn CreateDXGIFactory2(f: u32, i: usize, o: *mut usize) -> HResult {
            *o = single(0);
            0
        }
    }
}

pub fn table(v: &mut HashMap<&'static str, usize>) {
    entry::table(v)
}
