use crate::order::*;
use std::collections::HashMap;
use std::ffi::{c_char, CString};
use std::sync::atomic::{AtomicU64, AtomicUsize};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::util::*;

pub enum Body {
    None,
    Bytes(Box<dyn AsRef<[u8]> + Send>),
    Stream(
        Box<dyn FnMut(&mut [u8]) -> Option<usize> + Send>,
        Option<u64>,
    ),
}

pub struct Request {
    pub url: String,
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Body,
    pub idle: f64,
    pub total: f64,
}

#[derive(Clone, Default, Debug)]
pub struct Response {
    pub status: i64,
    pub headers: Vec<(String, String)>,
}

impl Response {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|h| h.0.eq_ignore_ascii_case(name))
            .map(|h| h.1.as_str())
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Flow {
    Go,
    Wait,
    Stop,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Failure {
    Cancelled,
    Timeout,
    Curl(i32, String),
}

pub trait Watch: Send {
    fn response(&mut self, r: Response) -> Flow;
    fn data(&mut self, b: &[u8]) -> Flow;

    fn sent(&mut self, _now: u64, _total: u64) {}

    fn done(self: Box<Self>, r: Result<(), Failure>);
}

crate::dynlib! { Lib "curl_" ["libcurl.so.4", "libcurl.so", "/usr/lib/libcurl.4.dylib"] {
    easy_init: fn() -> usize,
    easy_cleanup: fn(usize),
    easy_setopt: fn(usize, u32, ...) -> i32,
    easy_pause: fn(usize, i32) -> i32,
    easy_strerror: fn(i32) -> *const u8,
    slist_append: fn(usize, *const c_char) -> usize,
    slist_free_all: fn(usize),
    multi_init: fn() -> usize,
    multi_setopt: fn(usize, u32, ...) -> i32,
    multi_add_handle: fn(usize, usize) -> i32,
    multi_remove_handle: fn(usize, usize) -> i32,
    multi_perform: fn(usize, *mut i32) -> i32,
    multi_poll: fn(usize, usize, u32, i32, *mut i32) -> i32,
    multi_wakeup: fn(usize) -> i32,
    multi_info_read: fn(usize, *mut i32) -> *const Done,
    multi_cleanup: fn(usize) -> i32,
} }

#[repr(C)]
struct Done {
    msg: i32,
    easy: usize,
    result: i32,
}

static LIB: OnceLock<Option<Lib>> = OnceLock::new();

fn lib() -> &'static Lib {
    LIB.get().unwrap().as_ref().unwrap()
}

pub fn available() -> bool {
    LIB.get_or_init(|| {
        let lib = Lib::load();
        if lib.is_none() {
            eprintln!("yx: libcurl was not found, so NSURLSession cannot reach the network");
        }
        lib
    })
    .is_some()
}

const WRITEDATA: u32 = 10001;
const URL: u32 = 10002;
const READDATA: u32 = 10009;
const WRITEFUNCTION: u32 = 20011;
const READFUNCTION: u32 = 20012;
const HTTPHEADER: u32 = 10023;
const HEADERDATA: u32 = 10029;
const CUSTOMREQUEST: u32 = 10036;
const NOBODY: u32 = 44;
const UPLOAD: u32 = 46;
const HEADERFUNCTION: u32 = 20079;
const NOSIGNAL: u32 = 99;
const ACCEPT_ENCODING: u32 = 10102;
const INFILESIZE: u32 = 30115;
const CONNECT_MS: u32 = 156;
const SEEKFUNCTION: u32 = 20167;
const SEEKDATA: u32 = 10168;
const PIPEWAIT: u32 = 237;
const NO_CONNECT_HEADERS: u32 = 265;
const PROTOCOLS: u32 = 10318;
const PAUSE: usize = 0x1000_0001;
const MOST_AT_ONCE: usize = 4 << 20;

struct Transfer {
    id: u64,
    easy: usize,
    list: usize,
    url: CString,
    watch: Option<Box<dyn Watch>>,
    body: Body,
    at: usize,
    sent: u64,
    total: u64,
    head: Response,
    open: bool,
    wait: bool,
    stopped: bool,
    last: Instant,
    idle: Option<Duration>,
    end: Option<Instant>,
}

impl Drop for Transfer {
    fn drop(&mut self) {
        unsafe {
            (lib().easy_cleanup)(self.easy);
            (lib().slist_free_all)(self.list);
        }
    }
}

