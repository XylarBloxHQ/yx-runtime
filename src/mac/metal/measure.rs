use std::time::Instant;

use super::own::{self, Look};
use super::*;

const SHADERS: &str = include_str!("measure.metal");

const COLORS: usize = 70;
const LIGHT: usize = 115;
const WINDOW: usize = 80;
const DEPTH: usize = 252;
const MADE_AND_READ: usize = 5;

const SIZE: [usize; 2] = [1920, 1080];
const HALF: [usize; 2] = [SIZE[0] / 2, SIZE[1] / 2];
const GRAIN: [usize; 2] = [256, 256];
const SHADOW: [usize; 2] = [1024, 1024];

const HILLS: usize = 120;
const WINDOWS_OF_GLASS: usize = 6;
const CORNERS_OF_A_HILL: usize = 24 * 24 * 6;
const ONE_TRIANGLE: usize = 3;

const PICTURES_IN_A_ROUND: usize = 6;
const IN_FLIGHT: usize = 3;
const LEAST_ROUNDS: usize = 3;
const SECONDS: f64 = 0.7;

#[repr(C, align(16))]
struct Piece {
    place: [f32; 4],
    color: [f32; 4],
}

struct Scene {
    queue: Id,
    grain: Id,
    shadow: Id,
    light: Id,
    depth: Id,
    glow: Id,
    picture: Id,
    shade: Id,
    hill: Id,
    glass: Id,
    soften: Id,
    finish: Id,
    in_front: Id,
    behind: Id,
}

unsafe fn texture(format: usize, size: [usize; 2]) -> Id {
    const FOR_THE_CARD_ONLY: usize = 2;
    let desc = msg!(
        class("MTLTextureDescriptor"),
        "texture2DDescriptorWithPixelFormat:width:height:mipmapped:",
        (usize, usize, usize, u8) -> Id,
        format,
        size[0],
        size[1],
        0
    );
    msg!(desc, "setUsage:", (usize) -> (), MADE_AND_READ);
    msg!(desc, "setStorageMode:", (usize) -> (), FOR_THE_CARD_ONLY);
    msg!(device::object(), "newTextureWithDescriptor:", (Id) -> Id, desc)
}

unsafe fn nearer(write: bool) -> Id {
    const LESS: usize = 1;
    let desc = msg!(class("MTLDepthStencilDescriptor"), "new", () -> Id);
    msg!(desc, "setDepthCompareFunction:", (usize) -> (), LESS);
    msg!(desc, "setDepthWriteEnabled:", (u8) -> (), write as u8);
    msg!(device::object(), "newDepthStencilStateWithDescriptor:", (Id) -> Id, desc)
}

impl Scene {
    unsafe fn new() -> Option<Scene> {
        let library = own::library(SHADERS);
        if library == 0 {
            return None;
        }
        let pipeline = |vertex, fragment, color, depth, see_through| {
            let look = Look {
                vertex,
                fragment,
                color,
                depth,
                see_through,
            };
            own::pipeline(library, &look)
        };
        let whole = |fragment, color| pipeline("whole", Some(fragment), color, 0, false);
        let scene = Scene {
            queue: encode::new_queue(),
            grain: texture(COLORS, GRAIN),
            shadow: texture(DEPTH, SHADOW),
            light: texture(LIGHT, SIZE),
            depth: texture(DEPTH, SIZE),
            glow: texture(LIGHT, HALF),
            picture: texture(WINDOW, SIZE),
            shade: pipeline("hill", None, 0, DEPTH, false),
            hill: pipeline("hill", Some("lit"), LIGHT, DEPTH, false),
            glass: pipeline("hill", Some("lit"), LIGHT, DEPTH, true),
            soften: whole("soft", LIGHT),
            finish: whole("together", WINDOW),
            in_front: nearer(true),
            behind: nearer(false),
        };
        let paint = whole("grains", COLORS);
        let all = [
            scene.shade,
            scene.hill,
            scene.glass,
            scene.soften,
            scene.finish,
            paint,
        ];
        if all.contains(&0) {
            return None;
        }
        let command = scene.command();
        let encoder = own::begin(command, Some((scene.grain, own::LOAD_NOTHING)), None, paint);
        own::draw(encoder, ONE_TRIANGLE);
        own::end(encoder);
        msg!(command, "commit", () -> ());
        Some(scene)
    }

