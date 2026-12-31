use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::Ordering::*;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};

use super::cookies::{self, array, dict, items, url_text, Jar};
use super::curl::{self, Body, Failure, Flow, Request, Response, Watch};
use super::on_operations;
use crate::mac::objc::*;
use crate::util::*;
use crate::{call_block, msg};

struct Held(Id);

impl Drop for Held {
    fn drop(&mut self) {
        unsafe {
            objc_release(self.0);
        }
    }
}

impl Held {
    unsafe fn new(o: Id) -> Held {
        Held(objc_retain(o))
    }
}

struct HeldData {
    _owner: Held,
    start: usize,
    len: usize,
}

impl AsRef<[u8]> for HeldData {
    fn as_ref(&self) -> &[u8] {
        if self.len == 0 {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(self.start as *const u8, self.len) }
        }
    }
}

unsafe fn held_data(object: Id) -> HeldData {
    HeldData {
        _owner: Held::new(object),
        start: msg!(object, "bytes", () -> usize),
        len: msg!(object, "length", () -> usize),
    }
}

unsafe fn make_data(bytes: &[u8]) -> Id {
    msg!(
        class("NSData"),
        "dataWithBytes:length:",
        (*const u8, usize) -> Id,
        bytes.as_ptr(),
        bytes.len()
    )
}

unsafe fn make_url(s: &str) -> Id {
    msg!(class("NSURL"), "URLWithString:", (Id) -> Id, string(s))
}

unsafe fn file_url(p: &str) -> Id {
    msg!(class("NSURL"), "fileURLWithPath:", (Id) -> Id, string(p))
}

const CANCELLED: isize = -999;

pub unsafe fn error(code: isize, why: &str, url: &str) -> Id {
    let text = match code {
        CANCELLED => "cancelled",
        -1001 => "The request timed out.",
        -1002 => "unsupported URL",
        -1003 => "A server with the specified hostname could not be found.",
        -1004 => "Could not connect to the server.",
        -1005 => "The network connection was lost.",
        -1007 => "too many HTTP redirects",
        -1009 => "The Internet connection appears to be offline.",
        -1100 => "The requested URL was not found on this server.",
        -1200 => "An SSL error has occurred and a secure connection to the server cannot be made.",
        -1202 => "The certificate for this server is invalid.",
        _ => why,
    };
    let mut list = vec![
        (cfstr("NSLocalizedDescription"), string(text)),
        (cfstr("NSErrorFailingURLStringKey"), string(url)),
        (cfstr("NSErrorFailingURLKey"), make_url(url)),
    ];
    if !why.is_empty() && why != text {
        list.push((cfstr("NSDebugDescription"), string(why)));
    }
    msg!(
        class("NSError"),
        "errorWithDomain:code:userInfo:",
        (Id, isize, Id) -> Id,
        cfstr("NSURLErrorDomain"),
        code,
        dict(list)
    )
}

fn code_of(failure: &Failure) -> (isize, String) {
    match failure {
        Failure::Cancelled => (CANCELLED, String::new()),
        Failure::Timeout => (-1001, String::new()),
        Failure::Curl(c, text) => (
            match c {
                5 | 6 | 7 if !super::links::look().online() => -1009,
                1 => -1002,
                3 => -1000,
                5 | 6 => -1003,
                7 => -1004,
                8 | 1000 => -1011,
                23 => -3003,
                26 => -1021,
                28 => -1001,
                35 | 53 | 54 | 58 | 59 | 66 => -1200,
                51 | 60 | 77 | 83 | 90 | 91 => -1202,
                47 => -1007,
                61 => -1016,
                9 => -1100,
                _ => -1005,
            },
            text.clone(),
        ),
    }
}

#[derive(Default)]
pub struct ResponseVars {
    url: OnceLock<String>,
    status: OnceLock<i64>,
    headers: OnceLock<Vec<(String, String)>>,
    mime: OnceLock<String>,
    encoding: OnceLock<String>,
    length: OnceLock<i64>,
}

fn spelling(name: &str) -> String {
    if name.bytes().any(|b| b.is_ascii_uppercase()) {
        return name.into();
    }
    match name {
        "etag" => return "ETag".into(),
        "www-authenticate" => return "WWW-Authenticate".into(),
        "content-md5" => return "Content-MD5".into(),
        "te" => return "TE".into(),
        _ => {}
    }
    name.split('-')
        .map(|w| {
            let mut chars = w.chars();
            chars.next().map_or(String::new(), |f| {
                f.to_ascii_uppercase().to_string() + chars.as_str()
            })
        })
        .collect::<Vec<_>>()
        .join("-")
}

fn joined(h: &[(String, String)]) -> Vec<(String, String)> {
    let mut list: Vec<(String, String)> = vec![];
    for (key, value) in h {
        match list.iter_mut().find(|x| x.0.eq_ignore_ascii_case(key)) {
            Some(x) => {
                x.1 += ", ";
                x.1 += value;
            }
            None => list.push((spelling(key), value.clone())),
        }
    }
    list
}

unsafe fn fill(object: Id, url: &str, response: &Response) {
    let vars = ivars::<ResponseVars>(object);
    let text = response.get("content-type").unwrap_or("");
    vars.url.set(url.into()).ok();
    vars.status.set(response.status).ok();
    vars.headers.set(joined(&response.headers)).ok();
    vars.mime
        .set(text.split(';').next().unwrap().trim().to_ascii_lowercase())
        .ok();
    vars.encoding
        .set(
            text.split(';')
                .skip(1)
                .filter_map(|p| p.split_once('='))
                .find(|p| p.0.trim().eq_ignore_ascii_case("charset"))
                .map_or(String::new(), |p| {
                    p.1.trim().trim_matches('"').to_ascii_lowercase()
                }),
        )
        .ok();
    let packed = response
        .get("content-encoding")
        .is_some_and(|e| e != "identity");
    vars.length
        .set(if packed {
            -1
        } else {
            response
                .get("content-length")
                .and_then(|n| n.parse().ok())
                .unwrap_or(-1)
        })
        .ok();
}

unsafe fn new_response(url: &str, response: &Response, http: bool) -> Id {
    let object = create(class(if http {
        "NSHTTPURLResponse"
    } else {
        "NSURLResponse"
    }));
    fill(object, url, response);
    objc_autorelease(object)
}

#[derive(Default)]
pub struct ConfigVars {
    objects: Mutex<HashMap<&'static str, Id>>,
    numbers: Mutex<HashMap<&'static str, f64>>,
}

impl Drop for ConfigVars {
    fn drop(&mut self) {
        for object in self.objects.get_mut().unwrap().values() {
            unsafe {
                objc_release(*object);
            }
        }
    }
}

unsafe fn object(c: Id, key: &str) -> Id {
    objc_autorelease(objc_retain(
        ivars::<ConfigVars>(c)
            .objects
            .lock()
            .unwrap()
            .get(key)
            .copied()
            .unwrap_or(0),
    ))
}

unsafe fn set_object(c: Id, key: &'static str, value: Id) {
    let objects = ivars::<ConfigVars>(c)
        .objects
        .lock()
        .unwrap()
        .insert(key, objc_retain(value));
    objc_release(objects.unwrap_or(0));
}