enum Order {
    Start(u64, Request, Box<dyn Watch>),
    Cancel(u64),
    Resume(u64),
}

struct Queue {
    orders: Vec<Order>,
    running: bool,
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue {
    orders: Vec::new(),
    running: false,
});

static MULTI: AtomicUsize = AtomicUsize::new(0);
static NEXT: AtomicU64 = AtomicU64::new(1);

pub fn new_id() -> u64 {
    NEXT.fetch_add(1, Relaxed)
}

pub fn start(id: u64, request: Request, w: Box<dyn Watch>) {
    if available() {
        order(Order::Start(id, request, w));
    } else {
        w.done(Err(Failure::Curl(7, "libcurl was not found".into())));
    }
}

struct Whole {
    head: Response,
    body: Vec<u8>,
    most: usize,
    sender: Sender<Result<(Response, Vec<u8>), Failure>>,
}

impl Watch for Whole {
    fn response(&mut self, response: Response) -> Flow {
        self.head = response;
        Flow::Go
    }

    fn data(&mut self, bytes: &[u8]) -> Flow {
        if self.body.len() + bytes.len() > self.most {
            return Flow::Stop;
        }
        self.body.extend_from_slice(bytes);
        Flow::Go
    }

    fn done(self: Box<Self>, result: Result<(), Failure>) {
        let Whole {
            head, body, sender, ..
        } = *self;
        sender.send(result.map(|()| (head, body))).ok();
    }
}

pub fn get(
    url: &str,
    headers: Vec<(String, String)>,
    patience: f64,
) -> Result<(Response, Vec<u8>), Failure> {
    get_up_to(url, headers, patience, MOST_AT_ONCE)
}

pub fn get_up_to(
    url: &str,
    headers: Vec<(String, String)>,
    patience: f64,
    most: usize,
) -> Result<(Response, Vec<u8>), Failure> {
    let request = Request {
        url: url.into(),
        method: "GET".into(),
        headers,
        body: Body::None,
        idle: patience,
        total: patience,
    };
    ask(request, most)
}

pub fn ask(request: Request, most: usize) -> Result<(Response, Vec<u8>), Failure> {
    let (sender, receiver) = channel();
    let whole = Whole {
        head: Response::default(),
        body: vec![],
        most,
        sender,
    };
    start(new_id(), request, Box::new(whole));
    receiver.recv().unwrap_or(Err(Failure::Cancelled))
}

pub fn cancel(id: u64) {
    order(Order::Cancel(id));
}

pub fn resume(id: u64) {
    order(Order::Resume(id));
}

fn order(order: Order) {
    let mut queue = QUEUE.lock().unwrap();
    if !queue.running && !matches!(order, Order::Start(..)) {
        return;
    }
    queue.orders.push(order);
    if queue.running {
        let m = MULTI.load(Acquire);
        if m != 0 {
            unsafe {
                (lib().multi_wakeup)(m);
            }
        }
        return;
    }
    queue.running = true;
    std::thread::Builder::new()
        .name("net".into())
        .stack_size(512 << 10)
        .spawn(|| unsafe {
            crate::prepare_thread();
            work()
        })
        .expect("no thread for the network");
}

const QUIET: Duration = Duration::from_secs(120);

