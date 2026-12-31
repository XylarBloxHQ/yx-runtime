use std::fs::read_to_string;

use crate::mac::cpu::facts;
use crate::mac::posix::info::Cpu;

pub fn read() -> Cpu {
    let text = read_to_string("/proc/cpuinfo").unwrap_or_default();
    let all = |key: &str| {
        text.lines()
            .filter(|l| l.starts_with(key))
            .filter_map(|l| Some(l.split_once(':')?.1.trim().to_string()))
            .collect::<Vec<_>>()
    };
    let first = |k: &str| all(k).first().cloned().unwrap_or_default();
    let n = |k: &str| first(k).parse().unwrap_or(0);
    let uniq = |list: Vec<String>| {
        let mut v = list;
        v.sort();
        v.dedup();
        v.len().max(1) as u32
    };
    let phys = all("physical id");
    let logical = all("processor").len().max(1) as u32;
    let cores = uniq(
        phys.iter()
            .zip(all("core id"))
            .map(|(a, b)| format!("{a}:{b}"))
            .collect(),
    );
    let file = |p: String| read_to_string(p).unwrap_or_default().trim().to_string();
    let khz = |f: &str| {
        file(format!("/sys/devices/system/cpu/cpu0/cpufreq/{f}"))
            .parse::<u64>()
            .unwrap_or(0)
            * 1000
    };
    let mhz = (first("cpu MHz").parse::<f64>().unwrap_or(0.0) * 1e6) as u64;
    let mut cpu = Cpu {
        logical,
        physical: if phys.is_empty() { logical } else { cores },
        packages: uniq(phys),
        name: first("model name"),
        vendor: first("vendor_id"),
        family: n("cpu family"),
        model: text
            .lines()
            .find(|l| l.starts_with("model\t"))
            .and_then(|l| l.split_once(':')?.1.trim().parse().ok())
            .unwrap_or(0),
        stepping: n("stepping"),
        flags: format!(" {} ", first("flags")),
        hz: khz("cpuinfo_max_freq"),
        min_hz: khz("cpuinfo_min_freq"),
        line: 64,
        l1i: 0,
        l1d: 0,
        l2: 0,
        l3: 0,
        l2_share: 1,
        l3_share: 1,
    };
    if cpu.hz == 0 {
        cpu.hz = mhz;
    }
    if cpu.min_hz == 0 {
        cpu.min_hz = mhz;
    }
    for i in 0..8 {
        let d = format!("/sys/devices/system/cpu/cpu0/cache/index{i}");
        let g = |f: &str| file(format!("{d}/{f}"));
        let s = g("size");
        if s.is_empty() {
            break;
        }
        let size = s.trim_end_matches(['K', 'M']).parse::<u64>().unwrap_or(0)
            * if s.ends_with('M') { 1 << 20 } else { 1 << 10 };
        let share = g("shared_cpu_list")
            .split(',')
            .map(|rest| {
                rest.split_once('-').map_or(1, |(a, b)| {
                    b.parse::<u64>().unwrap_or(0) + 1 - a.parse::<u64>().unwrap_or(0)
                })
            })
            .sum();
        cpu.line = g("coherency_line_size").parse().unwrap_or(64);
        match (g("level").as_str(), g("type").as_str()) {
            ("1", "Instruction") => cpu.l1i = size,
            ("1", _) => cpu.l1d = size,
            ("2", _) => {
                cpu.l2 = size;
                cpu.l2_share = share;
            }
            ("3", _) => {
                cpu.l3 = size;
                cpu.l3_share = share;
            }
            _ => {}
        }
    }
    if cpu.l1d == 0 {
        let ask = |what| unsafe { crate::mac::ext::sysconf(what) }.max(0) as u64;
        [cpu.l1i, cpu.l1d, cpu.l2, cpu.l3] = [185, 188, 191, 194].map(ask);
    }
    facts::complete(&mut cpu, &text);
    cpu
}
