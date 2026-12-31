use std::collections::{HashMap, VecDeque};
use std::ffi::c_int;
use std::io::{Read, Seek};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use super::mach::{BOOTSTRAP, CALENDAR, CLOCK, HOST, TASK};
use crate::host::queue::{self, Event};
use crate::sys;
use crate::util::*;

mod c {
    use std::ffi::c_int;

    extern "C" {
        pub fn eventfd(v: u32, f: c_int) -> c_int;
        pub fn socket(d: c_int, t: c_int, p: c_int) -> c_int;
        pub fn socketpair(d: c_int, t: c_int, p: c_int, o: *mut c_int) -> c_int;
        pub fn bind(f: c_int, a: usize, n: u32) -> c_int;
        pub fn connect(f: c_int, a: usize, n: u32) -> c_int;
        pub fn listen(f: c_int, n: c_int) -> c_int;
        pub fn accept4(f: c_int, a: usize, n: *mut u32, g: c_int) -> c_int;
        pub fn getsockopt(f: c_int, l: c_int, o: c_int, v: usize, n: *mut u32) -> c_int;
        pub fn setsockopt(f: c_int, l: c_int, o: c_int, v: usize, n: u32) -> c_int;
        pub fn memfd_create(n: *const u8, f: u32) -> c_int;
        pub fn getuid() -> u32;
    }
}

pub type End = Arc<OwnedFd>;

pub struct Wait {
    queue: OwnedFd,
    event: OwnedFd,
}

pub struct Msg {
    pub bytes: Vec<u8>,
    pub who: Option<[u32; 3]>,
}

#[derive(Default)]
pub struct Port {
    pub recv: bool,
    pub set: bool,
    pub queue: VecDeque<Msg>,
    pub sends: u32,
    pub told: bool,
    pub inside: u32,
    pub members: Vec<u32>,
    pub dead: Option<u32>,
    pub nosend: Option<u32>,
    pub out: Option<End>,
    pub once: bool,
    pub pid: u32,
    uid: [u64; 2],
    remotes: Vec<(End, bool)>,
    listen: Option<End>,
    made: u32,
    wait: Option<Arc<Wait>>,
    watch: HashMap<i32, u32>,
}

pub struct Ports {
    map: Option<HashMap<u32, Port>>,
    next: u32,
    pub names: Vec<(String, u32)>,
    pub remote: bool,
    trash: Vec<End>,
}

pub static PORTS: Mutex<Ports> = Mutex::new(Ports {
    map: None,
    next: 0x1000_1003,
    names: vec![],
    remote: false,
    trash: vec![],
});

pub static NEWS: Condvar = Condvar::new();

#[repr(C)]
#[derive(Clone, Copy)]
struct Right {
    off: u32,
    kind: u32,
    fds: u32,
    listen: u32,
    once: u64,
    uid: [u64; 2],
}

struct Piece {
    at: usize,
    addr: usize,
    len: usize,
    ports: Option<u32>,
    free: bool,
}

pub enum Act {
    Remote(u32, End, bool),
    Unref(u32),
    Move(u32, Option<End>),
    Free(usize, usize),
}

pub struct Parcel {
    data: Vec<u8>,
    fds: Vec<End>,
    pub acts: Vec<Act>,
}

pub fn fixed(p: u32) -> bool {
    matches!(p, TASK | HOST | CLOCK | CALENDAR | BOOTSTRAP) || p > 0 && p < 1 << 22 || p >> 28 == 2
}

pub fn kind(k: u32) -> u32 {
    match k {
        0 | 16 => k,
        18 | 21 => 18,
        _ => 17,
    }
}

fn own(f: c_int) -> Option<OwnedFd> {
    if f < 0 {
        None
    } else {
        Some(unsafe { OwnedFd::from_raw_fd(f) })
    }
}

#[cfg(target_os = "linux")]
const SOCKET_CLOEXEC: c_int = 0x80000;
#[cfg(target_os = "freebsd")]
const SOCKET_CLOEXEC: c_int = libc::SOCK_CLOEXEC;
#[cfg(target_os = "linux")]
const SOCKET_NONBLOCK: c_int = 0x800;
#[cfg(target_os = "freebsd")]
const SOCKET_NONBLOCK: c_int = libc::SOCK_NONBLOCK;

#[cfg(target_os = "linux")]
fn creds(end: &End) -> [u32; 3] {
    let mut list = [0, !0, !0];
    let mut n = 12;
    unsafe {
        c::getsockopt(end.as_raw_fd(), 1, 17, list.as_mut_ptr() as usize, &mut n);
    }
    list
}

#[cfg(target_os = "freebsd")]
fn creds(end: &End) -> [u32; 3] {
    let (mut uid, mut gid) = (u32::MAX, u32::MAX);
    unsafe {
        libc::getpeereid(end.as_raw_fd(), &mut uid, &mut gid);
    }
    [0, uid, gid]
}

fn pass_creds(end: &End) {
    let on = 1i32;
    #[cfg(target_os = "linux")]
    let (level, option) = (1, 16);
    #[cfg(target_os = "freebsd")]
    let (level, option) = (0, 3); // SOL_LOCAL, LOCAL_CREDS_PERSISTENT
    unsafe {
        c::setsockopt(
            end.as_raw_fd(),
            level,
            option,
            &on as *const i32 as usize,
            4,
        );
    }
}

