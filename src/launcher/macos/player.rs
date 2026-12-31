use std::ffi::{c_void, OsStr};
use std::fs::{self, File};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::hardware::pictures_a_second;
use crate::apple::objc::{in_a_pool, items_of, send, string, Id};
use crate::files::data_dir;
use crate::launcher::picked::Picked;
use crate::launcher::settings::{Rate, Settings};
use crate::launcher::tune::{set_frame_limit, NO_LIMIT};
use crate::launcher::{Fallible, Running};

const PROGRAM: &str = "RobloxPlayer";
const PATIENCE: Duration = Duration::from_secs(90);
const TIME_TO_RESTART: Duration = Duration::from_secs(10);
const SIGKILL: i32 = 9;
const SIGTERM: i32 = 15;

extern "C" {
    fn kill(process: i32, signal: i32) -> i32;
    fn proc_listallpids(list: *mut c_void, bytes: i32) -> i32;
    fn proc_pidpath(process: i32, path: *mut c_void, bytes: u32) -> i32;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGWindowListCopyWindowInfo(which: u32, beside: u32) -> Id;
}

fn processes() -> Vec<i32> {
    const ROOM_FOR_NEW_ONES: usize = 64;
    unsafe {
        let count = proc_listallpids(std::ptr::null_mut(), 0).max(0) as usize;
        let mut list = vec![0i32; count + ROOM_FOR_NEW_ONES];
        let bytes = size_of_val(&list[..]) as i32;
        let count = proc_listallpids(list.as_mut_ptr().cast(), bytes).max(0) as usize;
        list.truncate(count);
        list
    }
}

fn program_of(process: i32) -> Option<PathBuf> {
    let mut path = [0u8; 4096];
    let size = unsafe { proc_pidpath(process, path.as_mut_ptr().cast(), path.len() as u32) };
    let size = usize::try_from(size).ok().filter(|size| *size > 0)?;
    Some(OsStr::from_bytes(&path[..size]).into())
}

fn process_of(app: &Path) -> Option<i32> {
    let program = fs::canonicalize(app)
        .ok()?
        .join("Contents/MacOS")
        .join(PROGRAM);
    processes()
        .into_iter()
        .find(|process| program_of(*process).as_ref() == Some(&program))
}

fn has_a_window(process: i32) -> bool {
    const ON_THE_SCREEN: u32 = 1;
    const WITHOUT_THE_DESKTOP: u32 = 16;
    in_a_pool(|| unsafe {
        let windows = CGWindowListCopyWindowInfo(ON_THE_SCREEN | WITHOUT_THE_DESKTOP, 0);
        if windows == 0 {
            return false;
        }
        let windows = send!(windows, "autorelease", () -> Id);
        items_of(windows).into_iter().any(|window| {
            let number = |key: &str| {
                let value = send!(window, "objectForKey:", (Id) -> Id, string(key));
                send!(value, "intValue", () -> i32)
            };
            number("kCGWindowOwnerPID") == process && number("kCGWindowLayer") == 0
        })
    })
}

fn open(app: &Path, link: Option<&str>) -> Fallible<()> {
    let output = Command::new("/usr/bin/open")
        .arg("-a")
        .arg(app)
        .args(link)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    let reason = String::from_utf8_lossy(&output.stderr);
    Err(format!("macOS did not open Roblox: {}", reason.trim()))
}

pub fn runs(app: &Path) -> bool {
    process_of(app).is_some()
}

pub fn ask(app: &Path, link: Option<&str>) -> Running {
    if !runs(app) {
        return Running::No;
    }
    match open(app, link) {
        Ok(()) => Running::Open,
        Err(error) => {
            eprintln!("yx: {error}");
            Running::Silent
        }
    }
}

pub fn end(app: &Path) -> Fallible<()> {
    for (signal, seconds) in [(SIGTERM, 6), (SIGKILL, 2)] {
        let Some(process) = process_of(app) else {
            return Ok(());
        };
        unsafe {
            kill(process, signal);
        }
        let begun = Instant::now();
        while begun.elapsed().as_secs() < seconds {
            if process_of(app) != Some(process) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    Err("The running Roblox cannot be ended.".into())
}

pub fn wait_for_the_end(app: &Path) {
    while let Some(process) = process_of(app) {
        while unsafe { kill(process, 0) } == 0 {
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

pub fn limit_frames(rate: Rate, roblox_settings: &Path) -> std::io::Result<()> {
    let most = match rate {
        Rate::Unlimited => NO_LIMIT,
        Rate::Screen => pictures_a_second(),
        Rate::Most(fps) => fps,
    };
    set_frame_limit(roblox_settings, most)
}

pub fn launch(
    app: &Path,
    link: Option<&str>,
    _settings: &Settings,
    _picked: &Picked,
) -> Fallible<bool> {
    open(app, link)?;
    let begun = Instant::now();
    let mut last_seen = None;
    while begun.elapsed() < PATIENCE {
        match process_of(app) {
            Some(process) if has_a_window(process) => return Ok(true),
            Some(_) => last_seen = Some(Instant::now()),
            None if last_seen.is_some_and(|seen| seen.elapsed() > TIME_TO_RESTART) => {
                return Err("Roblox ended before its window came up.".into());
            }
            None => {}
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    match last_seen {
        Some(_) => Ok(false),
        None => Err("macOS did not start Roblox.".into()),
    }
}

pub fn start_lock() -> Option<File> {
    fs::create_dir_all(data_dir()).ok()?;
    let lock = File::create(data_dir().join("start.lock")).ok()?;
    lock.lock().ok()?;
    Some(lock)
}