unsafe fn work() {
    let multi = (lib().multi_init)();
    (lib().multi_setopt)(multi, 7, 6usize);
    MULTI.store(multi, Release);
    let mut all: HashMap<u64, Box<Transfer>> = HashMap::new();
    let mut used = Instant::now();
    loop {
        let orders = {
            let mut queue = QUEUE.lock().unwrap();
            if queue.orders.is_empty() && all.is_empty() && used.elapsed() >= QUIET {
                queue.running = false;
                MULTI.store(0, Release);
                (lib().multi_cleanup)(multi);
                return;
            }
            std::mem::take(&mut queue.orders)
        };
        for order in orders {
            match order {
                Order::Start(id, request, w) => match prepare(id, request, w) {
                    Ok(transfer) => {
                        (lib().multi_add_handle)(multi, transfer.easy);
                        all.insert(id, transfer);
                    }
                    Err((w, e)) => w.done(Err(e)),
                },
                Order::Cancel(id) => finish(multi, &mut all, id, Err(Failure::Cancelled)),
                Order::Resume(id) => {
                    if let Some(transfer) = all.get_mut(&id) {
                        transfer.wait = false;
                        transfer.last = Instant::now();
                        (lib().easy_pause)(transfer.easy, 0);
                    }
                }
            }
        }
        let mut number = 0;
        (lib().multi_perform)(multi, &mut number);
        loop {
            let done = (lib().multi_info_read)(multi, &mut number);
            if done.is_null() {
                break;
            }
            if (*done).msg != 1 {
                continue;
            }
            let (easy, code) = ((*done).easy, (*done).result);
            let Some(transfer) = all.values().find(|t| t.easy == easy) else {
                continue;
            };
            let (id, stopped) = (transfer.id, transfer.stopped);
            finish(
                multi,
                &mut all,
                id,
                if code == 0 {
                    Ok(())
                } else if stopped {
                    Err(Failure::Cancelled)
                } else {
                    Err(Failure::Curl(code, astr((lib().easy_strerror)(code))))
                },
            );
        }
        let now = Instant::now();
        let late: Vec<u64> = all
            .values()
            .filter(|t| t.due().is_some_and(|d| d <= now))
            .map(|t| t.id)
            .collect();
        for id in late {
            finish(multi, &mut all, id, Err(Failure::Timeout));
        }
        if !all.is_empty() {
            used = now;
        }
        let next = all
            .values()
            .filter_map(|t| t.due())
            .min()
            .unwrap_or(if all.is_empty() {
                used + QUIET
            } else {
                now + Duration::from_secs(3600)
            });
        (lib().multi_poll)(
            multi,
            0,
            0,
            next.saturating_duration_since(now).as_millis() as i32 + 1,
            &mut number,
        );
    }
}

