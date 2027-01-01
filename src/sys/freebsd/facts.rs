use std::ffi::c_int;
use std::path::PathBuf;

use super::super::facts::{Mapping, Memory, MemoryWork, OwnMemory, Program, Thread};
use super::super::{getpid, page_size};
use super::{fact, facts, number, until_zero};

const KERNEL: c_int = 1;
const PROCESSES: c_int = 14;
const WORDS: c_int = 7;
const PATH: c_int = 12;
const MEMORY: c_int = 32;

pub struct ProcessFacts(Vec<u8>);

impl ProcessFacts {
    const SIZE: usize = 1088;
    const NUMBER: usize = 72;
    const PARENT: usize = 76;
    const GROUP: usize = 80;
    const USER: usize = 168;
    const REAL_USER: usize = 172;
    const REAL_GROUP: usize = 180;
    const SIZE_IN_MEMORY: usize = 256;
    const PAGES: usize = 264;
    const RUN_TIME: usize = 328;
    const START: usize = 336;
    const FLAGS: usize = 368;
    const STATE: usize = 388;
    const THREAD_NAME: usize = 394;
    const NAME: usize = 447;
    const REST_OF_THREAD_NAME: usize = 502;
    const THREAD_COUNT: usize = 596;
    const THREAD: usize = 600;
    const TIMES: usize = 608;
    const MOST_IN_MEMORY: usize = Self::TIMES + 32;
    const FAULTS: usize = Self::TIMES + 64;

    fn all(what: c_int, process: i32) -> Vec<ProcessFacts> {
        let bytes = facts(&[KERNEL, PROCESSES, what, process]).unwrap_or_default();
        bytes
            .chunks_exact(Self::SIZE)
            .map(|one| ProcessFacts(one.to_vec()))
            .collect()
    }

    pub fn of(process: i32) -> Option<ProcessFacts> {
        const ONE: c_int = 1;
        Self::all(ONE, process).pop()
    }

    pub fn of_the_threads_of(process: i32) -> Vec<ProcessFacts> {
        const ONE_WITH_THREADS: c_int = 0x11;
        Self::all(ONE_WITH_THREADS, process)
    }

    pub fn of_everything() -> Vec<ProcessFacts> {
        const EVERYTHING: c_int = 8;
        Self::all(EVERYTHING, 0)
    }

    fn number(&self, place: usize) -> u32 {
        u32::from_ne_bytes(self.0[place..place + 4].try_into().unwrap())
    }

    fn long(&self, place: usize) -> u64 {
        u64::from_ne_bytes(self.0[place..place + 8].try_into().unwrap())
    }

    pub fn process(&self) -> i32 {
        self.number(Self::NUMBER) as i32
    }

    pub fn parent(&self) -> i32 {
        self.number(Self::PARENT) as i32
    }

    pub fn group(&self) -> i32 {
        self.number(Self::GROUP) as i32
    }

    pub fn user(&self) -> u32 {
        self.number(Self::USER)
    }

    pub fn real_user(&self) -> u32 {
        self.number(Self::REAL_USER)
    }

    pub fn real_group(&self) -> u32 {
        self.number(Self::REAL_GROUP)
    }

    pub fn thread(&self) -> u32 {
        self.number(Self::THREAD)
    }

    pub fn thread_count(&self) -> u32 {
        self.number(Self::THREAD_COUNT)
    }

    pub fn bytes_in_memory(&self) -> u64 {
        self.long(Self::PAGES) * page_size() as u64
    }

    pub fn most_bytes_in_memory(&self) -> u64 {
        self.long(Self::MOST_IN_MEMORY) * 1024
    }

    pub fn bytes_of_addresses(&self) -> u64 {
        self.long(Self::SIZE_IN_MEMORY)
    }

    pub fn faults(&self) -> u64 {
        self.long(Self::FAULTS)
    }

    pub fn microseconds(&self) -> u64 {
        self.long(Self::RUN_TIME)
    }

