use std::collections::HashMap;
use std::ffi::c_int;
use std::fs::read_to_string;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use super::mach::{token, TASK};
use crate::mac::images;
use crate::mac::system::fail;
use crate::sys;
use crate::util::*;

pub const VERSION: [u32; 3] = [12, 7, 6];
const BUILD: &str = "21H1320";
const KERNEL: &str = "21.6.0";

mod c {
    use std::ffi::c_int;

    extern "C" {
        pub fn getrusage(w: c_int, r: *mut [i64; 18]) -> c_int;
        pub fn gethostname(b: *mut u8, n: usize) -> c_int;
        pub fn getloadavg(o: *mut f64, n: c_int) -> c_int;
    }
}

pub struct Cpu {
    pub logical: u32,
    pub physical: u32,
    pub packages: u32,
    pub name: String,
    pub vendor: String,
    family: u32,
    model: u32,
    stepping: u32,
    flags: String,
    hz: u64,
    min_hz: u64,
    line: u64,
    l1i: u64,
    l1d: u64,
    l2: u64,
    l3: u64,
    l2_share: u64,
    l3_share: u64,
}

pub fn cpu() -> &'static Cpu {
    static C: OnceLock<Cpu> = OnceLock::new();
    C.get_or_init(|| {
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
        cpu
    })
}

fn table(f: &str) -> HashMap<String, u64> {
    let k = if f.ends_with("meminfo") { 1024 } else { 1 };
    read_to_string(f)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let mut w = line.split_whitespace();
            Some((
                w.next()?.trim_end_matches(':').to_string(),
                w.next()?.parse::<u64>().ok()? * k,
            ))
        })
        .collect()
}

pub fn memory() -> u64 {
    static M: OnceLock<u64> = OnceLock::new();
    *M.get_or_init(|| table("/proc/meminfo").get("MemTotal").copied().unwrap_or(0))
}

fn own() -> [u64; 5] {
    let map = table("/proc/self/status");
    let g = |k: &str| map.get(k).copied().unwrap_or(0) * 1024;
    [
        g("VmSize"),
        g("VmRSS"),
        g("RssFile") + g("RssShmem"),
        g("VmHWM"),
        g("VmSwap"),
    ]
}

fn ticks() -> Vec<[u32; 4]> {
    read_to_string("/proc/stat")
        .unwrap_or_default()
        .lines()
        .take_while(|l| l.starts_with("cpu"))
        .map(|line| {
            let list: Vec<u64> = line
                .split_whitespace()
                .skip(1)
                .filter_map(|x| x.parse().ok())
                .collect();
            let g = |i: usize| list.get(i).copied().unwrap_or(0);
            [
                g(0) as u32,
                (g(2) + g(5) + g(6) + g(7)) as u32,
                (g(3) + g(4)) as u32,
                g(1) as u32,
            ]
        })
        .collect()
}

fn own_times() -> (u64, u64) {
    let mut u = [0; 18];
    unsafe {
        c::getrusage(0, &mut u);
    }
    (
        (u[0] * 1_000_000 + u[1]) as u64,
        (u[2] * 1_000_000 + u[3]) as u64,
    )
}

pub unsafe fn put_usage(l: &[i64; 18], o: usize) {
    write_at(o, *l);
    write_at(o + 32, l[4] * 1024);
}

enum Value {
    I(u32),
    Q(u64),
    S(String),
    B(Vec<u8>),
}

fn bytes(value: Value) -> Vec<u8> {
    match value {
        Value::I(n) => n.to_le_bytes().to_vec(),
        Value::Q(n) => n.to_le_bytes().to_vec(),
        Value::S(text) => {
            let mut b = text.into_bytes();
            b.push(0);
            b
        }
        Value::B(b) => b,
    }
}

fn leaf(l: u32) -> std::arch::x86_64::CpuidResult {
    std::arch::x86_64::__cpuid_count(l, 0)
}

