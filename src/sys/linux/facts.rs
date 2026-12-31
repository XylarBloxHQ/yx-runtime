use std::collections::HashMap;
use std::fs::read_to_string;
use std::path::PathBuf;

use super::super::facts::{Mapping, Memory, MemoryWork, OwnMemory, Program, Thread};
use super::super::page_size;

const TICKS_A_SECOND: u64 = 100;
const MICROSECONDS_A_TICK: u64 = 10_000;

fn number_in(path: &str) -> u64 {
    let text = read_to_string(path).unwrap_or_default();
    let first = text.split_whitespace().next();
    first.and_then(|word| word.parse().ok()).unwrap_or(0)
}

fn table(path: &str) -> HashMap<String, u64> {
    let text = read_to_string(path).unwrap_or_default();
    let line = |line: &str| {
        let mut words = line.split_whitespace();
        let name = words.next()?.trim_end_matches(':');
        Some((name.to_string(), words.next()?.parse().ok()?))
    };
    text.lines().filter_map(line).collect()
}

struct Stat {
    name: String,
    state: char,
    numbers: Vec<u64>,
}

fn stat(path: &str) -> Option<Stat> {
    let text = read_to_string(path).ok()?;
    let (start, rest) = text.rsplit_once(") ")?;
    let (_, name) = start.split_once('(')?;
    Some(Stat {
        name: name.into(),
        state: rest.chars().next()?,
        numbers: rest
            .split(' ')
            .map(|word| word.trim().parse().unwrap_or(0))
            .collect(),
    })
}

pub fn program(number: i32) -> Option<Program> {
    const START: usize = 19;
    let text = read_to_string(format!("/proc/{number}/status")).ok()?;
    let word = |name: &str| {
        let line = text.lines().find_map(|line| line.strip_prefix(name));
        line.and_then(|line| line.split_whitespace().next())
            .unwrap_or("")
    };
    let stat = stat(&format!("/proc/{number}/stat"));
    let ticks = stat
        .as_ref()
        .and_then(|stat| stat.numbers.get(START).copied())
        .unwrap_or(0);
    Some(Program {
        parent: word("PPid:").parse().unwrap_or(0),
        user: word("Uid:").parse().unwrap_or(0),
        start: [
            start_of_the_system() + ticks / TICKS_A_SECOND,
            ticks % TICKS_A_SECOND * MICROSECONDS_A_TICK,
        ],
        state: word("State:").chars().next().unwrap_or('S'),
        name: word("Name:").into(),
        is_debugged: word("TracerPid:") != "0",
    })
}

pub fn programs() -> Vec<i32> {
    super::numbers_in("/proc")
}

pub fn path_of_program(number: i32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{number}/exe")).ok()
}

pub fn words_of_program(number: i32) -> Vec<u8> {
    std::fs::read(format!("/proc/{number}/cmdline")).unwrap_or_default()
}

fn time_used_by(thread: u32) -> Option<u64> {
    extern "C" {
        fn clock_gettime(clock: i32, time: *mut [i64; 2]) -> i32;
    }
    const ONE_THREAD: i32 = 4;
    const ALL_TIME: i32 = 2;
    let clock = !(thread as i32) << 3 | ONE_THREAD | ALL_TIME;
    let mut time = [0; 2];
    let known = unsafe { clock_gettime(clock, &mut time) == 0 };
    known.then(|| time[0] as u64 * 1_000_000 + time[1] as u64 / 1000)
}

pub fn thread(number: u32) -> Option<Thread> {
    const FAULTS: usize = 7;
    const OWN_TIME: usize = 11;
    let Some(stat) = stat(&format!("/proc/self/task/{number}/stat")) else {
        return Some(Thread {
            number,
            name: String::new(),
            state: 'R',
            own: time_used_by(number)?,
            system: 0,
            faults: 0,
        });
    };
    let get = |place: usize| stat.numbers.get(place).copied().unwrap_or(0);
    Some(Thread {
        number,
        own: get(OWN_TIME) * MICROSECONDS_A_TICK,
        system: get(OWN_TIME + 1) * MICROSECONDS_A_TICK,
        faults: get(FAULTS),
        state: stat.state,
        name: stat.name,
    })
}

pub fn own_threads() -> Vec<Thread> {
    super::threads().into_iter().filter_map(thread).collect()
}