    pub fn user_and_system_microseconds(&self) -> [u64; 2] {
        [0, 16].map(|place| {
            let at = Self::TIMES + place;
            self.long(at) * 1_000_000 + self.long(at + 8)
        })
    }

    pub fn start(&self) -> [u64; 2] {
        [Self::START, Self::START + 8].map(|place| self.long(place))
    }

    pub fn state(&self) -> char {
        const LETTERS: [char; 8] = ['R', 'R', 'R', 'S', 'T', 'Z', 'S', 'S'];
        LETTERS[self.0[Self::STATE] as usize & 7]
    }

    pub fn is_debugged(&self) -> bool {
        const TRACED: u64 = 0x800;
        self.long(Self::FLAGS) & TRACED != 0
    }

    pub fn name(&self) -> String {
        until_zero(&self.0[Self::NAME..Self::NAME + 20])
    }

    pub fn thread_name(&self) -> String {
        let start = until_zero(&self.0[Self::THREAD_NAME..Self::THREAD_NAME + 17]);
        let rest = Self::REST_OF_THREAD_NAME;
        start + &until_zero(&self.0[rest..rest + 4])
    }
}

pub fn program(number: i32) -> Option<Program> {
    let facts = ProcessFacts::of(number)?;
    Some(Program {
        parent: facts.parent(),
        user: facts.user(),
        start: facts.start(),
        state: facts.state(),
        name: facts.name(),
        is_debugged: facts.is_debugged(),
    })
}

pub fn programs() -> Vec<i32> {
    let all = ProcessFacts::of_everything();
    all.iter().map(ProcessFacts::process).collect()
}

pub fn path_of_program(number: i32) -> Option<PathBuf> {
    let path = until_zero(&facts(&[KERNEL, PROCESSES, PATH, number])?);
    (!path.is_empty()).then(|| path.into())
}

pub fn words_of_program(number: i32) -> Vec<u8> {
    facts(&[KERNEL, PROCESSES, WORDS, number]).unwrap_or_default()
}

pub fn own_threads() -> Vec<Thread> {
    let all = ProcessFacts::of_the_threads_of(unsafe { getpid() });
    all.iter()
        .map(|facts| {
            let [own, system] = facts.user_and_system_microseconds();
            let is_only_known_as_a_whole = own + system == 0;
            Thread {
                number: facts.thread(),
                name: facts.thread_name(),
                state: facts.state(),
                own: if is_only_known_as_a_whole {
                    facts.microseconds()
                } else {
                    own
                },
                system,
                faults: facts.faults(),
            }
        })
        .collect()
}

pub fn thread(number: u32) -> Option<Thread> {
    let mut all = own_threads().into_iter();
    all.find(|thread| thread.number == number)
}

pub fn memory() -> Memory {
    let pages = |name: &str| {
        let count = number(&format!("vm.stats.vm.v_{name}_count")).unwrap_or(0);
        count * page_size() as u64
    };
    let cached = number("vfs.bufspace").unwrap_or(0);
    let (active, inactive) = (pages("active"), pages("inactive") + pages("laundry"));
    let swap = number("vm.swap_total").unwrap_or(0);
    Memory {
        all: number("hw.physmem").unwrap_or(0),
        free: pages("free"),
        active,
        inactive,
        wired: pages("wire"),
        cached,
        of_programs: active + inactive,
        packed: 0,
        before_packing: 0,
        swap,
        free_swap: swap.saturating_sub(used_swap()),
    }
}

fn used_swap() -> u64 {
    const USED: usize = 24;
    let Some(name) = super::numbers_of("vm.swap_info") else {
        return 0;
    };
    let device = |index: c_int| {
        let bytes = facts(&[&name[..], &[index]].concat())?;
        let used = bytes.get(USED..USED + 4)?;
        Some(u32::from_ne_bytes(used.try_into().ok()?) as u64)
    };
    (0..).map_while(device).sum::<u64>() * page_size() as u64
}