fn sysctl_value(name: &str) -> Option<Value> {
    use Value::*;
    let c = cpu();
    let flag = |f: &str| I(c.flags.contains(&format!(" {f} ")) as u32);
    let file = |p: &str| read_to_string(p).unwrap_or_default().trim().to_string();
    let long = |v: &[u64]| B(v.iter().flat_map(|x| x.to_le_bytes()).collect());
    if let Some(f) = name.strip_prefix("hw.optional.") {
        return Some(match f {
            "sse" | "sse2" | "avx2_0" | "mmx" | "floatingpoint" | "x86_64" | "sse3"
            | "supplementalsse3" | "sse4_1" | "sse4_2" | "avx1_0" | "aes" | "rdrand" | "f16c"
            | "enfstrg" | "fma" | "bmi1" | "bmi2" | "rtm" | "hle" | "adx" | "mpx" | "sgx"
            | "avx512f" | "avx512cd" | "avx512dq" | "avx512bw" | "avx512vl" | "avx512ifma"
            | "avx512vbmi" => flag(match f {
                "floatingpoint" => "fpu",
                "x86_64" => "lm",
                "sse3" => "pni",
                "supplementalsse3" => "ssse3",
                "avx1_0" => "avx",
                "avx2_0" => "avx2",
                "enfstrg" => "erms",
                "avx512ifma" => "avx512ifma",
                "avx512vbmi" => "avx512vbmi",
                f => f,
            }),
            _ => return None,
        });
    }
    Some(match name {
        "hw.ncpu"
        | "hw.logicalcpu"
        | "hw.logicalcpu_max"
        | "hw.activecpu"
        | "hw.availcpu"
        | "machdep.cpu.thread_count" => I(c.logical),
        "hw.physicalcpu" | "hw.physicalcpu_max" | "machdep.cpu.core_count" => I(c.physical),
        "hw.packages" => I(c.packages),
        "machdep.cpu.logical_per_package" => I(c.logical / c.packages),
        "machdep.cpu.cores_per_package" => I(c.physical / c.packages),
        "hw.memsize" => Q(memory()),
        "hw.physmem" | "hw.usermem" => I(memory().min(u32::MAX as u64) as u32),
        "hw.pagesize" | "vm.pagesize" => Q(4096),
        "hw.pagesize32" => Q(4096),
        "hw.byteorder" => I(1234),
        "hw.model" | "hw.machine" | "hw.target" => S("x86_64".into()),
        "hw.cputype" => I(7),
        "hw.cpusubtype" => I(if c.flags.contains(" avx2 ") { 8 } else { 3 }),
        "hw.cpu64bit_capable" | "hw.vectorunit" | "hw.epoch" => I(1),
        "hw.cpufamily" => I(0),
        "hw.cpufrequency" | "hw.cpufrequency_max" => Q(c.hz),
        "hw.cpufrequency_min" => Q(c.min_hz),
        "hw.tbfrequency" => Q(1_000_000_000),
        "hw.cachelinesize" => Q(c.line),
        "hw.l1icachesize" if c.l1i > 0 => Q(c.l1i),
        "hw.l1dcachesize" if c.l1d > 0 => Q(c.l1d),
        "hw.l2cachesize" if c.l2 > 0 => Q(c.l2),
        "hw.l3cachesize" if c.l3 > 0 => Q(c.l3),
        "hw.cacheconfig" => long(&[
            c.logical as u64,
            c.l2_share.min(2),
            c.l2_share,
            c.l3_share,
            0,
            0,
            0,
            0,
            0,
            0,
        ]),
        "hw.cachesize" => long(&[memory(), c.l1d, c.l2, c.l3, 0, 0, 0, 0, 0, 0]),
        "machdep.cpu.brand_string" => S(c.name.clone()),
        "machdep.cpu.vendor" => S(c.vendor.clone()),
        "machdep.cpu.family" => I(c.family),
        "machdep.cpu.model" => I(c.model),
        "machdep.cpu.stepping" => I(c.stepping),
        "machdep.cpu.signature" => I(leaf(1).eax),
        "machdep.cpu.brand" => I(leaf(1).ebx & 255),
        "machdep.cpu.max_basic" => I(leaf(0).eax),
        "machdep.cpu.cache.linesize" => I(c.line as u32),
        "machdep.cpu.cache.size" => I((c.l2 / 1024) as u32),
        "machdep.cpu.feature_bits" => {
            let l = leaf(1);
            Q(l.edx as u64 | (l.ecx as u64) << 32)
        }
        "machdep.cpu.extfeature_bits" => {
            let l = leaf(0x8000_0001);
            Q(l.edx as u64 | (l.ecx as u64) << 32)
        }
        "machdep.cpu.leaf7_feature_bits" => {
            let l = leaf(7);
            Q(l.ebx as u64 | (l.ecx as u64) << 32)
        }
        "machdep.cpu.features" => S([
            ("fpu", "FPU"),
            ("mmx", "MMX"),
            ("sse", "SSE"),
            ("sse2", "SSE2"),
            ("pni", "SSE3"),
            ("ssse3", "SSSE3"),
            ("fma", "FMA"),
            ("sse4_1", "SSE4.1"),
            ("sse4_2", "SSE4.2"),
            ("popcnt", "POPCNT"),
            ("aes", "AES"),
            ("f16c", "F16C"),
            ("avx", "AVX1.0"),
        ]
        .iter()
        .filter(|x| c.flags.contains(&format!(" {} ", x.0)))
        .map(|x| x.1)
        .collect::<Vec<_>>()
        .join(" ")),
        "machdep.cpu.leaf7_features" => S([
            ("bmi1", "BMI1"),
            ("avx2", "AVX2"),
            ("bmi2", "BMI2"),
            ("adx", "ADX"),
            ("avx512f", "AVX512F"),
        ]
        .iter()
        .filter(|x| c.flags.contains(&format!(" {} ", x.0)))
        .map(|x| x.1)
        .collect::<Vec<_>>()
        .join(" ")),
        "kern.ostype" => S("Darwin".into()),
        "kern.osrelease" => S(KERNEL.into()),
        "kern.osversion" => S(BUILD.into()),
        "kern.osproductversion" => S(version()),
        "kern.version" => S(kernel()),
        "kern.osrevision" => I(199506),
        "kern.hostname" => S(host_name()),
        "kern.boottime" => long(&[table("/proc/stat").get("btime").copied().unwrap_or(0), 0]),
        "kern.argmax" => I(1 << 20),
        "kern.ngroups" => I(16),
        "kern.nx" => I(flag_on(c, "nx")),
        "kern.posix1version" => I(200112),
        "kern.job_control" | "kern.saved_ids" => I(1),
        "kern.maxfiles" => I(file("/proc/sys/fs/file-max")
            .parse::<u64>()
            .unwrap_or(0)
            .min(i32::MAX as u64) as u32),
        "kern.maxfilesperproc" => {
            let mut list = [0u64; 2];
            unsafe {
                super::files::getrlimit(8, &mut list);
            }
            I(list[1].min(i32::MAX as u64) as u32)
        }
        "kern.num_files" => I(file("/proc/sys/fs/file-nr")
            .split_whitespace()
            .next()
            .and_then(|x| x.parse().ok())
            .unwrap_or(0)),
        "kern.maxproc" | "kern.maxprocperuid" => {
            I(file("/proc/sys/kernel/pid_max").parse().unwrap_or(0))
        }
        "kern.ipc.somaxconn" => I(file("/proc/sys/net/core/somaxconn").parse().unwrap_or(0)),
        "kern.ipc.maxsockbuf" => I(file("/proc/sys/net/core/rmem_max").parse().unwrap_or(0)),
        "kern.hv_vmm_present" => I(flag_on(c, "hypervisor")),
        "vm.loadavg" => {
            let list = load();
            B([list[0] as u32, list[1] as u32, list[2] as u32, 0]
                .iter()
                .flat_map(|x| x.to_le_bytes())
                .chain(1000u64.to_le_bytes())
                .collect())
        }
        "vm.swapusage" => {
            let map = table("/proc/meminfo");
            let (a, f) = (
                map.get("SwapTotal").copied().unwrap_or(0),
                map.get("SwapFree").copied().unwrap_or(0),
            );
            long(&[a, f, a - f, 4096])
        }
        _ => return None,
    })
}

