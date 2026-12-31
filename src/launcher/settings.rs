use std::fmt;
use std::fs;
use std::path::PathBuf;

use super::desk;
use crate::mac::foundation::home;
use crate::mac::net::write_private;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum Rate {
    #[default]
    Unlimited,
    Screen,
    Most(u32),
}

impl Rate {
    fn read(text: &str) -> Rate {
        if text.eq_ignore_ascii_case("screen") {
            return Rate::Screen;
        }
        match text.parse() {
            Ok(fps) if fps > 0 => Rate::Most(fps),
            _ => Rate::Unlimited,
        }
    }
}

impl fmt::Display for Rate {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Rate::Unlimited => formatter.write_str("unlimited"),
            Rate::Screen => formatter.write_str("screen"),
            Rate::Most(fps) => write!(formatter, "{fps}"),
        }
    }
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Settings {
    pub opengl: bool,
    pub rate: Rate,
    pub links: bool,
    pub links_before: Option<String>,
}

impl Settings {
    pub fn file() -> PathBuf {
        desk::config().join("yx/settings")
    }

    pub fn load() -> Settings {
        Settings::read(&fs::read_to_string(Settings::file()).unwrap_or_default())
    }

    fn read(text: &str) -> Settings {
        let get = |key: &str| {
            text.lines()
                .filter_map(|line| line.split_once('='))
                .find(|(name, _)| name.trim() == key)
                .map(|(_, value)| value.trim().to_string())
        };
        Settings {
            opengl: get("graphics").is_some_and(|value| value.eq_ignore_ascii_case("opengl")),
            rate: get("fps").map_or(Rate::Unlimited, |value| Rate::read(&value)),
            links: get("links").as_deref() == Some("on"),
            links_before: get("links-before").filter(|value| !value.is_empty()),
        }
    }

    fn text(&self) -> String {
        let graphics = if self.opengl { "opengl" } else { "metal" };
        let links = if self.links { "on" } else { "off" };
        [
            "# metal or opengl".into(),
            format!("graphics = {graphics}"),
            "# unlimited, screen (as many pictures as it shows) or a number".into(),
            format!("fps = {}", self.rate),
            "# on: yx opens the Play links of Roblox's website".into(),
            format!("links = {links}"),
            format!(
                "links-before = {}",
                self.links_before.as_deref().unwrap_or("")
            ),
            String::new(),
        ]
        .join("\n")
    }

    pub fn save(&self) {
        let path = Settings::file();
        let saved =
            fs::create_dir_all(path.parent().unwrap()).and_then(|_| fs::write(&path, self.text()));
        if let Err(error) = saved {
            eprintln!("yx: {}: {error}", path.display());
        }
    }
}

pub fn roblox_files() -> PathBuf {
    let new = PathBuf::from(home()).join("Library/Roblox");
    if std::env::var_os("YX_HOME").is_some() {
        return new;
    }
    let Some(old) = std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Library")) else {
        return new;
    };

    if old.join("Roblox").is_dir() {
        fs::remove_dir(&new).ok();
        if !new.exists() {
            match fs::rename(old.join("Roblox"), &new) {
                Ok(()) => {
                    fs::remove_dir(&old).ok();
                }
                Err(error) => eprintln!("yx: Roblox's settings stay in {}: {error}", old.display()),
            }
        }
    }
    new
}

pub fn lift_frame_limit(file: PathBuf) {
    let Ok(text) = fs::read_to_string(&file) else {
        return;
    };
    let changed = text.replace(
        r#"<int name="FramerateCap">240</int>"#,
        r#"<int name="FramerateCap">9999</int>"#,
    );
    if changed != text {
        if let Err(error) = write_private(&file, changed.as_bytes(), false) {
            eprintln!("yx: {}: {error}", file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_the_file() {
        let settings = Settings {
            opengl: true,
            rate: Rate::Most(144),
            links: true,
            links_before: Some("x.desktop".into()),
        };
        assert_eq!(Settings::read(&settings.text()), settings);
        assert_eq!(
            Settings::read(&Settings::default().text()),
            Settings::default()
        );
        assert_eq!(
            Settings::read("graphics=OpenGL\nnonsense\n"),
            Settings {
                opengl: true,
                ..Settings::default()
            }
        );
    }

    #[test]
    fn frame_rates() {
        for (text, rate) in [
            ("Screen", Rate::Screen),
            ("unlimited", Rate::Unlimited),
            ("0", Rate::Unlimited),
            ("60", Rate::Most(60)),
        ] {
            assert_eq!(Settings::read(&format!("fps = {text}")).rate, rate);
        }
    }

    #[test]
    fn only_the_highest_limit_is_lifted() {
        let folder = std::env::temp_dir().join(format!("yx-cap-{}", std::process::id()));
        let file = folder.join("x.xml");
        let line = |fps: u32| format!("<a>\n\t<int name=\"FramerateCap\">{fps}</int>\n</a>");
        lift_frame_limit(file.clone());
        assert!(!file.exists());

        fs::create_dir(&folder).unwrap();
        for (before, after) in [(240, 9999), (120, 120), (9999, 9999)] {
            fs::write(&file, line(before)).unwrap();
            lift_frame_limit(file.clone());
            assert_eq!(fs::read_to_string(&file).unwrap(), line(after));
        }
        fs::remove_dir_all(folder).unwrap();
    }
}
