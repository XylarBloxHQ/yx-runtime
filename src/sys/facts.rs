pub struct Program {
    pub parent: i32,
    pub user: u32,
    pub start: [u64; 2],
    pub state: char,
    pub name: String,
    pub is_debugged: bool,
}

pub struct Thread {
    pub number: u32,
    pub name: String,
    pub state: char,
    pub own: u64,
    pub system: u64,
    pub faults: u64,
}

#[derive(Default)]
pub struct Memory {
    pub all: u64,
    pub free: u64,
    pub active: u64,
    pub inactive: u64,
    pub wired: u64,
    pub cached: u64,
    pub of_programs: u64,
    pub packed: u64,
    pub before_packing: u64,
    pub swap: u64,
    pub free_swap: u64,
}

#[derive(Default)]
pub struct MemoryWork {
    pub taken: u64,
    pub activated: u64,
    pub read: u64,
    pub written: u64,
    pub faults: u64,
    pub swapped_in: u64,
    pub swapped_out: u64,
    pub unpacked: u64,
    pub packed: u64,
}

#[derive(Default)]
pub struct OwnMemory {
    pub addresses: u64,
    pub resident: u64,
    pub of_files: u64,
    pub most: u64,
    pub swapped: u64,
}

#[derive(Clone, Debug)]
pub struct Mapping {
    pub start: usize,
    pub end: usize,
    pub offset: u64,
    pub protection: i32,
    pub is_shared: bool,
}
