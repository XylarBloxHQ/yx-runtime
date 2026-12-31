use super::live;
use super::own::{self, Look};
use super::render::{self, NOT_NEEDED};
use super::resource::Tex;
use super::*;

const SHADERS: &str = include_str!("finish.metal");
const ONE_TRIANGLE: usize = 3;

struct Tools {
    format: usize,
    enlarge: Id,
    write: Id,
}

static TOOLS: Mutex<Vec<Tools>> = Mutex::new(vec![]);

unsafe fn library() -> Id {
    static LIBRARY: OnceLock<Id> = OnceLock::new();
    *LIBRARY.get_or_init(|| own::library(SHADERS))
}

unsafe fn tools(format: usize) -> (Id, Id) {
    let mut tools = TOOLS.lock().unwrap();
    if let Some(tools) = tools.iter().find(|tools| tools.format == format) {
        return (tools.enlarge, tools.write);
    }
    let pipeline = |fragment, see_through| {
        let look = Look {
            vertex: "whole_picture",
            fragment: Some(fragment),
            color: format,
            depth: 0,
            see_through,
        };
        own::pipeline(library(), &look)
    };
    let made = Tools {
        format,
        enlarge: pipeline("enlarged", false),
        write: pipeline("written", true),
    };
    let both = (made.enlarge, made.write);
    tools.push(made);
    both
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
    let encoder = own::begin(command, Some((onto, NOT_NEEDED)), None, enlarge);
    own::read_from(encoder, &[from]);
    own::give(encoder, &size);
    own::draw(encoder, ONE_TRIANGLE);
    own::end(encoder);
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
    let encoder = own::begin(command, Some((onto, own::LOAD)), None, write);
    let [columns, rows] = words.cells.map(|count| count as f64);
    let size = [(columns * 6.0 + 3.0) * dot, (rows * 9.0 + 2.0) * dot];
    let corner = 6.0 * dot;
    render::set_viewport(encoder, [corner, corner, size[0], size[1], 0.0, 1.0]);
    own::give(encoder, &words);
    own::draw(encoder, ONE_TRIANGLE);
    own::end(encoder);
}