fn flag_on(c: &Cpu, f: &str) -> u32 {
    c.flags.contains(&format!(" {f} ")) as u32
}

pub fn version() -> String {
    let [a, b, c] = VERSION;
    if c == 0 {
        format!("{a}.{b}")
    } else {
        format!("{a}.{b}.{c}")
    }
}

fn kernel() -> String {
    format!("Darwin Kernel Version {KERNEL}")
}

fn host_name() -> String {
    let mut b = [0u8; 256];
    unsafe {
        c::gethostname(b.as_mut_ptr(), 255);
        astr(b.as_ptr())
    }
}

fn load() -> [f64; 3] {
    let mut list = [0.0; 3];
    unsafe {
        c::getloadavg(list.as_mut_ptr(), 3);
    }
    list.map(|x| x * 1000.0)
}

const MIB: &[(&[i32], &str)] = &[
    (&[1, 1], "kern.ostype"),
    (&[1, 2], "kern.osrelease"),
    (&[1, 3], "kern.osrevision"),
    (&[1, 4], "kern.version"),
    (&[1, 6], "kern.maxproc"),
    (&[1, 7], "kern.maxfiles"),
    (&[1, 8], "kern.argmax"),
    (&[1, 10], "kern.hostname"),
    (&[1, 18], "kern.ngroups"),
    (&[1, 21], "kern.boottime"),
    (&[1, 29], "kern.maxfilesperproc"),
    (&[1, 65], "kern.osversion"),
    (&[2, 2], "vm.loadavg"),
    (&[2, 5], "vm.swapusage"),
    (&[6, 1], "hw.machine"),
    (&[6, 2], "hw.model"),
    (&[6, 3], "hw.ncpu"),
    (&[6, 4], "hw.byteorder"),
    (&[6, 5], "hw.physmem"),
    (&[6, 6], "hw.usermem"),
    (&[6, 7], "hw.pagesize"),
    (&[6, 12], "hw.epoch"),
    (&[6, 13], "hw.floatingpoint"),
    (&[6, 15], "hw.cpufrequency"),
    (&[6, 16], "hw.cachelinesize"),
    (&[6, 17], "hw.l1icachesize"),
    (&[6, 18], "hw.l1dcachesize"),
    (&[6, 20], "hw.l2cachesize"),
    (&[6, 22], "hw.l3cachesize"),
    (&[6, 23], "hw.tbfrequency"),
    (&[6, 24], "hw.memsize"),
    (&[6, 25], "hw.availcpu"),
];

