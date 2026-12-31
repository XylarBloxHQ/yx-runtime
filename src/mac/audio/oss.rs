use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::sync::Mutex;

use super::hal::{by_default, Device};
use super::stream::{Kind, Moved, Spec};
use crate::sys;

const USUAL: &str = "/dev/dsp";

const GIVES: u64 = 0x4000_0000;
const TAKES: u64 = 0x8000_0000;
const NUMBER: u64 = 4 << 16;

const fn request(kind: u64, number: u64) -> u64 {
    kind | (b'P' as u64) << 8 | number
}

const SET_RATE: u64 = request(GIVES | TAKES | NUMBER, 2);
const SET_FORMAT: u64 = request(GIVES | TAKES | NUMBER, 5);
const SET_CHANNELS: u64 = request(GIVES | TAKES | NUMBER, 6);
const SET_PARTS: u64 = request(GIVES | TAKES | NUMBER, 10);
const BYTES_UNTIL_HEARD: u64 = request(GIVES | NUMBER, 23);
const ERRORS: u64 = request(GIVES | (size_of::<Errors>() as u64) << 16, 25);

const WHOLE_32_BITS: i32 = 0x1000;

#[repr(C)]
#[derive(Default)]
struct Errors {
    late_to_play: i32,
    late_to_record: i32,
    adjusted: [u32; 2],
    counts: [i32; 4],
    details: [i64; 2],
    rest: [i32; 16],
}

#[derive(Debug, PartialEq)]
struct Found {
    file: String,
    title: String,
    plays: bool,
    records: bool,
    is_usual: bool,
}

pub struct Sound {
    file: File,
    bytes_a_second: u64,
    changes_floats: Option<Kind>,
    numbers: Vec<u8>,
}

fn format(kind: Kind) -> Option<i32> {
    match kind {
        Kind::U8 => Some(8),
        Kind::S16 => Some(0x10),
        Kind::S24 => Some(0x1_0000),
        Kind::S32 => Some(WHOLE_32_BITS),
        Kind::F32 => Some(0x1000_0000),
        Kind::F64 => None,
    }
}

fn found(list: &str) -> Vec<Found> {
    let device = |line: &str| {
        let (name, rest) = line.split_once(": <")?;
        let file = match name.strip_prefix("pcm") {
            Some(unit) => format!("{USUAL}{unit}"),
            None => format!("/dev/{name}"),
        };
        let (title, rest) = rest.rsplit_once("> (")?;
        let (ways, rest) = rest.split_once(')')?;
        Some(Found {
            is_usual: file == USUAL || rest.contains("default"),
            file,
            title: title.into(),
            plays: ways.contains("play"),
            records: ways.contains("rec"),
        })
    };
    list.lines().filter_map(device).collect()
}

fn installed() -> Vec<Found> {
    let mut found = found(&fs::read_to_string("/dev/sndstat").unwrap_or_default());
    let replaces_the_usual_one = |device: &Found| device.file == USUAL;
    if found.iter().any(replaces_the_usual_one) {
        for device in &mut found {
            device.is_usual = replaces_the_usual_one(device);
        }
    }
    found
}

static FILES: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn number_of(file: &str) -> u32 {
    let mut files = FILES.lock().unwrap();
    let known = files.iter().position(|known| known == file);
    known.unwrap_or_else(|| {
        files.push(file.into());
        files.len() - 1
    }) as u32
}

fn file_of(number: u32) -> Option<String> {
    FILES.lock().unwrap().get(number as usize).cloned()
}

pub fn devices() -> Vec<Device> {
    let mut found = installed();
    found.sort_by_key(|device| !device.is_usual);
    let mut devices = vec![];
    for input in [false, true] {
        let fits = |device: &&Found| if input { device.records } else { device.plays };
        for device in found.iter().filter(fits) {
            let end = if input { "in" } else { "out" };
            let name = format!("{} {end}", device.file);
            let mut listed = by_default(&name, &device.title, input);
            listed.serial = number_of(&device.file);
            devices.push(listed);
        }
    }
    if !devices.iter().any(|device| !device.input) {
        devices.insert(0, by_default("default", "Default output", false));
    }
    devices
}