unsafe fn num(c: Id, key: &str) -> f64 {
    ivars::<ConfigVars>(c)
        .numbers
        .lock()
        .unwrap()
        .get(key)
        .copied()
        .unwrap_or(match key {
            "request" => 60.0,
            "resource" => 604800.0,
            "cookies" | "cellular" => 1.0,
            "host" => 6.0,
            "policy" => 2.0,
            _ => 0.0,
        })
}

unsafe fn set_num(c: Id, k: &'static str, v: f64) {
    ivars::<ConfigVars>(c).numbers.lock().unwrap().insert(k, v);
}

unsafe fn copy_config(c: Id) -> Id {
    let o = create(class("NSURLSessionConfiguration"));
    for (k, v) in ivars::<ConfigVars>(c).objects.lock().unwrap().iter() {
        set_object(o, k, *v);
    }
    *ivars::<ConfigVars>(o).numbers.lock().unwrap() =
        ivars::<ConfigVars>(c).numbers.lock().unwrap().clone();
    o
}

unsafe fn new_config(store: Id) -> Id {
    let c = create(class("NSURLSessionConfiguration"));
    set_object(c, "store", store);
    objc_autorelease(c)
}

#[derive(Default)]
pub struct SessionVars {
    config: AtomicUsize,
    delegate: AtomicUsize,
    queue: AtomicUsize,
    tasks: Mutex<Vec<Id>>,
    next: AtomicUsize,
    ending: AtomicBool,
    name: AtomicUsize,
}

impl Drop for SessionVars {
    fn drop(&mut self) {
        for o in [&self.config, &self.delegate, &self.queue, &self.name] {
            unsafe {
                objc_release(o.load(Relaxed));
            }
        }
    }
}

unsafe fn ses(s: Id) -> &'static SessionVars {
    ivars(s)
}

unsafe fn new_session(config: Id, delegate: Id, queue: Id) -> Id {
    if responds(
        delegate,
        "URLSession:didReceiveChallenge:completionHandler:",
    ) || responds(
        delegate,
        "URLSession:task:didReceiveChallenge:completionHandler:",
    ) {
        crate::partly!(
            "NSURLSession: servers are checked with the system's certificates; the program's own \
             check is not asked"
        );
    }
    let s = create(class("NSURLSession"));
    let vars = ses(s);
    vars.config.store(copy_config(config), Release);
    vars.delegate.store(objc_retain(delegate), Release);
    vars.queue.store(
        if queue != 0 {
            objc_retain(queue)
        } else {
            let q = msg!(class("NSOperationQueue"), "new", () -> Id);
            msg!(q, "setMaxConcurrentOperationCount:", (isize) -> (), 1);
            q
        },
        Release,
    );
    s
}

fn shared() -> Id {
    static S: OnceLock<Id> = OnceLock::new();
    *S.get_or_init(|| unsafe { pooled(|| new_session(new_config(cookies::shared()), 0, 0)) })
}

unsafe fn ended(object: Id) {
    let vars = ses(object);
    if vars.ending.load(Acquire) && vars.tasks.lock().unwrap().is_empty() {
        let delegate = vars.delegate.swap(0, AcqRel);
        if delegate == 0 {
            return;
        }
        objc_retain(object);
        on_operations(vars.queue.load(Acquire), move || {
            if responds(delegate, "URLSession:didBecomeInvalidWithError:") {
                msg!(
                    delegate,
                    "URLSession:didBecomeInvalidWithError:",
                    (Id, Id) -> (),
                    object,
                    0
                );
            }
            objc_release(delegate);
            objc_release(object);
        });
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Data,
    Upload,
    Download,
}

#[derive(Default)]
struct Now {
    state: isize,
    net: u64,
    begun: bool,
    response: Id,
    error: Id,
    data: Vec<u8>,
    queued: bool,
    full: bool,
    turns: u32,
    file: Option<(std::fs::File, PathBuf)>,
}

struct Task {
    kind: Kind,
    id: usize,
    session: Id,
    handler: Id,
    direct: bool,
    first: Id,
    current: AtomicUsize,
    given: Id,
    now: Mutex<Now>,
    sent: AtomicI64,
    to_send: AtomicI64,
    got: AtomicI64,
    expected: AtomicI64,
    telling: AtomicBool,
    note: AtomicUsize,
}

impl Drop for Task {
    fn drop(&mut self) {
        let now = self.now.get_mut().unwrap();
        unsafe {
            for object in [
                self.session,
                self.first,
                self.current.load(Relaxed),
                self.given,
                now.response,
                now.error,
                self.note.load(Relaxed),
            ] {
                objc_release(object);
            }
            _Block_release(self.handler);
        }
        if let Some((_, p)) = &now.file {
            std::fs::remove_file(p).ok();
        }
    }
}

#[derive(Default)]
pub struct TaskVars(OnceLock<Task>);

unsafe fn task(object: Id) -> &'static Task {
    ivars::<TaskVars>(object)
        .0
        .get()
        .expect("a task made without a session")
}

impl Task {
    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap()
    }

    unsafe fn delegate(&self) -> Id {
        ses(self.session).delegate.load(Acquire)
    }

    unsafe fn post(&self, f: impl FnOnce() + Send + 'static) {
        if self.direct {
            pooled(f)
        } else {
            on_operations(ses(self.session).queue.load(Acquire), f)
        }
    }

    unsafe fn jar(&self) -> Option<Arc<Jar>> {
        let config = ses(self.session).config.load(Acquire);
        let s = object(config, "store");
        if s == 0
            || num(config, "cookies") == 0.0
            || !msg!(
                self.current.load(Acquire),
                "HTTPShouldHandleCookies",
                () -> bool
            )
        {
            None
        } else {
            Some(cookies::jar(s).clone())
        }
    }
}

unsafe fn new_task(
    session: Id,
    kind: Kind,
    request: Id,
    given: Id,
    handler: Id,
    direct: bool,
) -> Id {
    if request == 0 {
        return 0;
    }
    if ses(session).ending.load(Acquire) {
        eprintln!("yx: a task for an NSURLSession that was already closed");
        return 0;
    }
    let object = create(class(match kind {
        Kind::Data => "NSURLSessionDataTask",
        Kind::Upload => "NSURLSessionUploadTask",
        Kind::Download => "NSURLSessionDownloadTask",
    }));
    let r = msg!(request, "copy", () -> Id);
    ivars::<TaskVars>(object)
        .0
        .set(Task {
            kind,
            id: ses(session).next.fetch_add(1, Relaxed) + 1,
            session: objc_retain(session),
            handler: _Block_copy(handler),
            direct,
            first: r,
            current: objc_retain(r).into(),
            given: objc_retain(given),
            now: Mutex::new(Now {
                state: 1,
                ..Default::default()
            }),
            sent: 0.into(),
            to_send: 0.into(),
            got: 0.into(),
            expected: (-1).into(),
            telling: false.into(),
            note: 0.into(),
        })
        .ok();
    objc_autorelease(object)
}

