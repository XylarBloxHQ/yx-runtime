use std::fs;
use std::path::{Path, PathBuf};

use super::hardware::{Class, Hardware};
use crate::files::write_private;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Quality,
    Balanced,
    Fps,
}

impl Mode {
    pub fn read(word: &str) -> Option<Mode> {
        match word.to_lowercase().as_str() {
            "quality" => Some(Mode::Quality),
            "balanced" => Some(Mode::Balanced),
            "fps" => Some(Mode::Fps),
            _ => None,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Mode::Quality => "quality",
            Mode::Balanced => "balanced",
            Mode::Fps => "fps",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Graphics {
    level: u32,
    style: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tuning {
    graphics: Graphics,
    flags: Vec<(&'static str, &'static str)>,
}

const FASTEST: u32 = 0;
const BALANCED: u32 = 1;
const FINEST: u32 = 2;

const LEVEL: &str = "SavedQualityLevel";
const STYLE: &str = "GraphicsOptimizationMode";
const FRAME_LIMIT: &str = "FramerateCap";
pub const NO_LIMIT: u32 = 9999;

const EMPTY_SETTINGS: &str = r#"<roblox xmlns:xmime="http://www.w3.org/2005/05/xmlmime" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:noNamespaceSchemaLocation="http://www.roblox.com/roblox.xsd" version="4">
	<External>null</External>
	<External>nil</External>
	<Item class="UserGameSettings" referent="RBX0">
		<Properties>
		</Properties>
	</Item>
</roblox>
"#;

impl Tuning {
    pub fn new(mode: Mode, far_view: bool, hardware: &Hardware) -> Tuning {
        let class = hardware.class();
        let by_class = |weak, middle, strong| match class {
            Class::Weak => weak,
            Class::Middle => middle,
            Class::Strong => strong,
        };
        let textures = |size: u32| {
            [
                ("DFFlagTextureQualityOverrideEnabled", "True"),
                (
                    "DFIntTextureQualityOverride",
                    ["0", "1", "2", "3"][size as usize],
                ),
            ]
        };
        let mut flags = vec![];
        let (level, style) = match mode {
            Mode::Quality => {
                if class > Class::Weak {
                    flags.extend(textures(3));
                }
                (by_class(8, 9, 10), FINEST)
            }
            Mode::Balanced => {
                if class == Class::Weak {
                    flags.push(("FIntDebugForceMSAASamples", "1"));
                }
                (by_class(4, 6, 7), BALANCED)
            }
            Mode::Fps => {
                flags.extend(textures(by_class(0, 1, 2)));
                flags.extend([
                    ("DFIntDebugFRMQualityLevelOverride", "1"),
                    ("FIntDebugForceMSAASamples", "1"),
                    ("DFFlagDebugPauseVoxelizer", "True"),
                    ("FIntFRMMinGrassDistance", "0"),
                    ("FIntFRMMaxGrassDistance", "0"),
                    ("DFIntCSGLevelOfDetailSwitchingDistance", "0"),
                    ("DFIntCSGLevelOfDetailSwitchingDistanceL12", "0"),
                    ("DFIntCSGLevelOfDetailSwitchingDistanceL23", "0"),
                    ("DFIntCSGLevelOfDetailSwitchingDistanceL34", "0"),
                ]);
                if class == Class::Weak {
                    flags.push(("DFFlagDisableDPIScale", "True"));
                }
                (if far_view { 10 } else { 1 }, FASTEST)
            }
        };
        Tuning {
            graphics: Graphics { level, style },
            flags,
        }
    }

    pub fn about(&self, mode: Mode, hardware: &Hardware) -> [String; 2] {
        let level = format!("Graphics {} of 10", self.graphics.level);
        let card = hardware.card_name().unwrap_or("this computer".into());
        match mode {
            Mode::Quality if self.flags.is_empty() => [level, format!("The most for {card}")],
            Mode::Quality => [
                format!("{level} and the sharpest textures"),
                format!("The most for {card}"),
            ],
            Mode::Balanced => [level, format!("Picked for {card}")],
            Mode::Fps if self.graphics.level == 1 => [
                "Fewest effects, short view: the most fps".into(),
                format!("Textures picked for {card}"),
            ],
            Mode::Fps => [
                "Fewest effects, but you still see far".into(),
                format!("Textures picked for {card}"),
            ],
        }
    }

    fn flags_file(&self) -> String {
        let lines: Vec<_> = self
            .flags
            .iter()
            .map(|(name, value)| format!("  \"{name}\": \"{value}\""))
            .collect();
        format!("{{\n{}\n}}\n", lines.join(",\n"))
    }
}

fn place_of(text: &str, name: &str) -> Option<(usize, usize)> {
    let start = text.find(&format!(" name=\"{name}\">"))? + name.len() + 9;
    let end = start + text[start..].find('<')?;
    Some((start, end))
}

fn get(text: &str, name: &str) -> Option<u32> {
    let (start, end) = place_of(text, name)?;
    text[start..end].trim().parse().ok()
}

fn put(text: &str, kind: &str, name: &str, value: u32) -> String {
    if let Some((start, end)) = place_of(text, name) {
        return format!("{}{value}{}", &text[..start], &text[end..]);
    }
    let line = format!("\t<{kind} name=\"{name}\">{value}</{kind}>\n\t\t</Properties>");
    text.replacen("</Properties>", &line, 1)
}

fn change(file: &Path, change: impl FnOnce(String) -> String) -> std::io::Result<()> {
    let before = fs::read_to_string(file).ok();
    let after = change(before.clone().unwrap_or(EMPTY_SETTINGS.into()));
    if before.as_ref() != Some(&after) {
        fs::create_dir_all(file.parent().unwrap())?;
        write_private(file, after.as_bytes(), false)?;
    }
    Ok(())
}

pub fn lift_frame_limit(file: &Path) -> std::io::Result<()> {
    const HIGHEST_IN_THE_MENU: u32 = 240;
    change(file, |text| match get(&text, FRAME_LIMIT) {
        None | Some(HIGHEST_IN_THE_MENU) => put(&text, "int", FRAME_LIMIT, NO_LIMIT),
        Some(_) => text,
    })
}

#[cfg(target_os = "macos")]
pub fn set_frame_limit(file: &Path, most: u32) -> std::io::Result<()> {
    change(file, |text| put(&text, "int", FRAME_LIMIT, most))
}

pub struct Places {
    pub settings: PathBuf,
    pub app: PathBuf,
    pub notes: PathBuf,
}

#[derive(Default)]
struct Notes {
    tuned: Option<Graphics>,
    before: Option<Graphics>,
}

impl Notes {
    fn read(text: &str) -> Notes {
        let find = |key: &str| {
            let line = text.lines().find_map(|line| line.strip_prefix(key))?;
            let (level, style) = line.trim().split_once(' ')?;
            Some(Graphics {
                level: level.parse().ok()?,
                style: style.parse().ok()?,
            })
        };
        Notes {
            tuned: find("tuned "),
            before: find("before "),
        }
    }

    fn text(&self) -> String {
        [("tuned", self.tuned), ("before", self.before)]
            .into_iter()
            .filter_map(|(key, graphics)| {
                let Graphics { level, style } = graphics?;
                Some(format!("{key} {level} {style}\n"))
            })
            .collect()
    }
}

fn set_graphics(file: &Path, graphics: Graphics) -> std::io::Result<()> {
    change(file, |text| {
        let text = put(&text, "token", STYLE, graphics.style);
        put(&text, "token", LEVEL, graphics.level)
    })
}

impl Places {
    fn choose_graphics(&self, wanted: Option<Graphics>) -> std::io::Result<()> {
        let file = self.notes.join("tuned");
        let notes = Notes::read(&fs::read_to_string(&file).unwrap_or_default());
        if notes.tuned == wanted {
            return Ok(());
        }
        let Some(graphics) = wanted else {
            if let Some(before) = notes.before {
                set_graphics(&self.settings, before)?;
            }
            return fs::remove_file(&file);
        };
        let text = fs::read_to_string(&self.settings).unwrap_or_default();
        let now = Graphics {
            level: get(&text, LEVEL).unwrap_or(0),
            style: get(&text, STYLE).unwrap_or(BALANCED),
        };
        set_graphics(&self.settings, graphics)?;
        let notes = Notes {
            tuned: Some(graphics),
            before: notes.before.or(Some(now)),
        };
        fs::write(file, notes.text())
    }

    fn put_flags(&self, wanted: Option<String>) -> std::io::Result<bool> {
        let folder = self.app.join("Contents/MacOS/ClientSettings");
        let file = folder.join("ClientAppSettings.json");
        let copy = self.notes.join("flags.json");
        let there = fs::read_to_string(&file).ok();
        let ours = fs::read_to_string(&copy).ok();
        if there.is_some() && there != ours {
            return Ok(false);
        }
        match wanted {
            Some(text) => {
                fs::create_dir_all(&folder)?;
                fs::write(&copy, &text)?;
                fs::write(&file, &text)?;
            }
            None if ours.is_some() => {
                if there.is_some() {
                    fs::remove_file(&file)?;
                    fs::remove_dir(&folder).ok();
                }
                fs::remove_file(&copy)?;
            }
            None => {}
        }
        Ok(true)
    }

    pub fn apply(&self, tuning: Option<&Tuning>) -> std::io::Result<()> {
        if tuning.is_some() {
            fs::create_dir_all(&self.notes)?;
        }
        self.choose_graphics(tuning.map(|tuning| tuning.graphics))?;
        let flags = tuning.filter(|tuning| !tuning.flags.is_empty());
        if !self.put_flags(flags.map(Tuning::flags_file))? {
            eprintln!("yx: there is a ClientAppSettings.json that yx did not write, so it stays");
        }
        if tuning.is_none() {
            fs::remove_dir(&self.notes).ok();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launcher::hardware::Card;

    fn pc(megabytes: u64) -> Hardware {
        Hardware {
            card: Some(Card {
                name: "NVIDIA GeForce RTX 5050".into(),
                shares_memory: false,
                memory: megabytes << 20,
                driver: String::new(),
            }),
            ..Hardware::default()
        }
    }

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("yx-{name}-{}", std::process::id()));
        fs::remove_dir_all(&folder).ok();
        fs::create_dir(&folder).unwrap();
        folder
    }

    #[test]
    fn tunings_fit_the_card() {
        let level =
            |mode, far, hardware: &Hardware| Tuning::new(mode, far, hardware).graphics.level;
        for (hardware, quality, balanced) in [
            (pc(8151), 10, 7),
            (pc(6144), 9, 6),
            (Hardware::default(), 8, 4),
        ] {
            assert_eq!(level(Mode::Quality, false, &hardware), quality);
            assert_eq!(level(Mode::Balanced, false, &hardware), balanced);
            assert_eq!(level(Mode::Fps, false, &hardware), 1);
            assert_eq!(level(Mode::Fps, true, &hardware), 10);
        }
        let flags = Tuning::new(Mode::Fps, true, &pc(8151)).flags_file();
        let flags = crate::json::Json::read(&flags).unwrap();
        assert_eq!(flags.get("DFIntDebugFRMQualityLevelOverride").text(), "1");
        assert_eq!(flags.get("DFIntTextureQualityOverride").text(), "2");
        assert_eq!(flags.get("DFFlagDisableDPIScale").text(), "");
        let [_, about] =
            Tuning::new(Mode::Balanced, true, &pc(8151)).about(Mode::Balanced, &pc(8151));
        assert_eq!(about, "Picked for RTX 5050");
    }

    #[test]
    fn numbers_in_the_settings() {
        let text = put(EMPTY_SETTINGS, "token", LEVEL, 10);
        let text = put(&text, "int", FRAME_LIMIT, 60);
        assert_eq!(
            (get(&text, LEVEL), get(&text, FRAME_LIMIT)),
            (Some(10), Some(60))
        );
        assert_eq!(get(&text, STYLE), None);
        assert!(text.contains("\t\t\t<token name=\"SavedQualityLevel\">10</token>\n"));
        let text = put(&text, "token", LEVEL, 3);
        assert_eq!(get(&text, LEVEL), Some(3));
        assert_eq!(text.matches(LEVEL).count(), 1);
        assert_eq!(text.matches("</Properties>").count(), 1);
    }

    #[test]
    fn only_the_highest_limit_is_lifted() {
        let folder = folder("cap");
        let file = folder.join("new/x.xml");
        lift_frame_limit(&file).unwrap();
        let limit = || get(&fs::read_to_string(&file).unwrap(), FRAME_LIMIT);
        assert_eq!(limit(), Some(NO_LIMIT));
        for (before, after) in [(240, NO_LIMIT), (120, 120), (NO_LIMIT, NO_LIMIT)] {
            fs::write(&file, put(EMPTY_SETTINGS, "int", FRAME_LIMIT, before)).unwrap();
            lift_frame_limit(&file).unwrap();
            assert_eq!(limit(), Some(after));
        }
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn modes_come_and_go() {
        let folder = folder("tune");
        let places = Places {
            settings: folder.join("settings.xml"),
            app: folder.join("Roblox.app"),
            notes: folder.join("notes"),
        };
        let file = places
            .app
            .join("Contents/MacOS/ClientSettings/ClientAppSettings.json");
        let level = || get(&fs::read_to_string(&places.settings).unwrap(), LEVEL);
        let own = put(EMPTY_SETTINGS, "token", LEVEL, 5);
        fs::create_dir_all(places.app.join("Contents/MacOS")).unwrap();
        fs::write(&places.settings, &own).unwrap();

        places.apply(None).unwrap();
        assert_eq!(fs::read_to_string(&places.settings).unwrap(), own);

        let fps = Tuning::new(Mode::Fps, false, &pc(8151));
        places.apply(Some(&fps)).unwrap();
        assert_eq!((level(), file.exists()), (Some(1), true));

        let changed = fs::read_to_string(&places.settings)
            .unwrap()
            .replace(">1<", ">3<");
        fs::write(&places.settings, changed).unwrap();
        fs::remove_file(&file).unwrap();
        places.apply(Some(&fps)).unwrap();
        assert_eq!((level(), file.exists()), (Some(3), true));

        places
            .apply(Some(&Tuning::new(Mode::Balanced, false, &pc(8151))))
            .unwrap();
        assert_eq!((level(), file.exists()), (Some(7), false));

        places.apply(None).unwrap();
        assert_eq!(level(), Some(5));

        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "{\"mine\": 1}").unwrap();
        places.apply(Some(&fps)).unwrap();
        places.apply(None).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "{\"mine\": 1}");
        fs::remove_dir_all(folder).unwrap();
    }
}