fn pair() -> Result<(End, End), i32> {
    let mut f = [0; 2];
    if unsafe { c::socketpair(1, SOCKET_CLOEXEC | 5, 0, f.as_mut_ptr()) } != 0 {
        return Err(0x1000_000d);
    }
    let [a, b] = f.map(|f| Arc::new(own(f).unwrap()));
    pass_creds(&a);
    Ok((a, b))
}

fn hung_up(end: &End) -> bool {
    let mut p = [end.as_raw_fd(), 0];
    unsafe {
        sys::wait_for_files(p.as_mut_ptr() as *mut _, 1, 0);
    }
    p[1] >> 16 & 0x18 != 0
}

fn hash(name: &str) -> [u64; 2] {
    [0xcbf2_9ce4_8422_2325u64, 0x6c62_272e_07bb_0142].map(|s| {
        name.bytes()
            .fold(s, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
    })
}

struct Address {
    bytes: [u8; 110],
    size: u32,
    file: Option<PathBuf>,
}

impl Address {
    fn of(name: &str) -> Address {
        let [a, b] = hash(name);
        if let Some(folder) = folder_for_names() {
            let file = folder.join(format!("{a:016x}{b:016x}"));
            return Address::new(file.as_os_str().as_encoded_bytes(), Some(file.clone()));
        }
        let mut bytes = format!("\0yx/{}/{name}", unsafe { c::getuid() }).into_bytes();
        if bytes.len() > 108 {
            bytes.truncate(75);
            bytes.extend(format!("{a:016x}{b:016x}").bytes());
        }
        Address::new(&bytes, None)
    }

    fn new(text: &[u8], file: Option<PathBuf>) -> Address {
        let mut bytes = [0u8; 110];
        #[cfg(target_os = "linux")]
        let count = {
            bytes[0] = 1;
            text.len().min(108)
        };
        #[cfg(target_os = "freebsd")]
        let count = {
            let count = text.len().min(103);
            bytes[0] = (count + 2) as u8;
            bytes[1] = 1;
            count
        };
        bytes[2..2 + count].copy_from_slice(&text[..count]);
        Address {
            bytes,
            size: count as u32 + 2,
            file,
        }
    }

    fn take(&self, socket: &OwnedFd) -> bool {
        #[cfg(target_os = "linux")]
        const TAKEN: i32 = 98;
        #[cfg(target_os = "freebsd")]
        const TAKEN: i32 = libc::EADDRINUSE;
        let bind = || unsafe {
            let at = self.bytes.as_ptr() as usize;
            c::bind(socket.as_raw_fd(), at, self.size) == 0
        };
        bind() || sys::errno() == TAKEN && self.remove_if_left_over(Duration::ZERO) && bind()
    }

    fn reach(&self, socket: &OwnedFd) -> bool {
        let at = self.bytes.as_ptr() as usize;
        unsafe { c::connect(socket.as_raw_fd(), at, self.size) == 0 }
    }

    fn remove_if_left_over(&self, age: Duration) -> bool {
        #[cfg(target_os = "linux")]
        const NOBODY_LISTENS: i32 = 111;
        #[cfg(target_os = "freebsd")]
        const NOBODY_LISTENS: i32 = libc::ECONNREFUSED;
        let Some(file) = &self.file else {
            return false;
        };
        let changed = std::fs::symlink_metadata(file).and_then(|found| found.modified());
        let old = changed.is_ok_and(|time| time.elapsed().is_ok_and(|passed| passed >= age));
        old && new_socket().is_some_and(|socket| {
            !self.reach(&socket)
                && sys::errno() == NOBODY_LISTENS
                && std::fs::remove_file(file).is_ok()
        })
    }
}

fn new_socket() -> Option<OwnedFd> {
    own(unsafe { c::socket(1, SOCKET_CLOEXEC | SOCKET_NONBLOCK | 5, 0) })
}

fn folder_for_names() -> Option<&'static PathBuf> {
    const SURELY_LEFT_OVER: Duration = Duration::from_secs(60);
    static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOLDER
        .get_or_init(|| {
            #[cfg(target_os = "linux")]
            {
                let example = format!("\0yx/example/{}", unsafe { sys::getpid() });
                let nameless = Address::new(example.as_bytes(), None);
                if new_socket().is_none_or(|socket| nameless.take(&socket)) {
                    return None;
                }
            }
            let folder = crate::files::run_folder("ports")?;
            for entry in std::fs::read_dir(&folder).ok()?.flatten() {
                let file = entry.path();
                Address::new(file.as_os_str().as_encoded_bytes(), Some(file.clone()))
                    .remove_if_left_over(SURELY_LEFT_OVER);
            }
            Some(folder)
        })
        .as_ref()
}

