use crate::order::*;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32};
use std::time::{Duration, Instant};

use super::app;
use super::base::*;
use crate::mac::foundation;
use crate::mac::posix::signal;
use crate::sys;

const TIME_TO_ANSWER: Duration = Duration::from_secs(10);
const TIME_TO_END: Duration = Duration::from_secs(3);

fn place(id: &str) -> Option<PathBuf> {
    let text = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty())?;
    if id.is_empty() || id.contains('/') {
        return None;
    }
    Some(PathBuf::from(text).join("yx").join(id))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Gone,
    Silent,
    Old,
    Open,
    Hidden,
    Ending,
}

impl State {
    pub fn answers(self) -> bool {
        !matches!(self, State::Gone | State::Silent)
    }
}

fn ask(id: &str, words: &str) -> State {
    let begun = Instant::now();
    loop {
        if let Some(state) = ask_once(id, words) {
            return state;
        }
        if begun.elapsed() > TIME_TO_END {
            return State::Silent;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn ask_once(id: &str, words: &str) -> Option<State> {
    let Some(mut stream) = place(id).and_then(|p| UnixStream::connect(p).ok()) else {
        return Some(State::Gone);
    };
    stream.set_read_timeout(Some(TIME_TO_ANSWER)).ok();
    stream.write_all(words.as_bytes()).ok()?;
    stream.shutdown(std::net::Shutdown::Write).ok()?;

    let mut answer = [0];
    match stream.read(&mut answer) {
        Ok(1) => {}
        Err(error) if error.kind() == ErrorKind::WouldBlock => return Some(State::Silent),
        _ => return None,
    }
    Some(match stream.read(&mut answer) {
        Ok(0) => State::Old,
        Ok(_) => match answer[0] {
            b'w' => State::Open,
            b'e' => State::Ending,
            _ => State::Hidden,
        },
        Err(_) => State::Silent,
    })
}

pub fn knock(id: &str, link: &str) -> State {
    let token = std::env::var("XDG_ACTIVATION_TOKEN").unwrap_or_default();
    let line = |t: &str| t.replace(['\n', '\r'], "");
    ask(id, &format!("{}\n{}\n", line(&token), line(link)))
}

pub fn look(id: &str) -> State {
    ask(id, "\n\nlook\n")
}

pub fn runs(id: &str) -> bool {
    place(id).is_some_and(|p| UnixStream::connect(p).is_ok())
}

pub fn pid(id: &str) -> Option<i32> {
    let connect = UnixStream::connect(place(id)?).ok()?;
    let (mut who, mut n) = ([0i32; 3], 12u32);
    if unsafe { getsockopt(connect.as_raw_fd(), 1, 17, who.as_mut_ptr(), &mut n) } == 0
        && who[0] > 0
    {
        Some(who[0])
    } else {
        None
    }
}

pub fn dismiss(id: &str) -> bool {
    place(id)
        .and_then(|p| UnixStream::connect(p).ok())
        .is_some_and(|mut s| s.write_all(b"\n\nquit\n").is_ok())
}

pub unsafe fn quit_when_asked_to_end() {
    let bell = sys::eventfd(0, sys::CLOSE_ON_START_AND_NEVER_WAIT);
    if bell < 0 {
        return;
    }
    foundation::watch(
        bell,
        Box::new(move || unsafe {
            let mut count = 0u64;
            sys::read(bell, &mut count as *mut u64 as *mut _, 8);
            msg!(app::shared(), "terminate:", (Id) -> (), 0);
        }),
    );
    signal::ring_when_asked_to_end(bell);
}

pub unsafe fn open() {
    if each(app::info("CFBundleURLTypes")).is_empty() {
        return;
    }
    let Some(path) = place(&text(app::info("CFBundleIdentifier"))) else {
        return;
    };
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path.parent().unwrap())
        .ok();

    if path.exists() {
        if UnixStream::connect(&path).is_ok() {
            return;
        }
        std::fs::remove_file(&path).ok();
    }
    let unix_listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(error) => {
            eprintln!(
                "yx: links from other programs cannot be taken: {}: {error}",
                path.display()
            );
            return;
        }
    };
    unix_listener.set_nonblocking(true).ok();
    let fd = unix_listener.as_raw_fd();
    foundation::watch(
        fd,
        Box::new(move || {
            while let Ok((s, _)) = unix_listener.accept() {
                take(s);
            }
        }),
    );
}

fn take(mut stream: UnixStream) {
    stream.set_nonblocking(false).ok();
    stream
        .set_read_timeout(Some(Duration::from_millis(500)))
        .ok();
    let mut text = String::new();
    if (&mut stream)
        .take(1 << 16)
        .read_to_string(&mut text)
        .is_err()
        || text.is_empty()
    {
        return;
    }
    let say = |b: u8| unsafe {
        send(stream.as_raw_fd(), &b, 1, 0x4000);
    };
    say(b'k');
    let mut lines = text.lines();
    let (token, link) = (lines.next().unwrap_or(""), lines.next().unwrap_or(""));
    match lines.next() {
        Some("quit") => {
            drop(stream);
            unsafe {
                msg!(app::shared(), "terminate:", (Id) -> (), 0);
            }
            return;
        }
        Some("look") => {}
        _ => {
            if !app::ending() {
                unsafe {
                    app::again(link, token);
                }
            }
        }
    }
    say(if app::ending() {
        b'e'
    } else if app::seen() {
        b'w'
    } else {
        b'n'
    });
}

static TELL: AtomicI32 = AtomicI32::new(-1);
static BY_LAUNCHER: AtomicBool = AtomicBool::new(false);

pub fn launched() -> bool {
    BY_LAUNCHER.load(Acquire)
}

extern "C" {
    fn fcntl(fd: i32, op: i32, ...) -> i32;
    fn getsockopt(fd: i32, level: i32, what: i32, to: *mut i32, n: *mut u32) -> i32;
    fn send(fd: i32, b: *const u8, n: usize, flags: i32) -> isize;
}

pub fn prepare() {
    let Ok(value) = std::env::var("YX_READY") else {
        return;
    };
    std::env::remove_var("YX_READY");
    BY_LAUNCHER.store(true, Release);
    if let Ok(fd) = value.parse::<i32>() {
        if fd > 2 && unsafe { fcntl(fd, 2, 1) } == 0 {
            TELL.store(fd, Release);
        }
    }
}

pub fn shown() {
    if TELL.load(Relaxed) < 0 {
        return;
    }
    let fd = TELL.swap(-1, AcqRel);
    if fd >= 0 {
        unsafe {
            sys::write(fd, b"k".as_ptr() as *const _, 1);
            sys::close(fd);
        }
    }
}