unsafe fn give(bytes: Vec<u8>, pointer: usize, count: *mut usize) -> c_int {
    if count.is_null() {
        return 0;
    }
    if pointer == 0 {
        *count = bytes.len();
        return 0;
    }
    let k = bytes.len().min(*count);
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), pointer as *mut u8, k);
    *count = k;
    if k < bytes.len() {
        fail(12)
    } else {
        0
    }
}

unsafe fn process(pid: i32) -> Option<Vec<u8>> {
    let text = read_to_string(format!("/proc/{pid}/status")).ok()?;
    let g = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key))
            .map(|v| v.split_whitespace().next().unwrap_or("").to_string())
            .unwrap_or_default()
    };
    let mut bytes = vec![0u8; 648];
    let p = bytes.as_mut_ptr() as usize;
    write_at(p, started(pid));
    write_at(
        p + 32,
        4u32 | if g("TracerPid:") != "0" { 0x800 } else { 0 },
    );
    write_at(
        p + 36,
        match g("State:").as_str() {
            "R" => 2u8,
            "Z" => 5,
            "T" => 4,
            _ => 3,
        },
    );
    write_at(p + 40, pid);
    let name = g("Name:");
    put_ansi(&name[..name.len().min(16)], (p + 243) as *mut u8, 17);
    let u: u32 = g("Uid:").parse().unwrap_or(0);
    write_at(p + 392, u);
    write_at(p + 420, u);
    write_at(p + 560, g("PPid:").parse::<i32>().unwrap_or(0));
    Some(bytes)
}