pub fn memory_work() -> MemoryWork {
    let count = |name: &str| number(&format!("vm.stats.vm.v_{name}")).unwrap_or(0);
    MemoryWork {
        taken: count("tfree"),
        activated: count("reactivated"),
        read: count("vnodepgsin"),
        written: count("vnodepgsout"),
        faults: count("vm_faults"),
        swapped_in: count("swappgsin"),
        swapped_out: count("swappgsout"),
        unpacked: 0,
        packed: 0,
    }
}

pub fn own_memory() -> OwnMemory {
    let Some(facts) = ProcessFacts::of(unsafe { getpid() }) else {
        return OwnMemory::default();
    };
    OwnMemory {
        addresses: facts.bytes_of_addresses(),
        resident: facts.bytes_in_memory(),
        of_files: 0,
        most: facts.most_bytes_in_memory().max(facts.bytes_in_memory()),
        swapped: 0,
    }
}

pub fn resident_bytes() -> u64 {
    let facts = ProcessFacts::of(unsafe { getpid() });
    facts.map_or(0, |facts| facts.bytes_in_memory())
}

pub fn processor_times() -> Vec<[u32; 4]> {
    const PLACE_OF_THE_RATE: usize = 12;
    let rate = fact("kern.clockrate").unwrap_or_default();
    let rate = rate
        .get(PLACE_OF_THE_RATE..PLACE_OF_THE_RATE + 4)
        .map_or(128, |bytes| u32::from_ne_bytes(bytes.try_into().unwrap()));
    let times = |name: &str| {
        let bytes = fact(name).unwrap_or_default();
        let words: Vec<u64> = bytes
            .chunks_exact(8)
            .map(|word| u64::from_ne_bytes(word.try_into().unwrap()) * 100 / rate.max(1) as u64)
            .collect();
        words
            .chunks_exact(5)
            .map(|all| [all[0], all[2] + all[3], all[4], all[1]].map(|time| time as u32))
            .collect::<Vec<_>>()
    };
    [times("kern.cp_time"), times("kern.cp_times")].concat()
}

pub fn start_of_the_system() -> u64 {
    let bytes = fact("kern.boottime").unwrap_or_default();
    let seconds = bytes.first_chunk::<8>();
    seconds.map_or(0, |bytes| u64::from_ne_bytes(*bytes))
}

pub fn most_files() -> u64 {
    number("kern.maxfiles").unwrap_or(0)
}

pub fn open_files() -> u64 {
    number("kern.openfiles").unwrap_or(0)
}

pub fn most_programs() -> u64 {
    number("kern.maxproc").unwrap_or(0)
}

pub fn most_waiting_visitors() -> u64 {
    number("kern.ipc.soacceptqueue").unwrap_or(0)
}

pub fn largest_buffer() -> u64 {
    number("kern.ipc.maxsockbuf").unwrap_or(0)
}

pub fn mappings() -> Vec<Mapping> {
    const COPIED_ON_WRITE: u32 = 1;
    let bytes = facts(&[KERNEL, PROCESSES, MEMORY, unsafe { getpid() }]).unwrap_or_default();
    let mut found = vec![];
    let mut rest = &bytes[..];
    while rest.len() >= 136 {
        let number = |place: usize| u32::from_ne_bytes(rest[place..place + 4].try_into().unwrap());
        let long = |place: usize| u64::from_ne_bytes(rest[place..place + 8].try_into().unwrap());
        let size = number(0) as usize;
        if size < 136 || size > rest.len() {
            break;
        }
        let has_a_file = size > 136 && rest[136] != 0;
        found.push(Mapping {
            start: long(8) as usize,
            end: long(16) as usize,
            offset: long(24),
            protection: number(56) as i32 & crate::sys::PROT_RWX,
            is_shared: has_a_file && number(44) & COPIED_ON_WRITE == 0,
        });
        rest = &rest[size..];
    }
    found
}

pub fn mapping_at_or_after(address: usize) -> Option<Mapping> {
    mappings().into_iter().find(|mapping| mapping.end > address)
}