unsafe fn parts(bytes: &[u8]) -> (Vec<(usize, u32)>, Vec<Piece>) {
    let p = bytes.as_ptr() as usize;
    let bits: u32 = read_at(p);
    let (mut r, mut pieces) = (vec![], vec![]);
    if bits & 31 != 0 {
        r.push((8, bits & 31));
    }
    if bits >> 31 == 0 || bytes.len() < 28 {
        return (r, pieces);
    }
    let mut a = 28;
    for _ in 0..read_at::<u32>(p + 24) {
        if a + 12 > bytes.len() {
            break;
        }
        let k = bytes[a + 11];
        if k == 0 {
            r.push((a, bytes[a + 10] as u32));
            a += 12;
            continue;
        }
        if a + 16 > bytes.len() {
            break;
        }
        let n = read_at::<u32>(p + a + 12) as usize;
        pieces.push(Piece {
            at: a,
            addr: read_at(p + a),
            len: if k == 2 { n * 4 } else { n },
            ports: (k == 2).then_some(bytes[a + 10] as u32),
            free: bytes[a + 8] != 0,
        });
        a += 16;
    }
    (r, pieces)
}

unsafe fn memory(count: usize) -> usize {
    sys::mmap(
        std::ptr::null_mut(),
        count.max(1),
        sys::PROT_RW,
        sys::MAP_PRIVATE_ANON,
        -1,
        0,
    ) as usize
}

unsafe fn settle(bytes: &mut [u8]) {
    let p = bytes.as_mut_ptr() as usize;
    let value: u32 = read_at(p);
    write_at(p, value & !31 | kind(value & 31));
    let (r, pieces) = parts(bytes);
    for (o, k) in r {
        if o != 8 {
            bytes[o + 10] = kind(k) as u8;
        }
    }
    for x in pieces {
        if let Some(k) = x.ports {
            bytes[x.at + 10] = kind(k) as u8;
        }
    }
}

impl Parcel {
    pub fn send(&self, to: &End, ms: Option<u32>) -> i32 {
        unsafe {
            let big = self.data.len() > 60_000;
            let mut head = [0xfb0c_0001u64 | (big as u64) << 32, self.data.len() as u64];
            let mut fds: Vec<i32> = self.fds.iter().map(|f| f.as_raw_fd()).collect();
            let mut file = None;
            if big {
                let Some(fd) = own(c::memfd_create(c"message".as_ptr() as *const u8, 1)) else {
                    return 0x1000_000d;
                };
                let f = std::fs::File::from(fd);
                if f.write_all_at(&self.data, 0).is_err() {
                    return 0x1000_000d;
                }
                fds.push(f.as_raw_fd());
                file = Some(f);
            }
            let iov = [
                [head.as_mut_ptr() as usize, 16],
                [
                    self.data.as_ptr() as usize,
                    if big { 0 } else { self.data.len() },
                ],
            ];
            let mut ctl = [0u64; 160];
            let n = fds.len() * 4;
            if !fds.is_empty() {
                ctl[0] = 16 + n as u64;
                ctl[1] = 1 | 1 << 32;
                std::ptr::copy_nonoverlapping(
                    fds.as_ptr(),
                    ctl.as_mut_ptr().add(2) as *mut i32,
                    fds.len(),
                );
            }
            let h = sys::MsgHdr {
                name: 0,
                namelen: 0,
                iov: iov.as_ptr(),
                iovlen: 2,
                ctl: if n > 0 {
                    ctl.as_mut_ptr() as *mut _
                } else {
                    std::ptr::null_mut()
                },
                ctllen: if n > 0 { 16 + ((n + 7) & !7) } else { 0 },
                flags: 0,
            };
            loop {
                if sys::sendmsg(
                    to.as_raw_fd(),
                    &h,
                    sys::SEND_NO_SIGNAL | if ms.is_some() { sys::SEND_NONBLOCK } else { 0 },
                ) >= 0
                {
                    drop(file);
                    return 0;
                }
                match crate::mac::system::to_mac(sys::errno()) {
                    4 => {}
                    35 => {
                        let mut p = [to.as_raw_fd(), 4];
                        if ms == Some(0)
                            || sys::wait_for_files(
                                p.as_mut_ptr() as *mut _,
                                1,
                                ms.unwrap_or(0) as i32,
                            ) == 0
                        {
                            return 0x1000_0004;
                        }
                    }
                    32 | 54 | 57 | 61 => return 0x1000_0003,
                    _ => return 0x1000_000d,
                }
            }
        }
    }
}

enum Got {
    Message(Vec<u8>, Vec<End>, [u32; 3]),
    Nothing,
    End,
}