fn started(pid: i32) -> [u64; 2] {
    let text = read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    let t: u64 = text
        .rsplit_once(") ")
        .and_then(|x| x.1.split(' ').nth(19)?.parse().ok())
        .unwrap_or(0);
    [
        table("/proc/stat").get("btime").copied().unwrap_or(0) + t / 100,
        t % 100 * 10_000,
    ]
}

unsafe fn words(list: &[u32], pointer: usize, c: *mut u32) -> c_int {
    let n = (*c as usize).min(list.len());
    std::ptr::copy_nonoverlapping(list.as_ptr(), pointer as *mut u32, n);
    *c = n as u32;
    0
}

fn two(v: u64) -> [u32; 2] {
    [v as u32, (v >> 32) as u32]
}

fn memory_counts() -> ([u32; 15], [u32; 38]) {
    static LAST: Mutex<Option<(Instant, ([u32; 15], [u32; 38]))>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if let Some((start, v)) = &*last {
        if start.elapsed().as_millis() < 100 {
            return *v;
        }
    }
    let (map, v) = (table("/proc/meminfo"), table("/proc/vmstat"));
    let pg = |k: &str| (map.get(k).copied().unwrap_or(0) / 4096) as u32;
    let n = |k: &str| v.get(k).copied().unwrap_or(0);
    let wired = pg("Unevictable") + pg("Slab") + pg("KernelStack") + pg("PageTables");
    let (z, i, o, f, r) = (
        two(n("pgalloc_normal")),
        two(n("pgpgin") / 4),
        two(n("pgpgout") / 4),
        two(n("pgfault")),
        two(n("pgactivate")),
    );
    let (si, so, dz, cz) = (
        two(n("pswpin")),
        two(n("pswpout")),
        two(n("zswpin")),
        two(n("zswpout")),
    );
    let v = (
        [
            pg("MemFree"),
            pg("Active"),
            pg("Inactive"),
            wired,
            z[0],
            r[0],
            i[0],
            o[0],
            f[0],
            0,
            0,
            0,
            0,
            0,
            0,
        ],
        [
            pg("MemFree"),
            pg("Active"),
            pg("Inactive"),
            wired,
            z[0],
            z[1],
            r[0],
            r[1],
            i[0],
            i[1],
            o[0],
            o[1],
            f[0],
            f[1],
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            dz[0],
            dz[1],
            cz[0],
            cz[1],
            si[0],
            si[1],
            so[0],
            so[1],
            pg("Zswap"),
            0,
            pg("Cached") + pg("Buffers"),
            pg("AnonPages"),
            pg("Zswapped"),
            0,
        ],
    );
    *last = Some((Instant::now(), v));
    v
}