impl Transfer {
    fn due(&self) -> Option<Instant> {
        let i = self.idle.filter(|_| !self.wait).map(|d| self.last + d);
        match (i, self.end) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
}

unsafe fn finish(
    multi: usize,
    all: &mut HashMap<u64, Box<Transfer>>,
    id: u64,
    r: Result<(), Failure>,
) {
    let Some(mut transfer) = all.remove(&id) else {
        return;
    };
    (lib().multi_remove_handle)(multi, transfer.easy);
    let w = transfer.watch.take();
    drop(transfer);
    if let Some(w) = w {
        w.done(r);
    }
}

fn seconds(s: f64) -> Option<Duration> {
    if s > 0.0 && s < 1e8 {
        Some(Duration::from_secs_f64(s))
    } else {
        None
    }
}

fn unpacks(value: &str) -> bool {
    value.split(',').all(|e| {
        ["gzip", "deflate", "identity", "x-gzip"].contains(&e.split(';').next().unwrap().trim())
    })
}

type Refused = (Box<dyn Watch>, Failure);

unsafe fn prepare(
    id: u64,
    request: Request,
    watch: Box<dyn Watch>,
) -> Result<Box<Transfer>, Refused> {
    let (Ok(url), Ok(method)) = (
        CString::new(request.url),
        CString::new(request.method.as_str()),
    ) else {
        return Err((watch, Failure::Curl(3, "bad address".into())));
    };
    let now = Instant::now();
    let easy = (lib().easy_init)();
    let mut transfer = Box::new(Transfer {
        id,
        easy,
        list: 0,
        url,
        watch: Some(watch),
        body: request.body,
        at: 0,
        sent: 0,
        total: 0,
        head: Response::default(),
        open: false,
        wait: false,
        stopped: false,
        last: now,
        idle: seconds(request.idle),
        end: seconds(request.total).map(|d| now + d),
    });
    let p = &mut *transfer as *mut Transfer as usize;
    let set = |o: u32, v: usize| {
        (lib().easy_setopt)(easy, o, v);
    };
    set(URL, transfer.url.as_ptr() as usize);
    set(PROTOCOLS, c"http,https".as_ptr() as usize);
    set(NOSIGNAL, 1);
    set(PIPEWAIT, 1);
    set(NO_CONNECT_HEADERS, 1);
    set(CONNECT_MS, 0x7fff_ffff);
    set(HEADERFUNCTION, on_header as *const () as usize);
    set(HEADERDATA, p);
    set(WRITEFUNCTION, on_data as *const () as usize);
    set(WRITEDATA, p);

    let has = |n: &str| request.headers.iter().any(|h| h.0.eq_ignore_ascii_case(n));
    let mut add = |text: String| {
        if let Ok(c) = CString::new(text) {
            transfer.list = (lib().slist_append)(transfer.list, c.as_ptr());
        }
    };
    for name in ["Accept", "Content-Type", "Expect", "User-Agent"] {
        if !has(name) {
            add(format!("{name}:"));
        }
    }
    for (name, value) in &request.headers {
        let v = value.trim();
        if name.is_empty() || name.contains([':', '\r', '\n', ' ']) || v.contains(['\r', '\n']) {
            eprintln!("yx: a header with a line break or a bad name was not sent");
            continue;
        }
        if name.eq_ignore_ascii_case("accept-encoding") && unpacks(v) {
            if let Ok(c) = CString::new(v) {
                set(ACCEPT_ENCODING, c.as_ptr() as usize);
            }
            continue;
        }
        if name.eq_ignore_ascii_case("content-length") {
            continue;
        }
        add(if v.is_empty() {
            format!("{name};")
        } else {
            format!("{name}: {v}")
        });
    }
    let length = request
        .headers
        .iter()
        .find(|h| h.0.eq_ignore_ascii_case("content-length"))
        .and_then(|h| h.1.trim().parse().ok());
    let size = match &transfer.body {
        Body::None => None,
        Body::Bytes(b) => Some(Some((**b).as_ref().len() as u64)),
        Body::Stream(_, n) => Some(n.or(length)),
    };
    let post = ["POST", "PUT", "PATCH"].contains(&request.method.as_str());
    if size.is_some() || post {
        transfer.total = size.flatten().unwrap_or(0);
        set(UPLOAD, 1);
        set(READFUNCTION, on_read as *const () as usize);
        set(READDATA, p);
        set(SEEKFUNCTION, on_seek as *const () as usize);
        set(SEEKDATA, p);
        set(
            INFILESIZE,
            match size {
                Some(None) => -1i64 as usize,
                Some(Some(n)) => n as usize,
                None => 0,
            },
        );
    } else if request.method == "HEAD" {
        set(NOBODY, 1);
    }
    if request.method != "GET" || size.is_some() {
        set(CUSTOMREQUEST, method.as_ptr() as usize);
    }
    set(HTTPHEADER, transfer.list);
    Ok(transfer)
}

unsafe extern "C" fn on_header(
    p: *const u8,
    s: usize,
    count: usize,
    transfer: &mut Transfer,
) -> usize {
    let n = s * count;
    transfer.last = Instant::now();
    if transfer.open {
        return n;
    }
    let line = String::from_utf8_lossy(std::slice::from_raw_parts(p, n));
    let line = line.trim_end_matches(['\r', '\n']);
    if line.starts_with("HTTP/") && !line.contains(": ") {
        let status = line.split(' ').nth(1);
        transfer.head = Response {
            status: status.and_then(|code| code.parse().ok()).unwrap_or(0),
            headers: vec![],
        };
        return n;
    }
    if let Some(value) = line.strip_prefix([' ', '\t']) {
        if let Some(h) = transfer.head.headers.last_mut() {
            h.1 += " ";
            h.1 += value.trim();
        }
        return n;
    }
    if !line.is_empty() {
        if let Some((k, v)) = line.split_once(':') {
            transfer
                .head
                .headers
                .push((k.trim().into(), v.trim().into()));
        }
        return n;
    }
    if transfer.head.status / 100 == 1 && transfer.head.status != 101 {
        return n;
    }
    transfer.open = true;
    let response = std::mem::take(&mut transfer.head);
    match transfer.watch.as_mut().unwrap().response(response) {
        Flow::Go => n,
        Flow::Wait => {
            transfer.wait = true;
            n
        }
        Flow::Stop => {
            transfer.stopped = true;
            0
        }
    }
}

unsafe extern "C" fn on_data(
    p: *const u8,
    s: usize,
    count: usize,
    transfer: &mut Transfer,
) -> usize {
    let n = s * count;
    transfer.last = Instant::now();
    if transfer.wait {
        return PAUSE;
    }
    match transfer
        .watch
        .as_mut()
        .unwrap()
        .data(std::slice::from_raw_parts(p, n))
    {
        Flow::Go => n,
        Flow::Wait => {
            transfer.wait = true;
            n
        }
        Flow::Stop => {
            transfer.stopped = true;
            if n == 0 {
                1
            } else {
                0
            }
        }
    }
}

unsafe extern "C" fn on_read(p: *mut u8, s: usize, count: usize, transfer: &mut Transfer) -> usize {
    transfer.last = Instant::now();
    let to = std::slice::from_raw_parts_mut(p, s * count);
    let n = match &mut transfer.body {
        Body::None => 0,
        Body::Bytes(b) => {
            let bytes = &(**b).as_ref()[transfer.at..];
            let n = bytes.len().min(to.len());
            to[..n].copy_from_slice(&bytes[..n]);
            n
        }
        Body::Stream(f, _) => match f(to) {
            Some(n) => n,
            None => return 0x1000_0000,
        },
    };
    transfer.at += n;
    transfer.sent += n as u64;
    if n > 0 {
        let (a, b) = (transfer.sent, transfer.total);
        transfer.watch.as_mut().unwrap().sent(a, b);
    }
    n
}

unsafe extern "C" fn on_seek(transfer: &mut Transfer, off: i64, from: i32) -> i32 {
    match &transfer.body {
        Body::Bytes(b) if from == 0 && off as usize <= (**b).as_ref().len() => {
            transfer.at = off as usize;
            transfer.sent = off as u64;
            0
        }
        Body::None => 0,
        _ => 2,
    }
}

#[cfg(test)]
#[path = "../../tests/mac/net_server.rs"]
pub mod server;

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{channel, Receiver, Sender};