unsafe fn receive(f: &End) -> Got {
    let mut bytes: Vec<u8> = Vec::with_capacity(60_100);
    let mut ctl = [0u64; 160];
    let iov = [[bytes.as_mut_ptr() as usize, 60_100]];
    let mut h = sys::MsgHdr {
        name: 0,
        namelen: 0,
        iov: iov.as_ptr(),
        iovlen: 1,
        ctl: ctl.as_mut_ptr() as *mut _,
        ctllen: 1280,
        flags: 0,
    };

    let mut end = false;
    let n = loop {
        h.ctllen = 1280;
        let n = sys::recvmsg(
            f.as_raw_fd(),
            &mut h,
            sys::RECV_CLOEXEC | sys::SEND_NONBLOCK,
        );
        if n == 0 && !end {
            end = true;
            continue;
        }
        if n >= 0 || sys::errno() != 4 {
            break n;
        }
    };
    if n < 0 {
        return if crate::mac::system::to_mac(sys::errno()) == 35 {
            Got::Nothing
        } else {
            Got::End
        };
    }
    if n == 0 {
        return Got::End;
    }
    bytes.set_len(n as usize);
    let (mut fds, mut who, mut a, p) = (vec![], None, 0, ctl.as_ptr() as usize);
    while a + 16 <= h.ctllen {
        let l: usize = read_at(p + a);
        if l < 16 {
            break;
        }
        match read_at::<[i32; 2]>(p + a + 8) {
            [1, 1] => {
                for i in 0..(l - 16) / 4 {
                    fds.extend(own(read_at(p + a + 16 + i * 4)).map(Arc::new));
                }
            }
            [1, 2] => who = Some(read_at(p + a + 16)),
            _ => {}
        }
        a += (l + 7) & !7;
    }
    let who = who.unwrap_or_else(|| creds(f));
    let bad = Got::Message(vec![], vec![], who);
    if n < 16 {
        return bad;
    }
    let [magic, len]: [u64; 2] = read_at(bytes.as_ptr() as usize);
    if magic as u32 != 0xfb0c_0001 {
        return bad;
    }
    if magic >> 32 != 0 {
        let Some(fd) = fds.pop() else { return bad };
        let Ok(m) = fd.try_clone() else { return bad };
        let mut file = std::fs::File::from(m);
        if file.metadata().map_or(0, |x| x.len()) != len {
            return bad;
        }
        bytes = vec![0; len as usize];
        if file.rewind().is_err() || file.read_exact(&mut bytes).is_err() {
            return bad;
        }
    } else {
        bytes.drain(..16);
    }
    Got::Message(bytes, fds, who)
}

impl Ports {
    pub fn map(&mut self) -> &mut HashMap<u32, Port> {
        self.map.get_or_insert_default()
    }

    fn add(&mut self, port: Port) -> u32 {
        let mut n = self.next;
        while n >> 28 != 1 || self.map().contains_key(&n) {
            n = if n >> 28 != 1 { 0x1000_1003 } else { n + 1 };
        }
        self.next = n + 1;
        self.map().insert(n, port);
        n
    }

    pub fn new(&mut self, set: bool) -> u32 {
        self.add(Port {
            recv: !set,
            set,
            ..Default::default()
        })
    }

    pub fn mark(&mut self, p: u32) {
        for q in [p, self.map().get(&p).map_or(0, |x| x.inside)] {
            if let Some(w) = self.map().get(&q).and_then(|x| x.wait.clone()) {
                let full = self.pick(q).is_some();
                let mut pointer = 1u64;
                let raw_fd = w.event.as_raw_fd();
                unsafe {
                    if full {
                        sys::write(raw_fd, &pointer as *const u64 as *const _, 8);
                    } else {
                        sys::read(raw_fd, &mut pointer as *mut u64 as *mut _, 8);
                    }
                }
            }
        }
    }

    pub fn pick(&mut self, p: u32) -> Option<u32> {
        let map = self.map();
        let x = map.get(&p)?;
        if !x.queue.is_empty() {
            return Some(p);
        }
        x.members
            .iter()
            .copied()
            .find(|q| map.get(q).is_some_and(|x| !x.queue.is_empty()))
    }

    pub fn put(&mut self, p: u32, message: Msg) {
        if let Some(x) = self.map().get_mut(&p).filter(|x| x.recv) {
            x.queue.push_back(message);
            self.mark(p);
            NEWS.notify_all();
        }
    }

    fn note(&mut self, to: u32, id: u32, value: u32) {
        let n = if id == 71 { 24 } else { 36 };
        let mut bytes = vec![0u8; n];
        let p = bytes.as_mut_ptr() as usize;
        unsafe {
            write_at(p, [18u32 << 8, n as u32, 0, to, 0, id]);
            if n > 24 {
                write_at(p + 24, [0u32, 1, value]);
            }
        }
        self.put(
            to,
            Msg {
                bytes: bytes,
                who: Some([0; 3]),
            },
        );
    }

    pub fn end(&mut self, p: u32) {
        let Some(x) = self.map().remove(&p) else {
            return;
        };
        if let Some(w) = &x.wait {
            let pointer = 1u64;
            unsafe {
                sys::write(w.event.as_raw_fd(), &pointer as *const u64 as *const _, 8);
            }
        }
        self.leave(p, x.inside, &x.members);
        self.trash.extend(
            x.out
                .into_iter()
                .chain(x.listen)
                .chain(x.remotes.into_iter().map(|r| r.0)),
        );
        self.names.retain(|n| n.1 != p);
        for message in x.queue {
            unsafe {
                self.destroy(&message.bytes);
            }
        }
        if let Some(to) = x.dead {
            self.note(to, 72, p);
        }
        self.refresh();
        NEWS.notify_all();
    }

    fn leave(&mut self, p: u32, set: u32, members: &[u32]) {
        if let Some(s) = self.map().get_mut(&set) {
            s.members.retain(|q| *q != p);
        }
        for member in members {
            if let Some(y) = self.map().get_mut(member) {
                y.inside = 0;
            }
        }
    }

