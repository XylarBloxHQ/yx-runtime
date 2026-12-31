use std::fmt;
use std::fs;
use std::path::PathBuf;

use super::tune::Mode;
use crate::files::{config_dir, home};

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

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum Start {
    #[default]
    Launcher,
    Roblox,
    Both,
}

impl Start {
    fn read(text: &str) -> Start {
        match text.to_lowercase().as_str() {
            "roblox" => Start::Roblox,
            "both" => Start::Both,
            _ => Start::Launcher,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Start::Launcher => "launcher",
            Start::Roblox => "roblox",
            Start::Both => "both",
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub mode: Option<Mode>,
    pub far_view: bool,
    pub opengl: bool,
    pub rate: Rate,
    pub near_servers: bool,
    pub vr: bool,
    pub start: Start,
    pub own_updates: bool,
    pub links: bool,
    pub links_before: Option<String>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings::read("")
    }
}

impl Settings {
    pub fn file() -> PathBuf {
        config_dir().join("yx/settings")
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
        let is = |key: &str, word: &str| get(key).is_some_and(|v| v.eq_ignore_ascii_case(word));
        Settings {
            mode: get("mode").and_then(|word| Mode::read(&word)),
            far_view: is("view", "far"),
            near_servers: is("servers", "near"),
            opengl: is("graphics", "opengl"),
            vr: is("vr", "on"),
            rate: get("fps").map_or(Rate::Unlimited, |value| Rate::read(&value)),
            start: get("start").map_or(Start::Launcher, |word| Start::read(&word)),
            own_updates: !is("yx-updates", "off"),
            links: is("links", "on"),
            links_before: get("links-before").filter(|value| !value.is_empty()),
        }
    }

    pub fn text(&self) -> String {
        let mode = self.mode.map_or("own", Mode::word);
        let view = if self.far_view { "far" } else { "short" };
        let graphics = if self.opengl { "opengl" } else { "metal" };
        let servers = if self.near_servers { "near" } else { "any" };
        let vr = if self.vr { "on" } else { "off" };
        let own_updates = if self.own_updates { "on" } else { "off" };
        let links = if self.links { "on" } else { "off" };
        [
            "# quality, balanced, fps, or own: what you set in Roblox's menu".into(),
            format!("mode = {mode}"),
            "# far or short: how far you see with mode = fps".into(),
            format!("view = {view}"),
            "# metal or opengl".into(),
            format!("graphics = {graphics}"),
            "# unlimited, screen (as many pictures as it shows) or a number".into(),
            format!("fps = {}", self.rate),
            "# near: when Roblox picks a server far away, yx asks it for closer ones; or any"
                .into(),
            format!("servers = {servers}"),
            "# on: the game is on a big screen in your VR headset, too".into(),
            format!("vr = {vr}"),
            "# what yx opens: launcher, roblox, or both, and then the launcher stays open".into(),
            format!("start = {}", self.start.word()),
            "# on: yx brings its own updates, too".into(),
            format!("yx-updates = {own_updates}"),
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
    if cfg!(target_os = "macos") || std::env::var_os("YX_HOME").is_some() {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_the_file() {
        let settings = Settings {
            mode: Some(Mode::Fps),
            far_view: true,
            near_servers: true,
            vr: true,
            opengl: true,
            rate: Rate::Most(144),
            start: Start::Both,
            own_updates: false,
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
    fn starts() {
        assert_eq!(Settings::default().start, Start::Launcher);
        assert!(Settings::default().own_updates);
        for (text, start) in [
            ("Roblox", Start::Roblox),
            ("both", Start::Both),
            ("x", Start::Launcher),
        ] {
            assert_eq!(Settings::read(&format!("start = {text}")).start, start);
        }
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
}
