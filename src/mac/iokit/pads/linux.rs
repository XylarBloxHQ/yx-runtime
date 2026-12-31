use std::ffi::CString;
use std::fs;
use std::path::{Path, PathBuf};

use super::{has, Details, Node};
use crate::sys;

extern "C" {
    fn inotify_init1(flags: i32) -> i32;
    fn inotify_add_watch(file: i32, path: *const u8, what: u32) -> i32;
}

pub const AXIS: usize = 0x8018_4540;
pub const KEYS_DOWN: usize = 0x8060_4518;
pub const NEW_EFFECT: usize = 0x4030_4580;
pub const FORGET_EFFECT: usize = 0x4004_4581;
pub const LOOKS_WITHOUT_NEWS_EVERY: Option<u64> = None;
pub const LOOKS_AFTER_NEWS: u32 = 1;
pub const NAMES_FOLLOW_PLACES: bool = false;

fn root() -> Option<PathBuf> {
    std::env::var_os("YX_INPUT").map(PathBuf::from)
}

fn folders() -> (PathBuf, PathBuf) {
    match root() {
        Some(root) => (root.join("sys"), root.join("dev")),
        None => ("/sys/class/input".into(), "/dev/input".into()),
    }
}

fn line(path: PathBuf) -> String {
    let text = fs::read_to_string(path).unwrap_or_default();
    text.trim().to_string()
}

fn number(path: PathBuf) -> u32 {
    u32::from_str_radix(&line(path), 16).unwrap_or(0)
}

fn bits(path: PathBuf) -> Vec<u8> {
    line(path)
        .split_whitespace()
        .rev()
        .flat_map(|word| u64::from_str_radix(word, 16).unwrap_or(0).to_le_bytes())
        .collect()
}

pub fn news() -> i32 {
    const CHANGES: u32 = 0x100 | 0x200 | 0x40 | 0x80 | 4;
    let folder = CString::new(folders().1.to_string_lossy().as_bytes()).unwrap();
    unsafe {
        let file = inotify_init1(sys::CLOSE_ON_START | sys::NEVER_WAIT);
        inotify_add_watch(file, folder.as_ptr() as *const u8, CHANGES);
        file
    }
}

pub fn is_news(_message: &[u8]) -> bool {
    true
}

pub fn nodes() -> Vec<Node> {
    let (facts, files) = folders();
    let mut names: Vec<String> = fs::read_dir(&facts)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.starts_with("event") && files.join(name).exists())
        .collect();
    names.sort_by_key(|name| (name.len(), name.clone()));
    let node = |name: String| {
        let place = fs::canonicalize(facts.join(&name).join("device")).unwrap_or_default();
        Node {
            key: place.to_string_lossy().into_owned(),
            file: files.join(name),
            keys: bits(place.join("capabilities/key")),
            axes: bits(place.join("capabilities/abs")),
        }
    };
    names.into_iter().map(node).collect()
}

impl Node {
    fn place(&self) -> &Path {
        Path::new(&self.key)
    }

    fn device(&self) -> Option<PathBuf> {
        fs::canonicalize(self.place().join("device")).ok()
    }

    pub fn details(&self, all: &[Node]) -> Option<Details> {
        let place = self.place();
        let device = self.device();
        let hid = device
            .clone()
            .filter(|device| device.join("report_descriptor").exists());
        let description = hid
            .as_ref()
            .and_then(|hid| fs::read(hid.join("report_descriptor")).ok())
            .unwrap_or_default();
        let driver = device
            .as_ref()
            .and_then(|device| fs::read_link(device.join("driver")).ok())
            .and_then(|path| Some(path.file_name()?.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let is_touchpad = |other: &&Node| {
            other.key != self.key
                && device.is_some()
                && other.device() == device
                && line(other.place().join("name")).contains("Touchpad")
        };
        let id = |name: &str| number(place.join("id").join(name));
        let ids = ["bustype", "vendor", "product", "version"].map(id);
        const MICROSOFT: u32 = 0x45e;
        Some(Details {
            name: line(place.join("name")),
            maker: line(hid.as_deref().unwrap_or(place).join("../../manufacturer")),
            ids,
            description,
            is_xbox: driver == "xpad",
            has_usual_names: driver != "hid-generic" || ids[1] == MICROSOFT,
            only_numbers: false,
            rumbles: has(&bits(place.join("capabilities/ff")), 0x50),
            touchpads: all
                .iter()
                .filter(is_touchpad)
                .map(|node| node.file.clone())
                .collect(),
            hid,
        })
    }

    pub fn axis_without_a_device(&self, axis: u16) -> Option<[i32; 6]> {
        root()?;
        let list = line(self.place().join("absinfo"));
        let numbers = |line: &str| -> Vec<i32> {
            line.split_whitespace()
                .filter_map(|word| word.parse().ok())
                .collect()
        };
        let mut lines = list.lines().map(numbers);
        let found = lines.find(|numbers| numbers.first() == Some(&(axis as i32)))?;
        found.get(1..7)?.try_into().ok()
    }
}

pub fn battery(hid: &Path) -> Option<(f32, i64)> {
    let mut supplies = fs::read_dir(hid.join("power_supply")).ok()?.flatten();
    let supply = supplies.next()?.path();
    let percent: f32 = line(supply.join("capacity")).parse().ok()?;
    let state = match line(supply.join("status")).as_str() {
        "Charging" => 1,
        "Full" => 2,
        "Discharging" | "Not charging" => 0,
        _ => -1,
    };
    Some((percent / 100.0, state))
}

pub fn raw_file(hid: &Path) -> Option<PathBuf> {
    let mut files = fs::read_dir(hid.join("hidraw")).ok()?.flatten();
    let folder = root().map_or("/dev".into(), |root| root.join("dev"));
    Some(folder.join(files.next()?.file_name()))
}
