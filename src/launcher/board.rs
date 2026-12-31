use std::fs::{self, DirBuilder, File};
use std::io::{PipeReader, PipeWriter, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{exit, Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::*;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::hardware::{cores_with_most_cache, Hardware};
use super::last::{self, Session};
use super::renew::{self, News};
use super::roblox::{id_of, latest, megabytes, Place, Server, Step};
use super::settings::{roblox_files, Rate, Settings, Start};
use super::tune::{lift_frame_limit, Mode, Places, Tuning};
use super::window::{poll, PollFd, POLLIN};
use super::{desk, Fallible};
use crate::mac::appkit::door::{self, State};
use crate::mac::net::data_dir;
use crate::mac::net::games::Game;

pub const LOOKING: &str = "Looking for updates";
pub const STARTING: &str = "Starting Roblox";
const CLOSING: &str = "Closing the last Roblox";

const F_SETFD: i32 = 2;
const PIDFD_OPEN: i64 = 434;
const SIGKILL: i32 = 9;
const SIGTERM: i32 = 15;

extern "C" {
    fn fcntl(fd: i32, op: i32, ...) -> i32;
    fn kill(pid: i32, signal: i32) -> i32;
    fn sched_setaffinity(pid: i32, size: usize, mask: *const u64) -> i32;
    fn syscall(number: i64, ...) -> i64;
}

fn wait_for_the_end_of(pid: i32) {
    let file = unsafe { syscall(PIDFD_OPEN, pid, 0) };
    if file < 0 {
        return std::thread::sleep(Duration::from_secs(1));
    }
    let file = unsafe { OwnedFd::from_raw_fd(file as i32) };
    let mut event = PollFd {
        fd: file.as_raw_fd(),
        want: POLLIN,
        got: 0,
    };
    unsafe {
        poll(&mut event, 1, -1);
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum View {
    Ready,
    Busy(String, Option<f64>),
    Playing,
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Play,
    LastGame,
    Mode(Option<Mode>),
    FarView(bool),
    OpenGl(bool),
    Rate(Rate),
    NearServers(bool),
    Start(Start),
    Links(bool),
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Past {
    pub game: Option<Game>,
    pub session: Option<Session>,
}

pub struct Board {
    state: Mutex<(View, String)>,
    settings: Mutex<Settings>,
    hardware: OnceLock<Hardware>,
    changed: AtomicBool,
    stuck: AtomicBool,
    pressed: AtomicBool,
    may_stay: AtomicBool,
    beside: AtomicBool,
    checked: Mutex<Option<Instant>>,
    past: Mutex<Past>,
    news: Mutex<Option<String>>,
    ring: PipeWriter,
    pub bell: PipeReader,
    link: Mutex<Option<String>>,
    place: Place,
}

impl Board {
    pub fn new(link: Option<String>) -> &'static Board {
        let (bell, ring) = std::io::pipe().expect("no pipe");
        let place = Place::usual();
        let note = match place.version() {
            Some(version) => format!("Roblox {version}"),
            None => "About 170 MB, from Roblox's own servers.".into(),
        };
        Box::leak(Box::new(Board {
            state: Mutex::new((View::Ready, note)),
            settings: Mutex::new(Settings::load()),
            hardware: OnceLock::new(),
            changed: AtomicBool::new(false),
            stuck: AtomicBool::new(false),
            pressed: AtomicBool::new(false),
            may_stay: AtomicBool::new(false),
            beside: AtomicBool::new(false),
            checked: Mutex::new(None),
            past: Mutex::new(Past::default()),
            news: Mutex::new(None),
            ring,
            bell,
            link: Mutex::new(link),
            place,
        }))
    }

    pub fn look(&self) -> (View, String) {
        self.state.lock().unwrap().clone()
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    pub fn past(&self) -> Past {
        self.past.lock().unwrap().clone()
    }

    pub fn news(&self) -> Option<String> {
        self.news.lock().unwrap().clone()
    }

    pub fn may_stay(&self) {
        self.may_stay.store(true, Release);
    }

    fn stays(&self) -> bool {
        self.may_stay.load(Acquire) && self.settings().start == Start::Both
    }

    pub fn look_back(&self) {
        let past = Past {
            session: last::session(),
            game: last::game(),
        };
        *self.past.lock().unwrap() = past;
        self.ring();
    }

    pub fn renew(&self) {
        if !self.settings().own_updates {
            return;
        }
        let news = renew::look_in_a_process_of_its_own().map(|news| match news {
            News::Renewed(version) => format!("yx {version} is here and starts next time."),
            News::Elsewhere(version) => format!("yx {version} is out."),
        });
        if news.is_some() {
            *self.news.lock().unwrap() = news;
            self.ring();
        }
    }

    pub fn hardware(&self) -> Option<&Hardware> {
        self.hardware.get()
    }

    pub fn read_hardware(&self) -> &Hardware {
        let hardware = self.hardware.get_or_init(Hardware::read);
        self.ring();
        hardware
    }

    pub fn tuning(&self) -> Option<Tuning> {
        let settings = self.settings();
        let hardware = self.hardware()?;
        Some(Tuning::new(settings.mode?, settings.far_view, hardware))
    }

    pub fn installed(&self) -> bool {
        self.place.app().is_dir()
    }

    pub fn version(&self) -> Option<String> {
        self.place.version()
    }

    pub fn running(&self) -> bool {
        id_of(&self.place.app()).is_some_and(|id| door::runs(&id))
    }

    pub fn stuck(&self) -> bool {
        self.stuck.load(Acquire)
    }

    pub fn changed(&self) -> bool {
        self.changed.swap(false, AcqRel)
    }

    fn ring(&self) {
        if !self.changed.swap(true, AcqRel) {
            (&self.ring).write_all(b"!").ok();
        }
    }

    fn show(&self, view: View) {
        let mut state = self.state.lock().unwrap();
        if state.0 != view {
            state.0 = view;
            drop(state);
            self.ring();
        }
    }

    fn show_busy(&self, text: &str) {
        self.show(View::Busy(text.into(), None));
    }

    fn note(&self, text: String) {
        let mut state = self.state.lock().unwrap();
        if state.1 != text {
            state.1 = text;
            drop(state);
            self.ring();
        }
    }

    fn change(&self, change: impl FnOnce(&mut Settings)) {
        let settings = {
            let mut settings = self.settings.lock().unwrap();
            change(&mut settings);
            settings.clone()
        };
        settings.save();
        self.ring();
    }

    fn begin(&'static self) {
        self.pressed.store(true, Release);
        self.show_busy(LOOKING);
        if self.settings().mode.is_some() {
            std::thread::spawn(|| self.read_hardware());
        }
        std::thread::spawn(|| match self.play() {
            Ok(()) if self.stays() => self.stay_beside(),
            Ok(()) => {
                if self.settings().own_updates {
                    renew::leave_a_process_looking();
                }
                exit(0)
            }
            Err(reason) => {
                eprintln!("yx: {reason}");
                self.pressed.store(false, Release);
                self.show(View::Failed(reason));
            }
        });
    }

    fn stay_beside(&self) {
        *self.link.lock().unwrap() = None;
        self.pressed.store(false, Release);
        self.show(View::Playing);
        if self.beside.swap(true, AcqRel) {
            return;
        }
        if let Some(id) = id_of(&self.place.app()) {
            while let Some(pid) = door::pid(&id) {
                wait_for_the_end_of(pid);
                std::thread::sleep(Duration::from_millis(300));
            }
        }
        self.beside.store(false, Release);
        if self.look().0 == View::Playing {
            self.show(View::Ready);
        }
        self.look_back();
    }

    pub fn act(&'static self, act: Act) {
        match act {
            Act::Play => self.begin(),
            Act::LastGame => {
                if let Some(game) = self.past().game {
                    *self.link.lock().unwrap() = Some(game.link());
                    self.begin();
                }
            }
            Act::Start(start) => self.change(|settings| settings.start = start),
            Act::Mode(mode) => self.change(|settings| {
                settings.mode = mode;
                if mode == Some(Mode::Fps) {
                    settings.rate = Rate::Unlimited;
                }
            }),
            Act::FarView(on) => self.change(|settings| settings.far_view = on),
            Act::NearServers(on) => self.change(|settings| settings.near_servers = on),
            Act::OpenGl(on) => self.change(|settings| settings.opengl = on),
            Act::Rate(rate) => self.change(|settings| settings.rate = rate),
            Act::Links(on) => self.take_links(on),
        }
    }

    pub fn settle_in(&self) {
        let write_entry = |links| {
            if let Err(error) = desk::menu(links) {
                eprintln!("yx: the menu entry could not be written: {error}");
            }
        };
        if Settings::file().exists() {
            if desk::in_menu() {
                write_entry(self.settings().links);
            }
        } else if desk::links_go_to().is_none() || desk::links_are_ours() {
            self.take_links(true);
        } else {
            write_entry(false);
            self.change(|_| {});
        }
    }

    pub fn setup(&self) -> Fallible<bool> {
        let settings = self.settings();
        let links = settings.links || desk::links_go_to().is_none();
        desk::take_links(links, settings.links_before.as_deref())
            .map_err(|error| error.to_string())?;
        self.change(|settings| settings.links = links);
        Ok(links)
    }

    fn take_links(&self, on: bool) {
        let now = desk::links_go_to();
        let mut before = self.settings().links_before;
        if on && !desk::links_are_ours() {
            before = now;
        }
        match desk::take_links(on, before.as_deref()) {
            Ok(()) => self.change(|settings| {
                settings.links = on;
                settings.links_before = before.filter(|_| on);
            }),
            Err(error) => self.note(format!("The desktop's settings cannot be changed: {error}")),
        }
    }

    pub fn keep_up_to_date(&self) {
        let Some(version) = self.version() else {
            return;
        };
        let Ok(newest) = latest(&Server::official(), 15.0) else {
            return;
        };
        if self.place.has(&newest) {
            *self.checked.lock().unwrap() = Some(Instant::now());
            return self.note(format!("Roblox {version} is up to date."));
        }
        let _lock = start_lock();
        if self.running() {
            return self.note("An update is ready. It comes with the next start.".into());
        }
        match self.place.install(&newest, &|step| self.step_behind(step)) {
            Ok(()) => {
                *self.checked.lock().unwrap() = Some(Instant::now());
                self.note(format!("Updated to Roblox {}.", newest.version));
            }
            Err(error) => {
                eprintln!("yx: the update did not work: {error}");
                self.note("The update did not work. Play tries it again.".into());
            }
        }
    }

    fn just_checked(&self) -> bool {
        const FRESH: Duration = Duration::from_secs(600);
        let checked = self.checked.lock().unwrap();
        checked.is_some_and(|checked| checked.elapsed() < FRESH)
    }

    fn step_behind(&self, step: Step) {
        if self.pressed.load(Acquire) {
            return self.step(step);
        }
        self.note(match step {
            Step::Loading(_, 0) => "Updating Roblox".into(),
            Step::Loading(done, total) => format!(
                "Updating Roblox: {} of {} MB",
                megabytes(done),
                megabytes(total)
            ),
            Step::Unpacking(done, total) => {
                format!(
                    "Updating Roblox: unpacking, {} %",
                    done * 100 / total.max(1)
                )
            }
        });
    }

    pub fn update(&self, tell: &(dyn Fn(Step) + Sync)) -> Fallible<()> {
        let newest = latest(&Server::official(), 15.0)?;
        if !self.place.has(&newest) {
            self.place.install(&newest, tell)?;
        }
        Ok(())
    }

    pub fn step(&self, step: Step) {
        let part = |done: u64, total: u64| {
            (total > 0).then(|| (done as f64 / total as f64 * 400.0).floor() / 400.0)
        };
        self.show(match step {
            Step::Loading(_, 0) => View::Busy("Downloading".into(), None),
            Step::Loading(done, total) => View::Busy(
                format!("Downloading {} of {} MB", megabytes(done), megabytes(total)),
                part(done, total),
            ),
            Step::Unpacking(done, total) => View::Busy("Unpacking".into(), part(done, total)),
        });
    }

    fn play(&self) -> Fallible<()> {
        if self.stuck.swap(false, AcqRel) {
            if let Some(id) = id_of(&self.place.app()) {
                self.show_busy(CLOSING);
                self.end(&id)?;
            }
        }
        if self.hand_over()? {
            return Ok(());
        }

        let installed = self.installed();
        if installed && self.just_checked() {
            self.show_busy(STARTING);
            return self.start();
        }
        self.show_busy(LOOKING);
        match latest(&Server::official(), if installed { 4.0 } else { 15.0 }) {
            Ok(newest) => {
                if !self.place.has(&newest) {
                    self.place.install(&newest, &|step| self.step(step))?;
                    self.note(format!("Roblox {}", newest.version));
                }
            }
            Err(error) if installed => eprintln!("yx: {error} Starting the version that is here."),
            Err(error) => return Err(error),
        }
        self.show_busy(STARTING);
        self.start()
    }

    fn hand_over(&self) -> Fallible<bool> {
        let Some(id) = id_of(&self.place.app()) else {
            return Ok(false);
        };
        let stuck = |reason: &str| {
            self.stuck.store(true, Release);
            Err(reason.to_string())
        };

        let link = self.link.lock().unwrap().clone();
        let mut state = door::knock(&id, link.as_deref().unwrap_or(""));
        let begun = Instant::now();
        while state == State::Hidden && begun.elapsed().as_secs() < 3 {
            std::thread::sleep(Duration::from_millis(100));
            state = door::look(&id);
        }
        match state {
            State::Gone => Ok(false),
            State::Open => {
                if link.is_none() && !self.stays() {
                    self.show_busy("Roblox is already open");
                    std::thread::sleep(Duration::from_millis(1500));
                }
                Ok(true)
            }
            State::Hidden | State::Ending => {
                self.show_busy(CLOSING);
                self.end(&id)?;
                Ok(false)
            }
            State::Silent => stuck("Roblox is running, but does not answer."),
            State::Old => stuck(
                "Roblox still runs from before the last update of yx. If you do not see its \
                 window, restart it.",
            ),
        }
    }

    fn end(&self, id: &str) -> Fallible<()> {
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
        self.stuck.store(true, Release);
        Err("The running Roblox cannot be ended.".into())
    }

    fn start(&self) -> Fallible<()> {
        let _lock = start_lock();
        if self.hand_over()? {
            return Ok(());
        }
        let Err(error) = self.launch() else {
            return Ok(());
        };
        let Some(before) = self.place.go_back() else {
            return Err(error);
        };
        eprintln!("yx: {error}");
        self.note("The new Roblox did not open.".into());
        self.show_busy(&format!("Trying Roblox {before}"));
        let result = self.launch();
        if result.is_err() {
            self.place.undo_going_back();
        }
        result
    }

    fn launch(&self) -> Fallible<()> {
        let explain = |error: std::io::Error| error.to_string();
        let log = last::log_file();
        fs::create_dir_all(log.parent().unwrap()).map_err(explain)?;
        fs::rename(&log, log.with_file_name("roblox.old.log")).ok();
        let errors = File::create(&log).map_err(explain)?;

        let settings = self.settings();
        if let Err(error) = self.tune(&settings) {
            eprintln!("yx: Roblox's graphics settings could not be changed: {error}");
        }

        let (ready, signal) = std::io::pipe().map_err(explain)?;
        let mut child = self
            .command(&settings, &signal)
            .stderr(errors)
            .spawn()
            .map_err(explain)?;
        drop(signal);
        if self.window_opens(ready) {
            self.place.opened();
            std::thread::spawn(move || child.wait());
            return Ok(());
        }

        let status = child.wait().map_err(explain)?;
        if status.success() && self.restarts(child.id()) {
            return Ok(());
        }
        Err(format!(
            "Roblox ended before its window came up ({status}). See {}",
            with_tilde(&log)
        ))
    }

    fn tune(&self, settings: &Settings) -> std::io::Result<()> {
        let places = Places {
            settings: roblox_files().join("GlobalBasicSettings_13.xml"),
            app: self.place.app(),
            notes: data_dir().join("tuning"),
        };
        if matches!(settings.rate, Rate::Unlimited | Rate::Most(241..)) {
            lift_frame_limit(&places.settings)?;
        }
        if settings.mode.is_some() {
            self.read_hardware();
        }
        places.apply(self.tuning().as_ref())
    }

    fn command(&self, settings: &Settings, signal: &PipeWriter) -> Command {
        let this = std::env::current_exe()
            .ok()
            .filter(|path| path.exists())
            .unwrap_or("/proc/self/exe".into());
        let fd = signal.as_raw_fd();
        let mut command = Command::new(this);
        command
            .arg(self.place.app())
            .args(&*self.link.lock().unwrap())
            .env("YX_READY", fd.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .process_group(0);

        let metal = if settings.opengl { "0" } else { "1" };
        let rate = settings.rate.to_string();
        let servers = if settings.near_servers { "near" } else { "any" };
        let fast = settings.mode == Some(Mode::Fps);
        for (name, value) in [
            ("YX_METAL", metal),
            ("YX_FPS", &rate),
            ("YX_SERVERS", servers),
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

    fn window_opens(&self, mut ready: PipeReader) -> bool {
        let id = id_of(&self.place.app());
        loop {
            let mut event = PollFd {
                fd: ready.as_raw_fd(),
                want: POLLIN,
                got: 0,
            };
            if unsafe { poll(&mut event, 1, 1000) } > 0 {
                return matches!(ready.read(&mut [0]), Ok(1));
            }
            let state = id.as_deref().map(door::look);
            if state == Some(State::Open) {
                return true;
            }
        }
    }

    fn restarts(&self, child: u32) -> bool {
        let Some(id) = id_of(&self.place.app()) else {
            return false;
        };
        let group = -(child as i32);
        let begun = Instant::now();
        while begun.elapsed().as_secs() < 180 && unsafe { kill(group, 0) } == 0 {
            if door::runs(&id) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }
}

fn start_lock() -> Option<File> {
    let folder = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join("yx");
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&folder)
        .ok();
    let lock = File::create(folder.join("start.lock")).ok()?;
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
