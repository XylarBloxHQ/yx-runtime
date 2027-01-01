use std::arch::x86_64::{__cpuid_count, CpuidResult};

use crate::mac::cpu::facts;
use crate::mac::posix::info::Cpu;
use crate::sys;

type Flags = &'static [(u32, &'static str)];

const FIRST: Flags = &[
    (0, "pni"),
    (9, "ssse3"),
    (12, "fma"),
    (19, "sse4_1"),
    (20, "sse4_2"),
    (23, "popcnt"),
    (25, "aes"),
    (28, "avx"),
    (29, "f16c"),
    (30, "rdrand"),
    (31, "hypervisor"),
];
const FIRST_OLD: Flags = &[
    (0, "fpu"),
    (4, "tsc"),
    (23, "mmx"),
    (25, "sse"),
    (26, "sse2"),
];
const SEVENTH: Flags = &[
    (2, "sgx"),
    (3, "bmi1"),
    (4, "hle"),
    (5, "avx2"),
    (8, "bmi2"),
    (9, "erms"),
    (11, "rtm"),
    (14, "mpx"),
    (16, "avx512f"),
    (17, "avx512dq"),
    (19, "adx"),
    (21, "avx512ifma"),
    (28, "avx512cd"),
    (30, "avx512bw"),
    (31, "avx512vl"),
];
const SEVENTH_MORE: Flags = &[(1, "avx512vbmi")];
const LATER: Flags = &[(20, "nx"), (29, "lm")];

fn leaf(number: u32, part: u32) -> CpuidResult {
    let group = number & 0x8000_0000;
    let empty = CpuidResult {
        eax: 0,
        ebx: 0,
        ecx: 0,
        edx: 0,
    };
    if __cpuid_count(group, 0).eax < number {
        return empty;
    }
    __cpuid_count(number, part)
}

fn vendor() -> String {
    let first = leaf(0, 0);
    let bytes = [first.ebx, first.edx, first.ecx].map(u32::to_le_bytes);
    String::from_utf8_lossy(bytes.as_flattened()).into()
}

struct Cache {
    level: u32,
    is_for_code: bool,
    size: u64,
    line: u64,
    users: u64,
}

fn caches(is_amd: bool) -> Vec<Cache> {
    const INTELS_LIST: u32 = 4;
    const AMDS_LIST: u32 = 0x8000_001d;
    const FOR_CODE: u32 = 2;
    let list = if is_amd { AMDS_LIST } else { INTELS_LIST };
    let facts = (0..8).map(|part| leaf(list, part));
    facts
        .take_while(|facts| facts.eax & 31 != 0)
        .map(|facts| {
            let line = (facts.ebx & 0xfff) as u64 + 1;
            let parts = (facts.ebx >> 12 & 0x3ff) as u64 + 1;
            let ways = (facts.ebx >> 22) as u64 + 1;
            Cache {
                level: facts.eax >> 5 & 7,
                is_for_code: facts.eax & 31 == FOR_CODE,
                size: line * parts * ways * (facts.ecx as u64 + 1),
                line,
                users: (facts.eax >> 14 & 0xfff) as u64 + 1,
            }
        })
        .collect()
}

fn speeds() -> Option<(u64, u64)> {
    let levels = sys::text("dev.cpu.0.freq_levels")?;
    let speeds = levels
        .split_whitespace()
        .filter_map(|level| level.split('/').next()?.parse::<u64>().ok());
    let speeds: Vec<u64> = speeds.map(|megahertz| megahertz * 1_000_000).collect();
    Some((*speeds.iter().max()?, *speeds.iter().min()?))
}

pub fn read() -> Cpu {
    let vendor = vendor();
    let first = leaf(1, 0);
    let seventh = leaf(7, 0);
    let base_family = first.eax >> 8 & 15;
    let base_model = first.eax >> 4 & 15;
    let is_big = matches!(base_family, 6 | 15);
    let flags: String = [
        (first.ecx, FIRST),
        (first.edx, FIRST_OLD),
        (seventh.ebx, SEVENTH),
        (seventh.ecx, SEVENTH_MORE),
        (leaf(0x8000_0001, 0).edx, LATER),
    ]
    .into_iter()
    .flat_map(|(bits, flags)| flags.iter().filter(move |flag| bits >> flag.0 & 1 != 0))
    .map(|(_, name)| format!("{name} "))
    .collect();
    let number = |name: &str| sys::number(name).unwrap_or(1).max(1) as u32;
    let logical = number("hw.ncpu");
    let usual_speed = sys::number("machdep.tsc_freq").unwrap_or(0);
    let (hz, min_hz) = speeds().unwrap_or((usual_speed, usual_speed));
    let mut cpu = Cpu {
        logical,
        physical: number("kern.smp.cores").min(logical),
        packages: 1,
        name: sys::text("hw.model").unwrap_or_default().trim().into(),
        family: base_family
            + if base_family == 15 {
                first.eax >> 20 & 0xff
            } else {
                0
            },
        model: base_model
            | if is_big {
                (first.eax >> 16 & 15) << 4
            } else {
                0
            },
        stepping: first.eax & 15,
        flags: format!(" {flags}"),
        hz,
        min_hz,
        line: 64,
        l1i: 0,
        l1d: 0,
        l2: 0,
        l3: 0,
        l2_share: 1,
        l3_share: 1,
        vendor,
    };
    for cache in caches(cpu.vendor == "AuthenticAMD") {
        let users = cache.users.min(logical as u64);
        cpu.line = cache.line;
        match cache.level {
            1 if cache.is_for_code => cpu.l1i = cache.size,
            1 => cpu.l1d = cache.size,
            2 => (cpu.l2, cpu.l2_share) = (cache.size, users),
            3 => (cpu.l3, cpu.l3_share) = (cache.size, users),
            _ => {}
        }
    }
    facts::complete(&mut cpu, "");
    cpu
}
