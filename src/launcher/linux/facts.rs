use std::ffi::{c_char, CStr};
use std::fs::{self, File};
use std::os::fd::AsRawFd;
use std::path::Path;

pub use crate::sys::freebsd_below;

const SOUND: [(&str, &str); 2] = [
    ("libasound.so.2", "sound without PipeWire"),
    ("libpipewire-0.3.so.0", "sound"),
];

extern "C" {
    fn gnu_get_libc_version() -> *const c_char;
    fn syncfs(file: i32) -> i32;
}

fn memory_in(meminfo: &str) -> u64 {
    meminfo
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))
        .and_then(|rest| rest.trim().strip_suffix(" kB")?.parse::<u64>().ok())
        .map_or(0, |kilobytes| kilobytes << 10)
}

pub fn memory() -> u64 {
    memory_in(&fs::read_to_string("/proc/meminfo").unwrap_or_default())
}

fn numbers(list: &str) -> Vec<usize> {
    list.trim()
        .split(',')
        .filter_map(|part| {
            let (first, last) = part.split_once('-').unwrap_or((part, part));
            Some(first.parse().ok()?..=last.parse().ok()?)
        })
        .flatten()
        .collect()
}

fn cores_with_most_cache_in(processors: &Path) -> Option<Vec<usize>> {
    let mut groups: Vec<(u64, Vec<usize>)> = vec![];
    for index in 0.. {
        let cache = processors.join(format!("cpu{index}/cache/index3"));
        let Ok(list) = fs::read_to_string(cache.join("shared_cpu_list")) else {
            break;
        };
        let size = fs::read_to_string(cache.join("size")).ok()?;
        let size = size.trim().trim_end_matches('K').parse().ok()?;
        let group = (size, numbers(&list));
        if !groups.contains(&group) {
            groups.push(group);
        }
    }
    groups.sort_by_key(|(size, _)| std::cmp::Reverse(*size));
    match &groups[..] {
        [(most, cores), (next, _), ..] if *most >= next * 3 / 2 && cores.len() >= 6 => {
            Some(cores.clone())
        }
        _ => None,
    }
}

pub fn cores_with_most_cache() -> Option<Vec<usize>> {
    cores_with_most_cache_in(Path::new("/sys/devices/system/cpu"))
}

pub fn sound_is_there(all_there: impl Fn(&[(&str, &str)]) -> bool) -> bool {
    all_there(match freebsd_below() {
        Some(_) => &SOUND[..1],
        None => &SOUND,
    })
}

pub fn system() -> String {
    let release = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = release
        .lines()
        .find_map(|line| line.strip_prefix("PRETTY_NAME="))
        .unwrap_or("Linux")
        .trim_matches(['"', '\'']);
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    let libc = unsafe { CStr::from_ptr(gnu_get_libc_version()) }.to_string_lossy();
    let below = match freebsd_below() {
        Some(version) => format!("{version} with Linux programs from "),
        None => String::new(),
    };
    format!(
        "{below}{name}, Linux {}, glibc {libc}, {}",
        kernel.trim(),
        std::env::consts::ARCH
    )
}

pub fn computer_name() -> String {
    let name = fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
    name.trim().to_string()
}

pub fn write_to_the_disk(folder: &Path) {
    if let Ok(folder) = File::open(folder) {
        unsafe {
            syncfs(folder.as_raw_fd());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_memory_of_the_computer() {
        assert_eq!(
            memory_in("MemFree: 1 kB\nMemTotal:       15942396 kB\n"),
            15942396 << 10
        );
    }

    #[test]
    fn the_part_with_more_cache() {
        let root = std::env::temp_dir().join(format!("yx-cores-{}", std::process::id()));
        let write = |sizes: [u32; 2]| {
            for index in 0..16 {
                let cache = root.join(format!("cpu{index}/cache/index3"));
                fs::create_dir_all(&cache).unwrap();
                let part = index / 8;
                let list = ["0-7", "8-15"][part];
                fs::write(cache.join("shared_cpu_list"), format!("{list}\n")).unwrap();
                fs::write(cache.join("size"), format!("{}K\n", sizes[part])).unwrap();
            }
        };
        assert_eq!(cores_with_most_cache_in(&root), None);
        write([32768, 98304]);
        assert_eq!(cores_with_most_cache_in(&root), Some((8..16).collect()));
        write([32768, 32768]);
        assert_eq!(cores_with_most_cache_in(&root), None);
        fs::remove_dir_all(root).unwrap();
        assert_eq!(numbers("0-2,8,10-11\n"), [0, 1, 2, 8, 10, 11]);
    }
}