    use super::*;

    enum Got {
        Head(Response),
        Data(Vec<u8>),
        End(Result<(), Failure>),
    }

    struct Receiving(Sender<Got>, Flow);

    impl Watch for Receiving {
        fn response(&mut self, r: Response) -> Flow {
            self.0.send(Got::Head(r)).ok();
            self.1
        }

        fn data(&mut self, b: &[u8]) -> Flow {
            self.0.send(Got::Data(b.into())).ok();
            Flow::Go
        }

        fn done(self: Box<Self>, r: Result<(), Failure>) {
            self.0.send(Got::End(r)).ok();
        }
    }

    fn send(r: Request, f: Flow) -> (u64, Receiver<Got>) {
        let (s, g) = channel();
        let id = new_id();
        start(id, r, Box::new(Receiving(s, f)));
        (id, g)
    }

    fn get(url: String) -> Request {
        Request {
            url,
            method: "GET".into(),
            headers: vec![],
            body: Body::None,
            idle: 5.0,
            total: 0.0,
        }
    }

    fn all(g: Receiver<Got>) -> (Response, Vec<u8>, Result<(), Failure>) {
        let (mut h, mut b) = (Response::default(), vec![]);
        loop {
            match g.recv().unwrap() {
                Got::Head(r) => h = r,
                Got::Data(d) => b.extend(d),
                Got::End(r) => return (h, b, r),
            }
        }
    }

    fn run(r: Request) -> (Response, Vec<u8>, Result<(), Failure>) {
        all(send(r, Flow::Go).1)
    }

