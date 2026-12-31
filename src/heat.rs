use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU32;
use std::time::Instant;

use crate::library::{library, symbol};
use crate::order::Relaxed;

const HOT_PROCESSOR: i64 = 94_000;
const JUST_BELOW_THE_LIMIT: i64 = 2_000;
const SHARE_THAT_COUNTS: f64 = 0.1;
const LOOKS_UNTIL_A_WORD: u32 = 3;
const NVIDIAS_DRIVER: &str = "/proc/driver/nvidia/version";

static LOOKS: AtomicU32 = AtomicU32::new(0);
static HOT_LOOKS: AtomicU32 = AtomicU32::new(0);

pub fn share_since_the_last_question() -> Option<f64> {
    let (hot, looks) = (HOT_LOOKS.swap(0, Relaxed), LOOKS.swap(0, Relaxed));
    (looks > 0).then(|| (hot as f64 / looks as f64).min(1.0))
}

fn number(file: &Path) -> Option<i64> {
    fs::read_to_string(file).ok()?.trim().parse().ok()
}

fn entries(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut paths: Vec<_> = entries.map(|entry| entry.path()).collect();
    paths.sort();
    paths
}

fn word(file: PathBuf) -> String {
    let text = fs::read_to_string(file).unwrap_or_default();
    text.trim().to_string()
}

type Reasons = extern "C" fn(usize, *mut u64) -> i32;

struct NvidiaCard {
    reasons: Reasons,
    card: usize,
}

impl NvidiaCard {
    fn new() -> Option<NvidiaCard> {
        let lib = library("libnvidia-ml.so.1");
        let start = symbol(lib, "nvmlInit_v2");
        let find = symbol(lib, "nvmlDeviceGetHandleByIndex_v2");
        let reasons = ["Event", "Throttle"]
            .map(|word| symbol(lib, &format!("nvmlDeviceGetCurrentClocks{word}Reasons")))
            .into_iter()
            .find(|function| *function != 0)?;
        if start == 0 || find == 0 {
            return None;
        }
        let mut card = 0usize;
        let found = unsafe {
            let start = std::mem::transmute::<usize, extern "C" fn() -> i32>(start);
            let find = std::mem::transmute::<usize, extern "C" fn(u32, *mut usize) -> i32>(find);
            start() == 0 && find(0, &mut card) == 0
        };
        if !found {
            return None;
        }
        let reasons = unsafe { std::mem::transmute::<usize, Reasons>(reasons) };
        Some(NvidiaCard { reasons, card })
    }

    fn is_held_back(&self) -> bool {
        const BY_SOFTWARE: u64 = 0x20;
        const BY_HARDWARE: u64 = 0x40;
        let mut reasons = 0u64;
        let result = (self.reasons)(self.card, &mut reasons);
        result == 0 && reasons & (BY_SOFTWARE | BY_HARDWARE) != 0
    }
}

pub struct Watch {
    counters: Vec<PathBuf>,
    temperatures: Vec<(PathBuf, i64)>,
    brakes: Vec<PathBuf>,
    nvidia: Option<NvidiaCard>,
    held_back: i64,
    looked: Instant,
    in_a_row: u32,
}

impl Watch {
    pub fn new(on_a_laptop: bool) -> Watch {
        let nvidia = on_a_laptop && Path::new(NVIDIAS_DRIVER).exists();
        let mut watch = Watch::over(Path::new("/sys"));
        watch.nvidia = nvidia.then(NvidiaCard::new).flatten();
        watch
    }

    fn over(system: &Path) -> Watch {
        let counters = entries(&system.join("devices/system/cpu"))
            .iter()
            .flat_map(|processor| {
                ["core", "package"].map(|part| {
                    let file = format!("thermal_throttle/{part}_throttle_total_time_ms");
                    processor.join(file)
                })
            })
            .filter(|file| file.exists())
            .collect();
        let brakes = entries(&system.join("class/thermal"))
            .into_iter()
            .filter(|device| {
                let kind = word(device.join("type"));
                kind == "Processor" || kind.contains("cpufreq")
            })
            .map(|device| device.join("cur_state"))
            .collect();
        let mut watch = Watch {
            counters,
            temperatures: temperatures(&system.join("class/hwmon")),
            brakes,
            nvidia: None,
            held_back: 0,
            looked: Instant::now(),
            in_a_row: 0,
        };
        watch.held_back = watch.longest_brake();
        watch
    }