    pub unsafe fn destroy(&mut self, bytes: &[u8]) {
        let (r, pieces) = parts(bytes);
        for (o, k) in r {
            self.drop_right(read_at(bytes.as_ptr() as usize + o), k);
        }
        for x in pieces {
            if let Some(ports) = x.ports {
                for i in 0..x.len / 4 {
                    self.drop_right(read_at(x.addr + i * 4), ports);
                }
            }
            sys::munmap(x.addr as *mut _, x.len.max(1));
        }
    }

    fn drop_right(&mut self, count: u32, k: u32) {
        let Some(x) = self.map().get(&count) else {
            return;
        };
        if k == 16 {
            self.end(count);
        } else if k == 17 || !x.recv {
            self.unref(count, 1);
        }
    }

    pub fn unref(&mut self, count: u32, k: u32) {
        let Some(x) = self.map().get_mut(&count) else {
            return;
        };
        x.sends = x.sends.saturating_sub(k);
        if x.sends == 0 {
            if x.recv {
                if x.made > 0 {
                    self.no_senders(count);
                }
            } else if !x.set {
                self.end(count);
            }
        }
    }

    pub fn no_senders(&mut self, count: u32) {
        let Some(x) = self.map().get_mut(&count) else {
            return;
        };
        if x.made == 0 || x.sends > 0 || x.listen.is_some() || x.remotes.iter().any(|r| !r.1) {
            return;
        }
        let made = x.made;
        if let Some(to) = x.nosend.take() {
            self.note(to, 70, made);
        }
    }

    fn files(&mut self, p: u32) -> HashMap<i32, u32> {
        let map = self.map();
        let mut o = HashMap::new();
        let Some(x) = map.get(&p) else { return o };
        let here = |q: u32| q == p || x.members.contains(&q);
        for (q, y) in map.iter() {
            if here(*q) {
                if let Some(l) = &y.listen {
                    o.insert(l.as_raw_fd(), 1);
                }
            }
            if here(*q) || y.nosend.is_some_and(here) {
                for r in &y.remotes {
                    o.insert(r.0.as_raw_fd(), 1);
                }
            }
            if y.dead.is_some_and(here) {
                if let Some(f) = &y.out {
                    o.entry(f.as_raw_fd()).or_insert(0);
                }
            }
        }
        o
    }

    pub fn refresh(&mut self) {
        if !self.remote {
            return;
        }
        let list: Vec<u32> = self
            .map()
            .iter()
            .filter(|x| x.1.wait.is_some())
            .map(|x| *x.0)
            .collect();
        for p in list {
            let new = self.files(p);
            let x = self.map().get_mut(&p).unwrap();
            let raw_fd = x.wait.as_ref().unwrap().queue.as_raw_fd();
            for f in x.watch.keys().filter(|f| new.get(f) != x.watch.get(f)) {
                queue::remove(raw_fd, *f);
            }
            for (f, w) in new.iter().filter(|(f, w)| x.watch.get(f) != Some(w)) {
                queue::update(raw_fd, *f, Event { what: *w, id: 0 });
            }
            x.watch = new;
        }
        self.trash.clear();
        NEWS.notify_all();
    }

    pub fn wait(&mut self, p: u32) -> Option<Arc<Wait>> {
        let x = self.map().get_mut(&p)?;
        if let Some(w) = &x.wait {
            return Some(w.clone());
        }
        let w = unsafe {
            let w = Wait {
                queue: own(queue::create())?,
                event: own(c::eventfd(0, crate::sys::CLOSE_ON_START_AND_NEVER_WAIT))?,
            };
            queue::update(
                w.queue.as_raw_fd(),
                w.event.as_raw_fd(),
                Event {
                    what: queue::READ,
                    id: 0,
                },
            );
            Arc::new(w)
        };
        x.wait = Some(w.clone());
        self.refresh();
        self.mark(p);
        Some(w)
    }

    fn quiet(&mut self, p: u32) -> bool {
        self.map()
            .get(&p)
            .is_none_or(|x| !x.set && !x.told && x.remotes.is_empty() && x.listen.is_none())
    }

    pub fn far(&mut self, p: u32) -> bool {
        self.remote && !self.quiet(p) && !self.files(p).is_empty()
    }

    pub fn pull(&mut self, p: u32) {
        if self.quiet(p) {
            return;
        }
        let map = self.map();
        let Some(x) = map.get(&p) else { return };
        let mut members = x.members.clone();
        members.push(p);
        let more: Vec<u32> = map
            .iter()
            .filter(|(q, y)| !members.contains(q) && y.nosend.is_some_and(|t| members.contains(&t)))
            .map(|x| *x.0)
            .collect();
        let mut changed = false;
        for q in members.iter().chain(&more) {
            changed |= self.pull_one(*q);
        }
        let gone: Vec<(u32, u32)> = self
            .map()
            .iter()
            .filter_map(|(q, y)| {
                Some((*q, y.dead.filter(|t| members.contains(t))?, y.out.as_ref()?))
            })
            .filter(|x| hung_up(x.2))
            .map(|x| (x.0, x.1))
            .collect();
        for (q, to) in gone {
            let y = self.map().get_mut(&q).unwrap();
            y.dead = None;
            let out = y.out.take();
            self.trash.extend(out);
            self.note(to, 72, q);
            changed = true;
        }
        if changed {
            self.refresh();
        }
    }

