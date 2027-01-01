use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::roblox::numbers;
use super::sha256::sha256;
use super::system::program;
use super::Fallible;
use crate::graphics::codec::inflate;
use crate::net::curl::{self, Response};

const RELEASES: &str = "https://github.com/XylarBloxHQ/yx-runtime/releases";
const THIS: &str = env!("CARGO_PKG_VERSION");
const READY_MADE: bool = option_env!("YX_READY_MADE").is_some();
const PATIENCE: f64 = 60.0;
const MOST_BYTES: usize = 64 << 20;
const MOST_REDIRECTS: usize = 5;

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

fn is_wanted(version: &str) -> bool {
    let is_same = numbers(version) == numbers(THIS);
    is_newer(version) || is_same && program::has_a_better_kind()
}

fn own_place() -> Option<PathBuf> {
    if !READY_MADE && std::env::var_os("YX_FROM").is_none() {
        return None;
    }
    let place = program::own_place()?;
    let probe = beside(&place, "new");
    let writable = fs::create_dir(&probe).is_ok();
    fs::remove_dir(&probe).ok();
    writable.then_some(place)
}

pub fn beside(place: &Path, kind: &str) -> PathBuf {
    place.with_file_name(format!(".yx-{kind}-{}", std::process::id()))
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

pub struct Packed<'a> {
    pub name: String,
    pub rights: u32,
    pub content: &'a [u8],
}

pub fn files_in(tape: &[u8]) -> Option<Vec<Packed<'_>>> {
    const BLOCK: usize = 512;
    let text = |bytes: &[u8]| {
        let end = bytes.iter().position(|byte| *byte == 0);
        String::from_utf8_lossy(&bytes[..end.unwrap_or(bytes.len())]).into_owned()
    };
    let number = |bytes: &[u8]| usize::from_str_radix(text(bytes).trim(), 8).ok();
    let mut files = vec![];
    let mut rest = tape;
    while let Some((head, after)) = rest.split_at_checked(BLOCK) {
        if head[0] == 0 {
            return Some(files);
        }
        let size = number(&head[124..136])?;
        files.push(Packed {
            name: text(&head[..100]).trim_start_matches("./").into(),
            rights: number(&head[100..108])? as u32,
            content: after.get(..size)?,
        });
        rest = after.get(size.next_multiple_of(BLOCK)..)?;
    }
    None
}

fn bring(version: &str) -> Fallible<Vec<u8>> {
    let place = format!("{}/download/v{version}/{}", releases(), program::archive());
    let sum = String::from_utf8(fetch(&format!("{place}.sha256"))?).unwrap_or_default();
    let packed = fetch(&place)?;
    if sum.split_whitespace().next() != Some(&sha256(&packed)) {
        return Err("The new yx was damaged on the way.".into());
    }
    unzipped(&packed).ok_or_else(|| "The new yx cannot be unpacked.".into())
}

pub fn starts(file: &Path, version: &str) -> bool {
    let output = Command::new(file)
        .arg("--version")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    let expected = format!("yx {version} ");
    output.is_ok_and(|output| output.stdout.starts_with(expected.as_bytes()))
}

pub fn update() -> Fallible<Option<News>> {
    let version = newest()?;
    if !is_wanted(&version) {
        return Ok(None);
    }
    let Some(place) = own_place() else {
        return Ok(is_newer(&version).then_some(News::Elsewhere(version)));
    };
    let tape = bring(&version)?;
    let files = files_in(&tape).ok_or("The new yx cannot be unpacked.")?;
    program::replace(&place, &files, &version)?;
    Ok(Some(News::Renewed(version)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tape(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut tape = vec![];
        for (name, content) in files {
            let mut head = [0u8; 512];
            head[..name.len()].copy_from_slice(name.as_bytes());
            head[100..107].copy_from_slice(b"0000755");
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
        let tape = tape(&[("a", &[1; 700]), ("./yx", b"program"), ("z/", b"")]);
        let files = files_in(&tape).unwrap();
        let names: Vec<_> = files.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(names, ["a", "yx", "z/"]);
        assert_eq!(files[0].content, [1; 700]);
        assert_eq!(files[1].content, b"program");
        assert_eq!(files[1].rights, 0o755);
        assert!(files_in(&tape[..1300]).is_none());
        assert!(files_in(&tape[..1900]).is_none());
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