unsafe fn resume(object: Id) {
    let t = task(object);
    {
        let mut now = t.now();
        if now.state != 1 {
            return;
        }
        now.state = 0;
        if now.begun {
            if now.net != 0 && !now.full {
                curl::resume(now.net);
            }
            return;
        }
        now.begun = true;
    }
    ses(t.session)
        .tasks
        .lock()
        .unwrap()
        .push(objc_retain(object));
    launch(object);
}

unsafe fn cancel(object: Id) {
    let t = task(object);
    let (begun, net) = {
        let mut now = t.now();
        if now.state >= 2 {
            return;
        }
        now.state = 2;
        (now.begun, now.net)
    };
    if net != 0 {
        curl::cancel(net);
    } else {
        if !begun {
            t.now().begun = true;
            ses(t.session)
                .tasks
                .lock()
                .unwrap()
                .push(objc_retain(object));
        }
        finish(object, Some((CANCELLED, String::new())));
    }
}

unsafe fn launch(o: Id) {
    let t = task(o);
    let current = t.current.load(Acquire);
    let url = url_text(msg!(current, "URL", () -> Id));
    let scheme = url.split(':').next().unwrap().to_ascii_lowercase();
    match scheme.as_str() {
        "http" | "https" => {}
        "file" | "data" => {
            objc_retain(o);
            std::thread::spawn(move || {
                pooled(|| {
                    local(o, &url, scheme == "file");
                    objc_release(o);
                })
            });
            return;
        }
        _ => {
            return finish(
                o,
                Some((
                    if url.is_empty() { -1000 } else { -1002 },
                    "unsupported URL".into(),
                )),
            )
        }
    }
    let config = ses(t.session).config.load(Acquire);
    let mut headers = vec![];
    for d in [
        msg!(current, "allHTTPHeaderFields", () -> Id),
        object(config, "headers"),
    ] {
        if d == 0 {
            continue;
        }
        for k in items(msg!(d, "allKeys", () -> Id)) {
            let name = text(k);
            if !headers
                .iter()
                .any(|h: &(String, String)| h.0.eq_ignore_ascii_case(&name))
            {
                let object = msg!(d, "objectForKey:", (Id) -> Id, k);
                headers.push((
                    name,
                    if is_kind(object, "NSString") {
                        text(object)
                    } else {
                        text(msg!(object, "description", () -> Id))
                    },
                ));
            }
        }
    }
    let jar = t.jar();
    if let Some(j) = &jar {
        let matching = j.matching(&url);
        if !matching.is_empty() {
            headers.retain(|h| !h.0.eq_ignore_ascii_case("cookie"));
            headers.push(("Cookie".into(), cookies::header(&matching)));
        }
    }
    let method = Some(text(msg!(current, "HTTPMethod", () -> Id)))
        .filter(|m| !m.is_empty())
        .unwrap_or("GET".into());
    let plain = t.current.load(Acquire) == t.first
        || ["PUT", "PATCH", "POST", "DELETE"].contains(&method.as_str());
    let stream = msg!(current, "HTTPBodyStream", () -> Id);
    let data = if t.given != 0 && plain {
        t.given
    } else {
        msg!(current, "HTTPBody", () -> Id)
    };
    let body = if data != 0 && is_kind(data, "NSURL") {
        match std::fs::read(text(msg!(data, "path", () -> Id))) {
            Ok(b) => Body::Bytes(Box::new(b)),
            Err(e) => return finish(o, Some((-1100, e.to_string()))),
        }
    } else if data != 0 {
        Body::Bytes(Box::new(held_data(data)))
    } else if stream != 0 {
        let held = Held::new(stream);
        let mut open = false;
        Body::Stream(
            Box::new(move |bytes| {
                let s = &held;
                pooled(|| {
                    if !open {
                        open = true;
                        msg!(s.0, "open", () -> ());
                    }
                    let n = msg!(
                        s.0,
                        "read:maxLength:",
                        (*mut u8, usize) -> isize,
                        bytes.as_mut_ptr(),
                        bytes.len()
                    );
                    if n < 0 {
                        None
                    } else {
                        Some((n as usize).min(bytes.len()))
                    }
                })
            }),
            None,
        )
    } else {
        Body::None
    };
    let own = msg!(current, "timeoutInterval", () -> f64);
    let idle = if own > 0.0 && own != 60.0 {
        own
    } else {
        num(config, "request")
    };
    let id = curl::new_id();
    {
        let mut now = t.now();
        if now.state == 2 {
            drop(now);
            return finish(o, Some((CANCELLED, String::new())));
        }
        now.net = id;
    }
    curl::start(
        id,
        Request {
            url: url.clone(),
            method,
            headers,
            body,
            idle,
            total: num(config, "resource"),
        },
        Box::new(Run {
            object: Held::new(o),
            url,
            jar,
            turn: None,
            rest: vec![],
        }),
    );
}

unsafe fn local(object: Id, url: &str, file: bool) {
    let mut response = Response::default();
    let bytes = if file {
        let path = text(msg!(make_url(url), "path", () -> Id));
        match std::fs::read(&path) {
            Ok(b) => b,
            Err(_) => return finish(object, Some((-1100, String::new()))),
        }
    } else {
        let Some((head, b)) = url[5..].split_once(',') else {
            return finish(object, Some((-1000, "bad data URL".into())));
        };
        let raw = msg!(string(b), "stringByRemovingPercentEncoding", () -> Id);
        response.headers.push((
            "Content-Type".into(),
            head.trim_end_matches(";base64").into(),
        ));
        if head.ends_with(";base64") {
            let d = msg!(
                msg!(class("NSData"), "alloc", () -> Id),
                "initWithBase64EncodedString:options:",
                (Id, usize) -> Id,
                raw,
                1
            );
            let b = held_data(d).as_ref().to_vec();
            objc_release(d);
            b
        } else {
            text(raw).into_bytes()
        }
    };
    response
        .headers
        .push(("Content-Length".into(), bytes.len().to_string()));
    let mut run = Run {
        object: Held::new(object),
        url: url.into(),
        jar: None,
        turn: None,
        rest: vec![],
    };
    run.answer(new_response(url, &response, false));
    run.data(&bytes);
    drop(run);
    finish(object, None);
}