    fn pull_one(&mut self, q: u32) -> bool {
        unsafe {
            let mut changed = false;
            let Some(x) = self.map().get_mut(&q) else {
                return false;
            };
            if let Some(listen) = &x.listen {
                while let Some(fd) = own(c::accept4(
                    listen.as_raw_fd(),
                    0,
                    std::ptr::null_mut(),
                    SOCKET_CLOEXEC,
                )) {
                    let f = Arc::new(fd);
                    if creds(&f)[1] != c::getuid() {
                        continue;
                    }
                    pass_creds(&f);
                    x.remotes.push((f, false));
                    x.made += 1;
                    changed = true;
                }
            }
            let mut done = false;
            for (fd, once) in x.remotes.clone() {
                loop {
                    let over = match receive(&fd) {
                        Got::Nothing => break,
                        Got::Message(bytes, fds, who) => {
                            if let Some(data) = self.unpack(q, bytes, fds, who[0]) {
                                self.put(
                                    q,
                                    Msg {
                                        bytes: data,
                                        who: Some(who),
                                    },
                                );
                            }
                            changed = true;
                            once
                        }
                        Got::End => {
                            if once {
                                self.note(q, 71, 0);
                            }
                            true
                        }
                    };
                    if over {
                        if let Some(x) = self.map().get_mut(&q) {
                            x.remotes.retain(|r| !Arc::ptr_eq(&r.0, &fd));
                        }
                        self.trash.push(fd);
                        done = true;
                        break;
                    }
                }
            }
            if done {
                self.no_senders(q);
            }
            changed || done
        }
    }

    pub unsafe fn local(&mut self, bytes: &mut [u8]) {
        let p = bytes.as_mut_ptr() as usize;
        let (r, pieces) = parts(bytes);
        let mut give = |n: u32, k: u32| {
            if matches!(k, 19 | 20) {
                if let Some(x) = self.map().get_mut(&n) {
                    x.sends += 1;
                }
            }
        };
        for (o, k) in r {
            give(read_at(p + o), k);
        }
        for x in pieces {
            let new = memory(x.len);
            std::ptr::copy_nonoverlapping(x.addr as *const u8, new as *mut u8, x.len);
            if let Some(ports) = x.ports {
                for i in 0..x.len / 4 {
                    give(read_at(new + i * 4), ports);
                }
            }
            if x.free {
                sys::munmap(x.addr as *mut _, x.len);
            }
            write_at(p + x.at, new);
        }
        settle(bytes);
    }