    unsafe fn command(&self) -> Id {
        msg!(self.queue, "commandBuffer", () -> Id)
    }

    unsafe fn hills(&self, encoder: Id) {
        msg!(encoder, "setDepthStencilState:", (Id) -> (), self.in_front);
        for index in 0..HILLS {
            let (column, row) = (index % 12, index / 12);
            let shade = 0.5 + (index % 7) as f32 * 0.07;
            own::give_corners(
                encoder,
                &Piece {
                    place: [
                        column as f32 / 6.0 - 0.95,
                        row as f32 / 5.0 - 0.9,
                        0.95 - index as f32 * 0.006,
                        0.42,
                    ],
                    color: [shade, 1.0 - shade * 0.5, 0.8, 1.0],
                },
            );
            own::draw(encoder, CORNERS_OF_A_HILL);
        }
    }

    unsafe fn glass(&self, encoder: Id) {
        msg!(encoder, "setRenderPipelineState:", (Id) -> (), self.glass);
        msg!(encoder, "setDepthStencilState:", (Id) -> (), self.behind);
        for index in 0..WINDOWS_OF_GLASS {
            let column = index as f32 / WINDOWS_OF_GLASS as f32;
            own::give_corners(
                encoder,
                &Piece {
                    place: [column * 1.6 - 0.7, 0.1, 0.12, 0.9],
                    color: [0.7, 0.8, 1.0, 0.3],
                },
            );
            own::draw(encoder, CORNERS_OF_A_HILL);
        }
    }

    unsafe fn draw(&self) -> Id {
        let command = self.command();
        let encoder = own::begin(command, None, Some((self.shadow, own::CLEAR)), self.shade);
        self.hills(encoder);
        own::end(encoder);

        let onto = Some((self.light, own::CLEAR));
        let encoder = own::begin(command, onto, Some((self.depth, own::CLEAR)), self.hill);
        own::read_from(encoder, &[self.grain, self.shadow]);
        self.hills(encoder);
        self.glass(encoder);
        own::end(encoder);

        let onto = Some((self.glow, own::LOAD_NOTHING));
        let encoder = own::begin(command, onto, None, self.soften);
        own::read_from(encoder, &[self.light]);
        own::give(encoder, &HALF.map(|side| side as f32));
        own::draw(encoder, ONE_TRIANGLE);
        own::end(encoder);

        let onto = Some((self.picture, own::LOAD_NOTHING));
        let encoder = own::begin(command, onto, None, self.finish);
        own::read_from(encoder, &[self.light, self.glow]);
        own::draw(encoder, ONE_TRIANGLE);
        own::end(encoder);
        msg!(command, "commit", () -> ());
        objc_retain(command)
    }

    unsafe fn round(&self) -> f64 {
        let mut flying = std::collections::VecDeque::new();
        let land = |command: Id| {
            msg!(command, "waitUntilCompleted", () -> ());
            objc_release(command);
        };
        let mut begun = Instant::now();
        for picture in 0..PICTURES_IN_A_ROUND + IN_FLIGHT {
            if flying.len() == IN_FLIGHT {
                land(flying.pop_front().unwrap());
            }
            if picture == IN_FLIGHT {
                begun = Instant::now();
            }
            flying.push_back(pooled(|| self.draw()));
        }
        while flying.len() > IN_FLIGHT - 1 {
            land(flying.pop_front().unwrap());
        }
        let time = begun.elapsed().as_secs_f64();
        flying.into_iter().for_each(land);
        time / PICTURES_IN_A_ROUND as f64
    }
}

pub fn milliseconds_for_a_picture() -> Option<f64> {
    unsafe {
        if device::device() == 0 {
            return None;
        }
        pooled(|| {
            let scene = Scene::new()?;
            scene.round();
            let begun = Instant::now();
            let mut best = f64::MAX;
            for round in 0.. {
                if round >= LEAST_ROUNDS && begun.elapsed().as_secs_f64() > SECONDS {
                    break;
                }
                best = best.min(scene.round());
            }
            Some(best * 1e3)
        })
    }
}