unsafe fn finish(object: Id, bad: Option<(isize, String)>) {
    let t = task(object);
    let url = url_text(msg!(t.current.load(Acquire), "URL", () -> Id));
    let e = bad.map_or(0, |(c, w)| objc_retain(error(c, &w, &url)));
    let (response, data, file) = {
        let mut now = t.now();
        if now.state == 3 {
            drop(now);
            objc_release(e);
            return;
        }
        now.state = 3;
        now.net = 0;
        now.error = e;
        (
            now.response,
            if t.handler != 0 {
                std::mem::take(&mut now.data)
            } else {
                vec![]
            },
            now.file.take(),
        )
    };
    objc_retain(object);
    t.post(move || {
        let t = task(object);
        let delegate = t.delegate();
        let place = file.map(|(f, p)| {
            drop(f);
            p
        });
        let at = place
            .as_ref()
            .filter(|_| e == 0)
            .map_or(0, |p| file_url(&p.to_string_lossy()));
        if t.handler != 0 {
            let x = if t.kind == Kind::Download {
                at
            } else if e != 0 {
                0
            } else {
                make_data(&data)
            };
            call_block!(t.handler, (Id, Id, Id) -> (), x, response, e);
        } else {
            if at != 0
                && responds(
                    delegate,
                    "URLSession:downloadTask:didFinishDownloadingToURL:",
                )
            {
                msg!(
                    delegate,
                    "URLSession:downloadTask:didFinishDownloadingToURL:",
                    (Id, Id, Id) -> (),
                    t.session,
                    object,
                    at
                );
            }
            if responds(delegate, "URLSession:task:didCompleteWithError:") {
                msg!(
                    delegate,
                    "URLSession:task:didCompleteWithError:",
                    (Id, Id, Id) -> (),
                    t.session,
                    object,
                    e
                );
            }
        }
        if let Some(p) = place {
            std::fs::remove_file(p).ok();
        }
        let session = t.session;
        let l = {
            let mut l = ses(session).tasks.lock().unwrap();
            l.iter()
                .position(|x| *x == object)
                .map(|i| l.swap_remove(i))
        };
        objc_retain(session);
        if let Some(o) = l {
            objc_release(o);
        }
        objc_release(object);
        ended(session);
        objc_release(session);
    });
}

struct Run {
    object: Held,
    url: String,
    jar: Option<Arc<Jar>>,
    turn: Option<Response>,
    rest: Vec<u8>,
}

const FULL: usize = 4 << 20;

impl Run {
    unsafe fn answer(&self, x: Id) -> Flow {
        let object = self.object.0;
        let t = task(object);
        t.expected.store(
            ivars::<ResponseVars>(x).length.get().copied().unwrap_or(-1),
            Relaxed,
        );
        {
            let mut n = t.now();
            objc_release(n.response);
            n.response = objc_retain(x);
        }
        if t.kind == Kind::Download {
            static N: AtomicUsize = AtomicUsize::new(0);

            use std::os::unix::fs::OpenOptionsExt;
            let temp_dir = std::env::temp_dir().join(format!(
                "CFNetworkDownload_{}_{}.tmp",
                std::process::id(),
                N.fetch_add(1, Relaxed)
            ));
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&temp_dir)
            {
                Ok(f) => t.now().file = Some((f, temp_dir)),
                Err(e) => eprintln!("yx: {}: {e}", temp_dir.display()),
            }
        }
        if t.kind == Kind::Download
            || t.handler != 0
            || !responds(
                t.delegate(),
                "URLSession:dataTask:didReceiveResponse:completionHandler:",
            )
        {
            return Flow::Go;
        }

        unsafe extern "C" fn decided(b: usize, what: isize) {
            let o: Id = read_at(b + 32);
            match what {
                0 => cancel(o),
                1 => {
                    let now = task(o).now();
                    if now.state == 0 && now.net != 0 {
                        curl::resume(now.net);
                    }
                }
                _ => {
                    eprintln!("yx: turning a data task into a download is not written yet");
                    cancel(o)
                }
            }
        }

        unsafe fn gone(o: usize) {
            objc_release(o);
        }
        objc_retain(object);
        objc_retain(x);
        t.post(move || {
            let t = task(object);
            let b = make_block(
                decided as *const () as usize,
                objc_retain(object),
                Some(gone),
            );
            msg!(
                t.delegate(),
                "URLSession:dataTask:didReceiveResponse:completionHandler:",
                (Id, Id, Id, Id) -> (),
                t.session,
                object,
                x,
                b
            );
            objc_release(b);
            objc_release(x);
            objc_release(object);
        });
        Flow::Wait
    }

    unsafe fn follow(&mut self, response: Response) {
        let object = self.object.0;
        let t = task(object);
        let x = new_response(&self.url, &response, true);
        {
            let mut now = t.now();
            now.turns += 1;
            now.net = 0;
            if now.turns > 20 {
                drop(now);
                return finish(object, Some((-1007, String::new())));
            }
        }
        let to = msg!(
            class("NSURL"),
            "URLWithString:relativeToURL:",
            (Id, Id) -> Id,
            string(response.get("location").unwrap_or("")),
            make_url(&self.url)
        );
        let to = msg!(to, "absoluteURL", () -> Id);
        if to == 0 {
            return finish(object, Some((-1010, "bad redirect".into())));
        }
        let q = msg!(t.current.load(Acquire), "mutableCopy", () -> Id);
        objc_autorelease(q);
        msg!(q, "setURL:", (Id) -> (), to);
        let message = text(msg!(q, "HTTPMethod", () -> Id));
        let clear = |name: &str| {
            msg!(
                q,
                "setValue:forHTTPHeaderField:",
                (Id, Id) -> (),
                0,
                cfstr(name)
            )
        };
        if response.status == 303 && message != "HEAD"
            || matches!(response.status, 301 | 302) && message == "POST"
        {
            msg!(q, "setHTTPMethod:", (Id) -> (), cfstr("GET"));
            msg!(q, "setHTTPBody:", (Id) -> (), 0);
            if msg!(q, "HTTPBodyStream", () -> Id) != 0 {
                msg!(q, "setHTTPBodyStream:", (Id) -> (), 0);
            }
            for n in ["Content-Type", "Content-Length", "Content-Encoding"] {
                clear(n);
            }
        } else if msg!(q, "HTTPBodyStream", () -> Id) != 0 {
            return finish(
                object,
                Some((-1021, "the body can be sent only once".into())),
            );
        }
        let origin = |u: &str| {
            let (s, h, _) = cookies::split_url(u);
            (s, h)
        };
        if origin(&self.url) != origin(&url_text(to)) {
            clear("Authorization");
            clear("Cookie");
        }
        if !responds(
            t.delegate(),
            "URLSession:task:willPerformHTTPRedirection:newRequest:completionHandler:",
        ) {
            return go(object, q);
        }

        struct Ask(Id, Mutex<Option<(Response, String, Vec<u8>)>>);

        unsafe extern "C" fn decided(b: usize, queue: Id) {
            let ask = &*(read_at::<usize>(b + 32) as *const Ask);
            let Some((r, url, rest)) = ask.1.lock().unwrap().take() else {
                return;
            };
            if queue != 0 {
                return go(ask.0, queue);
            }
            let mut run = Run {
                object: Held::new(ask.0),
                url: url,
                jar: None,
                turn: None,
                rest: vec![],
            };
            let x = new_response(&run.url, &r, true);
            run.answer(x);
            run.data(&rest);
            finish(ask.0, None);
        }

        unsafe fn gone(p: usize) {
            let a = Box::from_raw(p as *mut Ask);
            objc_release(a.0);
        }
        let c = Box::into_raw(Box::new(Ask(
            objc_retain(object),
            Mutex::new(Some((
                response,
                self.url.clone(),
                std::mem::take(&mut self.rest),
            ))),
        ))) as usize;
        objc_retain(object);
        objc_retain(x);
        objc_retain(q);
        t.post(move || {
            let t = task(object);
            let b = make_block(decided as *const () as usize, c, Some(gone));
            msg!(
                t.delegate(),
                "URLSession:task:willPerformHTTPRedirection:newRequest:completionHandler:",
                (Id, Id, Id, Id, Id) -> (),
                t.session,
                object,
                x,
                q,
                b
            );
            objc_release(b);
            objc_release(q);
            objc_release(x);
            objc_release(object);
        });
    }
}

