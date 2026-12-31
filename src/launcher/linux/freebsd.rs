use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::launcher::tips::State;
use crate::power::{self, Power};
use crate::sys;

extern "C" {
    fn pthread_self() -> usize;
    fn pthread_setaffinity_np(thread: usize, size: usize, mask: *const u64) -> i32;
    fn sync();
    fn getloadavg(averages: *mut f64, count: i32) -> i32;
}

pub fn freebsd_below() -> Option<&'static str> {
    None
}

pub fn memory() -> u64 {
    sys::number("hw.physmem").unwrap_or(0)
}

fn free_memory() -> Option<u64> {
    let pages = |name: &str| sys::number(&format!("vm.stats.vm.v_{name}_count"));
    let free = (pages("free")? + pages("inactive")?) * sys::number("hw.pagesize")?;
    let zfs = |name: &str| sys::number(&format!("kstat.zfs.misc.arcstats.{name}"));
    let kept_by_zfs = zfs("size").unwrap_or(0);
    let never_given_back = zfs("c_min").unwrap_or(0);
    Some(free + kept_by_zfs.saturating_sub(never_given_back))
}

fn nvidia_version(text: &str) -> Option<u32> {
    let (_, rest) = text.split_once("Kernel Module")?;
    rest.split_whitespace()
        .find_map(|word| word.split_once('.')?.0.parse().ok())
}

pub fn look() -> State {
    let nvidia = sys::text("hw.nvidia.version").unwrap_or_default();
    State {
        free_memory: free_memory(),
        nvidia_driver: nvidia_version(&nvidia),
        ..State::default()
    }
}

pub fn details() -> Vec<String> {
    let supply = match power::look() {
        Power::Socket => "no battery",
        Power::BatteryIsCharging => "laptop, plugged in",
        Power::BatteryRunsDown => "laptop, on battery",
    };
    let number = |name: &str| sys::number(name).unwrap_or(0);
    let mut load = [0.0; 3];
    unsafe {
        getloadavg(load.as_mut_ptr(), 3);
    }
    let load = load.map(|average| format!("{average:.2}"));
    vec![
        format!(
            "Power: {supply}, processor at {} MHz",
            number("dev.cpu.0.freq")
        ),
        format!(
            "Memory now: {} MB free, {} MB of swap",
            free_memory().unwrap_or(0) >> 20,
            number("vm.swap_total") >> 20,
        ),
        format!("Load: {}", load.join(" ")),
    ]
}

#[cfg(target_arch = "x86_64")]
fn cache_of_this_core() -> Option<(u64, u32)> {
    use std::arch::x86_64::{__cpuid, __cpuid_count};
    const TOPOLOGY: u32 = 0xb;
    const MORE_FEATURES: u32 = 0x8000_0001;
    const KNOWS_CACHES: u32 = 1 << 22;
    const CACHES_OF_AMD: u32 = 0x8000_001d;
    const CACHES_OF_INTEL: u32 = 4;
    let is_amd = __cpuid(MORE_FEATURES).ecx & KNOWS_CACHES != 0;
    let leaf = if is_amd {
        CACHES_OF_AMD
    } else {
        CACHES_OF_INTEL
    };
    let number = __cpuid_count(TOPOLOGY, 0).edx;
    for index in 0..8 {
        let cache = __cpuid_count(leaf, index);
        let (kind, level) = (cache.eax & 31, cache.eax >> 5 & 7);
        if kind == 0 {
            return None;
        }
        if level == 3 {
            let part = |shift: u32, bits: u32| (cache.ebx >> shift & ((1 << bits) - 1)) as u64 + 1;
            let size = part(22, 10) * part(12, 10) * part(0, 12) * (cache.ecx as u64 + 1);
            let sharing = (cache.eax >> 14 & 0xfff) + 1;
            return Some((size, number / sharing.next_power_of_two()));
        }
    }
    None
}

#[cfg(not(target_arch = "x86_64"))]
fn cache_of_this_core() -> Option<(u64, u32)> {
    None
}

fn cache_of(core: usize) -> Option<(u64, u32)> {
    let look = move || {
        let mut mask = [0u64; 16];
        *mask.get_mut(core / 64)? = 1 << (core % 64);
        let size = size_of_val(&mask);
        let moved = unsafe { pthread_setaffinity_np(pthread_self(), size, mask.as_ptr()) };
        (moved == 0).then(cache_of_this_core)?
    };
    std::thread::spawn(look).join().ok()?
}

fn with_most_cache(caches: &[(u64, u32)]) -> Option<Vec<usize>> {
    let mut groups: HashMap<(u64, u32), Vec<usize>> = HashMap::new();
    for (core, cache) in caches.iter().enumerate() {
        groups.entry(*cache).or_default().push(core);
    }
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by_key(|((size, _), _)| std::cmp::Reverse(*size));
    match &groups[..] {
        [((most, _), cores), ((next, _), _), ..] if *most >= next * 3 / 2 && cores.len() >= 6 => {
            Some(cores.clone())
        }
        _ => None,
    }
}

pub fn cores_with_most_cache() -> Option<Vec<usize>> {
    let count = sys::number("hw.ncpu")? as usize;
    let caches: Option<Vec<_>> = (0..count).map(cache_of).collect();
    with_most_cache(&caches?)
}

pub fn sound_is_there(all_there: impl Fn(&[(&str, &str)]) -> bool) -> bool {
    all_there(&[("/dev/dsp", "sound")]);
    true
}

pub fn system() -> String {
    let release = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = release
        .lines()
        .find_map(|line| line.strip_prefix("PRETTY_NAME="))
        .map(|name| name.trim_matches(['"', '\'']))
        .filter(|name| !name.starts_with("FreeBSD"));
    let fact = |name: &str| sys::text(name).unwrap_or_default();
    let kernel = format!("{} {}", fact("kern.ostype"), fact("kern.osrelease"));
    let named = name.map_or(kernel.clone(), |name| format!("{name}, {kernel}"));
    format!("{named}, {}", std::env::consts::ARCH)
}

pub fn computer_name() -> String {
    sys::text("kern.hostname").unwrap_or_default()
}

pub fn write_to_the_disk(_folder: &Path) {
    unsafe {
        sync();
    }
}

#[cfg(test)]
#[test]
fn answers_of_the_system() {
    let driver = "NVIDIA UNIX x86_64 Kernel Module  580.142  Tue Mar  3 09:53:14 UTC 2026";
    assert_eq!(nvidia_version(driver), Some(580));
    assert_eq!(nvidia_version(""), None);

    let caches = |sizes: [u64; 2]| -> Vec<_> {
        let core = |core: usize| (sizes[core / 8], (core / 8) as u32);
        (0..16).map(core).collect()
    };
    assert_eq!(with_most_cache(&caches([32, 96])), Some((8..16).collect()));
    assert_eq!(with_most_cache(&caches([32, 32])), None);
    assert_eq!(with_most_cache(&[]), None);
}
