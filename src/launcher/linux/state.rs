use std::fs;
use std::path::Path;

use super::cards;
use crate::launcher::tips::{most_pictures_in, State};
use crate::power::{self, Power};

fn first_line(path: impl AsRef<Path>) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    Some(text.lines().next()?.trim().to_string())
}

fn free_memory(meminfo: &str) -> Option<u64> {
    let line = meminfo
        .lines()
        .find_map(|line| line.strip_prefix("MemAvailable:"))?;
    let kilobytes: u64 = line.trim().strip_suffix(" kB")?.parse().ok()?;
    Some(kilobytes << 10)
}

fn most_pictures(cards: &Path) -> Option<f64> {
    let connected: Vec<_> = fs::read_dir(cards)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| first_line(path.join("status")).as_deref() == Some("connected"))
        .collect();
    match &connected[..] {
        [only] => most_pictures_in(&fs::read(only.join("edid")).ok()?),
        _ => None,
    }
}

fn is_held_back(processor: &Path) -> bool {
    let of = |file| first_line(processor.join(file)).unwrap_or_default();
    let chooses_itself = ["intel_pstate", "amd-pstate-epp", "amd_pstate_epp"];
    of("scaling_governor") == "powersave"
        && !chooses_itself.contains(&of("scaling_driver").as_str())
}

fn nvidia_version(text: &str) -> Option<u32> {
    let (_, rest) = text.split_once("Kernel Module")?;
    rest.split_whitespace()
        .find_map(|word| word.split_once('.')?.0.parse().ok())
}

pub fn look() -> State {
    let profile = first_line("/sys/firmware/acpi/platform_profile");
    let nvidia = fs::read_to_string("/proc/driver/nvidia/version").unwrap_or_default();
    State {
        free_memory: free_memory(&fs::read_to_string("/proc/meminfo").unwrap_or_default()),
        most_pictures_of_the_screen: most_pictures(Path::new("/sys/class/drm")),
        saves_power: matches!(profile.as_deref(), Some("low-power" | "quiet")),
        processor_is_held_back: is_held_back(Path::new("/sys/devices/system/cpu/cpu0/cpufreq")),
        nvidia_driver: nvidia_version(&nvidia),
        screen_hangs_on_a_weaker_card: cards::screen_hangs_on_a_weaker_card(),
        details: details(),
    }
}

fn megabytes(meminfo: &str, name: &str) -> u64 {
    let line = meminfo.lines().find_map(|line| line.strip_prefix(name));
    let number = line.and_then(|rest| rest.trim().strip_suffix(" kB")?.parse::<u64>().ok());
    number.unwrap_or(0) >> 10
}

fn details() -> Vec<String> {
    let processor = Path::new("/sys/devices/system/cpu/cpu0/cpufreq");
    let of = |file: &str| first_line(processor.join(file)).unwrap_or("?".into());
    let or_none = |path: &str| first_line(path).unwrap_or("none".into());
    let meminfo = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let swap_free = megabytes(&meminfo, "SwapFree:");
    let swap_total = megabytes(&meminfo, "SwapTotal:");
    let supply = match power::look() {
        Power::Socket => "no battery",
        Power::BatteryIsCharging => "laptop, plugged in",
        Power::BatteryRunsDown => "laptop, on battery",
    };
    let load = or_none("/proc/loadavg");
    let load: Vec<&str> = load.split(' ').take(3).collect();
    let mut details = vec![
        format!(
            "Power: {supply}, profile {}, {} with {}, {} preference",
            or_none("/sys/firmware/acpi/platform_profile"),
            of("scaling_driver"),
            of("scaling_governor"),
            of("energy_performance_preference"),
        ),
        format!(
            "Memory now: {} MB free, swap {} of {swap_total} MB used, large pages {}",
            megabytes(&meminfo, "MemAvailable:"),
            swap_total.saturating_sub(swap_free),
            or_none("/sys/kernel/mm/transparent_hugepage/enabled"),
        ),
        format!("Load: {}", load.join(" ")),
    ];
    details.extend(cards::about());
    details
}

#[cfg(test)]
#[test]
fn answers_of_the_system() {
    assert_eq!(
        free_memory("MemTotal: 9 kB\nMemAvailable:    2048 kB\n"),
        Some(2 << 20)
    );
    assert_eq!(free_memory(""), None);
    let open = "NVRM version: NVIDIA UNIX Open Kernel Module for x86_64  595.71.05  Release Build";
    assert_eq!(nvidia_version(open), Some(595));
    let closed = "NVRM version: NVIDIA UNIX x86_64 Kernel Module  470.256.02  Thu May  2";
    assert_eq!(nvidia_version(closed), Some(470));
    assert_eq!(nvidia_version(""), None);

    let folder = std::env::temp_dir().join(format!("yx-state-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let write = |file: &str, text: &str| fs::write(folder.join(file), text).unwrap();
    assert!(!is_held_back(&folder));
    write("scaling_governor", "powersave\n");
    write("scaling_driver", "acpi-cpufreq\n");
    assert!(is_held_back(&folder));
    write("scaling_driver", "intel_pstate\n");
    assert!(!is_held_back(&folder));
    fs::remove_dir_all(folder).unwrap();
}