crate::apis_c! {
    fn sysctlbyname(n: *const u8, p: usize, l: *mut usize, new: usize, nl: usize) -> c_int {
        if new != 0 {
            return fail(1);
        }
        match sysctl_value(&astr(n)) {
            Some(v) => give(bytes(v), p, l),
            None => fail(2),
        }
    }

    fn sysctl(m: *const c_int, k: u32, p: usize, l: *mut usize, new: usize, nl: usize) -> c_int {
        let m = std::slice::from_raw_parts(m, k as usize);
        if new != 0 {
            return fail(1);
        }
        if m == [0, 3] {
            return fail(2);
        }
        if let [i32::MAX, i] = m {
            return match NAMES
                .lock()
                .unwrap()
                .get(*i as usize)
                .and_then(|n| sysctl_value(n))
            {
                Some(v) => give(bytes(v), p, l),
                None => fail(2),
            };
        }
        if let [1, 14, 1, pid, ..] = m {
            return match process(*pid) {
                Some(v) => give(v, p, l),
                None => {
                    if !l.is_null() {
                        *l = 0;
                    }
                    0
                }
            };
        }
        if let [1, 49, pid] = m {
            let bytes = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
            if bytes.is_empty() {
                return fail(22);
            }
            let mut data = (bytes.iter().filter(|x| **x == 0).count() as u32)
                .to_le_bytes()
                .to_vec();
            data.extend(bytes.split(|x| *x == 0).next().unwrap());
            data.push(0);
            data.extend(&bytes);
            return give(data, p, l);
        }
        match MIB
            .iter()
            .find(|x| x.0 == m)
            .and_then(|x| sysctl_value(x.1))
        {
            Some(Value::Q(v)) if !l.is_null() && *l == 4 && p != 0 => {
                give((v as u32).to_le_bytes().to_vec(), p, l)
            }
            Some(v) => give(bytes(v), p, l),
            None => fail(2),
        }
    }

    fn sysctlnametomib(n: *const u8, m: *mut c_int, k: *mut usize) -> c_int {
        let name = astr(n);
        if let Some(x) = MIB.iter().find(|x| x.1 == name) {
            if *k < x.0.len() {
                return fail(12);
            }
            std::ptr::copy_nonoverlapping(x.0.as_ptr(), m, x.0.len());
            *k = x.0.len();
            return 0;
        }
        if sysctl_value(&name).is_none() {
            return fail(2);
        }
        if *k < 2 {
            return fail(12);
        }
        let mut names = NAMES.lock().unwrap();
        let i = names.iter().position(|x| *x == name).unwrap_or_else(|| {
            names.push(name);
            names.len() - 1
        });
        *m = i32::MAX;
        *m.add(1) = i as i32;
        *k = 2;
        0
    }

    fn uname(o: usize) -> c_int {
        std::ptr::write_bytes(o as *mut u8, 0, 1280);
        for (i, text) in [
            "Darwin".to_string(),
            host_name(),
            KERNEL.into(),
            kernel(),
            "x86_64".into(),
        ]
        .iter()
        .enumerate()
        {
            put_ansi(text, (o + i * 256) as *mut u8, 256);
        }
        0
    }

    fn _availability_version_check(n: u32, list: *const [u32; 2]) -> bool {
        let now = VERSION[0] << 16 | VERSION[1] << 8 | VERSION[2];
        (0..n as usize).any(|i| {
            let [p, w] = *list.add(i);
            p == 1 && now >= w
        })
    }

    fn __isPlatformVersionAtLeast(p: u32, a: u32, b: u32, c: u32) -> c_int {
        (p == 1 && VERSION >= [a, b, c]) as c_int
    }

    fn __isOSVersionAtLeast(a: c_int, b: c_int, c: c_int) -> c_int {
        (VERSION >= [a as u32, b as u32, c as u32]) as c_int
    }

    fn gethostuuid(o: usize, t: usize) -> c_int {
        fail(45)
    }

    fn getrusage(w: c_int, o: usize) -> c_int {
        let mut u = [0; 18];
        let result = c::getrusage(w, &mut u);
        if result == 0 {
            put_usage(&u, o);
        }
        result
    }

    fn host_page_size(h: u32, o: *mut usize) -> c_int {
        *o = 4096;
        0
    }

    fn host_info(h: u32, k: c_int, o: usize, c: *mut u32) -> c_int {
        let u = cpu();
        if k != 1 {
            return 4;
        }
        let m = two(memory());
        words(
            &[
                u.logical,
                u.logical,
                memory().min(0x8000_0000) as u32,
                7,
                8,
                0,
                u.physical,
                u.physical,
                u.logical,
                u.logical,
                m[0],
                m[1],
            ],
            o,
            c,
        )
    }

    fn host_statistics(h: u32, k: c_int, o: usize, c: *mut u32) -> c_int {
        match k {
            1 => {
                let l = load();
                words(&[l[0] as u32, l[1] as u32, l[2] as u32, 0, 0, 0], o, c)
            }
            3 => words(&ticks().first().copied().unwrap_or_default(), o, c),
            2 | 4 => {
                let (a, b) = memory_counts();
                if k == 2 {
                    words(&a, o, c)
                } else {
                    words(&b, o, c)
                }
            }
            _ => 4,
        }
    }

    fn host_processor_info(h: u32, k: c_int, n: *mut u32, o: *mut usize, c: *mut u32) -> c_int {
        let list: Vec<u32> = match k {
            2 => ticks().into_iter().skip(1).flatten().collect(),
            1 => (0..cpu().logical)
                .flat_map(|i| [7, 8, 1, i, (i == 0) as u32])
                .collect(),
            _ => return 4,
        };
        let error = super::mach::vm_allocate(TASK, o, list.len() * 4, 1);
        if error != 0 {
            return error;
        }
        std::ptr::copy_nonoverlapping(list.as_ptr(), *o as *mut u32, list.len());
        *n = cpu().logical;
        *c = list.len() as u32;
        0
    }

    fn task_info(t: u32, k: u32, o: usize, c: *mut u32) -> c_int {
        if t != TASK {
            return 4;
        }
        let ((u, s), m) = (own_times(), own());
        let (us, ss) = (
            [(u / 1_000_000) as u32, (u % 1_000_000) as u32],
            [(s / 1_000_000) as u32, (s % 1_000_000) as u32],
        );
        let (list, r, top) = (two(m[0]), two(m[1]), two(m[3]));
        let private = m[1] - m[2].min(m[1]);
        match k {
            20 => words(
                &[
                    list[0], list[1], r[0], r[1], top[0], top[1], us[0], us[1], ss[0], ss[1], 1, 0,
                ],
                o,
                c,
            ),
            5 | 18 => words(
                &[0, list[0], list[1], r[0], r[1], us[0], us[1], ss[0], ss[1], 1],
                o,
                c,
            ),
            4 => words(
                &[
                    0,
                    m[0].min(u32::MAX as u64) as u32,
                    m[1].min(u32::MAX as u64) as u32,
                    us[0],
                    us[1],
                    ss[0],
                    ss[1],
                    1,
                ],
                o,
                c,
            ),
            3 => words(&[us[0], us[1], ss[0], ss[1]], o, c),
            15 => words(&token(), o, c),
            22 => {
                let q = [
                    m[0],
                    0,
                    m[1],
                    m[3],
                    0,
                    0,
                    private,
                    private,
                    m[2],
                    m[2],
                    0,
                    0,
                    0,
                    0,
                    0,
                    m[4],
                    m[4],
                    0,
                    private + m[4],
                    0x1000,
                    0x7fff_ffff_f000,
                ];
                let mut w: Vec<u32> = q.iter().flat_map(|x| two(*x)).collect();
                w[3] = 4096;
                words(&w, o, c)
            }
            _ => 4,
        }
    }

    fn proc_pidinfo(pid: c_int, k: c_int, a: u64, o: usize, count: c_int) -> c_int {
        let me = pid == sys::getpid();
        let need = |k: c_int| count < k;
        match k {
            1 if me => {
                let list: Vec<i32> = std::fs::read_dir("/proc/self/fd")
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter_map(|e| e.file_name().to_string_lossy().parse().ok())
                    .collect();
                if o == 0 {
                    return (list.len() as c_int + 16) * 8;
                }
                let m = list.len().min(count as usize / 8);
                for (i, f) in list.iter().take(m).enumerate() {
                    let link = std::fs::read_link(format!("/proc/self/fd/{f}"))
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    write_at(
                        o + i * 8,
                        [
                            *f,
                            if link.starts_with("socket:") {
                                2
                            } else if link.starts_with("pipe:") {
                                6
                            } else if link.contains("eventpoll") {
                                5
                            } else {
                                1
                            },
                        ],
                    );
                }
                m as c_int * 8
            }
            2 | 3 => {
                if need(if k == 2 { 232 } else { 136 }) {
                    return 0;
                }
                let Some(i) = process(pid) else {
                    fail(3);
                    return 0;
                };
                let i = i.as_ptr() as usize;
                std::ptr::write_bytes(o as *mut u8, 0, 136);
                let u: u32 = read_at(i + 392);
                write_at(o, [0u32, 2, 0, pid as u32, read_at(i + 560), u, u, u, u, u, u]);
                std::ptr::copy_nonoverlapping((i + 243) as *const u8, (o + 48) as *mut u8, 16);
                std::ptr::copy_nonoverlapping((i + 243) as *const u8, (o + 64) as *mut u8, 17);
                write_at(o + 120, started(pid));
                if k == 2 {
                    return 136 + put_task(o + 136);
                }
                136
            }
            4 if me => {
                if need(96) {
                    return 0;
                }
                put_task(o)
            }
            11 => proc_pidpath(pid, o, count as u32),
            _ => {
                fail(if me { 22 } else { 3 });
                0
            }
        }
    }

    fn proc_pidpath(pid: c_int, o: usize, n: u32) -> c_int {
        let path = if pid == sys::getpid() {
            images()[0].path.to_string_lossy().into_owned()
        } else {
            match std::fs::read_link(format!("/proc/{pid}/exe")) {
                Ok(p) => p.to_string_lossy().into_owned(),
                Err(_) => {
                    fail(3);
                    return 0;
                }
            }
        };
        if path.len() >= n as usize {
            fail(12);
            return 0;
        }
        put_ansi(&path, o as *mut u8, n);
        path.len() as c_int
    }

    fn proc_name(pid: c_int, o: usize, n: u32) -> c_int {
        let text = if pid == sys::getpid() {
            images()[0]
                .path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        } else {
            read_to_string(format!("/proc/{pid}/comm"))
                .unwrap_or_default()
                .trim()
                .into()
        };
        let s = &text[..text.len().min(n as usize - 1)];
        put_ansi(s, o as *mut u8, n);
        s.len() as c_int
    }

    fn proc_get_wakemon_params(pid: c_int, a: usize, b: usize) -> c_int {
        fail(45)
    }

    fn getprogname() -> usize {
        static N: OnceLock<usize> = OnceLock::new();
        *N.get_or_init(|| {
            std::ffi::CString::new(
                images()[0]
                    .path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .as_bytes(),
            )
            .unwrap()
            .into_raw() as usize
        })
    }

    fn setprogname(n: usize) {}

    fn issetugid() -> c_int {
        0
    }

    fn getlogin() -> usize {
        let user = super::files::getpwuid(ids());
        if user == 0 {
            0
        } else {
            read_at(user)
        }
    }
}

fn ids() -> u32 {
    extern "C" {
        fn getuid() -> u32;
    }
    unsafe { getuid() }
}

unsafe fn put_task(pointer: usize) -> c_int {
    let ((u, s), m) = (own_times(), own());
    std::ptr::write_bytes(pointer as *mut u8, 0, 96);
    write_at(pointer, [m[0], m[1], u * 1000, s * 1000]);
    let n = std::fs::read_dir("/proc/self/task").map_or(1, |d| d.count()) as i32;
    write_at(pointer + 48, 1i32);
    write_at(pointer + 84, [n, 1, 31]);
    96
}

static NAMES: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn more(map: &mut HashMap<&'static str, usize>) {
    map.insert("host_statistics64", host_statistics as *const () as usize);
    map.insert("vm_page_mask", crate::mac::objc::cell(4095));
    map.insert("vm_kernel_page_size", crate::mac::objc::cell(4096));
    map.insert("vm_kernel_page_mask", crate::mac::objc::cell(4095));
}
