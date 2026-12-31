use std::fs;
use std::path::{Path, PathBuf};

use super::art;

const ENTRY: &str = "yx.desktop";
const ICON_SIZES: [i32; 4] = [32, 48, 128, 256];
const KINDS: [&str; 2] = ["x-scheme-handler/roblox-player", "x-scheme-handler/roblox"];

fn folder(var: &str, usual: &str) -> PathBuf {
    std::env::var_os(var)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/tmp".into())).join(usual)
        })
}

pub fn config() -> PathBuf {
    folder("XDG_CONFIG_HOME", ".config")
}

fn data() -> PathBuf {
    folder("XDG_DATA_HOME", ".local/share")
}

fn put(path: &Path, content: &[u8]) -> std::io::Result<bool> {
    if fs::read(path).is_ok_and(|old| old == content) {
        return Ok(false);
    }
    fs::create_dir_all(path.parent().unwrap())?;
    let new = path.with_extension("yx-new");
    fs::write(&new, content)?;
    fs::rename(&new, path)?;
    Ok(true)
}

fn program() -> String {
    let this = std::env::current_exe().unwrap_or_else(|_| "yx".into());
    let found = std::env::var_os("PATH").and_then(|list| {
        std::env::split_paths(&list)
            .chain([folder("XDG_BIN_HOME", ".local/bin")])
            .map(|folder| folder.join("yx"))
            .find(|file| {
                file.is_absolute() && fs::canonicalize(file).is_ok_and(|file| file == this)
            })
    });
    found.unwrap_or(this).to_string_lossy().into_owned()
}

const MORE: [(&str, &str); 2] = [("launcher", "Open the launcher"), ("play", "Play Roblox")];

fn entry(program: &str, links: bool) -> String {
    let quoted: String = program
        .chars()
        .flat_map(|letter| {
            if "\"\\`$".contains(letter) {
                vec!['\\', letter]
            } else {
                vec![letter]
            }
        })
        .collect::<String>()
        .replace('\\', "\\\\")
        .replace('%', "%%");
    let kinds = if links {
        format!("MimeType={};\n", KINDS.join(";"))
    } else {
        String::new()
    };
    let tried = program.replace('\\', "\\\\");
    let names = MORE.map(|(word, _)| format!("{word};")).concat();
    let more = MORE.map(|(word, name)| {
        format!("\n[Desktop Action {word}]\nName={name}\nExec=\"{quoted}\" {word}\nIcon=yx\n")
    });
    format!(
        "[Desktop Entry]\nType=Application\nName=yx\nGenericName=Roblox\nComment=Play Roblox\n\
         TryExec={tried}\nExec=\"{quoted}\" %u\nIcon=yx\nTerminal=false\nCategories=Game;\n\
         Keywords=roblox;\nStartupWMClass=yx\nStartupNotify=true\nActions={names}\n{kinds}{}",
        more.concat()
    )
}

pub fn in_menu() -> bool {
    data().join("applications").join(ENTRY).exists()
}

fn icons(data: &Path) -> std::io::Result<()> {
    let icons = data.join("icons/hicolor");
    let mut new = put(
        &icons.join("scalable/apps/yx.svg"),
        art::vector_icon().as_bytes(),
    )?;
    for size in ICON_SIZES {
        let file = icons.join(format!("{size}x{size}/apps/yx.png"));
        new |= put(&file, &art::icon(size))?;
    }
    if new && icons.join("icon-theme.cache").exists() {
        run("gtk-update-icon-cache", &["-qtf".as_ref(), &icons]);
    }
    Ok(())
}

fn run(program: &str, arguments: &[&Path]) {
    std::process::Command::new(program)
        .args(arguments)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .ok();
}

pub fn menu(links: bool) -> std::io::Result<()> {
    let data = data();
    icons(&data)?;
    if put(
        &data.join("applications").join(ENTRY),
        entry(&program(), links).as_bytes(),
    )? {
        run("update-desktop-database", &[&data.join("applications")]);
    }
    Ok(())
}

fn chosen(text: &str, key: &str) -> Option<String> {
    let mut inside = false;
    for line in text.lines() {
        if line.starts_with('[') {
            inside = line.trim() == "[Default Applications]";
        } else if inside {
            if let Some((name, value)) = line.split_once('=') {
                if name.trim() == key {
                    return Some(value.trim().trim_end_matches(';').into());
                }
            }
        }
    }
    None
}