    pub unsafe fn pack(&mut self, bytes: &[u8]) -> Result<Parcel, i32> {
        let (mut names, m) = parts(bytes);
        let mut body = bytes.to_vec();
        let mut parcel = Parcel {
            data: vec![],
            fds: vec![],
            acts: vec![],
        };
        let mut pieces = vec![];
        let mut rights: Vec<Right> = vec![];
        for x in &m {
            let at = body.len();
            pieces.push([x.at as u64, x.len as u64]);
            body.extend_from_slice(std::slice::from_raw_parts(
                x.addr as *const u8,
                if x.len > 0 { x.len } else { 0 },
            ));
            if let Some(k) = x.ports {
                names.extend((0..x.len / 4).map(|i| (at + i * 4, k)));
            }
            if x.free {
                parcel.acts.push(Act::Free(x.addr, x.len));
            }
        }
        for (off, k) in names {
            let number: u32 = read_at(body.as_ptr() as usize + off);
            if number == 0 || number == !0 || matches!(number, HOST | CLOCK | CALENDAR | BOOTSTRAP)
            {
                continue;
            }
            let mut right = Right {
                off: off as u32,
                kind: kind(k),
                fds: 1,
                listen: !0,
                once: 0,
                uid: [0; 2],
            };
            if fixed(number) {
                right = Right {
                    kind: 1,
                    fds: 0,
                    once: if number == TASK {
                        sys::getpid() as u64
                    } else {
                        0
                    },
                    ..right
                };
                rights.push(right);
                continue;
            }
            let x = self
                .map()
                .get_mut(&number)
                .filter(|x| !x.set)
                .ok_or(0x1000_0007)?;
            if x.recv && x.uid == [0; 2] {
                sys::getrandom(x.uid.as_mut_ptr() as *mut _, 16, 0);
            }
            right.uid = x.uid;
            if right.kind == 16 {
                if !x.recv || x.remotes.len() > 60 {
                    return Err(0x1000_0007);
                }
                let sends = x.sends;
                right.fds = 0;
                for (fd, once) in &x.remotes {
                    right.once |= (*once as u64) << right.fds;
                    right.fds += 1;
                    parcel.fds.push(fd.clone());
                }
                if let Some(listen) = &x.listen {
                    right.listen = right.fds;
                    right.fds += 1;
                    parcel.fds.push(listen.clone());
                }

                let mut to = None;
                let queue = std::mem::take(&mut x.queue);
                if sends > 0 || !queue.is_empty() {
                    let (fd, s) = pair()?;
                    let mut error = 0;
                    for message in &queue {
                        match self.pack(&message.bytes) {
                            Ok(q) => {
                                error = q.send(&s, Some(0));
                                parcel.acts.extend(q.acts);
                                let (_, mem) = parts(&message.bytes);
                                parcel.acts.extend(
                                    mem.iter()
                                        .filter(|x| !x.free)
                                        .map(|x| Act::Free(x.addr, x.len)),
                                );
                            }
                            Err(k) => error = k,
                        }
                        if error != 0 {
                            break;
                        }
                    }
                    self.map().get_mut(&number).unwrap().queue = queue;
                    if error != 0 {
                        return Err(error);
                    }
                    right.fds += 1;
                    parcel.fds.push(fd);
                    if sends > 0 {
                        to = Some(s);
                    }
                }
                parcel.acts.push(Act::Move(number, to));
            } else if x.recv {
                let (fd, s) = pair()?;
                parcel.fds.push(s);
                parcel.acts.push(Act::Remote(number, fd, right.kind == 18));
                if k == 17 {
                    parcel.acts.push(Act::Unref(number));
                }
            } else if let Some(out) = &x.out {
                if x.once != (right.kind == 18) || k > 19 {
                    return Err(0x1000_0007);
                }
                parcel.fds.push(out.clone());
                if k != 19 {
                    parcel.acts.push(Act::Unref(number));
                }
            } else {
                right = Right {
                    kind: 1,
                    fds: 0,
                    once: x.pid as u64,
                    ..right
                };
                if k == 17 {
                    parcel.acts.push(Act::Unref(number));
                }
            }
            rights.push(right);
        }
        if parcel.fds.len() > 250 {
            return Err(0x1000_000d);
        }
        settle(&mut body[..bytes.len()]);
        let data = &mut parcel.data;
        for v in [bytes.len(), rights.len(), pieces.len(), 0] {
            data.extend((v as u32).to_le_bytes());
        }
        data.extend_from_slice(std::slice::from_raw_parts(
            rights.as_ptr() as *const u8,
            rights.len() * std::mem::size_of::<Right>(),
        ));
        for piece in pieces {
            for v in piece {
                data.extend(v.to_le_bytes());
            }
        }
        data.extend(body);
        Ok(parcel)
    }

    pub fn commit(&mut self, acts: Vec<Act>) {
        self.remote = true;
        for act in acts {
            match act {
                Act::Remote(n, fd, once) => {
                    if let Some(x) = self.map().get_mut(&n) {
                        x.remotes.push((fd, once));
                        x.made += !once as u32;
                    }
                }
                Act::Unref(n) => self.unref(n, 1),
                Act::Free(a, n) => unsafe {
                    sys::munmap(a as *mut _, n.max(1));
                },
                Act::Move(number, to) => {
                    let Some(x) = self.map().get_mut(&number) else {
                        continue;
                    };
                    let (inside, fd) = (x.inside, x.listen.take());
                    let r = std::mem::take(&mut x.remotes);
                    x.recv = false;
                    x.inside = 0;
                    x.queue.clear();
                    x.nosend = None;
                    let stay = to.is_some();
                    x.out = to;
                    self.leave(number, inside, &[]);
                    self.trash
                        .extend(fd.into_iter().chain(r.into_iter().map(|r| r.0)));
                    self.names.retain(|x| x.1 != number);
                    if !stay {
                        self.end(number);
                    }
                }
            }
        }
        self.refresh();
    }

