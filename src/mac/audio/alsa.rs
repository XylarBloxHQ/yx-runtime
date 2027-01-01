use std::ffi::{c_char, CString};

use super::hal::{by_default, Device};
use super::stream::{Kind, Moved, Spec};
use crate::library::{c, library, symbol};
use crate::sys;

const GOES_ON: i32 = 1;

pub struct Sound {
    library: usize,
    stream: usize,
    rate: u64,
    frame: usize,
}

pub fn devices() -> Vec<Device> {
    let mut devices = vec![by_default("default", "ALSA default output", false)];
    let list = std::fs::read_to_string("/proc/asound/pcm").unwrap_or_default();
    if list.contains("capture") {
        let (name, title) = ("default microphone", "ALSA default microphone");
        devices.push(by_default(name, title, true));
    }
    devices
}

unsafe fn open(library: usize, name: &str, spec: &Spec, time: u32) -> Option<usize> {
    const TO_PLAY: i32 = 0;
    const TO_RECORD: i32 = 1;
    const TAKES_TURNS: i32 = 3;
    let format = match spec.kind {
        Kind::U8 => 1,
        Kind::S16 => 2,
        Kind::S24 => 32,
        Kind::S32 => 10,
        Kind::F32 => 14,
        Kind::F64 => 16,
    };
    let (mut stream, name) = (0usize, CString::new(name).ok()?);
    let opened = c!(
        symbol(library, "snd_pcm_open"),
        (*mut usize, *const c_char, i32, i32) -> i32,
        &mut stream,
        name.as_ptr(),
        if spec.input { TO_RECORD } else { TO_PLAY },
        0
    );
    if opened < 0 {
        return None;
    }
    let ready = c!(
        symbol(library, "snd_pcm_set_params"),
        (usize, i32, i32, u32, u32, i32, u32) -> i32,
        stream,
        format,
        TAKES_TURNS,
        spec.channels,
        spec.rate,
        1,
        time
    );
    if ready < 0 {
        c!(symbol(library, "snd_pcm_close"), (usize) -> i32, stream);
        return None;
    }
    Some(stream)
}

impl Sound {
    pub fn open(spec: &Spec, device: Option<&str>, _target: Option<u32>) -> Option<Sound> {
        let library = library("libasound.so.2");
        if library == 0 {
            return None;
        }
        let two_blocks = spec.block as u64 * 2_000_000 / spec.rate as u64;
        let other = (device.is_none() && sys::freebsd_below().is_some()).then_some("oss");
        let names = [device.or(Some("default")), other];
        let open = |name| unsafe { open(library, name, spec, two_blocks as u32) };
        Some(Sound {
            library,
            stream: names.into_iter().flatten().find_map(open)?,
            rate: spec.rate as u64,
            frame: spec.kind.size() * spec.channels as usize,
        })
    }

    pub fn nanoseconds_until_heard(&self) -> u64 {
        let mut frames = 0i64;
        let delay = symbol(self.library, "snd_pcm_delay");
        let result = unsafe { c!(delay, (usize, *mut i64) -> i32, self.stream, &mut frames) };
        if result < 0 {
            return 0;
        }
        frames.max(0) as u64 * 1_000_000_000 / self.rate
    }

    fn move_all(&self, name: &str, start: usize, size: usize) -> Moved {
        let step = symbol(self.library, name);
        let recover = symbol(self.library, "snd_pcm_recover");
        let (mut done, mut moved) = (0, Moved::InTime);
        while done < size {
            let result = unsafe {
                c!(
                    step,
                    (usize, usize, u64) -> i64,
                    self.stream,
                    start + done,
                    ((size - done) / self.frame) as u64
                )
            };
            if result >= 0 {
                done += result as usize * self.frame;
                continue;
            }
            moved = Moved::Late;
            let error = result as i32;
            if unsafe { c!(recover, (usize, i32, i32) -> i32, self.stream, error, GOES_ON) } < 0 {
                return Moved::Gone;
            }
        }
        moved
    }

    pub fn play(&mut self, block: &[u8]) -> Moved {
        self.move_all("snd_pcm_writei", block.as_ptr() as usize, block.len())
    }

    pub fn record(&mut self, block: &mut [u8]) -> Moved {
        self.move_all("snd_pcm_readi", block.as_mut_ptr() as usize, block.len())
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        let close = symbol(self.library, "snd_pcm_close");
        unsafe {
            c!(close, (usize) -> i32, self.stream);
        }
    }
}