fn usual(input: bool) -> String {
    let found = installed();
    let fits = |device: &Found| if input { device.records } else { device.plays };
    if found.iter().any(|device| device.is_usual && fits(device)) {
        return USUAL.into();
    }
    let other = found.iter().find(|device| fits(device));
    other.map_or(USUAL.into(), |device| device.file.clone())
}

fn ask(file: &File, request: u64, value: i32) -> Option<i32> {
    let mut value = value;
    let result = unsafe { sys::ioctl(file.as_raw_fd(), request, &mut value as *mut i32) };
    (result >= 0).then_some(value)
}

fn parts(block: usize) -> i32 {
    const LEAST: u32 = 7;
    let part = (block as u32 / 2).max(1).ilog2().max(LEAST);
    let count = (2 * block).div_ceil(1 << part).max(2) as i32;
    count << 16 | part as i32
}

fn scaled(value: f64) -> i32 {
    const MOST: f64 = 2147483648.0;
    (value * MOST) as i32
}

fn whole_numbers(kind: Kind, floats: &[u8], numbers: &mut Vec<u8>) {
    numbers.clear();
    if kind == Kind::F64 {
        for value in floats.as_chunks::<8>().0 {
            numbers.extend(scaled(f64::from_ne_bytes(*value)).to_ne_bytes());
        }
    } else {
        for value in floats.as_chunks::<4>().0 {
            numbers.extend(scaled(f32::from_ne_bytes(*value) as f64).to_ne_bytes());
        }
    }
}

fn floats(kind: Kind, numbers: &[u8], floats: &mut [u8]) {
    const LEAST: f64 = 1.0 / 2147483648.0;
    let numbers = numbers.as_chunks::<4>().0.iter();
    let values = numbers.map(|number| i32::from_ne_bytes(*number) as f64 * LEAST);
    if kind == Kind::F64 {
        for (to, value) in floats.as_chunks_mut::<8>().0.iter_mut().zip(values) {
            *to = value.to_ne_bytes();
        }
    } else {
        for (to, value) in floats.as_chunks_mut::<4>().0.iter_mut().zip(values) {
            *to = (value as f32).to_ne_bytes();
        }
    }
}

impl Sound {
    pub fn open(spec: &Spec, device: Option<&str>, target: Option<u32>) -> Option<Sound> {
        let path = match (device, target) {
            (Some(path), _) => path.into(),
            (None, Some(number)) => file_of(number)?,
            (None, None) => usual(spec.input),
        };
        let file = OpenOptions::new()
            .read(spec.input)
            .write(!spec.input)
            .open(path)
            .ok()?;
        let wanted = format(spec.kind);
        let accepted = wanted.and_then(|format| ask(&file, SET_FORMAT, format));
        let changes = accepted.is_none() || accepted != wanted;
        if changes {
            let has_floats = matches!(spec.kind, Kind::F32 | Kind::F64);
            let accepted = ask(&file, SET_FORMAT, WHOLE_32_BITS);
            if !has_floats || accepted != Some(WHOLE_32_BITS) {
                return None;
            }
        }
        if ask(&file, SET_CHANNELS, spec.channels as i32)? != spec.channels as i32 {
            return None;
        }
        let rate = ask(&file, SET_RATE, spec.rate as i32)? as u32;
        if rate.abs_diff(spec.rate) > spec.rate / 100 {
            return None;
        }
        let size = if changes { 4 } else { spec.kind.size() };
        let frame = size * spec.channels as usize;
        ask(&file, SET_PARTS, parts(spec.block as usize * frame));
        Some(Sound {
            file,
            bytes_a_second: rate as u64 * frame as u64,
            changes_floats: changes.then_some(spec.kind),
            numbers: vec![],
        })
    }

    pub fn nanoseconds_until_heard(&self) -> u64 {
        let bytes = ask(&self.file, BYTES_UNTIL_HEARD, 0).unwrap_or(0);
        bytes.max(0) as u64 * 1_000_000_000 / self.bytes_a_second
    }

    fn was_late(&self) -> bool {
        let mut errors = Errors::default();
        let place = &mut errors as *mut Errors;
        let result = unsafe { sys::ioctl(self.file.as_raw_fd(), ERRORS, place) };
        result >= 0 && errors.late_to_play + errors.late_to_record > 0
    }