    unsafe fn unpack(
        &mut self,
        q: u32,
        bytes: Vec<u8>,
        fds: Vec<End>,
        from: u32,
    ) -> Option<Vec<u8>> {
        const R: usize = std::mem::size_of::<Right>();
        if bytes.len() < 40 {
            return None;
        }
        let p = bytes.as_ptr() as usize;
        let [number, nr, np, _]: [u32; 4] = read_at(p);
        let (n, nr, np) = (number as usize, nr as usize, np as usize);
        let at = nr
            .checked_mul(R)?
            .checked_add(np.checked_mul(16)?)?
            .checked_add(16)?;
        if n < 24 || at.checked_add(n)? > bytes.len() {
            return None;
        }
        let rights: Vec<Right> = (0..nr).map(|i| read_at(p + 16 + i * R)).collect();
        let pieces: Vec<[u64; 2]> = (0..np).map(|i| read_at(p + 16 + nr * R + i * 16)).collect();
        let mut body = bytes[at..].to_vec();
        if rights.iter().map(|r| r.fds as usize).sum::<usize>() != fds.len()
            || rights.iter().any(|right| {
                right.off as usize + 4 > body.len()
                    || !matches!(right.kind, 1 | 16..=18)
                    || (right.kind > 16 && right.fds != 1)
            })
            || pieces.iter().any(|x| x[0] as usize > n.saturating_sub(16))
            || pieces.iter().try_fold(n as u64, |a, x| a.checked_add(x[1]))
                != Some(body.len() as u64)
        {
            return None;
        }
        self.remote = true;
        let mut fds = fds.into_iter();
        for right in rights {
            let have = if right.uid == [0; 2] || !matches!(right.kind, 16 | 17) {
                None
            } else {
                self.map()
                    .iter()
                    .find(|(_, x)| {
                        x.uid == right.uid
                            && !x.once
                            && (x.recv || x.out.as_ref().is_some_and(|f| !hung_up(f)))
                    })
                    .map(|x| *x.0)
            };
            let name = match right.kind {
                1 => self.add(Port {
                    sends: 1,
                    pid: right.once as u32,
                    ..Default::default()
                }),
                16 => {
                    let list: Vec<End> = fds.by_ref().take(right.fds as usize).collect();
                    let name = have.unwrap_or_else(|| self.add(Port::default()));
                    let x = self.map().get_mut(&name).unwrap();
                    x.recv = true;
                    x.uid = right.uid;
                    let old = x.out.take();
                    for (i, fd) in list.into_iter().enumerate() {
                        if i as u32 == right.listen {
                            x.listen = Some(fd);
                        } else {
                            let once = right.once >> (i & 63) & 1 != 0;
                            x.made += !once as u32;
                            x.remotes.push((fd, once));
                        }
                    }
                    self.trash.extend(old);
                    name
                }
                kind => {
                    let fd = fds.next()?;
                    match have {
                        Some(n) => {
                            self.map().get_mut(&n).unwrap().sends += 1;
                            self.trash.push(fd);
                            n
                        }
                        None => self.add(Port {
                            sends: 1,
                            out: Some(fd),
                            once: kind == 18,
                            uid: right.uid,
                            ..Default::default()
                        }),
                    }
                }
            };
            write_at(body.as_mut_ptr() as usize + right.off as usize, name);
        }
        let _ = from;
        let mut a = n;
        for [d, len] in pieces {
            let len = len as usize;
            let pointer = memory(len);
            std::ptr::copy_nonoverlapping(body.as_ptr().add(a), pointer as *mut u8, len);
            write_at(body.as_mut_ptr() as usize + d as usize, pointer);
            a += len;
        }
        body.truncate(n);
        write_at(body.as_mut_ptr() as usize + 12, q);
        Some(body)
    }

    pub fn offer(&mut self, name: &str, p: u32) -> i32 {
        unsafe {
            let Some(fd) = new_socket() else {
                return 1100;
            };
            let f = Arc::new(fd);
            pass_creds(&f);
            if !Address::of(name).take(&f) || c::listen(f.as_raw_fd(), 128) != 0 {
                return 1103;
            }
            let Some(x) = self
                .map()
                .get_mut(&p)
                .filter(|x| x.recv && x.listen.is_none())
            else {
                return 1100;
            };
            x.listen = Some(f);
            x.uid = hash(name);
            self.names.push((name.into(), p));
            self.remote = true;
            self.refresh();
            0
        }
    }

    pub fn withdraw(&mut self, name: &str) {
        if let Some(i) = self.names.iter().position(|x| x.0 == name) {
            let p = self.names.swap_remove(i).1;
            if let Some(l) = self.map().get_mut(&p).and_then(|x| x.listen.take()) {
                self.trash.push(l);
            }
            if let Some(file) = Address::of(name).file {
                std::fs::remove_file(file).ok();
            }
            self.refresh();
        }
    }

    pub fn look_up(&mut self, name: &str) -> Option<u32> {
        unsafe {
            if let Some(p) = self.names.iter().find(|x| x.0 == name).map(|x| x.1) {
                self.map().get_mut(&p)?.sends += 1;
                return Some(p);
            }
            let uid = hash(name);
            if let Some(x) = self
                .map()
                .iter_mut()
                .find(|(_, x)| x.uid == uid && x.out.as_ref().is_some_and(|f| !hung_up(f)))
            {
                x.1.sends += 1;
                return Some(*x.0);
            }
            let fd = Arc::new(new_socket()?);
            if !Address::of(name).reach(&fd) || creds(&fd)[1] != c::getuid() {
                return None;
            }
            crate::mac::ext::fcntl(fd.as_raw_fd(), 4, 0);
            self.remote = true;
            Some(self.add(Port {
                sends: 1,
                out: Some(fd),
                uid,
                ..Default::default()
            }))
        }
    }
}

pub fn sleep(w: &Wait, ms: i32) {
    queue::wait_ms(w.queue.as_raw_fd(), &mut [Event::default()], ms);
}

pub fn event(p: u32) -> i32 {
    let mut ports = PORTS.lock().unwrap();
    if !ports.map().get(&p).is_some_and(|x| x.recv || x.set) {
        return -1;
    }
    ports
        .wait(p)
        .map_or(-1, |w| crate::mac::ext::dup_cloexec(w.queue.as_raw_fd()))
}

pub fn waiting_port(p: u32) -> Option<u32> {
    let mut ports = PORTS.lock().unwrap();
    if ports.remote {
        ports.pull(p);
    }
    let found = ports.pick(p);
    if found.is_none() {
        if let Some(wait) = ports.map().get(&p).and_then(|port| port.wait.clone()) {
            sleep(&wait, 0);
        }
    }
    found
}
