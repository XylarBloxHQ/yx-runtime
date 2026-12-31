use super::*;

macro_rules! props {
    (@set v $p:expr, $f:ident, $v:ident) => {
        $p.$f = $v
    };
    (@set o $p:expr, $f:ident, $v:ident) => {
        $p.$f = Obj::keep($v)
    };
    (@set c $p:expr, $f:ident, $v:ident) => {
        $p.$f = Obj(msg!($v, "copyWithZone:", (usize) -> Id, 0))
    };
    (@get v $p:expr, $f:ident) => {
        $p.$f
    };
    (@get o $p:expr, $f:ident) => {
        $p.$f.0
    };
    (@get c $p:expr, $f:ident) => {
        $p.$f.0
    };
    ($t:ty { $($k:ident $f:ident $enc:literal $ty:ty = $get:literal $set:literal;)* }) => {{
        #[allow(unused_mut)]
        let mut m: Vec<Method> = vec![];
        $({
            unsafe extern "C" fn g(me: Id, _: Sel) -> $ty { props!(@get $k (*data_of::<$t>(me)), $f) }

            unsafe extern "C" fn s(me: Id, _: Sel, v: $ty) {
                props!(@set $k (*data_of::<$t>(me)), $f, v)
            }
            m.push(Method { sel: $get, enc: concat!($enc, "@:"), imp: g as *const () as usize });
            if !$set.is_empty() {
                m.push(Method {
                    sel: $set,
                    enc: concat!("v@:", $enc),
                    imp: s as *const () as usize
                });
            }
        })*
        m
    }};
}

fn data<T: Default + Clone + 'static>(name: &'static str, mut methods: Vec<Method>) {
    unsafe extern "C" fn copy<T: Clone + 'static>(me: Id, _: Sel, _: usize) -> Id {
        let o = create(isa(me));
        *data_of::<T>(o) = (*data_of::<T>(me)).clone();
        o
    }
    methods.push(Method {
        sel: "copyWithZone:",
        enc: "@@:^v",
        imp: copy::<T> as *const () as usize,
    });
    define::<T>(name, "NSObject", methods, vec![]);
}

#[derive(Default)]
pub struct Slots {
    class: &'static str,
    max: usize,
    items: Vec<Obj>,
}

impl Clone for Slots {
    fn clone(&self) -> Slots {
        Slots {
            items: self
                .items
                .iter()
                .map(|o| unsafe { Obj(msg!(o.0, "copyWithZone:", (usize) -> Id, 0)) })
                .collect(),
            ..*self
        }
    }
}

unsafe fn slots(c: &'static str, max: usize) -> Obj {
    Obj(make(
        "YXMetalSlots",
        Slots {
            class: c,
            max,
            items: vec![],
        },
    ))
}

unsafe fn slot<T>(object: &Obj, i: usize) -> *const T {
    if object.0 == 0 {
        return std::ptr::null();
    }
    (&(*data_of::<Slots>(object.0)).items)
        .get(i)
        .filter(|o| o.0 != 0)
        .map_or(std::ptr::null(), |o| data_of::<T>(o.0))
}

unsafe fn deep(object: &Obj) -> Obj {
    if object.0 == 0 {
        Obj(0)
    } else {
        Obj(make("YXMetalSlots", (*data_of::<Slots>(object.0)).clone()))
    }
}

