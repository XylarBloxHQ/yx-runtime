use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::{has, ioctl, Details, Node};
use crate::sys;

extern "C" {
    fn socket(family: i32, kind: i32, protocol: i32) -> i32;
    fn connect(file: i32, address: *const u8, size: u32) -> i32;
}

const GIVES: usize = 0x4000_0000;
const TAKES: usize = 0x8000_0000;

pub const AXIS: usize = GIVES | 0x18_4540;
pub const KEYS_DOWN: usize = GIVES | 0x60_4518;
pub const NEW_EFFECT: usize = TAKES | 0x30_4580;
pub const FORGET_EFFECT: usize = 0x2004_4581;
pub const LOOKS_WITHOUT_NEWS_EVERY: Option<u64> = Some(3_000_000_000);
pub const LOOKS_AFTER_NEWS: u32 = 4;
pub const NAMES_FOLLOW_PLACES: bool = true;

const IDS: usize = GIVES | 8 << 16 | 0x4502;
const NAME: usize = GIVES | 0x100 << 16 | 0x4506;
const KEYS: usize = GIVES | 0x60 << 16 | 0x4521;
const AXES: usize = GIVES | 8 << 16 | 0x4523;
const EFFECTS: usize = GIVES | 0x10 << 16 | 0x4535;

const FOLDER: &str = "/dev/input";
const RUMBLES: u16 = 0x50;
const FIRST_NUMBERED_KEY: u16 = 0x120;
const FIRST_NAMED_KEY: u16 = 0x130;

type Bits = (Vec<u8>, Vec<u8>);

static KNOWN: Mutex<Option<HashMap<String, Bits>>> = Mutex::new(None);

pub fn news() -> i32 {
    let (address, size) = sys::unix_address(b"/var/run/devd.seqpacket.pipe");
    let kind = sys::PACKETS | sys::SOCKET_CLOSES_ON_START | sys::SOCKET_NEVER_WAITS;
    unsafe {
        let file = socket(sys::UNIX, kind, 0);
        if file >= 0 && connect(file, address.as_ptr(), size) != 0 {
            sys::close(file);
            return -1;
        }
        file
    }
}

pub fn is_news(message: &[u8]) -> bool {
    String::from_utf8_lossy(message).contains("cdev=input/event")
}

fn open(file: &Path) -> Option<File> {
    let mut options = OpenOptions::new();
    let options = options.read(true).custom_flags(sys::NEVER_WAIT);
    options.open(file).ok()
}

fn answer<const SIZE: usize>(file: &File, question: usize) -> [u8; SIZE] {
    let mut answer = [0u8; SIZE];
    unsafe {
        ioctl(file.as_raw_fd(), question, answer.as_mut_ptr() as usize);
    }
    answer
}

fn node(name: String, known: &mut HashMap<String, Bits>) -> Option<Node> {
    let file = Path::new(FOLDER).join(&name);
    let facts = fs::metadata(&file).ok()?;
    let key = format!("{name} {} {}", facts.ino(), facts.ctime());
    if !known.contains_key(&key) {
        let opened = open(&file)?;
        let keys = answer::<0x60>(&opened, KEYS).to_vec();
        let axes = answer::<8>(&opened, AXES).to_vec();
        known.insert(key.clone(), (keys, axes));
    }
    let (keys, axes) = known.get(&key)?.clone();
    Some(Node {
        key,
        file,
        keys,
        axes,
    })
}

pub fn nodes() -> Vec<Node> {
    let mut names: Vec<String> = fs::read_dir(FOLDER)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.starts_with("event"))
        .collect();
    names.sort_by_key(|name| (name.len(), name.clone()));
    let mut known = KNOWN.lock().unwrap();
    let known = known.get_or_insert_default();
    let nodes: Vec<Node> = names
        .into_iter()
        .filter_map(|name| node(name, known))
        .collect();
    known.retain(|key, _| nodes.iter().any(|node| node.key == *key));
    nodes
}

fn name_and_ids(file: &File) -> (String, [u32; 4]) {
    let name = sys::until_zero(&answer::<0x100>(file, NAME));
    let ids = answer::<8>(file, IDS);
    let id = |place: usize| u16::from_ne_bytes([ids[place], ids[place + 1]]) as u32;
    (name, [id(0), id(2), id(4), id(6)])
}

impl Node {
    pub fn details(&self, all: &[Node]) -> Option<Details> {
        let file = open(&self.file)?;
        let (name, ids) = name_and_ids(&file);
        let is_touchpad = |other: &&Node| {
            let found = open(&other.file).map(|file| name_and_ids(&file));
            other.key != self.key
                && found.is_some_and(|(name, other_ids)| {
                    other_ids[1..3] == ids[1..3] && name.contains("Touchpad")
                })
        };
        let only_numbers = has(&self.keys, FIRST_NUMBERED_KEY) && !has(&self.keys, FIRST_NAMED_KEY);
        Some(Details {
            maker: String::new(),
            ids,
            hid: None,
            description: vec![],
            is_xbox: name.to_lowercase().contains("xbox"),
            has_usual_names: !name.contains("Joystick"),
            only_numbers,
            rumbles: has(&answer::<0x10>(&file, EFFECTS), RUMBLES),
            touchpads: all
                .iter()
                .filter(is_touchpad)
                .map(|node| node.file.clone())
                .collect(),
            name,
        })
    }

    pub fn axis_without_a_device(&self, _axis: u16) -> Option<[i32; 6]> {
        None
    }
}

pub fn battery(_hid: &Path) -> Option<(f32, i64)> {
    None
}

pub fn raw_file(_hid: &Path) -> Option<PathBuf> {
    None
}

#[cfg(test)]
#[test]
fn what_devd_says() {
    let created = b"!system=DEVFS subsystem=CDEV type=CREATE cdev=input/event4\n";
    assert!(is_news(created));
    assert!(!is_news(
        b"!system=CAM subsystem=periph type=error device=cd0\n"
    ));
}
