use super::*;

pub const LOAD_NOTHING: usize = 0;
pub const LOAD: usize = 1;
pub const CLEAR: usize = 2;

const KEEP: usize = 1;
const TRIANGLES: usize = 3;

pub struct Look<'a> {
    pub vertex: &'a str,
    pub fragment: Option<&'a str>,
    pub color: usize,
    pub depth: usize,
    pub see_through: bool,
}

pub unsafe fn library(text: &str) -> Id {
    shader::from_text(text, std::ptr::null_mut())
}

pub unsafe fn smooth() -> Id {
    static SAMPLER: OnceLock<Id> = OnceLock::new();
    *SAMPLER.get_or_init(|| {
        const LINEAR: usize = 1;
        let desc = msg!(class("MTLSamplerDescriptor"), "new", () -> Id);
        msg!(desc, "setMinFilter:", (usize) -> (), LINEAR);
        msg!(desc, "setMagFilter:", (usize) -> (), LINEAR);
        let sampler = msg!(device::object(), "newSamplerStateWithDescriptor:", (Id) -> Id, desc);
        objc_release(desc);
        sampler
    })
}

pub unsafe fn pipeline(library: Id, look: &Look) -> Id {
    const ZERO: usize = 0;
    const ONE: usize = 1;
    const ALPHA: usize = 4;
    const REST: usize = 5;
    let desc = msg!(class("MTLRenderPipelineDescriptor"), "new", () -> Id);
    let function = |name: &str| {
        let name = string(name);
        objc_autorelease(msg!(library, "newFunctionWithName:", (Id) -> Id, name))
    };
    msg!(desc, "setVertexFunction:", (Id) -> (), function(look.vertex));
    if let Some(fragment) = look.fragment {
        msg!(desc, "setFragmentFunction:", (Id) -> (), function(fragment));
    }
    msg!(desc, "setDepthAttachmentPixelFormat:", (usize) -> (), look.depth);
    let colors = msg!(desc, "colorAttachments", () -> Id);
    let color = msg!(colors, "objectAtIndexedSubscript:", (usize) -> Id, 0);
    msg!(color, "setPixelFormat:", (usize) -> (), look.color);
    if look.see_through {
        msg!(color, "setBlendingEnabled:", (u8) -> (), 1);
        msg!(color, "setSourceRGBBlendFactor:", (usize) -> (), ALPHA);
        msg!(color, "setDestinationRGBBlendFactor:", (usize) -> (), REST);
        msg!(color, "setSourceAlphaBlendFactor:", (usize) -> (), ZERO);
        msg!(color, "setDestinationAlphaBlendFactor:", (usize) -> (), ONE);
    }
    let mut error = 0;
    let pipeline = msg!(
        device::object(),
        "newRenderPipelineStateWithDescriptor:error:",
        (Id, *mut Id) -> Id,
        desc,
        &mut error
    );
    objc_release(desc);
    pipeline
}

unsafe fn attach(place: Id, texture: Id, load: usize) {
    msg!(place, "setTexture:", (Id) -> (), texture);
    msg!(place, "setLoadAction:", (usize) -> (), load);
    msg!(place, "setStoreAction:", (usize) -> (), KEEP);
}

pub unsafe fn begin(
    command: Id,
    color: Option<(Id, usize)>,
    depth: Option<(Id, usize)>,
    pipeline: Id,
) -> Id {
    let pass = msg!(class("MTLRenderPassDescriptor"), "renderPassDescriptor", () -> Id);
    if let Some((texture, load)) = color {
        let colors = msg!(pass, "colorAttachments", () -> Id);
        let place = msg!(colors, "objectAtIndexedSubscript:", (usize) -> Id, 0);
        attach(place, texture, load);
    }
    if let Some((texture, load)) = depth {
        attach(msg!(pass, "depthAttachment", () -> Id), texture, load);
    }
    let encoder = msg!(command, "renderCommandEncoderWithDescriptor:", (Id) -> Id, pass);
    msg!(encoder, "setRenderPipelineState:", (Id) -> (), pipeline);
    encoder
}

pub unsafe fn draw(encoder: Id, corners: usize) {
    msg!(
        encoder,
        "drawPrimitives:vertexStart:vertexCount:",
        (usize, usize, usize) -> (),
        TRIANGLES,
        0,
        corners
    );
}

pub unsafe fn end(encoder: Id) {
    msg!(encoder, "endEncoding", () -> ());
}

pub unsafe fn read_from(encoder: Id, textures: &[Id]) {
    for (index, texture) in textures.iter().enumerate() {
        msg!(encoder, "setFragmentTexture:atIndex:", (Id, usize) -> (), *texture, index);
    }
    msg!(encoder, "setFragmentSamplerState:atIndex:", (Id, usize) -> (), smooth(), 0);
}

pub unsafe fn give<T>(encoder: Id, value: &T) {
    msg!(
        encoder,
        "setFragmentBytes:length:atIndex:",
        (*const T, usize, usize) -> (),
        value,
        size_of::<T>(),
        0
    );
}

pub unsafe fn give_corners<T>(encoder: Id, value: &T) {
    msg!(
        encoder,
        "setVertexBytes:length:atIndex:",
        (*const T, usize, usize) -> (),
        value,
        size_of::<T>(),
        0
    );
}