#[derive(Default, Clone)]
pub struct Attachment {
    pub tex: Obj,
    pub level: usize,
    pub slice: usize,
    pub plane: usize,
    pub resolve: Obj,
    pub rlevel: usize,
    pub rslice: usize,
    pub rplane: usize,
    pub load: usize,
    pub store: usize,
    pub options: usize,
    pub clear: [f64; 4],
    pub depth: f64,
    pub stencil: u32,
    pub filter: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Four([f64; 4]);

fn attachment() -> Vec<Method> {
    props!(Attachment {
        o tex "@" Id = "texture" "setTexture:";
        v level "Q" usize = "level" "setLevel:";
        v slice "Q" usize = "slice" "setSlice:";
        v plane "Q" usize = "depthPlane" "setDepthPlane:";
        o resolve "@" Id = "resolveTexture" "setResolveTexture:";
        v rlevel "Q" usize = "resolveLevel" "setResolveLevel:";
        v rslice "Q" usize = "resolveSlice" "setResolveSlice:";
        v rplane "Q" usize = "resolveDepthPlane" "setResolveDepthPlane:";
        v load "Q" usize = "loadAction" "setLoadAction:";
        v store "Q" usize = "storeAction" "setStoreAction:";
        v options "Q" usize = "storeActionOptions" "setStoreActionOptions:";
    })
}

#[derive(Default)]
pub struct Pass {
    pub colors: Obj,
    pub depth: Obj,
    pub stencil: Obj,
    pub visible: Obj,
    pub layers: usize,
    pub width: usize,
    pub height: usize,
    pub samples: usize,
}

impl Clone for Pass {
    fn clone(&self) -> Pass {
        unsafe {
            let c = |object: &Obj| {
                if object.0 == 0 {
                    Obj(0)
                } else {
                    Obj(msg!(object.0, "copyWithZone:", (usize) -> Id, 0))
                }
            };
            Pass {
                colors: deep(&self.colors),
                depth: c(&self.depth),
                stencil: c(&self.stencil),
                visible: self.visible.clone(),
                ..*self
            }
        }
    }
}

impl Pass {
    pub unsafe fn color(&self, i: usize) -> *const Attachment {
        slot(&self.colors, i)
    }

    pub unsafe fn one(object: &Obj) -> *const Attachment {
        if object.0 == 0 {
            std::ptr::null()
        } else {
            data_of(object.0)
        }
    }
}

#[derive(Clone)]
pub struct TexDesc {
    pub kind: usize,
    pub format: usize,
    pub width: usize,
    pub height: usize,
    pub depth: usize,
    pub levels: usize,
    pub samples: usize,
    pub layers: usize,
    pub cpu: usize,
    pub storage: usize,
    pub hazard: usize,
    pub usage: usize,
    pub swizzle: u32,
    pub tight: u8,
}

impl Default for TexDesc {
    fn default() -> Self {
        TexDesc {
            kind: 2,
            format: 70,
            width: 1,
            height: 1,
            depth: 1,
            levels: 1,
            samples: 1,
            layers: 1,
            cpu: 0,
            storage: 1,
            hazard: 0,
            usage: 1,
            swizzle: 0x05040302,
            tight: 1,
        }
    }
}

#[derive(Clone)]
pub struct SampDesc {
    pub min: usize,
    pub mag: usize,
    pub mip: usize,
    pub wrap_s: usize,
    pub wrap_t: usize,
    pub wrap_r: usize,
    pub aniso: usize,
    pub border: usize,
    pub normal: u8,
    pub lod: [f32; 2],
    pub average: u8,
    pub compare: usize,
    pub args: u8,
    pub label: Obj,
}

impl Default for SampDesc {
    fn default() -> Self {
        SampDesc {
            min: 0,
            mag: 0,
            mip: 0,
            wrap_s: 0,
            wrap_t: 0,
            wrap_r: 0,
            aniso: 1,
            border: 0,
            normal: 1,
            lod: [0.0, f32::MAX],
            average: 0,
            compare: 0,
            args: 0,
            label: Obj(0),
        }
    }
}

#[derive(Clone)]
pub struct Face {
    pub compare: usize,
    pub fail: usize,
    pub zfail: usize,
    pub pass: usize,
    pub read: u32,
    pub write: u32,
}

impl Default for Face {
    fn default() -> Self {
        Face {
            compare: 7,
            fail: 0,
            zfail: 0,
            pass: 0,
            read: !0,
            write: !0,
        }
    }
}

#[derive(Clone)]
pub struct DepthDesc {
    pub compare: usize,
    pub write: u8,
    pub front: Obj,
    pub back: Obj,
    pub label: Obj,
}

impl Default for DepthDesc {
    fn default() -> Self {
        unsafe {
            DepthDesc {
                compare: 7,
                write: 0,
                front: Obj(create(class("MTLStencilDescriptor"))),
                back: Obj(create(class("MTLStencilDescriptor"))),
                label: Obj(0),
            }
        }
    }
}

#[derive(Clone)]
pub struct Blend {
    pub format: usize,
    pub on: u8,
    pub src: usize,
    pub dst: usize,
    pub op: usize,
    pub asrc: usize,
    pub adst: usize,
    pub aop: usize,
    pub mask: usize,
}

impl Default for Blend {
    fn default() -> Self {
        Blend {
            format: 0,
            on: 0,
            src: 1,
            dst: 0,
            op: 0,
            asrc: 1,
            adst: 0,
            aop: 0,
            mask: 15,
        }
    }
}

#[derive(Default, Clone)]
pub struct Attr {
    pub format: usize,
    pub offset: usize,
    pub buffer: usize,
}

#[derive(Clone)]
pub struct Stream {
    pub stride: usize,
    pub step: usize,
    pub rate: usize,
}

impl Default for Stream {
    fn default() -> Self {
        Stream {
            stride: 0,
            step: 1,
            rate: 1,
        }
    }
}

#[derive(Default)]
pub struct VertexDesc {
    attrs: Obj,
    streams: Obj,
}

impl Clone for VertexDesc {
    fn clone(&self) -> Self {
        unsafe {
            VertexDesc {
                attrs: deep(&self.attrs),
                streams: deep(&self.streams),
            }
        }
    }
}

impl VertexDesc {
    pub unsafe fn attr(&self, i: usize) -> *const Attr {
        slot(&self.attrs, i)
    }