    fn moved(&self, result: std::io::Result<()>) -> Moved {
        match result {
            Ok(()) if self.was_late() => Moved::Late,
            Ok(()) => Moved::InTime,
            Err(error) if error.kind() == ErrorKind::WouldBlock => Moved::Late,
            Err(_) => Moved::Gone,
        }
    }

    pub fn play(&mut self, block: &[u8]) -> Moved {
        let result = match self.changes_floats {
            Some(kind) => {
                whole_numbers(kind, block, &mut self.numbers);
                self.file.write_all(&self.numbers)
            }
            None => self.file.write_all(block),
        };
        self.moved(result)
    }

    pub fn record(&mut self, block: &mut [u8]) -> Moved {
        let result = match self.changes_floats {
            Some(kind) => {
                self.numbers.resize(block.len() / kind.size() * 4, 0);
                let result = self.file.read_exact(&mut self.numbers);
                floats(kind, &self.numbers, block);
                result
            }
            None => self.file.read_exact(block),
        };
        self.moved(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_of_the_system() {
        let list = "Installed devices:\n\
                    pcm0: <Realtek ALC1220 (Rear Analog)> (play/rec) default\n\
                    pcm1: <USB microphone> (rec)\n\
                    Installed devices from userspace:\n\
                    dsp.game: <Virtual OSS> (play/rec)\n";
        let found = found(list);
        assert_eq!(found.len(), 3);
        assert_eq!(found[2].file, "/dev/dsp.game");
        assert!(!found[2].is_usual);
        assert_eq!(found[0].title, "Realtek ALC1220 (Rear Analog)");
        assert!(found[0].plays && found[0].records && found[0].is_usual);
        assert_eq!(
            (found[1].file.as_str(), found[1].plays),
            ("/dev/dsp1", false)
        );
        assert!(super::found("No devices installed.\n").is_empty());
    }

    #[test]
    fn two_blocks_wait_at_most() {
        assert_eq!(parts(256 * 8), 4 << 16 | 10);
        assert_eq!(parts(480 * 8), 8 << 16 | 10);
        assert_eq!(parts(32 * 4), 2 << 16 | 7);
    }

    #[test]
    fn floats_become_whole_numbers_and_back() {
        let values = [0.0f32, 0.5, -1.0, 1.0, 2.0];
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_ne_bytes()).collect();
        let mut numbers = vec![];
        whole_numbers(Kind::F32, &bytes, &mut numbers);
        let whole: Vec<i32> = numbers
            .as_chunks::<4>()
            .0
            .iter()
            .map(|number| i32::from_ne_bytes(*number))
            .collect();
        assert_eq!(whole, [0, 1 << 30, i32::MIN, i32::MAX, i32::MAX]);
        let mut back = vec![0; bytes.len()];
        floats(Kind::F32, &numbers, &mut back);
        assert_eq!(back[..12], bytes[..12]);
    }
    #[test]
    #[ignore = "needs a sound card"]
    fn a_real_device_plays_and_records() {
        const BLOCK: u32 = 256;
        println!("{:?}", devices());
        let device = super::super::hal::output();
        for (kind, input) in [
            (Kind::F32, false),
            (Kind::F64, false),
            (Kind::S16, false),
            (Kind::F32, true),
        ] {
            let spec = Spec {
                rate: 48000,
                channels: 2,
                kind,
                planar: false,
                block: BLOCK,
                input,
            };
            let mut sound = Sound::open(&spec, device.as_deref(), None).unwrap();
            let mut block = vec![0u8; BLOCK as usize * 2 * kind.size()];
            let mut longest = 0;
            let mut late = 0;
            let begun = std::time::Instant::now();
            for _ in 0..2 * spec.rate / BLOCK {
                let moved = if input {
                    sound.record(&mut block)
                } else {
                    longest = longest.max(sound.nanoseconds_until_heard());
                    sound.play(&block)
                };
                assert!(!matches!(moved, Moved::Gone));
                late += matches!(moved, Moved::Late) as u32;
            }
            let time = begun.elapsed().as_secs_f64();
            println!("{kind:?} input {input}: {time:.3} s, waits {longest} ns, late {late}");
            assert!((1.8..2.2).contains(&time));
        }
    }
}