unsafe fn go(object: Id, queue: Id) {
    let t = task(object);
    if t.now().state >= 2 {
        return finish(object, Some((CANCELLED, String::new())));
    }
    objc_release(t.current.swap(msg!(queue, "copy", () -> Id), AcqRel));
    launch(object);
}

unsafe fn deliver(object: Id) {
    let t = task(object);
    let (bytes, net) = {
        let mut now = t.now();
        now.queued = false;
        let full = std::mem::take(&mut now.full);
        (
            std::mem::take(&mut now.data),
            if full && now.state == 0 { now.net } else { 0 },
        )
    };
    if !bytes.is_empty() {
        msg!(
            t.delegate(),
            "URLSession:dataTask:didReceiveData:",
            (Id, Id, Id) -> (),
            t.session,
            object,
            make_data(&bytes)
        );
    }
    if net != 0 {
        curl::resume(net);
    }
}

impl Watch for Run {
    fn response(&mut self, response: Response) -> Flow {
        pooled(|| unsafe {
            if let Some(j) = &self.jar {
                j.from_response(&response, &self.url);
            }
            if matches!(response.status, 301 | 302 | 303 | 307 | 308)
                && response.get("location").is_some()
            {
                self.turn = Some(response);
                return Flow::Go;
            }
            self.answer(new_response(&self.url, &response, true))
        })
    }

    fn data(&mut self, bytes: &[u8]) -> Flow {
        unsafe {
            if self.turn.is_some() {
                self.rest.extend_from_slice(bytes);
                return if self.rest.len() > 1 << 20 {
                    Flow::Stop
                } else {
                    Flow::Go
                };
            }
            let object = self.object.0;
            let t = task(object);
            let got = t.got.fetch_add(bytes.len() as i64, Relaxed) + bytes.len() as i64;
            let mut now = t.now();
            let flow = if now.state == 1 { Flow::Wait } else { Flow::Go };
            if t.kind == Kind::Download {
                if let Some((file, _)) = &mut now.file {
                    if file.write_all(bytes).is_err() {
                        return Flow::Stop;
                    }
                }
                drop(now);
                if t.handler == 0
                    && !t.telling.swap(true, AcqRel)
                    && responds(
                        t.delegate(),
                        "URLSession:downloadTask:didWriteData:totalBytesWritten:totalBytesExpectedToWrite:",
                    )
                {
                    objc_retain(object);
                    let before = got - bytes.len() as i64;
                    t.post(move || {
                        let t = task(object);
                        t.telling.store(false, Release);
                        let got = t.got.load(Relaxed);
                        msg!(
                            t.delegate(),
                            "URLSession:downloadTask:didWriteData:totalBytesWritten:totalBytesExpectedToWrite:",
                            (Id, Id, i64, i64, i64) -> (),
                            t.session,
                            object,
                            got - before,
                            got,
                            t.expected.load(Relaxed)
                        );
                        objc_release(object);
                    });
                }
                return flow;
            }
            if t.handler != 0 {
                if now.data.is_empty() {
                    let expected = t.expected.load(Relaxed);
                    if expected > 0 {
                        now.data.reserve_exact((expected as usize).min(1 << 26));
                    }
                }
                now.data.extend_from_slice(bytes);
                return flow;
            }
            if !responds(t.delegate(), "URLSession:dataTask:didReceiveData:") {
                return flow;
            }
            now.data.extend_from_slice(bytes);
            now.full = now.data.len() > FULL;
            let (post, full) = (!std::mem::replace(&mut now.queued, true), now.full);
            drop(now);
            if post {
                objc_retain(object);
                t.post(move || {
                    deliver(object);
                    objc_release(object);
                });
            }
            if full {
                Flow::Wait
            } else {
                flow
            }
        }
    }

    fn sent(&mut self, now: u64, total: u64) {
        unsafe {
            let object = self.object.0;
            let t = task(object);
            t.sent.store(now as i64, Relaxed);
            t.to_send.store(total as i64, Relaxed);
            if t.handler != 0
                || t.telling.swap(true, AcqRel)
                || !responds(
                    t.delegate(),
                    "URLSession:task:didSendBodyData:totalBytesSent:totalBytesExpectedToSend:",
                )
            {
                return;
            }
            objc_retain(object);
            t.post(move || {
                let t = task(object);
                t.telling.store(false, Release);
                let n = t.sent.load(Relaxed);
                msg!(
                    t.delegate(),
                    "URLSession:task:didSendBodyData:totalBytesSent:totalBytesExpectedToSend:",
                    (Id, Id, i64, i64, i64) -> (),
                    t.session,
                    object,
                    n,
                    n,
                    t.to_send.load(Relaxed)
                );
                objc_release(object);
            });
        }
    }

    fn done(mut self: Box<Self>, r: Result<(), Failure>) {
        pooled(|| unsafe {
            match (self.turn.take(), r) {
                (Some(t), Ok(())) => self.follow(t),
                (_, Ok(())) => finish(self.object.0, None),
                (_, Err(f)) => finish(self.object.0, Some(code_of(&f))),
            }
        })
    }
}

unsafe fn wait_for(request: Id, response: *mut Id, bad: *mut Id) -> Id {
    struct Mail(Mutex<Option<[Id; 3]>>, Condvar);
    let mail = Arc::new(Mail(Mutex::new(None), Condvar::new()));

    unsafe extern "C" fn come(b: usize, object: Id, r: Id, e: Id) {
        let m = &*(read_at::<usize>(b + 32) as *const Mail);
        *m.0.lock().unwrap() = Some([objc_retain(object), objc_retain(r), objc_retain(e)]);
        m.1.notify_all();
    }

    unsafe fn gone(p: usize) {
        drop(Arc::from_raw(p as *const Mail));
    }
    let object = make_block(
        come as *const () as usize,
        Arc::into_raw(mail.clone()) as usize,
        Some(gone),
    );
    let o = new_task(shared(), Kind::Data, request, 0, object, true);
    objc_release(object);
    if o == 0 {
        return 0;
    }
    resume(o);
    let mut g = mail.0.lock().unwrap();
    while g.is_none() {
        g = mail.1.wait(g).unwrap();
    }
    let [d, r, e] = g.take().unwrap().map(|o| objc_autorelease(o));
    if !response.is_null() {
        *response = r;
    }
    if !bad.is_null() && e != 0 {
        *bad = e;
    }
    d
}

unsafe fn plain_request(u: Id) -> Id {
    msg!(class("NSURLRequest"), "requestWithURL:", (Id) -> Id, u)
}