    #[test]
    fn transfers() {
        let p = server::start();
        let u = |x: &str| format!("http://127.0.0.1:{p}{x}");
        let (h, b, r) = run(get(u("/hello")));
        assert!(h.status == 200 && b == b"hello" && r.is_ok() && h.get("X-SMALL") == Some("yes"));

        let (_, b, _) = run(get(u("/echo")));
        assert_eq!(
            String::from_utf8(b).unwrap(),
            format!("GET /echo HTTP/1.1\r\nHost: 127.0.0.1:{p}\r\n\r\n")
        );
        let mut q = get(u("/echo"));
        q.method = "POST".into();
        q.headers = vec![
            ("User-Agent".into(), "X/1".into()),
            ("Empty".into(), "".into()),
            ("bad".into(), "a\r\nEvil: 1".into()),
        ];
        q.body = Body::Bytes(Box::new(b"abc".to_vec()));
        let (_, b, _) = run(q);
        assert_eq!(
            String::from_utf8(b).unwrap(),
            format!(
                "POST /echo HTTP/1.1\r\nHost: 127.0.0.1:{p}\r\nUser-Agent: X/1\r\nEmpty:\r\n\
                 Content-Length: 3\r\n\r\nabc"
            )
        );
        let mut n = 0;
        let mut q = get(u("/echo"));
        q.method = "POST".into();
        q.body = Body::Stream(
            Box::new(move |b| {
                n += 1;
                if n > 3 {
                    return Some(0);
                }
                b[..2].copy_from_slice(b"xy");
                Some(2)
            }),
            None,
        );
        let (_, b, _) = run(q);
        assert!(b.ends_with(b"xyxyxy"), "{}", String::from_utf8_lossy(&b));
        let mut q = get(u("/gzip"));
        q.headers.push(("Accept-Encoding".into(), "gzip".into()));
        assert_eq!(run(q).1, b"hello");
        let (_, b, r) = run(get(u("/big?3000000")));
        assert!(b.len() == 3000000 && b[1000] == (1000 % 251) as u8 && r.is_ok());
        assert_eq!(
            server::CONNECTIONS.load(SeqCst),
            1,
            "the connection is used again"
        );
        let mut q = get(u("/hello"));
        q.method = "HEAD".into();
        let (h, b, r) = run(q);
        assert!(h.get("content-length") == Some("5") && b.is_empty() && r.is_ok());

        let t = Instant::now();
        let mut q = get(u("/slow?3000"));
        q.idle = 0.3;
        assert_eq!(run(q).2, Err(Failure::Timeout));
        assert!(t.elapsed() < Duration::from_millis(900));
        let mut q = get(u("/drip?8"));
        q.idle = 0.4;
        let (_, b, r) = run(q);
        assert!(r.is_ok() && b == b"01234567");
        let mut q = get(u("/drip?50"));
        q.total = 0.5;
        assert_eq!(run(q).2, Err(Failure::Timeout));
        let (id, g) = send(get(u("/slow?3000")), Flow::Go);
        let t = Instant::now();
        std::thread::sleep(Duration::from_millis(100));
        cancel(id);
        let e = all(g);
        assert_eq!(e.2, Err(Failure::Cancelled));
        assert!(t.elapsed() < Duration::from_millis(500));
        assert_eq!(run_wait(u("/big?1000000")), 1000000);
        assert!(matches!(run(get(u("/drop"))).2, Err(Failure::Curl(52, _))));
        assert!(matches!(
            run(get("http://127.0.0.1:1/".into())).2,
            Err(Failure::Curl(7, _))
        ));
        assert!(matches!(
            run(get("ftp://127.0.0.1/".into())).2,
            Err(Failure::Curl(1, _))
        ));
        assert!(matches!(
            run(get("file:///etc/passwd".into())).2,
            Err(Failure::Curl(1, _))
        ));
        let l: Vec<_> = (0..40)
            .map(|i| send(get(u(&format!("/big?{}", 100000 + i))), Flow::Go))
            .collect();
        for (i, (_, g)) in l.into_iter().enumerate() {
            assert_eq!(all(g).1.len(), 100000 + i);
        }
    }

    fn run_wait(u: String) -> usize {
        let (id, g) = send(get(u), Flow::Wait);
        let Got::Head(_) = g.recv().unwrap() else {
            panic!()
        };
        assert!(g.recv_timeout(Duration::from_millis(200)).is_err());
        resume(id);
        all(g).1.len()
    }

    #[test]
    fn own_certificate() {
        let d = std::env::temp_dir().join(format!("yx-tls-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let sh = |a: &str| {
            std::process::Command::new("openssl")
                .args(a.split(' '))
                .current_dir(&d)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap()
        };
        assert!(sh(
            "req -x509 -newkey rsa:2048 -nodes -keyout k.pem -out c.pem -days 2 -subj \
                    /CN=localhost -addext subjectAltName=DNS:localhost"
        )
        .wait()
        .unwrap()
        .success());
        let p = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let mut s = sh(&format!(
            "s_server -accept 127.0.0.1:{p} -key k.pem -cert c.pem -www"
        ));
        for _ in 0..50 {
            if std::net::TcpStream::connect(("127.0.0.1", p)).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let r = run(get(format!("https://localhost:{p}/"))).2;
        s.kill().ok();
        s.wait().ok();
        std::fs::remove_dir_all(d).unwrap();
        assert!(matches!(r, Err(Failure::Curl(60, _))), "{r:?}");
    }

    #[test]
    #[ignore = "needs the internet"]
    fn real_certificate() {
        let (h, _, r) = run(get("https://example.com/".into()));
        assert!(h.status == 200 && r.is_ok(), "{r:?}");
    }
}
