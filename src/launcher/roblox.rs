use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};

use super::zip;
use crate::mac::net::curl::{self, Body, Failure, Flow, Request, Response, Watch};
use crate::mac::net::data_dir;

type Fallible<T> = Result<T, String>;

const ARCHIVES: &str = if cfg!(target_arch = "aarch64") {
    "https://setup.rbxcdn.com/mac/arm64/"
} else {
    "https://setup.rbxcdn.com/mac/"
};

pub struct Server {
    pub version: String,
    pub archives: String,
}

impl Server {
    pub fn official() -> Server {
        Server {
            version: "https://clientsettingscdn.roblox.com/v2/client-version/MacPlayer".into(),
            archives: ARCHIVES.into(),
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Step {
    Loading(u64, u64),
    Unpacking(u64, u64),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Latest {
    pub version: String,
    pub archive: String,
}

pub fn numbers(version: &str) -> Vec<u64> {
    version
        .split('.')
        .map(|part| part.parse().unwrap_or(0))
        .collect()
}

pub fn word(json: &str, key: &str) -> Option<String> {
    let quoted = format!("\"{key}\"");
    let rest = json[json.find(&quoted)? + quoted.len()..]
        .trim_start()
        .strip_prefix(':')?
        .trim_start()
        .strip_prefix('"')?;
    Some(rest[..rest.find('"')?].into())
}

struct Take {
    head: Option<Response>,
    out: Box<dyn FnMut(&Response, &[u8]) -> bool + Send>,
    sender: Sender<(Option<Response>, Result<(), Failure>)>,
}

impl Watch for Take {
    fn response(&mut self, response: Response) -> Flow {
        let go = response.status == 200;
        self.head = Some(response);
        if go {
            Flow::Go
        } else {
            Flow::Stop
        }
    }

    fn data(&mut self, bytes: &[u8]) -> Flow {
        if (self.out)(self.head.as_ref().unwrap(), bytes) {
            Flow::Go
        } else {
            Flow::Stop
        }
    }

    fn done(self: Box<Self>, result: Result<(), Failure>) {
        self.sender.send((self.head, result)).ok();
    }
}

fn fetch(
    url: &str,
    total: f64,
    out: Box<dyn FnMut(&Response, &[u8]) -> bool + Send>,
) -> Fallible<()> {
    let (sender, receiver) = channel();
    curl::start(
        curl::new_id(),
        Request {
            url: url.into(),
            method: "GET".into(),
            headers: vec![],
            body: Body::None,
            idle: 20.0,
            total,
        },
        Box::new(Take {
            head: None,
            out,
            sender,
        }),
    );
    let (head, result) = receiver.recv().map_err(|error| error.to_string())?;
    match (head, result) {
        (Some(head), _) if head.status != 200 => Err(format!(
            "Roblox's server answered with error {}.",
            head.status
        )),
        (_, Ok(())) => Ok(()),
        (_, Err(Failure::Timeout)) => Err("Roblox's server did not answer in time.".into()),
        (_, Err(Failure::Cancelled)) => Err("The download was stopped.".into()),
        (_, Err(Failure::Curl(6 | 7, _))) => {
            Err("Roblox's server cannot be reached. Is the internet connection working?".into())
        }
        (_, Err(Failure::Curl(_, reason))) => Err(format!(
            "The connection to Roblox's server failed: {reason}."
        )),
    }
}

pub fn latest(server: &Server, patience: f64) -> Fallible<Latest> {
    let (sender, receiver) = channel();
    let mut answer = vec![];
    fetch(
        &server.version,
        patience,
        Box::new(move |_, data| {
            answer.extend_from_slice(data);
            sender.send(answer.clone()).ok();
            answer.len() < 1 << 16
        }),
    )?;
    let text =
        String::from_utf8(receiver.try_iter().last().unwrap_or_default()).unwrap_or_default();
    let (Some(version), Some(name)) = (word(&text, "version"), word(&text, "clientVersionUpload"))
    else {
        return Err("Roblox's server gave an answer that makes no sense.".into());
    };
    if !version.starts_with(|letter: char| letter.is_ascii_digit())
        || !name
            .bytes()
            .all(|letter| letter.is_ascii_alphanumeric() || letter == b'-')
    {
        return Err("Roblox's server gave an answer that makes no sense.".into());
    }
    Ok(Latest {
        version,
        archive: format!("{}{name}-RobloxPlayer.zip", server.archives),
    })
}

pub struct Place(pub PathBuf);

const PACKED: &str = "RobloxPlayer.app";
const APP: &str = "Roblox.app";
const LAST: &str = ".last";
const FAILED: &str = ".failed";
const OPENED: &str = ".opened";
const BAD: &str = ".bad";

fn marked_bad(version: &str) -> String {
    format!("Roblox {version} with yx {}", env!("CARGO_PKG_VERSION"))
}

impl Place {
    pub fn usual() -> Place {
        Place(data_dir().join("roblox/official"))
    }

    pub fn app(&self) -> PathBuf {
        self.0.join(APP)
    }

    pub fn version(&self) -> Option<String> {
        version_of(&self.app())
    }

    pub fn has(&self, latest: &Latest) -> bool {
        self.version()
            .is_some_and(|version| numbers(&version) >= numbers(&latest.version))
            || self.read(BAD) == Some(marked_bad(&latest.version))
    }

    fn read(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.0.join(name)).ok()
    }

    fn write(&self, name: &str, text: &str) {
        if self.read(name).as_deref() != Some(text) {
            if let Err(error) = fs::write(self.0.join(name), text) {
                eprintln!("yx: {}: {error}", self.0.join(name).display());
            }
        }
    }

    pub fn opened(&self) {
        let (last, failed) = (self.0.join(LAST), self.0.join(FAILED));
        if let Some(bad) = version_of(&failed) {
            eprintln!("yx: Roblox {bad} does not open with this yx, so the one before it stays");
            self.write(BAD, &marked_bad(&bad));
        }
        self.write(OPENED, &self.version().unwrap_or_default());
        fs::remove_dir_all(failed).ok();
        fs::remove_dir_all(last).ok();
    }

    pub fn go_back(&self) -> Option<String> {
        let (last, failed) = (self.0.join(LAST), self.0.join(FAILED));
        let before = version_of(&last)?;
        if self.read(OPENED) == self.version() {
            return None;
        }
        fs::remove_dir_all(&failed).ok();
        fs::rename(self.app(), &failed).ok()?;
        fs::rename(&last, self.app()).ok()?;
        Some(before)
    }

    pub fn undo_going_back(&self) {
        let (last, failed) = (self.0.join(LAST), self.0.join(FAILED));
        if failed.exists() && fs::rename(self.app(), last).is_ok() {
            fs::rename(failed, self.app()).ok();
        }
    }

    fn keep(&self, old: &Path) {
        if version_of(old).is_some() && version_of(old) == self.read(OPENED) {
            let last = self.0.join(LAST);
            fs::remove_dir_all(&last).ok();
            fs::rename(old, last).ok();
        }
    }

    fn list(&self, start: &str) -> Vec<PathBuf> {
        fs::read_dir(&self.0)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with(start))
            })
            .collect()
    }

