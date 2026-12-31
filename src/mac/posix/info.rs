use std::collections::HashMap;
use std::ffi::c_int;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use super::mach::{token, TASK};
use crate::mac::cpu::{facts, NAME};
use crate::mac::host;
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
        pub fn getloadavg(o: *mut f64, n: c_int) -> c_int;
    }
}

pub struct Cpu {
    pub logical: u32,
    pub physical: u32,
    pub packages: u32,
    pub name: String,
    pub vendor: String,
    pub family: u32,
    pub model: u32,
    pub stepping: u32,
    pub flags: String,
    pub hz: u64,
    pub min_hz: u64,
    pub line: u64,
    pub l1i: u64,
    pub l1d: u64,
    pub l2: u64,
    pub l3: u64,
    pub l2_share: u64,
    pub l3_share: u64,
}

impl Cpu {
    pub fn has(&self, flag: &str) -> bool {
        self.flags.contains(&format!(" {flag} "))
    }
}

pub fn cpu() -> &'static Cpu {
    static C: OnceLock<Cpu> = OnceLock::new();
    C.get_or_init(host::processor::read)
}

pub fn memory() -> u64 {
    static M: OnceLock<u64> = OnceLock::new();
    *M.get_or_init(|| sys::memory().all)
}

fn own() -> [u64; 5] {
    let memory = sys::own_memory();
    [
        memory.addresses,
        memory.resident,
        memory.of_files,
        memory.most,
        memory.swapped,
    ]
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

pub enum Value {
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

fn sysctl_value(name: &str) -> Option<Value> {
    use Value::*;
    let c = cpu();
    let count = |number: u64| I(number.min(i32::MAX as u64) as u32);
    let long = |v: &[u64]| B(v.iter().flat_map(|x| x.to_le_bytes()).collect());
    if let Some(value) = facts::value(name, c) {
        return Some(value);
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
        "hw.pagesize" | "vm.pagesize" | "hw.pagesize32" => Q(sys::page_size() as u64),
        "hw.byteorder" => I(1234),
        "hw.model" | "hw.machine" | "hw.target" => S(NAME.into()),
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
        "kern.ostype" => S("Darwin".into()),
        "kern.osrelease" => S(KERNEL.into()),
        "kern.osversion" => S(BUILD.into()),
        "kern.osproductversion" => S(version()),
        "kern.version" => S(kernel()),
        "kern.osrevision" => I(199506),
        "kern.hostname" => S(sys::host_name()),
        "kern.boottime" => long(&[sys::start_of_the_system(), 0]),
        "kern.argmax" => I(1 << 20),
        "kern.ngroups" => I(16),
        "kern.nx" => I(c.has("nx") as u32),
        "kern.posix1version" => I(200112),
        "kern.job_control" | "kern.saved_ids" => I(1),
        "kern.maxfiles" => count(sys::most_files()),
        "kern.maxfilesperproc" => {
            let mut list = [0u64; 2];
            unsafe {
                super::files::getrlimit(8, &mut list);
            }
            I(list[1].min(i32::MAX as u64) as u32)
        }
        "kern.num_files" => count(sys::open_files()),
        "kern.maxproc" | "kern.maxprocperuid" => count(sys::most_programs()),
        "kern.ipc.somaxconn" => count(sys::most_waiting_visitors()),
        "kern.ipc.maxsockbuf" => count(sys::largest_buffer()),
        "kern.hv_vmm_present" => I(c.has("hypervisor") as u32),
        "vm.loadavg" => {
            let list = load();
            B([list[0] as u32, list[1] as u32, list[2] as u32, 0]
                .iter()
                .flat_map(|x| x.to_le_bytes())
                .chain(1000u64.to_le_bytes())
                .collect())
        }
        "vm.swapusage" => {
            let memory = sys::memory();
            let (all, free) = (memory.swap, memory.free_swap);
            long(&[all, free, all - free, sys::page_size() as u64])
        }
        _ => return None,
    })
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
    const DEBUGGED: u32 = 0x800;
    let program = sys::program(pid)?;
    let mut bytes = vec![0u8; 648];
    let p = bytes.as_mut_ptr() as usize;
    write_at(p, program.start);
    write_at(p + 32, 4 | if program.is_debugged { DEBUGGED } else { 0 });
    let state = match program.state {
        'R' => 2u8,
        'Z' => 5,
        'T' => 4,
        _ => 3,
    };
    write_at(p + 36, state);
    write_at(p + 40, pid);
    put_ansi(&program.name, (p + 243) as *mut u8, 17);
    write_at(p + 392, program.user);
    write_at(p + 420, program.user);
    write_at(p + 560, program.parent);
    Some(bytes)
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
    let (memory, work) = (sys::memory(), sys::memory_work());
    let pg = |bytes: u64| (bytes / sys::page_size() as u64) as u32;
    let wired = pg(memory.wired);
    let (z, i, o, f, r) = (
        two(work.taken),
        two(work.read),
        two(work.written),
        two(work.faults),
        two(work.activated),
    );
    let (si, so, dz, cz) = (
        two(work.swapped_in),
        two(work.swapped_out),
        two(work.unpacked),
        two(work.packed),
    );
    let v = (
        [
            pg(memory.free),
            pg(memory.active),
            pg(memory.inactive),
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
            pg(memory.free),
            pg(memory.active),
            pg(memory.inactive),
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
            pg(memory.packed),
            0,
            pg(memory.cached),
            pg(memory.of_programs),
            pg(memory.before_packing),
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
            let bytes = sys::words_of_program(*pid);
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
            sys::host_name(),
            KERNEL.into(),
            kernel(),
            NAME.into(),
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
        const THIS_PROGRAM: c_int = 0;
        let mut u = [0; 18];
        let result = c::getrusage(w, &mut u);
        if result == 0 {
            if w == THIS_PROGRAM {
                u[4] = u[4].max(sys::resident_bytes() as i64 / 1024);
            }
            put_usage(&u, o);
        }
        result
    }

    fn host_page_size(h: u32, o: *mut usize) -> c_int {
        *o = sys::page_size() as _;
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
            3 => words(&sys::processor_times().first().copied().unwrap_or_default(), o, c),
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
            2 => sys::processor_times().into_iter().skip(1).flatten().collect(),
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
                w[3] = sys::page_size() as _;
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
                let list = sys::open_handles();
                if o == 0 {
                    return (list.len() as c_int + 16) * 8;
                }
                let m = list.len().min(count as usize / 8);
                for (i, f) in list.iter().take(m).enumerate() {
                    let link = sys::name_of(*f)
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
                write_at(o + 120, read_at::<[u64; 2]>(i));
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

    fn proc_listallpids(list: *mut c_int, bytes: c_int) -> c_int {
        const ROOM_FOR_NEW_ONES: usize = 20;
        let mut all = sys::programs();
        if list.is_null() || bytes <= 0 {
            return (all.len() + ROOM_FOR_NEW_ONES) as c_int;
        }
        all.sort_by(|a, b| b.cmp(a));
        all.truncate(bytes as usize / size_of::<c_int>());
        std::ptr::copy_nonoverlapping(all.as_ptr(), list, all.len());
        all.len() as c_int
    }

    fn proc_pidpath(pid: c_int, o: usize, n: u32) -> c_int {
        let path = if pid == sys::getpid() {
            images()[0].path.to_string_lossy().into_owned()
        } else {
            let Some(path) = sys::path_of_program(pid) else {
                fail(3);
                return 0;
            };
            path.to_string_lossy().into_owned()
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
            sys::program(pid).map_or(String::new(), |program| program.name)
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
    let n = crate::mac::system::all_threads().len() as i32;
    write_at(pointer + 48, 1i32);
    write_at(pointer + 84, [n, 1, 31]);
    96
}

static NAMES: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn more(map: &mut HashMap<&'static str, usize>) {
    map.insert("host_statistics64", host_statistics as *const () as usize);
    map.insert("vm_page_mask", crate::mac::objc::cell(sys::page_size() - 1));
    map.insert(
        "vm_kernel_page_size",
        crate::mac::objc::cell(sys::page_size()),
    );
    map.insert(
        "vm_kernel_page_mask",
        crate::mac::objc::cell(sys::page_size() - 1),
    );
}
