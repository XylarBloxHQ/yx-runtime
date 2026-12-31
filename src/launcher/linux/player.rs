use std::fs::{self, File};
use std::io::{PipeReader, PipeWriter, Read};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::hardware::cores_with_most_cache;
use super::wait_for;
use crate::files::own_temporary;
use crate::launcher::last;
use crate::launcher::roblox::id_of;
use crate::launcher::settings::{Rate, Settings};
use crate::launcher::tune::{lift_frame_limit, Mode};
use crate::launcher::{Fallible, Running};
use crate::mac::appkit::door::{self, State};
use crate::sys::file_for_the_end_of;

const F_SETFD: i32 = 2;
const SIGKILL: i32 = 9;
const SIGTERM: i32 = 15;

extern "C" {
    fn fcntl(file: i32, what: i32, ...) -> i32;
    fn kill(process: i32, signal: i32) -> i32;
    fn sched_setaffinity(process: i32, size: usize, mask: *const u64) -> i32;
}

pub fn runs(app: &Path) -> bool {
    id_of(app).is_some_and(|id| door::runs(&id))
}

pub fn ask(app: &Path, link: Option<&str>) -> Running {
    let Some(id) = id_of(app) else {
        return Running::No;
    };
    let mut state = door::knock(&id, link.unwrap_or(""));
    let begun = Instant::now();
    while state == State::Hidden && begun.elapsed().as_secs() < 3 {
        std::thread::sleep(Duration::from_millis(100));
        state = door::look(&id);
    }
    match state {
        State::Gone => Running::No,
        State::Open => Running::Open,
        State::Hidden | State::Ending => Running::Closing,
        State::Silent => Running::Silent,
        State::Old => Running::Old,
    }
}

pub fn end(app: &Path) -> Fallible<()> {
    let Some(id) = &id_of(app) else {
        return Ok(());
    };
    let Some(pid) = door::pid(id) else {
        return Ok(());
    };
    let ends_within = |seconds| {
        let begun = Instant::now();
        while begun.elapsed().as_secs() < seconds {
            if door::pid(id) != Some(pid) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    };

    door::dismiss(id);
    if ends_within(6) {
        return Ok(());
    }
    for signal in [SIGTERM, SIGKILL] {
        if door::pid(id) == Some(pid) {
            eprintln!("yx: the running Roblox did not end by itself (signal {signal})");
            unsafe {
                kill(pid, signal);
            }
        }
        if ends_within(2) {
            return Ok(());
        }
    }
    Err("The running Roblox cannot be ended.".into())
}

pub fn wait_for_the_end(app: &Path) {
    let Some(id) = id_of(app) else {
        return;
    };
    while let Some(pid) = door::pid(&id) {
        match file_for_the_end_of(pid) {
            Ok(file) => {
                wait_for([file.as_raw_fd()], -1);
            }
            Err(_) => std::thread::sleep(Duration::from_secs(1)),
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

pub fn limit_frames(rate: Rate, roblox_settings: &Path) -> std::io::Result<()> {
    if matches!(rate, Rate::Unlimited | Rate::Most(241..)) {
        lift_frame_limit(roblox_settings)?;
    }
    Ok(())
}

fn remove_empty_folders_of_earlier_starts() {
    let folders = fs::read_dir(own_temporary().join("Roblox"));
    for entry in folders.into_iter().flatten().flatten() {
        fs::remove_dir(entry.path()).ok();
    }
}

pub fn launch(app: &Path, link: Option<&str>, settings: &Settings) -> Fallible<bool> {
    let explain = |error: std::io::Error| error.to_string();
    let log = last::log_file();
    fs::create_dir_all(log.parent().unwrap()).map_err(explain)?;
    fs::rename(&log, log.with_file_name("roblox.old.log")).ok();
    let errors = File::create(&log).map_err(explain)?;
    remove_empty_folders_of_earlier_starts();

    let (ready, signal) = std::io::pipe().map_err(explain)?;
    let mut child = command(app, link, settings, &signal)
        .stderr(errors)
        .spawn()
        .map_err(explain)?;
    drop(signal);
    if window_opens(app, ready) {
        std::thread::spawn(move || child.wait());
        return Ok(true);
    }

    let status = child.wait().map_err(explain)?;
    if status.success() && restarts(app, child.id()) {
        return Ok(false);
    }
    Err(format!(
        "Roblox ended before its window came up ({status}). See {}",
        with_tilde(&log)
    ))
}

fn command(app: &Path, link: Option<&str>, settings: &Settings, signal: &PipeWriter) -> Command {
    let this = std::env::current_exe()
        .ok()
        .filter(|path| path.exists())
        .unwrap_or("/proc/self/exe".into());
    let fd = signal.as_raw_fd();
    let mut command = Command::new(this);
    command
        .arg(app)
        .args(link)
        .env("YX_READY", fd.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .process_group(0);

    let metal = if settings.opengl && !settings.vr {
        "0"
    } else {
        "1"
    };
    let rate = settings.rate.to_string();
    let servers = if settings.near_servers { "near" } else { "any" };
    let fast = settings.mode == Some(Mode::Fps);
    for (name, value) in [
        ("YX_METAL", metal),
        ("YX_FPS", &rate),
        ("YX_MENUS", "calm"),
        ("YX_SERVERS", servers),
        ("YX_VR", if settings.vr { "on" } else { "off" }),
        ("YX_BOOST", if fast { "1" } else { "0" }),
    ] {
        if std::env::var_os(name).is_none() {
            command.env(name, value);
        }
    }

    let cores = fast.then(|| cores_with_most_cache(Path::new("/sys/devices/system/cpu")));
    let mut mask = [0u64; 16];
    for core in cores.flatten().unwrap_or_default() {
        if let Some(word) = mask.get_mut(core / 64) {
            *word |= 1 << (core % 64);
        }
    }
    unsafe {
        command.pre_exec(move || {
            if mask != [0; 16] {
                sched_setaffinity(0, size_of_val(&mask), mask.as_ptr());
            }
            match fcntl(fd, F_SETFD, 0) {
                0 => Ok(()),
                _ => Err(std::io::Error::last_os_error()),
            }
        });
    }
    command
}

fn window_opens(app: &Path, mut ready: PipeReader) -> bool {
    let id = id_of(app);
    loop {
        let [told] = wait_for([ready.as_raw_fd()], 1000);
        if told {
            return matches!(ready.read(&mut [0]), Ok(1));
        }
        let state = id.as_deref().map(door::look);
        if state == Some(State::Open) {
            return true;
        }
    }
}

fn restarts(app: &Path, child: u32) -> bool {
    let group = -(child as i32);
    let begun = Instant::now();
    while begun.elapsed().as_secs() < 180 && unsafe { kill(group, 0) } == 0 {
        if runs(app) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

pub fn start_lock() -> Option<File> {
    let lock = File::create(crate::files::run_folder("")?.join("start.lock")).ok()?;
    lock.lock().ok()?;
    Some(lock)
}

fn with_tilde(path: &Path) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    match path.strip_prefix(&home) {
        Ok(rest) if home.len() > 1 => format!("~/{}", rest.display()),
        _ => path.display().to_string(),
    }
}