    pub fn lock(&self) -> Fallible<File> {
        let explain = |error: std::io::Error| format!("{}: {error}", self.0.display());
        fs::create_dir_all(&self.0).map_err(explain)?;
        let file = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.0.join(".lock"))
            .map_err(explain)?;
        file.lock().map_err(explain)?;
        Ok(file)
    }

    pub fn install(&self, latest: &Latest, tell: &(dyn Fn(Step) + Sync)) -> Fallible<()> {
        let _lock = self.lock()?;
        if !self.app().exists() {
            if let Some(old) = self.list(".old-").pop() {
                fs::rename(old, self.app()).ok();
            }
        }
        for path in self.list(".new-").into_iter().chain(self.list(".old-")) {
            fs::remove_dir_all(path).ok();
        }
        if self.has(latest) {
            return Ok(());
        }
        let pid = std::process::id();
        let (download, new, old) = (
            self.0.join(".download"),
            self.0.join(format!(".new-{pid}")),
            self.0.join(format!(".old-{pid}")),
        );
        let result = self.bring(latest, tell, &download, &new, &old);
        fs::remove_file(&download).ok();
        fs::remove_dir_all(&new).ok();
        if self.app().exists() {
            if result.is_ok() {
                self.keep(&old);
            }
            fs::remove_dir_all(&old).ok();
        }
        result
    }

    fn bring(
        &self,
        latest: &Latest,
        tell: &(dyn Fn(Step) + Sync),
        download: &Path,
        new: &Path,
        old: &Path,
    ) -> Fallible<()> {
        let explain = |error: std::io::Error| match error.raw_os_error() {
            Some(28) => "There is not enough space on the disk.".into(),
            _ => error.to_string(),
        };
        tell(Step::Loading(0, 0));
        let mut file = File::create(download).map_err(explain)?;

        let (sender, news) = channel::<Fallible<(u64, u64)>>();
        let url = latest.archive.clone();
        let result = std::thread::scope(|scope| {
            let thread = scope.spawn(move || {
                let mut received = 0;
                let keep = sender.clone();
                let result = fetch(
                    &url,
                    0.0,
                    Box::new(move |head, data| {
                        let total = head
                            .get("content-length")
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(0);
                        received += data.len() as u64;
                        let result = file.write_all(data).map(|_| (received, total));
                        let written = result.is_ok();
                        sender.send(result.map_err(|error| error.to_string())).ok();
                        written
                    }),
                );
                drop(keep);
                result
            });
            let (mut received, mut failure) = ((0, 0), None);
            for progress in news {
                match progress {
                    Ok(progress) => {
                        received = progress;
                        tell(Step::Loading(progress.0, progress.1));
                    }
                    Err(thread) => failure = Some(thread),
                }
            }
            let result = thread.join().unwrap();
            if let Some(thread) = failure {
                return Err(thread);
            }
            result?;
            if received.0 == 0 || received.1 != 0 && received.0 != received.1 {
                return Err("The download ended too early.".into());
            }
            Ok(())
        });
        result?;
        tell(Step::Unpacking(0, 0));
        zip::unpack(download, new, &|done, total| {
            tell(Step::Unpacking(done, total))
        })?;
        let app = new.join(PACKED);
        if version_of(&app).as_deref() != Some(&latest.version)
            || !app.join("Contents/MacOS/RobloxPlayer").is_file()
        {
            return Err("The downloaded app is not the one that was announced.".into());
        }

        if let Ok(folder) = File::open(new) {
            unsafe {
                syncfs(std::os::fd::AsRawFd::as_raw_fd(&folder));
            }
        }
        let replaces = self.app().exists();
        if replaces {
            fs::rename(self.app(), old).map_err(explain)?;
        }
        if let Err(error) = fs::rename(&app, self.app()) {
            if replaces {
                fs::rename(old, self.app()).ok();
            }
            return Err(explain(error));
        }
        Ok(())
    }
}