fn choose(text: &str, key: &str, value: Option<&str>) -> String {
    let mut out: Vec<String> = vec![];
    let (mut inside, mut place) = (false, None);
    for line in text.lines() {
        if line.starts_with('[') {
            inside = line.trim() == "[Default Applications]";
            if inside {
                place = Some(out.len() + 1);
            }
        } else if inside
            && line
                .split_once('=')
                .is_some_and(|(name, _)| name.trim() == key)
        {
            continue;
        }
        out.push(line.into());
    }
    if let Some(value) = value {
        let at = place.unwrap_or_else(|| {
            if out.last().is_some_and(|line| !line.is_empty()) {
                out.push(String::new());
            }
            out.push("[Default Applications]".into());
            out.len()
        });
        out.insert(at, format!("{key}={value}"));
    }
    let mut changed = out.join("\n");
    if !changed.is_empty() {
        changed.push('\n');
    }
    changed
}

pub fn links_go_to() -> Option<String> {
    let dirs = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|folder| !folder.is_empty())
        .unwrap_or("/usr/local/share:/usr/share".into());
    let apps: Vec<PathBuf> = [data()]
        .into_iter()
        .chain(dirs.split(':').map(PathBuf::from))
        .map(|folder| folder.join("applications"))
        .collect();
    let read = |path: PathBuf| fs::read_to_string(path).unwrap_or_default();
    if let Some(value) = [config()]
        .iter()
        .chain(&apps)
        .find_map(|folder| chosen(&read(folder.join("mimeapps.list")), KINDS[0]))
    {
        return Some(value.split(';').next().unwrap().into());
    }
    apps.iter().find_map(|folder| {
        read(folder.join("mimeinfo.cache"))
            .lines()
            .find_map(|line| {
                line.strip_prefix(KINDS[0])?
                    .strip_prefix('=')
                    .map(|value| value.split(';').next().unwrap_or("").to_string())
            })
            .filter(|value| !value.is_empty())
    })
}

pub fn links_are_ours() -> bool {
    links_go_to().as_deref() == Some(ENTRY)
}

pub fn take_links(on: bool, before: Option<&str>) -> std::io::Result<()> {
    menu(on)?;
    let path = config().join("mimeapps.list");
    let mut text = fs::read_to_string(&path).unwrap_or_default();
    for kind in KINDS {
        text = choose(&text, kind, if on { Some(ENTRY) } else { before });
    }
    let path = fs::canonicalize(&path).unwrap_or(path);
    put(&path, text.as_bytes()).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries() {
        assert!(entry("/a b/y$x", true).contains("Exec=\"/a b/y\\\\$x\" %u\n"));
        assert!(!entry("/x", false).contains("MimeType"));
        assert!(entry("/x", true).contains("Actions=launcher;play;\nMimeType="));
        assert!(entry("/x", true)
            .ends_with("\n\n[Desktop Action play]\nName=Play Roblox\nExec=\"/x\" play\nIcon=yx\n"));
        let text = "[Added Associations]\nx-scheme-handler/roblox=no.desktop;\n\n[Default \
                 Applications]\ntext/plain=ed.desktop\nx-scheme-handler/roblox=old.desktop;\n\n\
                 [Other]\nx=y\n";
        assert_eq!(chosen(text, KINDS[1]).as_deref(), Some("old.desktop"));
        assert_eq!(chosen(text, KINDS[0]), None);
        let changed = choose(text, KINDS[1], Some(ENTRY));
        assert_eq!(chosen(&changed, KINDS[1]).as_deref(), Some(ENTRY));
        assert_eq!(changed.lines().count(), text.lines().count());
        assert!(
            changed.contains("text/plain=ed.desktop\n")
                && changed.contains("[Added Associations]\nx-scheme-handler/roblox=no.desktop;\n")
                && changed.ends_with("[Other]\nx=y\n")
        );
        let back = choose(&changed, KINDS[1], None);
        assert_eq!(chosen(&back, KINDS[1]), None);
        assert_eq!(choose("", "a", Some("b")), "[Default Applications]\na=b\n");
        assert_eq!(
            choose("[X]\nq=1", "a", Some("b")),
            "[X]\nq=1\n\n[Default Applications]\na=b\n"
        );
        assert_eq!(choose("", "a", None), "");
    }
}
