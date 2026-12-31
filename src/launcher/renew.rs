use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use super::roblox::numbers;
use super::sha256::sha256;
use super::Fallible;
use crate::mac::graphics::codec::inflate;
use crate::mac::net::curl::{self, Response};
use crate::mac::net::data_dir;

const RELEASES: &str = "https://github.com/usbstarzz-ux/yx/releases";
const THIS: &str = env!("CARGO_PKG_VERSION");
const READY_MADE: bool = option_env!("YX_READY_MADE").is_some();
const PATIENCE: f64 = 60.0;
const MOST_BYTES: usize = 64 << 20;
const MOST_REDIRECTS: usize = 5;
const BETWEEN_LOOKS: Duration = Duration::from_secs(4 * 3600);

#[derive(Clone, PartialEq, Debug)]
pub enum News {
    Renewed(String),
    Elsewhere(String),
}

fn releases() -> String {
    std::env::var("YX_FROM").unwrap_or_else(|_| RELEASES.into())
}

fn ask(url: &str) -> Fallible<(Response, Vec<u8>)> {
    let name = ("User-Agent".to_string(), format!("yx/{THIS}"));
    curl::get_up_to(url, vec![name], PATIENCE, MOST_BYTES)
        .map_err(|_| "GitHub cannot be reached.".into())
}

fn fetch(url: &str) -> Fallible<Vec<u8>> {
    let mut url = url.to_string();
    for _ in 0..MOST_REDIRECTS {
        let (head, body) = ask(&url)?;
        match (head.status, head.get("location")) {
            (200, _) => return Ok(body),
            (300..=399, Some(next)) if next.starts_with("https://") => url = next.into(),
            (status, _) => return Err(format!("GitHub answered with error {status}.")),
        }
    }
    Err("GitHub sends yx in circles.".into())
}

fn newest() -> Fallible<String> {
    let (head, _) = ask(&format!("{}/latest", releases()))?;
    let target = head.get("location").unwrap_or("");
    let version = target.rsplit_once("/tag/v").map_or("", |(_, name)| name);
    let good = |letter: char| letter.is_ascii_digit() || letter == '.';
    if version.is_empty() || !version.chars().all(good) {
        return Err("GitHub does not name the newest yx.".into());
    }
    Ok(version.into())
}

fn is_newer(version: &str) -> bool {
    numbers(version) > numbers(THIS)
}

fn own_file() -> Option<PathBuf> {
    if !READY_MADE && std::env::var_os("YX_FROM").is_none() {
        return None;
    }
    let file = fs::canonicalize(std::env::current_exe().ok()?).ok()?;
    let probe = beside(&file);
    let writable = OpenOptions::new().write(true).create_new(true).open(&probe);
    fs::remove_file(&probe).ok();
    writable.is_ok().then_some(file)
}

fn beside(file: &Path) -> PathBuf {
    file.with_file_name(format!(".yx-new-{}", std::process::id()))
}

fn unzipped(archive: &[u8]) -> Option<Vec<u8>> {
    const HAS_NAME: u8 = 8;
    let (head, mut rest) = archive.split_at_checked(10)?;
    if !head.starts_with(&[0x1f, 0x8b, 8]) || head[3] & !HAS_NAME != 0 {
        return None;
    }
    if head[3] & HAS_NAME != 0 {
        let end = rest.iter().position(|byte| *byte == 0)?;
        rest = &rest[end + 1..];
    }
    inflate(rest, MOST_BYTES)
}

fn file_in(tape: &[u8], wanted: &str) -> Option<Vec<u8>> {
    const BLOCK: usize = 512;
    let text = |bytes: &[u8]| {
        let end = bytes.iter().position(|byte| *byte == 0);
        String::from_utf8_lossy(&bytes[..end.unwrap_or(bytes.len())]).into_owned()
    };
    let mut rest = tape;
    while let Some((head, after)) = rest.split_at_checked(BLOCK) {
        let name = text(&head[..100]);
        let size = usize::from_str_radix(text(&head[124..136]).trim(), 8).ok()?;
        if name == wanted {
            return after.get(..size).map(<[u8]>::to_vec);
        }
        rest = after.get(size.next_multiple_of(BLOCK)..)?;
    }
    None
}

fn bring(version: &str) -> Fallible<Vec<u8>> {
    let archive = format!("yx-linux-{}.tar.gz", std::env::consts::ARCH);
    let place = format!("{}/download/v{version}/{archive}", releases());
    let sum = String::from_utf8(fetch(&format!("{place}.sha256"))?).unwrap_or_default();
    let packed = fetch(&place)?;
    if sum.split_whitespace().next() != Some(&sha256(&packed)) {
        return Err("The new yx was damaged on the way.".into());
    }
    unzipped(&packed)
        .and_then(|tape| file_in(&tape, "yx"))
        .ok_or_else(|| "The new yx cannot be unpacked.".into())
}