pub fn memory() -> Memory {
    let map = table("/proc/meminfo");
    let get = |name: &str| map.get(name).copied().unwrap_or(0) * 1024;
    let kept = ["Unevictable", "Slab", "KernelStack", "PageTables"];
    Memory {
        all: get("MemTotal"),
        free: get("MemFree"),
        active: get("Active"),
        inactive: get("Inactive"),
        wired: kept.into_iter().map(get).sum(),
        cached: get("Cached") + get("Buffers"),
        of_programs: get("AnonPages"),
        packed: get("Zswap"),
        before_packing: get("Zswapped"),
        swap: get("SwapTotal"),
        free_swap: get("SwapFree"),
    }
}

pub fn memory_work() -> MemoryWork {
    let map = table("/proc/vmstat");
    let get = |name: &str| map.get(name).copied().unwrap_or(0);
    MemoryWork {
        taken: get("pgalloc_normal"),
        activated: get("pgactivate"),
        read: get("pgpgin") / 4,
        written: get("pgpgout") / 4,
        faults: get("pgfault"),
        swapped_in: get("pswpin"),
        swapped_out: get("pswpout"),
        unpacked: get("zswpin"),
        packed: get("zswpout"),
    }
}

pub fn own_memory() -> OwnMemory {
    let map = table("/proc/self/status");
    let get = |name: &str| map.get(name).copied().unwrap_or(0) * 1024;
    OwnMemory {
        addresses: get("VmSize"),
        resident: get("VmRSS"),
        of_files: get("RssFile") + get("RssShmem"),
        most: get("VmHWM"),
        swapped: get("VmSwap"),
    }
}

pub fn resident_bytes() -> u64 {
    let text = read_to_string("/proc/self/statm").unwrap_or_default();
    let pages = text.split(' ').nth(1).and_then(|word| word.parse().ok());
    pages.unwrap_or(0) * page_size() as u64
}

pub fn processor_times() -> Vec<[u32; 4]> {
    let text = read_to_string("/proc/stat").unwrap_or_default();
    let lines = text.lines().take_while(|line| line.starts_with("cpu"));
    lines
        .map(|line| {
            let words = line.split_whitespace().skip(1);
            let times: Vec<u64> = words.filter_map(|word| word.parse().ok()).collect();
            let get = |place: usize| times.get(place).copied().unwrap_or(0);
            [
                get(0),
                get(2) + get(5) + get(6) + get(7),
                get(3) + get(4),
                get(1),
            ]
            .map(|time| time as u32)
        })
        .collect()
}

pub fn start_of_the_system() -> u64 {
    table("/proc/stat").get("btime").copied().unwrap_or(0)
}

pub fn most_files() -> u64 {
    number_in("/proc/sys/fs/file-max")
}

pub fn open_files() -> u64 {
    number_in("/proc/sys/fs/file-nr")
}

pub fn most_programs() -> u64 {
    number_in("/proc/sys/kernel/pid_max")
}

pub fn most_waiting_visitors() -> u64 {
    number_in("/proc/sys/net/core/somaxconn")
}

pub fn largest_buffer() -> u64 {
    number_in("/proc/sys/net/core/rmem_max")
}

fn mapping(line: &str) -> Option<Mapping> {
    let mut words = line.splitn(4, ' ');
    let (start, end) = words.next()?.split_once('-')?;
    let rights = words.next()?.as_bytes();
    let offset = u64::from_str_radix(words.next()?, 16).unwrap_or(0);
    let right = |place: usize, letter: u8| (rights[place] == letter) as i32;
    Some(Mapping {
        start: usize::from_str_radix(start, 16).ok()?,
        end: usize::from_str_radix(end, 16).ok()?,
        offset,
        protection: right(0, b'r') | right(1, b'w') << 1 | right(2, b'x') << 2,
        is_shared: rights[3] == b's',
    })
}

pub fn mappings() -> Vec<Mapping> {
    let text = read_to_string("/proc/self/maps").unwrap_or_default();
    text.lines().filter_map(mapping).collect()
}

pub fn mapping_at_or_after(address: usize) -> Option<Mapping> {
    let text = read_to_string("/proc/self/maps").ok()?;
    let line = text.lines().find(|line| {
        let end = line.split([' ', '-']).nth(1);
        end.and_then(|end| usize::from_str_radix(end, 16).ok())
            .is_some_and(|end| end > address)
    });
    mapping(line?)
}