extern "C" {
    fn syncfs(fd: i32) -> i32;
}

fn version_of(app: &Path) -> Option<String> {
    let text = fs::read_to_string(app.join("Contents/Info.plist")).ok()?;
    let r = &text[text.find("<key>CFBundleShortVersionString</key>")?..];
    let r = &r[r.find("<string>")? + 8..];
    Some(r[..r.find('<')?].trim().into())
}

pub fn id_of(app: &Path) -> Option<String> {
    let text = fs::read_to_string(app.join("Contents/Info.plist")).ok()?;
    let r = &text[text.find("<key>CFBundleIdentifier</key>")?..];
    let r = &r[r.find("<string>")? + 8..];
    Some(r[..r.find('<')?].trim().into())
}

pub fn megabytes(bytes: u64) -> u64 {
    (bytes + 500_000) / 1_000_000
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::process::Command;
    use std::sync::{Arc, Mutex};

    use super::*;

    fn server() -> (Server, Arc<Mutex<(Vec<u8>, Vec<u8>, usize)>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let content = Arc::new(Mutex::new((vec![], vec![], 0)));
        let shared = content.clone();
        std::thread::spawn(move || {
            for connection in listener.incoming().flatten() {
                let mut reader = BufReader::new(connection.try_clone().unwrap());
                let mut head = String::new();
                while reader.read_line(&mut head).unwrap_or(0) > 2 {}
                let files = content.lock().unwrap();
                let (body, missing) = if head.starts_with("GET /version ") {
                    (&files.0, 0)
                } else if head.starts_with("GET /mac/version-abc-RobloxPlayer.zip ") {
                    (&files.1, files.2)
                } else {
                    (&vec![], 0)
                };
                let mut connection = connection;
                let code = if body.is_empty() { 404 } else { 200 };
                write!(
                    connection,
                    "HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .ok();
                connection.write_all(&body[..body.len() - missing]).ok();
            }
        });
        (
            Server {
                version: format!("http://127.0.0.1:{port}/version"),
                archives: format!("http://127.0.0.1:{port}/mac/"),
            },
            shared,
        )
    }

    const MAKE_ARCHIVE: &str = r#"
import sys, zipfile

path, version = sys.argv[1:]
info = f"""<dict><key>CFBundleIdentifier</key><string>com.example.Player</string>
<key>CFBundleShortVersionString</key>
\t<string>{version}</string></dict>"""
with zipfile.ZipFile(path, 'w', zipfile.ZIP_DEFLATED) as z:
    z.writestr('RobloxPlayer.app/Contents/Info.plist', info)
    z.writestr('RobloxPlayer.app/Contents/MacOS/RobloxPlayer', 'program ' + version)
"#;

    fn archive(folder: &Path, version: &str) -> Vec<u8> {
        let file = folder.join("make.zip");
        let made = Command::new("python3")
            .args(["-c", MAKE_ARCHIVE])
            .arg(&file)
            .arg(version)
            .status()
            .unwrap();
        assert!(made.success());
        fs::read(file).unwrap()
    }

    #[test]
    fn goes_back_when_the_new_one_does_not_open() {
        let folder = std::env::temp_dir().join(format!("yx-back-{}", std::process::id()));
        fs::remove_dir_all(&folder).ok();
        fs::create_dir_all(&folder).unwrap();
        let place = Place(folder.join("official"));
        let (server, content) = server();
        let bring = |version: &str| {
            let answer =
                format!("{{\"version\":\"{version}\",\"clientVersionUpload\":\"version-abc\"}}");
            *content.lock().unwrap() = (answer.into_bytes(), archive(&folder, version), 0);
            let newest = latest(&server, 5.0).unwrap();
            let there = place.has(&newest);
            place.install(&newest, &|_| ()).unwrap();
            there
        };
        let version = || place.version().unwrap();

        assert!(!bring("0.1.0"));
        assert_eq!(place.go_back(), None);
        place.opened();
        assert!(!bring("0.2.0"));
        assert_eq!(place.go_back().as_deref(), Some("0.1.0"));
        assert_eq!(version(), "0.1.0");
        place.undo_going_back();
        assert_eq!(version(), "0.2.0");
        assert_eq!(place.go_back().as_deref(), Some("0.1.0"));
        place.opened();
        assert!(bring("0.2.0"));
        assert_eq!(version(), "0.1.0");

        assert!(!bring("0.3.0"));
        assert!(!bring("0.4.0"));
        assert_eq!(place.go_back().as_deref(), Some("0.1.0"));
        place.undo_going_back();
        place.opened();
        assert_eq!((version().as_str(), place.go_back()), ("0.4.0", None));
        assert!(!place.0.join(LAST).exists() && !place.0.join(FAILED).exists());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn updates() {
        let folder = std::env::temp_dir().join(format!("yx-update-{}", std::process::id()));
        fs::remove_dir_all(&folder).ok();
        fs::create_dir_all(&folder).unwrap();
        let place = Place(folder.join("official"));
        let (server, content) = server();
        let steps = Mutex::new(vec![]);
        let tell = |step: Step| steps.lock().unwrap().push(step);
        assert!(latest(&server, 5.0).unwrap_err().contains("404"));
        let set = |version: &str, archive: Vec<u8>, missing: usize| {
            *content.lock().unwrap() = (
                format!(
                    "{{\"version\":\"{version}\",\"clientVersionUpload\":\"version-abc\",\"bootstrapperVersion\":\"\"}}"
                )
                .into_bytes(),
                archive,
                missing,
            )
        };

        set("0.9.0.5", archive(&folder, "0.9.0.5"), 0);
        let newest = latest(&server, 5.0).unwrap();
        assert!(place.version().is_none() && !place.has(&newest));
        place.install(&newest, &tell).unwrap();
        assert_eq!(
            (
                place.version().unwrap().as_str(),
                id_of(&place.app()).unwrap().as_str()
            ),
            ("0.9.0.5", "com.example.Player")
        );
        assert!(place.has(&newest));
        assert!(
            steps
                .lock()
                .unwrap()
                .iter()
                .any(|server| matches!(server, Step::Loading(a, b) if a == b && *a > 0))
                && steps
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|server| matches!(server, Step::Unpacking(a, b) if a == b && *a > 0))
        );

        let good = archive(&folder, "0.10.0.1");
        let mut broken = good.clone();
        broken[80] ^= 8;
        for (version, archive, missing) in [
            ("0.10.0.1", good.clone(), 40),
            ("0.10.0.1", broken, 0),
            ("0.11.0.1", good.clone(), 0),
            ("0.10.0.1", vec![], 0),
        ] {
            set(version, archive, missing);
            let newest = latest(&server, 5.0).unwrap();
            assert!(!place.has(&newest));
            let error = place.install(&newest, &tell).unwrap_err();
            assert!(!error.is_empty());
            assert_eq!(place.version().unwrap(), "0.9.0.5");
        }

        set("0.10.0.1", good, 0);
        let newest = latest(&server, 5.0).unwrap();
        place.install(&newest, &tell).unwrap();
        assert_eq!(place.version().unwrap(), "0.10.0.1");
        assert_eq!(
            fs::read(place.app().join("Contents/MacOS/RobloxPlayer")).unwrap(),
            b"program 0.10.0.1"
        );
        set("0.9.9.9", vec![], 0);
        assert!(place.has(&latest(&server, 5.0).unwrap()));
        fs::rename(place.app(), place.0.join(".old-1")).unwrap();
        fs::create_dir(place.0.join(".new-2")).unwrap();
        place.install(&newest, &tell).unwrap();
        assert_eq!(place.version().unwrap(), "0.10.0.1");
        let left: Vec<_> = fs::read_dir(&place.0)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().into_string().unwrap())
            .filter(|name| name != APP && name != ".lock")
            .collect();
        assert!(left.is_empty(), "{left:?}");
        set("<html>", vec![], 0);
        assert!(latest(&server, 5.0).is_err());
        *content.lock().unwrap() = (
            b"{\"version\":\"1.0\",\"clientVersionUpload\":\"../../x\"}".to_vec(),
            vec![],
            0,
        );
        assert!(latest(&server, 5.0).is_err());
        assert!(latest(
            &Server {
                version: "http://127.0.0.1:1/".into(),
                archives: String::new()
            },
            5.0
        )
        .unwrap_err()
        .contains("reached"));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "needs the internet"]
    fn official() {
        let newest = latest(&Server::official(), 8.0).unwrap();
        println!("{newest:?}");
        assert!(
            newest.version.starts_with("0.")
                && newest.archive.starts_with(&format!("{ARCHIVES}version-"))
        );
    }
}