    pub unsafe fn stream(&self, i: usize) -> *const Stream {
        slot(&self.streams, i)
    }
}

#[derive(Clone)]
pub struct PipeDesc {
    pub label: Obj,
    pub vertex: Obj,
    pub fragment: Obj,
    pub input: Obj,
    pub samples: usize,
    pub a2c: u8,
    pub a2one: u8,
    pub raster: u8,
    pub depth: usize,
    pub stencil: usize,
    pub topology: usize,
    pub icb: u8,
    pub amplify: usize,
    pub archives: Obj,
    pub colors: Colors,
    vbuf: Obj,
    fbuf: Obj,
}

pub struct Colors(pub Obj);

impl Clone for Colors {
    fn clone(&self) -> Self {
        unsafe { Colors(deep(&self.0)) }
    }
}

impl Default for PipeDesc {
    fn default() -> Self {
        PipeDesc {
            label: Obj(0),
            vertex: Obj(0),
            fragment: Obj(0),
            input: Obj(0),
            samples: 1,
            a2c: 0,
            a2one: 0,
            raster: 1,
            depth: 0,
            stencil: 0,
            topology: 0,
            icb: 0,
            amplify: 1,
            archives: Obj(0),
            colors: Colors(Obj(0)),
            vbuf: Obj(0),
            fbuf: Obj(0),
        }
    }
}

impl PipeDesc {
    pub unsafe fn color(&self, i: usize) -> *const Blend {
        slot(&self.colors.0, i)
    }
}

#[derive(Default, Clone)]
pub struct CompDesc {
    pub label: Obj,
    pub function: Obj,
    pub multiple: u8,
    pub max: usize,
    pub icb: u8,
    bufs: Obj,
}

#[derive(Default, Clone)]
pub struct Mutability {
    how: usize,
}

#[derive(Default, Clone)]
pub struct CompileOptions {
    fast: u8,
    version: usize,
    macros: Obj,
    invariance: u8,
}

#[derive(Default, Clone)]
pub struct HeapDesc {
    pub size: usize,
    pub storage: usize,
    pub cpu: usize,
    pub hazard: usize,
    pub kind: usize,
}

#[derive(Default, Clone)]
pub struct CmdDesc {
    pub retained: u8,
    pub errors: usize,
}

#[derive(Default, Clone)]
pub struct DispatchPass {
    pub kind: usize,
}

#[derive(Default, Clone)]
pub struct CaptureDesc {
    object: Obj,
    to: usize,
    url: Obj,
}

#[derive(Default, Clone)]
pub struct Constants(pub Vec<(u32, String, Vec<u8>)>);

fn data_size(t: usize) -> usize {
    let v = |b: usize, s: usize| (t - b + 1) * s;
    match t {
        3..=6 => v(3, 4),
        16..=19 => v(16, 2),
        29..=32 => v(29, 4),
        33..=36 => v(33, 4),
        37..=40 => v(37, 2),
        41..=44 => v(41, 2),
        45..=48 => v(45, 1),
        49..=52 => v(49, 1),
        53..=56 => v(53, 1),
        _ => 0,
    }
}

macro_rules! lazy {
    ($t:ty, $f:ident, $sel:literal, $make:expr) => {{
        unsafe extern "C" fn g(me: Id, _: Sel) -> Id {
            let d = data_of::<$t>(me);
            if (*d).$f.0 == 0 {
                (*d).$f = $make;
            }
            (*d).$f.0
        }
        Method {
            sel: $sel,
            enc: "@@:",
            imp: g as *const () as usize,
        }
    }};
}

crate::classes! {
    class YXMetalSlots: NSObject [Slots] {
        - "objectAtIndexedSubscript:" "@@:Q"
        fn(me: Id, s: Sel, i: usize) -> Id {
            let slots = &mut *data_of::<Slots>(me);
            if i >= slots.max {
                return 0;
            }
            if slots.items.len() <= i {
                slots.items.resize_with(i + 1, Obj::default);
            }
            if slots.items[i].0 == 0 {
                slots.items[i] = Obj(create(class(slots.class)));
            }
            slots.items[i].0
        }

        - "setObject:atIndexedSubscript:" "v@:@Q"
        fn(me: Id, s: Sel, o: Id, i: usize) {
            let slots = &mut *data_of::<Slots>(me);
            if i >= slots.max {
                return;
            }
            if slots.items.len() <= i {
                slots.items.resize_with(i + 1, Obj::default);
            }
            slots.items[i] = Obj(if o == 0 {
                0
            } else {
                msg!(o, "copyWithZone:", (usize) -> Id, 0)
            });
        }
    }

    class MTLFunctionConstantValues: NSObject [Constants] {
        - "setConstantValue:type:atIndex:" "v@:^vQQ"
        fn(me: Id, s: Sel, p: usize, t: usize, i: usize) {
            let n = data_size(t);
            if n == 0 {
                once!("function constant of the unknown type {t}");
                return;
            }
            let d = &mut (*data_of::<Constants>(me)).0;
            d.retain(|x| x.0 != i as u32);
            d.push((
                i as u32,
                String::new(),
                std::slice::from_raw_parts(p as *const u8, n).to_vec(),
            ));
        }

        - "setConstantValue:type:withName:" "v@:^vQ@"
        fn(me: Id, s: Sel, p: usize, t: usize, name: Id) {
            let n = data_size(t);
            if n == 0 {
                once!("function constant of the unknown type {t}");
                return;
            }
            let name = text(name);
            let d = &mut (*data_of::<Constants>(me)).0;
            d.retain(|x| x.1 != name);
            d.push((
                !0,
                name,
                std::slice::from_raw_parts(p as *const u8, n).to_vec(),
            ));
        }

        - "setConstantValues:type:withRange:" "v@:^vQ{_NSRange=QQ}"
        fn(me: Id, s: Sel, p: usize, t: usize, r: Range) {
            let n = data_size(t);
            for k in 0..r.count {
                msg!(
                    me,
                    "setConstantValue:type:atIndex:",
                    (usize, usize, usize) -> (),
                    p + k * n,
                    t,
                    r.at + k
                );
            }
        }

        - "reset" "v@:"
        fn(me: Id, s: Sel) {
            (*data_of::<Constants>(me)).0.clear();
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            make("MTLFunctionConstantValues", (*data_of::<Constants>(me)).clone())
        }
    }

    class MTLSharedEventListener: NSObject [()] {}
}

pub fn setup() {
    register();
    let mut methods = attachment();
    methods.push(clear_get());
    methods.push(clear_set());
    data::<Attachment>("MTLRenderPassColorAttachmentDescriptor", methods);
    let mut m = attachment();
    m.extend(props!(Attachment {
        v depth "d" f64 = "clearDepth" "setClearDepth:";
        v filter "Q" usize = "depthResolveFilter" "setDepthResolveFilter:";
    }));
    data::<Attachment>("MTLRenderPassDepthAttachmentDescriptor", m);
    let mut m = attachment();
    m.extend(props!(Attachment {
        v stencil "I" u32 = "clearStencil" "setClearStencil:";
        v filter "Q" usize = "stencilResolveFilter" "setStencilResolveFilter:";
    }));
    data::<Attachment>("MTLRenderPassStencilAttachmentDescriptor", m);
    let mut m = props!(Pass {
        o visible "@" Id = "visibilityResultBuffer" "setVisibilityResultBuffer:";
        v layers "Q" usize = "renderTargetArrayLength" "setRenderTargetArrayLength:";
        v width "Q" usize = "renderTargetWidth" "setRenderTargetWidth:";
        v height "Q" usize = "renderTargetHeight" "setRenderTargetHeight:";
        v samples "Q" usize = "defaultRasterSampleCount" "setDefaultRasterSampleCount:";
        o depth "@" Id = "" "setDepthAttachment:";
        o stencil "@" Id = "" "setStencilAttachment:";
    });
    m.retain(|m| !m.sel.is_empty());
    m.push(lazy!(
        Pass,
        colors,
        "colorAttachments",
        slots("MTLRenderPassColorAttachmentDescriptor", 8)
    ));
    m.push(lazy!(Pass, depth, "depthAttachment", {
        let o = create(class("MTLRenderPassDepthAttachmentDescriptor"));
        (*data_of::<Attachment>(o)).depth = 1.0;
        Obj(o)
    }));
    m.push(lazy!(
        Pass,
        stencil,
        "stencilAttachment",
        Obj(create(class("MTLRenderPassStencilAttachmentDescriptor")))
    ));
    data::<Pass>("MTLRenderPassDescriptor", m);
    {
        unsafe extern "C" fn new(_: Id, _: Sel) -> Id {
            objc_autorelease(create(class("MTLRenderPassDescriptor")))
        }
        add_methods(
            "MTLRenderPassDescriptor",
            vec![],
            vec![Method {
                sel: "renderPassDescriptor",
                enc: "@@:",
                imp: new as *const () as usize,
            }],
        );
    }

    data::<TexDesc>(
        "MTLTextureDescriptor",
        props!(TexDesc {
            v kind "Q" usize = "textureType" "setTextureType:";
            v format "Q" usize = "pixelFormat" "setPixelFormat:";
            v width "Q" usize = "width" "setWidth:";
            v height "Q" usize = "height" "setHeight:";
            v depth "Q" usize = "depth" "setDepth:";
            v levels "Q" usize = "mipmapLevelCount" "setMipmapLevelCount:";
            v samples "Q" usize = "sampleCount" "setSampleCount:";
            v layers "Q" usize = "arrayLength" "setArrayLength:";
            v cpu "Q" usize = "cpuCacheMode" "setCpuCacheMode:";
            v storage "Q" usize = "storageMode" "setStorageMode:";
            v hazard "Q" usize = "hazardTrackingMode" "setHazardTrackingMode:";
            v usage "Q" usize = "usage" "setUsage:";
            v swizzle "{?=CCCC}" u32 = "swizzle" "setSwizzle:";
            v tight "c" u8 = "allowGPUOptimizedContents" "setAllowGPUOptimizedContents:";
        }),
    );
    {
        unsafe extern "C" fn two(_: Id, _: Sel, f: usize, w: usize, h: usize, mips: u8) -> Id {
            let object = create(class("MTLTextureDescriptor"));
            let desc = &mut *data_of::<TexDesc>(object);
            desc.format = f;
            desc.width = w;
            desc.height = h;
            desc.levels = if mips != 0 { full_mips(w, h, 1) } else { 1 };
            objc_autorelease(object)
        }

        unsafe extern "C" fn cube(_: Id, _: Sel, f: usize, w: usize, mips: u8) -> Id {
            let o = two(0, 0, f, w, w, mips);
            (*data_of::<TexDesc>(o)).kind = 5;
            o
        }

        unsafe extern "C" fn buf(
            _: Id,
            _: Sel,
            f: usize,
            w: usize,
            opts: usize,
            usage: usize,
        ) -> Id {
            let o = two(0, 0, f, w, 1, 0);
            options(o, 0, opts);
            let desc = &mut *data_of::<TexDesc>(o);
            desc.kind = 9;
            desc.usage = usage;
            o
        }

        unsafe extern "C" fn options(me: Id, _: Sel, o: usize) {
            let desc = &mut *data_of::<TexDesc>(me);
            desc.cpu = o & 15;
            desc.storage = o >> 4 & 15;
            desc.hazard = o >> 8 & 3;
        }

        unsafe extern "C" fn get(me: Id, _: Sel) -> usize {
            let d = &*data_of::<TexDesc>(me);
            d.cpu | d.storage << 4 | d.hazard << 8
        }
        add_methods(
            "MTLTextureDescriptor",
            vec![
                Method {
                    sel: "setResourceOptions:",
                    enc: "v@:Q",
                    imp: options as *const () as usize,
                },
                Method {
                    sel: "resourceOptions",
                    enc: "Q@:",
                    imp: get as *const () as usize,
                },
            ],
            vec![
                Method {
                    sel: "texture2DDescriptorWithPixelFormat:width:height:mipmapped:",
                    enc: "@@:QQQc",
                    imp: two as *const () as usize,
                },
                Method {
                    sel: "textureCubeDescriptorWithPixelFormat:size:mipmapped:",
                    enc: "@@:QQc",
                    imp: cube as *const () as usize,
                },
                Method {
                    sel: "textureBufferDescriptorWithPixelFormat:width:resourceOptions:usage:",
                    enc: "@@:QQQQ",
                    imp: buf as *const () as usize,
                },
            ],
        );
    }
    let mut m = props!(SampDesc {
        v min "Q" usize = "minFilter" "setMinFilter:";
        v mag "Q" usize = "magFilter" "setMagFilter:";
        v mip "Q" usize = "mipFilter" "setMipFilter:";
        v wrap_s "Q" usize = "sAddressMode" "setSAddressMode:";
        v wrap_t "Q" usize = "tAddressMode" "setTAddressMode:";
        v wrap_r "Q" usize = "rAddressMode" "setRAddressMode:";
        v aniso "Q" usize = "maxAnisotropy" "setMaxAnisotropy:";
        v border "Q" usize = "borderColor" "setBorderColor:";
        v normal "c" u8 = "normalizedCoordinates" "setNormalizedCoordinates:";
        v average "c" u8 = "lodAverage" "setLodAverage:";
        v compare "Q" usize = "compareFunction" "setCompareFunction:";
        v args "c" u8 = "supportArgumentBuffers" "setSupportArgumentBuffers:";
        c label "@" Id = "label" "setLabel:";
    });

    macro_rules! lod {
        ($g:literal $s:literal $i:literal) => {{
            unsafe extern "C" fn g(me: Id, _: Sel) -> f32 {
                (*data_of::<SampDesc>(me)).lod[$i]
            }

            unsafe extern "C" fn s(me: Id, _: Sel, v: f32) {
                (*data_of::<SampDesc>(me)).lod[$i] = v;
            }
            m.push(Method {
                sel: $g,
                enc: "f@:",
                imp: g as *const () as usize,
            });
            m.push(Method {
                sel: $s,
                enc: "v@:f",
                imp: s as *const () as usize,
            });
        }};
    }
    lod!("lodMinClamp" "setLodMinClamp:" 0);
    lod!("lodMaxClamp" "setLodMaxClamp:" 1);
    data::<SampDesc>("MTLSamplerDescriptor", m);
    data::<Face>(
        "MTLStencilDescriptor",
        props!(Face {
            v compare "Q" usize = "stencilCompareFunction" "setStencilCompareFunction:";
            v fail "Q" usize = "stencilFailureOperation" "setStencilFailureOperation:";
            v zfail "Q" usize = "depthFailureOperation" "setDepthFailureOperation:";
            v pass "Q" usize = "depthStencilPassOperation" "setDepthStencilPassOperation:";
            v read "I" u32 = "readMask" "setReadMask:";
            v write "I" u32 = "writeMask" "setWriteMask:";
        }),
    );
    data::<DepthDesc>(
        "MTLDepthStencilDescriptor",
        props!(DepthDesc {
            v compare "Q" usize = "depthCompareFunction" "setDepthCompareFunction:";
            v write "c" u8 = "isDepthWriteEnabled" "setDepthWriteEnabled:";
            o front "@" Id = "frontFaceStencil" "setFrontFaceStencil:";
            o back "@" Id = "backFaceStencil" "setBackFaceStencil:";
            c label "@" Id = "label" "setLabel:";
        }),
    );

    data::<Blend>(
        "MTLRenderPipelineColorAttachmentDescriptor",
        props!(Blend {
            v format "Q" usize = "pixelFormat" "setPixelFormat:";
            v on "c" u8 = "isBlendingEnabled" "setBlendingEnabled:";
            v src "Q" usize = "sourceRGBBlendFactor" "setSourceRGBBlendFactor:";
            v dst "Q" usize = "destinationRGBBlendFactor" "setDestinationRGBBlendFactor:";
            v op "Q" usize = "rgbBlendOperation" "setRgbBlendOperation:";
            v asrc "Q" usize = "sourceAlphaBlendFactor" "setSourceAlphaBlendFactor:";
            v adst "Q" usize = "destinationAlphaBlendFactor" "setDestinationAlphaBlendFactor:";
            v aop "Q" usize = "alphaBlendOperation" "setAlphaBlendOperation:";
            v mask "Q" usize = "writeMask" "setWriteMask:";
        }),
    );
    data::<Attr>(
        "MTLVertexAttributeDescriptor",
        props!(Attr {
            v format "Q" usize = "format" "setFormat:";
            v offset "Q" usize = "offset" "setOffset:";
            v buffer "Q" usize = "bufferIndex" "setBufferIndex:";
        }),
    );
    data::<Stream>(
        "MTLVertexBufferLayoutDescriptor",
        props!(Stream {
            v stride "Q" usize = "stride" "setStride:";
            v step "Q" usize = "stepFunction" "setStepFunction:";
            v rate "Q" usize = "stepRate" "setStepRate:";
        }),
    );

    unsafe extern "C" fn vd_new(_: Id, _: Sel) -> Id {
        objc_autorelease(create(class("MTLVertexDescriptor")))
    }

    unsafe extern "C" fn vd_reset(me: Id, _: Sel) {
        *data_of::<VertexDesc>(me) = VertexDesc::default();
    }
    data::<VertexDesc>(
        "MTLVertexDescriptor",
        vec![
            lazy!(
                VertexDesc,
                attrs,
                "attributes",
                slots("MTLVertexAttributeDescriptor", 31)
            ),
            lazy!(
                VertexDesc,
                streams,
                "layouts",
                slots("MTLVertexBufferLayoutDescriptor", 31)
            ),
            Method {
                sel: "reset",
                enc: "v@:",
                imp: vd_reset as *const () as usize,
            },
        ],
    );
    add_methods(
        "MTLVertexDescriptor",
        vec![],
        vec![Method {
            sel: "vertexDescriptor",
            enc: "@@:",
            imp: vd_new as *const () as usize,
        }],
    );
    data::<Mutability>(
        "MTLPipelineBufferDescriptor",
        props!(Mutability { v how "Q" usize = "mutability" "setMutability:"; }),
    );
    let mut m = props!(PipeDesc {
        c label "@" Id = "label" "setLabel:";
        o vertex "@" Id = "vertexFunction" "setVertexFunction:";
        o fragment "@" Id = "fragmentFunction" "setFragmentFunction:";
        c input "@" Id = "vertexDescriptor" "setVertexDescriptor:";
        v samples "Q" usize = "sampleCount" "setSampleCount:";
        v samples "Q" usize = "rasterSampleCount" "setRasterSampleCount:";
        v a2c "c" u8 = "isAlphaToCoverageEnabled" "setAlphaToCoverageEnabled:";
        v a2one "c" u8 = "isAlphaToOneEnabled" "setAlphaToOneEnabled:";
        v raster "c" u8 = "isRasterizationEnabled" "setRasterizationEnabled:";
        v depth "Q" usize = "depthAttachmentPixelFormat" "setDepthAttachmentPixelFormat:";
        v stencil "Q" usize = "stencilAttachmentPixelFormat" "setStencilAttachmentPixelFormat:";
        v topology "Q" usize = "inputPrimitiveTopology" "setInputPrimitiveTopology:";
        v icb "c" u8 = "supportIndirectCommandBuffers" "setSupportIndirectCommandBuffers:";
        v amplify "Q" usize = "maxVertexAmplificationCount" "setMaxVertexAmplificationCount:";
        c archives "@" Id = "binaryArchives" "setBinaryArchives:";
    });
    {
        unsafe extern "C" fn colors(me: Id, _: Sel) -> Id {
            let pipe_desc = data_of::<PipeDesc>(me);
            if (*pipe_desc).colors.0 .0 == 0 {
                (*pipe_desc).colors =
                    Colors(slots("MTLRenderPipelineColorAttachmentDescriptor", 8));
            }
            (*pipe_desc).colors.0 .0
        }
        m.push(Method {
            sel: "colorAttachments",
            enc: "@@:",
            imp: colors as *const () as usize,
        });

        unsafe extern "C" fn reset(me: Id, _: Sel) {
            *data_of::<PipeDesc>(me) = PipeDesc::default();
        }
        m.push(Method {
            sel: "reset",
            enc: "v@:",
            imp: reset as *const () as usize,
        });
    }
    m.push(lazy!(
        PipeDesc,
        vbuf,
        "vertexBuffers",
        slots("MTLPipelineBufferDescriptor", 31)
    ));
    m.push(lazy!(
        PipeDesc,
        fbuf,
        "fragmentBuffers",
        slots("MTLPipelineBufferDescriptor", 31)
    ));
    data::<PipeDesc>("MTLRenderPipelineDescriptor", m);
    let mut m = props!(CompDesc {
        c label "@" Id = "label" "setLabel:";
        o function "@" Id = "computeFunction" "setComputeFunction:";
        v multiple "c" u8 = "threadGroupSizeIsMultipleOfThreadExe\
        cutionWidth" "setThreadGroupSizeIsMultipleOfThread\
        ExecutionWidth:";
        v max "Q" usize = "maxTotalThreadsPerThreadgroup" "setMaxTotalThreadsPerThreadgroup:";
        v icb "c" u8 = "supportIndirectCommandBuffers" "setSupportIndirectCommandBuffers:";
    });
    m.push(lazy!(
        CompDesc,
        bufs,
        "buffers",
        slots("MTLPipelineBufferDescriptor", 31)
    ));
    data::<CompDesc>("MTLComputePipelineDescriptor", m);
    data::<CompileOptions>(
        "MTLCompileOptions",
        props!(CompileOptions {
            v fast "c" u8 = "fastMathEnabled" "setFastMathEnabled:";
            v version "Q" usize = "languageVersion" "setLanguageVersion:";
            c macros "@" Id = "preprocessorMacros" "setPreprocessorMacros:";
            v invariance "c" u8 = "preserveInvariance" "setPreserveInvariance:";
        }),
    );
    data::<HeapDesc>(
        "MTLHeapDescriptor",
        props!(HeapDesc {
            v size "Q" usize = "size" "setSize:";
            v storage "Q" usize = "storageMode" "setStorageMode:";
            v cpu "Q" usize = "cpuCacheMode" "setCpuCacheMode:";
            v hazard "Q" usize = "hazardTrackingMode" "setHazardTrackingMode:";
            v kind "q" usize = "type" "setType:";
        }),
    );
    data::<CmdDesc>(
        "MTLCommandBufferDescriptor",
        props!(CmdDesc {
            v retained "c" u8 = "retainedReferences" "setRetainedReferences:";
            v errors "Q" usize = "errorOptions" "setErrorOptions:";
        }),
    );
    data::<DispatchPass>(
        "MTLComputePassDescriptor",
        props!(DispatchPass { v kind "Q" usize = "dispatchType" "setDispatchType:"; }),
    );
    data::<DispatchPass>("MTLBlitPassDescriptor", vec![]);
    for name in ["MTLComputePassDescriptor", "MTLBlitPassDescriptor"] {
        unsafe extern "C" fn new(c: Id, _: Sel) -> Id {
            objc_autorelease(create(c))
        }
        add_methods(
            name,
            vec![],
            vec![Method {
                sel: if name == "MTLBlitPassDescriptor" {
                    "blitPassDescriptor"
                } else {
                    "computePassDescriptor"
                },
                enc: "@@:",
                imp: new as *const () as usize,
            }],
        );
    }
    data::<CaptureDesc>(
        "MTLCaptureDescriptor",
        props!(CaptureDesc {
            o object "@" Id = "captureObject" "setCaptureObject:";
            v to "q" usize = "destination" "setDestination:";
            c url "@" Id = "outputURL" "setOutputURL:";
        }),
    );
}

pub fn full_mips(w: usize, h: usize, d: usize) -> usize {
    w.max(h).max(d).max(1).ilog2() as usize + 1
}

fn clear_get() -> Method {
    unsafe extern "C" fn f(me: Id, _: Sel) -> Four {
        Four((*data_of::<Attachment>(me)).clear)
    }
    Method {
        sel: "clearColor",
        enc: "{?=dddd}@:",
        imp: f as *const () as usize,
    }
}

fn clear_set() -> Method {
    unsafe extern "C" fn f(me: Id, _: Sel, v: Four) {
        (*data_of::<Attachment>(me)).clear = v.0;
    }
    Method {
        sel: "setClearColor:",
        enc: "v@:{?=dddd}",
        imp: f as *const () as usize,
    }
}
