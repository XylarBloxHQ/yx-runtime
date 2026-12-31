use super::live;
use super::render::{self, NOT_NEEDED};
use super::resource::Tex;
use super::*;

const SHADERS: &str = include_str!("finish.metal");
const TRIANGLES: usize = 3;
const LOAD: usize = 1;

struct Tools {
    format: usize,
    enlarge: Id,
    write: Id,
}

static TOOLS: Mutex<Vec<Tools>> = Mutex::new(vec![]);

unsafe fn library() -> Id {
    static LIBRARY: OnceLock<Id> = OnceLock::new();
    *LIBRARY.get_or_init(|| shader::from_text(SHADERS, std::ptr::null_mut()))
}

unsafe fn smooth() -> Id {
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

unsafe fn pipeline(fragment: &str, format: usize, see_through: bool) -> Id {
    const ZERO: usize = 0;
    const ONE: usize = 1;
    const ALPHA: usize = 4;
    const REST: usize = 5;
    let desc = msg!(class("MTLRenderPipelineDescriptor"), "new", () -> Id);
    let function = |name: &str| msg!(library(), "newFunctionWithName:", (Id) -> Id, string(name));
    msg!(desc, "setVertexFunction:", (Id) -> (), objc_autorelease(function("whole_picture")));
    msg!(desc, "setFragmentFunction:", (Id) -> (), objc_autorelease(function(fragment)));
    let colors = msg!(desc, "colorAttachments", () -> Id);
    let color = msg!(colors, "objectAtIndexedSubscript:", (usize) -> Id, 0);
    msg!(color, "setPixelFormat:", (usize) -> (), format);
    if see_through {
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

unsafe fn tools(format: usize) -> (Id, Id) {
    let mut tools = TOOLS.lock().unwrap();
    if let Some(tools) = tools.iter().find(|tools| tools.format == format) {
        return (tools.enlarge, tools.write);
    }
    let made = Tools {
        format,
        enlarge: pipeline("enlarged", format, false),
        write: pipeline("written", format, true),
    };
    let both = (made.enlarge, made.write);
    tools.push(made);
    both
}

unsafe fn begin(command: Id, onto: Id, load: usize, pipeline: Id) -> Id {
    let pass = msg!(class("MTLRenderPassDescriptor"), "renderPassDescriptor", () -> Id);
    let colors = msg!(pass, "colorAttachments", () -> Id);
    let color = msg!(colors, "objectAtIndexedSubscript:", (usize) -> Id, 0);
    msg!(color, "setTexture:", (Id) -> (), onto);
    msg!(color, "setLoadAction:", (usize) -> (), load);
    msg!(color, "setStoreAction:", (usize) -> (), 1);
    let encoder = msg!(command, "renderCommandEncoderWithDescriptor:", (Id) -> Id, pass);
    msg!(encoder, "setRenderPipelineState:", (Id) -> (), pipeline);
    encoder
}

unsafe fn end(encoder: Id) {
    msg!(
        encoder,
        "drawPrimitives:vertexStart:vertexCount:",
        (usize, usize, usize) -> (),
        TRIANGLES,
        0,
        3
    );
    msg!(encoder, "endEncoding", () -> ());
}

unsafe fn give<T>(encoder: Id, value: &T) {
    msg!(
        encoder,
        "setFragmentBytes:length:atIndex:",
        (*const T, usize, usize) -> (),
        value,
        size_of::<T>(),
        0
    );
}

pub unsafe fn can_enlarge(format: usize) -> bool {
    pooled(|| tools(format)).0 != 0
}

pub unsafe fn enlarge(command: Id, from: Id, onto: Id) {
    let texture = &*data_of::<Tex>(from);
    let size = [texture.desc.width as f32, texture.desc.height as f32];
    let (enlarge, _) = tools(texture.desc.format);
    if enlarge == 0 {
        return;
    }
    let encoder = begin(command, onto, NOT_NEEDED, enlarge);
    msg!(encoder, "setFragmentTexture:atIndex:", (Id, usize) -> (), from, 0);
    msg!(
        encoder,
        "setFragmentSamplerState:atIndex:",
        (Id, usize) -> (),
        smooth(),
        0
    );
    give(encoder, &size);
    end(encoder);
}

const MOST_LETTERS: usize = 40;

#[repr(C)]
struct Words {
    cells: [f32; 2],
    letters: [[u32; 2]; MOST_LETTERS],
}

impl Words {
    fn new(lines: &[String]) -> Words {
        let columns = lines.iter().map(|line| line.len()).max().unwrap_or(0);
        let mut words = Words {
            cells: [columns as f32, lines.len() as f32],
            letters: [[0; 2]; MOST_LETTERS],
        };
        for (row, line) in lines.iter().enumerate() {
            for (column, letter) in line.chars().enumerate() {
                if let Some(place) = words.letters.get_mut(row * columns + column) {
                    *place = dots(letter);
                }
            }
        }
        words
    }
}

fn dots(letter: char) -> [u32; 2] {
    let mut dots = [0; 2];
    for (row, line) in crate::launcher::letter(letter).iter().enumerate() {
        for column in 0..5 {
            let index = row * 5 + column;
            dots[index / 20] |= ((line >> (4 - column) & 1) as u32) << (index % 20);
        }
    }
    dots
}

pub unsafe fn write(command: Id, onto: Id) {
    let Some(lines) = live::lines() else {
        return;
    };
    let texture = &*data_of::<Tex>(onto);
    let (_, write) = tools(texture.desc.format);
    if write == 0 {
        return;
    }
    let words = Words::new(&lines);
    let dot = (texture.desc.height as f64 / 540.0).round().max(1.0);
    let encoder = begin(command, onto, LOAD, write);
    let [columns, rows] = words.cells.map(|count| count as f64);
    let size = [(columns * 6.0 + 3.0) * dot, (rows * 9.0 + 2.0) * dot];
    let corner = 6.0 * dot;
    render::set_viewport(encoder, [corner, corner, size[0], size[1], 0.0, 1.0]);
    give(encoder, &words);
    end(encoder);
}