fn starts(file: &Path, version: &str) -> bool {
    let output = Command::new(file)
        .arg("--version")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    let expected = format!("yx {version} ");
    output.is_ok_and(|output| output.stdout.starts_with(expected.as_bytes()))
}

fn replace(file: &Path, program: &[u8], version: &str) -> Fallible<()> {
    let new = beside(file);
    let written = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o755)
        .open(&new)
        .and_then(|mut out| out.write_all(program).and_then(|_| out.sync_data()));
    let result = match written {
        Err(error) => Err(error.to_string()),
        Ok(()) if !starts(&new, version) => Err("The new yx does not start here.".into()),
        Ok(()) => fs::rename(&new, file).map_err(|error| error.to_string()),
    };
    if result.is_err() {
        fs::remove_file(&new).ok();
    }
    result
}

fn note() -> PathBuf {
    data_dir().join("newest-yx")
}

fn known_newest() -> Option<String> {
    let age = fs::metadata(note()).ok()?.modified().ok()?.elapsed().ok()?;
    let version = fs::read_to_string(note()).ok()?;
    (age < BETWEEN_LOOKS).then(|| version.trim().to_string())
}

pub fn look(now: bool) -> Fallible<Option<News>> {
    if let Some(version) = known_newest().filter(|_| !now) {
        let elsewhere = is_newer(&version) && own_file().is_none();
        return Ok(elsewhere.then_some(News::Elsewhere(version)));
    }
    let version = newest()?;
    fs::create_dir_all(data_dir()).ok();
    fs::write(note(), &version).ok();
    if !is_newer(&version) {
        return Ok(None);
    }
    let Some(file) = own_file() else {
        return Ok(Some(News::Elsewhere(version)));
    };
    let program = bring(&version)?;
    replace(&file, &program, &version)?;
    Ok(Some(News::Renewed(version)))
}

const RENEWED: i32 = 10;
const ELSEWHERE: i32 = 11;

pub fn look_quietly() -> ! {
    std::process::exit(match look(false) {
        Ok(None) => 0,
        Ok(Some(News::Renewed(_))) => RENEWED,
        Ok(Some(News::Elsewhere(_))) => ELSEWHERE,
        Err(_) => 1,
    })
}

fn process() -> Option<Command> {
    let mut command = Command::new(std::env::current_exe().ok()?);
    command
        .args(["update", "yx", "quietly"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    Some(command)
}

pub fn look_in_a_process_of_its_own() -> Option<News> {
    let status = process()?.status().ok()?;
    let version = fs::read_to_string(note()).ok()?.trim().to_string();
    match status.code()? {
        RENEWED => Some(News::Renewed(version)),
        ELSEWHERE => Some(News::Elsewhere(version)),
        _ => None,
    }
}

pub fn leave_a_process_looking() {
    if known_newest().is_none() {
        process().and_then(|mut command| command.spawn().ok());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tape(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut tape = vec![];
        for (name, content) in files {
            let mut head = [0u8; 512];
            head[..name.len()].copy_from_slice(name.as_bytes());
            head[124..135].copy_from_slice(format!("{:011o}", content.len()).as_bytes());
            tape.extend(head);
            tape.extend(*content);
            tape.resize(tape.len().next_multiple_of(512), 0);
        }
        tape.resize(tape.len() + 1024, 0);
        tape
    }

    #[test]
    fn files_in_a_tape() {
        let tape = tape(&[("a", &[1; 700]), ("yx", b"program"), ("z", b"")]);
        assert_eq!(file_in(&tape, "yx").as_deref(), Some(&b"program"[..]));
        assert_eq!(file_in(&tape, "a"), Some(vec![1; 700]));
        assert_eq!(file_in(&tape, "nothing"), None);
        assert_eq!(file_in(&tape[..1300], "yx"), None);
    }

    #[test]
    fn stored_gzip() {
        let packed = |flags: u8, name: &[u8]| {
            let mut bytes = vec![0x1f, 0x8b, 8, flags, 0, 0, 0, 0, 0, 3];
            bytes.extend(name);
            bytes.extend([1, 3, 0, 252, 255]);
            bytes.extend(b"abc");
            bytes.extend([0; 8]);
            bytes
        };
        assert_eq!(unzipped(&packed(0, b"")).as_deref(), Some(&b"abc"[..]));
        assert_eq!(
            unzipped(&packed(8, b"x.tar\0")).as_deref(),
            Some(&b"abc"[..])
        );
        assert_eq!(unzipped(&packed(4, b"")), None);
        assert_eq!(unzipped(b"no"), None);
    }

    #[test]
    fn newer_versions() {
        assert!(is_newer("99.0.0"));
        assert!(!is_newer(THIS));
        assert!(!is_newer("0.0.9"));
    }
}