unsafe fn tasks(s: Id) -> Vec<Id> {
    ses(s)
        .tasks
        .lock()
        .unwrap()
        .iter()
        .map(|o| objc_autorelease(objc_retain(*o)))
        .collect()
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    string_constants(
        map,
        "NSURLErrorDomain NSURLErrorFailingURLErrorKey=NSErrorFailingURLKey \
         NSURLErrorFailingURLStringErrorKey=NSErrorFailingURLStringKey \
         NSURLErrorFailingURLPeerTrustErrorKey NSURLErrorBackgroundTaskCancelledReasonKey \
         NSURLSessionDownloadTaskResumeData NSURLAuthenticationMethodDefault \
         NSURLAuthenticationMethodHTTPBasic NSURLAuthenticationMethodHTTPDigest \
         NSURLAuthenticationMethodServerTrust NSURLAuthenticationMethodClientCertificate",
    );
    map.insert("NSURLSessionTransferSizeUnknown", cell(-1isize as usize));
    for (name, p) in [
        ("NSURLSessionTaskPriorityDefault", 0.5f32),
        ("NSURLSessionTaskPriorityLow", 0.0),
        ("NSURLSessionTaskPriorityHigh", 1.0),
    ] {
        map.insert(name, cell(p.to_bits() as usize));
    }
}

pub fn protocols() {
    for c in [
        "NSURLSessionConfiguration",
        "NSURLSessionTask",
        "NSURLResponse",
    ] {
        adopt(c, &["NSCopying"]);
    }
}

use crate::mac::appkit::base::Own;

#[derive(Default)]
pub struct Login(Own, Own, std::cell::Cell<usize>);