    fn longest_brake(&self) -> i64 {
        let times = self.counters.iter().filter_map(|file| number(file));
        times.max().unwrap_or(0)
    }

    fn is_held_back(&mut self) -> bool {
        let now = self.longest_brake();
        let time = self.looked.elapsed().as_secs_f64() * 1e3;
        let by_the_counters = (now - self.held_back) as f64 > SHARE_THAT_COUNTS * time.max(1.0);
        (self.held_back, self.looked) = (now, Instant::now());
        let at_the_limit =
            |(file, limit): &(PathBuf, i64)| number(file).is_some_and(|now| now >= *limit);
        let brakes = |file: &PathBuf| number(file).is_some_and(|state| state > 0);
        by_the_counters
            || self.temperatures.iter().any(at_the_limit)
            || self.brakes.iter().any(brakes)
            || self.nvidia.as_ref().is_some_and(NvidiaCard::is_held_back)
    }

    pub fn look(&mut self) {
        LOOKS.fetch_add(1, Relaxed);
        if !self.is_held_back() {
            self.in_a_row = 0;
            return;
        }
        HOT_LOOKS.fetch_add(1, Relaxed);
        self.in_a_row += 1;
        if self.in_a_row == LOOKS_UNTIL_A_WORD {
            eprintln!("yx: the PC is hot and holds itself back");
        }
    }
}

fn temperatures(sensors: &Path) -> Vec<(PathBuf, i64)> {
    let mut found = vec![];
    for sensor in entries(sensors) {
        match word(sensor.join("name")).as_str() {
            "k10temp" => {
                let without_an_offset = word(sensor.join("temp2_label")) == "Tdie";
                let index = if without_an_offset { 2 } else { 1 };
                found.push((sensor.join(format!("temp{index}_input")), HOT_PROCESSOR));
            }
            "amdgpu" => found.extend((1..=2).filter_map(|index| {
                let limit = number(&sensor.join(format!("temp{index}_crit")))?;
                let file = sensor.join(format!("temp{index}_input"));
                (limit > 50_000).then_some((file, limit - JUST_BELOW_THE_LIMIT))
            })),
            _ => {}
        }
    }
    found
}

#[cfg(test)]
#[test]
fn every_kind_of_brake() {
    let system = std::env::temp_dir().join(format!("yx-heat-{}", std::process::id()));
    let put = |file: &str, text: &str| {
        let file = system.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, format!("{text}\n")).unwrap();
    };
    let counter = "devices/system/cpu/cpu1/thermal_throttle/package_throttle_total_time_ms";
    put(counter, "7000");
    put("class/hwmon/hwmon0/name", "k10temp");
    put("class/hwmon/hwmon0/temp1_input", "71000");
    put("class/hwmon/hwmon1/name", "amdgpu");
    put("class/hwmon/hwmon1/temp1_input", "60000");
    put("class/hwmon/hwmon1/temp1_crit", "100000");
    put("class/thermal/cooling_device0/type", "Processor");
    put("class/thermal/cooling_device0/cur_state", "0");
    put("class/thermal/cooling_device1/type", "Fan");
    put("class/thermal/cooling_device1/cur_state", "3");

    let mut watch = Watch::over(&system);
    assert!(!watch.is_held_back());
    put(counter, "9000");
    assert!(watch.is_held_back());
    assert!(!watch.is_held_back());
    for (file, hot, cool) in [
        ("class/hwmon/hwmon0/temp1_input", "95250", "80000"),
        ("class/hwmon/hwmon1/temp1_input", "98000", "80000"),
        ("class/thermal/cooling_device0/cur_state", "2", "0"),
    ] {
        put(file, hot);
        assert!(watch.is_held_back(), "{file}");
        put(file, cool);
        assert!(!watch.is_held_back(), "{file}");
    }
    put("class/hwmon/hwmon0/temp1_input", "97000");
    put("class/hwmon/hwmon0/temp2_input", "70000");
    put("class/hwmon/hwmon0/temp2_label", "Tdie");
    assert!(!Watch::over(&system).is_held_back());
    fs::remove_dir_all(&system).unwrap();
    assert!(!Watch::over(&system).is_held_back());
}
