use super::desc::TexDesc;
use super::*;

pub const GENERAL: u32 = 1;
const COLOR_TARGET: u32 = 2;
const DEPTH_TARGET: u32 = 3;
const SAMPLED: u32 = 5;
const COPIED_FROM: u32 = 6;
const COPIED_TO: u32 = 7;

const NVIDIA: u32 = 0x10de;

const SHADER_WRITE: usize = 2;
const RENDER_TARGET: usize = 4;
const SHADER_ATOMIC: usize = 0x20;
const KIND_3D: usize = 7;

pub fn wanted(vendor: u32) -> bool {
    match std::env::var("YX_LAYOUTS").as_deref() {
        Ok("on") => true,
        Ok("off") => false,
        _ => vendor != NVIDIA,
    }
}

#[derive(Default)]
pub struct Track {
    pub wrote: u64,
    pub by: u8,
    pub settled: u8,
    pub read: [u64; 5],
    pub swap: usize,
    pub layout: u32,
    image: Handle,
    aspect: u32,
    changes: bool,
    mixed: AtomicBool,
}

impl Track {
    pub fn new(image: Handle, aspect: u32, desc: &TexDesc, swap: usize) -> *mut Track {
        let only_drawn_and_read =
            desc.usage & RENDER_TARGET != 0 && desc.usage & (SHADER_WRITE | SHADER_ATOMIC) == 0;
        let whole = desc.levels == 1 && desc.kind != KIND_3D;
        Box::into_raw(Box::new(Track {
            swap,
            layout: GENERAL,
            image,
            aspect,
            changes: gpu().has.layouts && only_drawn_and_read && whole,
            ..Default::default()
        }))
    }

    fn one_of(&self, layout: u32) -> u32 {
        if self.changes && !self.mixed.load(Relaxed) {
            layout
        } else {
            GENERAL
        }
    }

    pub fn target(&self) -> u32 {
        self.one_of(if self.aspect == 1 {
            COLOR_TARGET
        } else {
            DEPTH_TARGET
        })
    }

    pub fn sampled(&self) -> u32 {
        self.one_of(SAMPLED)
    }

    pub fn copied(&self, write: bool) -> u32 {
        self.one_of(if write { COPIED_TO } else { COPIED_FROM })
    }

    pub fn read_while_drawn_on(&self) -> bool {
        self.changes && self.mixed.load(Relaxed)
    }

    fn mix(&self) {
        if !self.mixed.swap(true, Relaxed) {
            once!("a picture is read while it is drawn on");
        }
    }

    pub unsafe fn change(&mut self, commands: usize, to: u32, from_stages: u64, to_stages: u64) {
        if self.layout != to {
            let (image, aspect) = (self.image, self.aspect);
            sync::layout(
                commands,
                image,
                aspect,
                self.layout,
                to,
                from_stages,
                to_stages,
            );
            self.layout = to;
        }
    }

    pub fn turn(&self, to: u32, from: [u64; 2], onto: [u64; 2]) -> vk::ImageMemoryBarrier2 {
        vk::ImageMemoryBarrier2 {
            src: from[0],
            src_access: from[1],
            dst: onto[0],
            dst_access: onto[1],
            old: self.layout,
            new: to,
            src_family: !0,
            dst_family: !0,
            image: self.image,
            range: sync::whole(self.aspect),
            ..Default::default()
        }
    }
}

pub unsafe fn sampled(track: *mut Track) -> u32 {
    if track.is_null() {
        GENERAL
    } else {
        (*track).sampled()
    }
}

#[derive(Clone, Copy)]
pub struct Use {
    pub track: *mut Track,
    pub read: u8,
    pub write: u8,
    pub enter: u32,
    pub leave: u32,
}

impl Use {
    pub unsafe fn also(&mut self, layout: u32) {
        if self.leave != layout {
            (*self.track).mix();
        }
    }

    pub unsafe fn also_copied(&mut self, layout: u32, commands: usize) {
        const COPIES: u64 = 0x1000;
        if self.leave != layout && self.leave != GENERAL {
            let track = &*self.track;
            let (image, aspect) = (track.image, track.aspect);
            sync::layout(
                commands, image, aspect, self.leave, GENERAL, COPIES, COPIES,
            );
            self.leave = GENERAL;
        }
    }
}