crate::classes! {
    class NSURLResponse: NSObject [ResponseVars] {
        - "initWithURL:MIMEType:expectedContentLength:textEncodingName:" "@@:@@q@"
        fn(me: Id, s: Sel, u: Id, m: Id, n: i64, e: Id) -> Id {
            let vars = ivars::<ResponseVars>(me);
            vars.url.set(url_text(u)).ok();
            vars.mime.set(text(m)).ok();
            vars.length.set(n).ok();
            vars.encoding.set(text(e)).ok();
            me
        }

        - "URL" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<ResponseVars>(me).url.get().map_or(0, |u| make_url(u))
        }

        - "MIMEType" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<ResponseVars>(me)
                .mime
                .get()
                .filter(|m| !m.is_empty())
                .map_or(0, |m| string(m))
        }

        - "textEncodingName" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<ResponseVars>(me)
                .encoding
                .get()
                .filter(|m| !m.is_empty())
                .map_or(0, |m| string(m))
        }

        - "expectedContentLength" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            ivars::<ResponseVars>(me).length.get().copied().unwrap_or(-1)
        }

        - "suggestedFilename" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let vars = ivars::<ResponseVars>(me);
            let named = vars
                .headers
                .get()
                .and_then(|h| h.iter().find(|h| h.0 == "Content-Disposition"))
                .and_then(|h| {
                    h.1.split(';')
                        .filter_map(|p| p.split_once('='))
                        .find(|p| p.0.trim() == "filename")
                        .map(|p| p.1.trim().trim_matches('"').to_string())
                });
            let last = vars
                .url
                .get()
                .map(|u| cookies::split_url(u).2)
                .unwrap_or_default();
            string(
                named
                    .as_deref()
                    .unwrap_or(&last)
                    .rsplit('/')
                    .next()
                    .filter(|n| !n.is_empty() && *n != "..")
                    .unwrap_or("Unknown"),
            )
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            objc_retain(me)
        }
    }

    class NSHTTPURLResponse: NSURLResponse [()] {
        + "localizedStringForStatusCode:" "@@:q"
        fn(me: Id, s: Sel, c: isize) -> Id {
            string(match c {
                200 => "no error",
                400 => "bad request",
                401 => "unauthorized",
                403 => "forbidden",
                404 => "not found",
                408 => "request timeout",
                429 => "too many requests",
                500 => "internal server error",
                502 => "bad gateway",
                503 => "service unavailable",
                100..=199 => "informational",
                201..=299 => "success",
                300..=399 => "redirected",
                402..=499 => "client error",
                _ => "server error",
            })
        }

        - "initWithURL:statusCode:HTTPVersion:headerFields:" "@@:@q@@"
        fn(me: Id, s: Sel, u: Id, c: i64, v: Id, h: Id) -> Id {
            let list = if h == 0 {
                vec![]
            } else {
                items(msg!(h, "allKeys", () -> Id))
                    .into_iter()
                    .map(|k| (text(k), text(msg!(h, "objectForKey:", (Id) -> Id, k))))
                    .collect()
            };
            fill(
                me,
                &url_text(u),
                &Response {
                    status: c,
                    headers: list,
                },
            );
            me
        }

        - "statusCode" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            ivars::<ResponseVars>(me).status.get().copied().unwrap_or(0)
        }

        - "allHeaderFields" "@@:"
        fn(me: Id, s: Sel) -> Id {
            dict(
                ivars::<ResponseVars>(me)
                    .headers
                    .get()
                    .into_iter()
                    .flatten()
                    .map(|(k, v)| (string(k), string(v))),
            )
        }

        - "valueForHTTPHeaderField:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            let name = text(n);
            ivars::<ResponseVars>(me)
                .headers
                .get()
                .and_then(|l| l.iter().find(|h| h.0.eq_ignore_ascii_case(&name)))
                .map_or(0, |h| string(&h.1))
        }
    }

    class NSURLSessionConfiguration: NSObject [ConfigVars] {
        + "defaultSessionConfiguration" "@@:"
        fn(me: Id, s: Sel) -> Id {
            new_config(cookies::shared())
        }

        + "ephemeralSessionConfiguration" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let j = cookies::new_store(Default::default());
            let c = new_config(j);
            objc_release(j);
            c
        }

        + "backgroundSessionConfigurationWithIdentifier:" "@@:@"
        fn(me: Id, s: Sel, i: Id) -> Id {
            let c = new_config(cookies::shared());
            set_object(c, "identifier", i);
            c
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            copy_config(me)
        }

        - "identifier" "@@:"
        fn(me: Id, s: Sel) -> Id {
            object(me, "identifier")
        }

        - "HTTPAdditionalHeaders" "@@:"
        fn(me: Id, s: Sel) -> Id {
            object(me, "headers")
        }

        - "setHTTPAdditionalHeaders:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {
            let c = msg!(v, "copy", () -> Id);
            set_object(me, "headers", c);
            objc_release(c);
        }

        - "HTTPCookieStorage" "@@:"
        fn(me: Id, s: Sel) -> Id {
            object(me, "store")
        }

        - "setHTTPCookieStorage:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {
            set_object(me, "store", v);
        }

        - "HTTPShouldSetCookies" "B@:"
        fn(me: Id, s: Sel) -> bool {
            num(me, "cookies") != 0.0
        }

        - "setHTTPShouldSetCookies:" "v@:B"
        fn(me: Id, s: Sel, v: bool) {
            set_num(me, "cookies", v as u8 as f64);
        }

        - "HTTPCookieAcceptPolicy" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            num(me, "policy") as usize
        }

        - "setHTTPCookieAcceptPolicy:" "v@:Q"
        fn(me: Id, s: Sel, v: usize) {
            set_num(me, "policy", v as f64);
        }

        - "timeoutIntervalForRequest" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            num(me, "request")
        }

        - "setTimeoutIntervalForRequest:" "v@:d"
        fn(me: Id, s: Sel, v: f64) {
            set_num(me, "request", v);
        }

        - "timeoutIntervalForResource" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            num(me, "resource")
        }

        - "setTimeoutIntervalForResource:" "v@:d"
        fn(me: Id, s: Sel, v: f64) {
            set_num(me, "resource", v);
        }

        - "HTTPMaximumConnectionsPerHost" "q@:"
        fn(me: Id, s: Sel) -> isize {
            num(me, "host") as isize
        }

        - "setHTTPMaximumConnectionsPerHost:" "v@:q"
        fn(me: Id, s: Sel, v: isize) {
            set_num(me, "host", v as f64);
        }

        - "requestCachePolicy" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            num(me, "cache") as usize
        }

        - "setRequestCachePolicy:" "v@:Q"
        fn(me: Id, s: Sel, v: usize) {
            set_num(me, "cache", v as f64);
        }

        - "URLCache" "@@:"
        fn(me: Id, s: Sel) -> Id {
            0
        }

        - "setURLCache:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {}

        - "setURLCredentialStorage:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {}

        - "allowsCellularAccess" "B@:"
        fn(me: Id, s: Sel) -> bool {
            num(me, "cellular") != 0.0
        }

        - "setAllowsCellularAccess:" "v@:B"
        fn(me: Id, s: Sel, v: bool) {
            set_num(me, "cellular", v as u8 as f64);
        }

        - "waitsForConnectivity" "B@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "setWaitsForConnectivity:" "v@:B"
        fn(me: Id, s: Sel, v: bool) {}

        - "setHTTPShouldUsePipelining:" "v@:B"
        fn(me: Id, s: Sel, v: bool) {}

        - "setNetworkServiceType:" "v@:Q"
        fn(me: Id, s: Sel, v: usize) {}

        - "setDiscretionary:" "v@:B"
        fn(me: Id, s: Sel, v: bool) {}

        - "setSessionSendsLaunchEvents:" "v@:B"
        fn(me: Id, s: Sel, v: bool) {}

        - "setShouldUseExtendedBackgroundIdleMode:" "v@:B"
        fn(me: Id, s: Sel, v: bool) {}
    }

    class NSURLCredential: NSObject [Login] {
        + "credentialForTrust:" "@@:^{__SecTrust=}"
        fn(me: Id, s: Sel, t: Id) -> Id {
            objc_autorelease(create(me))
        }

        - "initWithTrust:" "@@:^{__SecTrust=}"
        fn(me: Id, s: Sel, t: Id) -> Id {
            me
        }

        + "credentialWithUser:password:persistence:" "@@:@@Q"
        fn(me: Id, s: Sel, u: Id, p: Id, k: usize) -> Id {
            objc_autorelease(msg!(
                msg!(me, "alloc", () -> Id),
                "initWithUser:password:persistence:",
                (Id, Id, usize) -> Id,
                u,
                p,
                k
            ))
        }

        - "initWithUser:password:persistence:" "@@:@@Q"
        fn(me: Id, s: Sel, u: Id, p: Id, k: usize) -> Id {
            let login = ivars::<Login>(me);
            login.0.set(u);
            login.1.set(p);
            login.2.set(k);
            me
        }

        - "user" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Login>(me).0.get()
        }

        - "password" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Login>(me).1.get()
        }

        - "hasPassword" "c@:"
        fn(me: Id, s: Sel) -> bool {
            ivars::<Login>(me).1.get() != 0
        }

        - "persistence" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            ivars::<Login>(me).2.get()
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            objc_retain(me)
        }
    }

    class NSURLSession: NSObject [SessionVars] {
        + "sharedSession" "@@:"
        fn(me: Id, s: Sel) -> Id {
            shared()
        }

        + "sessionWithConfiguration:" "@@:@"
        fn(me: Id, s: Sel, c: Id) -> Id {
            objc_autorelease(new_session(c, 0, 0))
        }

        + "sessionWithConfiguration:delegate:delegateQueue:" "@@:@@@"
        fn(me: Id, s: Sel, c: Id, d: Id, q: Id) -> Id {
            objc_autorelease(new_session(c, d, q))
        }

        - "configuration" "@@:"
        fn(me: Id, s: Sel) -> Id {
            objc_autorelease(copy_config(ses(me).config.load(Acquire)))
        }

        - "delegate" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ses(me).delegate.load(Acquire)
        }

        - "delegateQueue" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ses(me).queue.load(Acquire)
        }

        - "sessionDescription" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ses(me).name.load(Acquire)
        }

        - "setSessionDescription:" "v@:@"
        fn(me: Id, s: Sel, n: Id) {
            objc_release(ses(me).name.swap(msg!(n, "copy", () -> Id), AcqRel));
        }

        - "dataTaskWithRequest:" "@@:@"
        fn(me: Id, s: Sel, r: Id) -> Id {
            new_task(me, Kind::Data, r, 0, 0, false)
        }

        - "dataTaskWithURL:" "@@:@"
        fn(me: Id, s: Sel, u: Id) -> Id {
            new_task(me, Kind::Data, plain_request(u), 0, 0, false)
        }

        - "dataTaskWithRequest:completionHandler:" "@@:@@?"
        fn(me: Id, s: Sel, r: Id, h: Id) -> Id {
            new_task(me, Kind::Data, r, 0, h, false)
        }

        - "dataTaskWithURL:completionHandler:" "@@:@@?"
        fn(me: Id, s: Sel, u: Id, h: Id) -> Id {
            new_task(me, Kind::Data, plain_request(u), 0, h, false)
        }

        - "uploadTaskWithRequest:fromData:" "@@:@@"
        fn(me: Id, s: Sel, r: Id, d: Id) -> Id {
            new_task(me, Kind::Upload, r, d, 0, false)
        }

        - "uploadTaskWithRequest:fromFile:" "@@:@@"
        fn(me: Id, s: Sel, r: Id, u: Id) -> Id {
            new_task(me, Kind::Upload, r, u, 0, false)
        }

        - "uploadTaskWithRequest:fromData:completionHandler:" "@@:@@@?"
        fn(me: Id, s: Sel, r: Id, d: Id, h: Id) -> Id {
            new_task(me, Kind::Upload, r, d, h, false)
        }

        - "uploadTaskWithRequest:fromFile:completionHandler:" "@@:@@@?"
        fn(me: Id, s: Sel, r: Id, u: Id, h: Id) -> Id {
            new_task(me, Kind::Upload, r, u, h, false)
        }

        - "uploadTaskWithStreamedRequest:" "@@:@"
        fn(me: Id, s: Sel, r: Id) -> Id {
            new_task(me, Kind::Upload, r, 0, 0, false)
        }

        - "downloadTaskWithRequest:" "@@:@"
        fn(me: Id, s: Sel, r: Id) -> Id {
            new_task(me, Kind::Download, r, 0, 0, false)
        }

        - "downloadTaskWithURL:" "@@:@"
        fn(me: Id, s: Sel, u: Id) -> Id {
            new_task(me, Kind::Download, plain_request(u), 0, 0, false)
        }

        - "downloadTaskWithRequest:completionHandler:" "@@:@@?"
        fn(me: Id, s: Sel, r: Id, h: Id) -> Id {
            new_task(me, Kind::Download, r, 0, h, false)
        }

        - "downloadTaskWithURL:completionHandler:" "@@:@@?"
        fn(me: Id, s: Sel, u: Id, h: Id) -> Id {
            new_task(me, Kind::Download, plain_request(u), 0, h, false)
        }

        - "finishTasksAndInvalidate" "v@:"
        fn(me: Id, s: Sel) {
            if me != shared() {
                ses(me).ending.store(true, Release);
                ended(me);
            }
        }

        - "invalidateAndCancel" "v@:"
        fn(me: Id, s: Sel) {
            if me != shared() {
                ses(me).ending.store(true, Release);
                for t in tasks(me) {
                    cancel(t);
                }
                ended(me);
            }
        }

        - "getAllTasksWithCompletionHandler:" "v@:@?"
        fn(me: Id, s: Sel, h: Id) {
            let h = _Block_copy(h);
            objc_retain(me);
            on_operations(ses(me).queue.load(Acquire), move || {
                call_block!(h, (Id) -> (), array(tasks(me)));
                _Block_release(h);
                objc_release(me);
            });
        }

        - "getTasksWithCompletionHandler:" "v@:@?"
        fn(me: Id, s: Sel, h: Id) {
            let h = _Block_copy(h);
            objc_retain(me);
            on_operations(ses(me).queue.load(Acquire), move || {
                let of = |k: Kind| array(tasks(me).into_iter().filter(|o| task(*o).kind == k));
                call_block!(
                    h,
                    (Id, Id, Id) -> (),
                    of(Kind::Data),
                    of(Kind::Upload),
                    of(Kind::Download)
                );
                _Block_release(h);
                objc_release(me);
            });
        }

        - "resetWithCompletionHandler:" "v@:@?"
        fn(me: Id, s: Sel, h: Id) {
            let j = object(ses(me).config.load(Acquire), "store");
            if j != 0 {
                cookies::jar(j).remove(|_| true);
            }
            let h = _Block_copy(h);
            on_operations(ses(me).queue.load(Acquire), move || {
                call_block!(h, () -> ());
                _Block_release(h);
            });
        }

        - "flushWithCompletionHandler:" "v@:@?"
        fn(me: Id, s: Sel, h: Id) {
            let h = _Block_copy(h);
            on_operations(ses(me).queue.load(Acquire), move || {
                call_block!(h, () -> ());
                _Block_release(h);
            });
        }
    }

    class NSURLSessionTask: NSObject [TaskVars] {
        - "resume" "v@:"
        fn(me: Id, s: Sel) {
            resume(me);
        }

        - "suspend" "v@:"
        fn(me: Id, s: Sel) {
            let mut now = task(me).now();
            if now.state == 0 {
                now.state = 1;
            }
        }

        - "cancel" "v@:"
        fn(me: Id, s: Sel) {
            cancel(me);
        }

        - "state" "q@:"
        fn(me: Id, s: Sel) -> isize {
            task(me).now().state
        }

        - "taskIdentifier" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            task(me).id
        }

        - "originalRequest" "@@:"
        fn(me: Id, s: Sel) -> Id {
            task(me).first
        }

        - "currentRequest" "@@:"
        fn(me: Id, s: Sel) -> Id {
            objc_autorelease(objc_retain(task(me).current.load(Acquire)))
        }

        - "response" "@@:"
        fn(me: Id, s: Sel) -> Id {
            objc_autorelease(objc_retain(task(me).now().response))
        }

        - "error" "@@:"
        fn(me: Id, s: Sel) -> Id {
            task(me).now().error
        }

        - "countOfBytesReceived" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            task(me).got.load(Relaxed)
        }

        - "countOfBytesExpectedToReceive" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            task(me).expected.load(Relaxed)
        }

        - "countOfBytesSent" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            task(me).sent.load(Relaxed)
        }

        - "countOfBytesExpectedToSend" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            task(me).to_send.load(Relaxed)
        }

        - "taskDescription" "@@:"
        fn(me: Id, s: Sel) -> Id {
            task(me).note.load(Acquire)
        }

        - "setTaskDescription:" "v@:@"
        fn(me: Id, s: Sel, n: Id) {
            objc_release(task(me).note.swap(msg!(n, "copy", () -> Id), AcqRel));
        }

        - "priority" "f@:"
        fn(me: Id, s: Sel) -> f32 {
            0.5
        }

        - "setPriority:" "v@:f"
        fn(me: Id, s: Sel, p: f32) {}

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            objc_retain(me)
        }
    }

    class NSURLSessionDataTask: NSURLSessionTask [()] {}

    class NSURLSessionUploadTask: NSURLSessionDataTask [()] {}

    class NSURLSessionDownloadTask: NSURLSessionTask [()] {

        - "cancelByProducingResumeData:" "v@:@?"
        fn(me: Id, s: Sel, h: Id) {
            cancel(me);
            if h != 0 {
                let h = _Block_copy(h);
                task(me).post(move || {
                    call_block!(h, (Id) -> (), 0);
                    _Block_release(h);
                });
            }
        }
    }

    class NSURLConnection: NSObject [()] {
        + "sendSynchronousRequest:returningResponse:error:" "@@:@^@^@"
        fn(me: Id, s: Sel, r: Id, a: *mut Id, e: *mut Id) -> Id {
            wait_for(r, a, e)
        }

        + "sendAsynchronousRequest:queue:completionHandler:" "v@:@@@?"
        fn(me: Id, s: Sel, r: Id, q: Id, h: Id) {
            struct Recipient(Id, Id);

            unsafe extern "C" fn come(b: usize, object: Id, r: Id, e: Id) {
                let recipient = &*(read_at::<usize>(b + 32) as *const Recipient);
                let (h, list) = (
                    _Block_copy(recipient.1),
                    [objc_retain(object), objc_retain(r), objc_retain(e)],
                );
                on_operations(recipient.0, move || {
                    let [d, r, e] = list;
                    call_block!(h, (Id, Id, Id) -> (), r, d, e);
                    for o in list {
                        objc_release(o);
                    }
                    _Block_release(h);
                });
            }

            unsafe fn gone(pointer: usize) {
                let t = Box::from_raw(pointer as *mut Recipient);
                objc_release(t.0);
                _Block_release(t.1);
            }
            let object = make_block(
                come as *const () as usize,
                Box::into_raw(Box::new(Recipient(objc_retain(q), _Block_copy(h)))) as usize,
                Some(gone),
            );
            let o = new_task(shared(), Kind::Data, r, 0, object, true);
            objc_release(object);
            if o != 0 {
                resume(o);
            }
        }

        + "canHandleRequest:" "B@:@"
        fn(me: Id, s: Sel, r: Id) -> bool {
            ["http", "https", "file", "data"].contains(
                &text(msg!(msg!(r, "URL", () -> Id), "scheme", () -> Id))
                    .to_ascii_lowercase()
                    .as_str(),
            )
        }
    }
}
