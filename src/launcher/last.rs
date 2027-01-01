use std::fs;
use std::path::{Path, PathBuf};

use crate::files::{data_dir, home, write_private};
use crate::net::game::{self, Game};

const NEWEST_LOGS: usize = 8;

fn universe_in(log: &str) -> Option<u64> {
    let line = log
        .lines()
        .rev()
        .find(|line| line.contains("Report game_join_loadtime:"))?;
    let (_, rest) = line.split_once("universeid:")?;
    let end = rest.find(|letter: char| !letter.is_ascii_digit());
    rest[..end.unwrap_or(rest.len())].parse().ok()
}

fn newest_universe(logs: &Path) -> Option<u64> {
    let mut files: Vec<_> = fs::read_dir(logs)
        .ok()?
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().contains("_Player_"))
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    files.sort_by(|a, b| b.cmp(a));
    files
        .iter()
        .take(NEWEST_LOGS)
        .filter_map(|(_, file)| fs::read(file).ok())
        .find_map(|log| universe_in(&String::from_utf8_lossy(&log)))
}

pub fn universe() -> Option<u64> {
    newest_universe(&PathBuf::from(home()).join("Library/Logs/Roblox"))
}

fn note() -> PathBuf {
    data_dir().join("last-game")
}

fn read_note(text: &str) -> Option<(u64, Game)> {
    let mut lines = text.lines();
    let universe = lines.next()?.parse().ok()?;
    let place = lines.next()?.parse().ok()?;
    let name = lines.next().unwrap_or("").to_string();
    Some((universe, Game { place, name }))
}

pub fn game() -> Option<Game> {
    let known = fs::read_to_string(note())
        .ok()
        .and_then(|text| read_note(&text));
    let Some(universe) = universe() else {
        return known.map(|(_, game)| game);
    };
    if let Some((_, game)) = known.filter(|(known, _)| *known == universe) {
        return Some(game);
    }
    let game = game::game(universe).ok()?;
    let text = format!("{universe}\n{}\n{}\n", game.place, game.name);
    if let Err(error) = write_private(&note(), text.as_bytes(), false) {
        eprintln!("yx: {}: {error}", note().display());
    }
    Some(game)
}

pub fn log_file() -> PathBuf {
    data_dir().join("logs/roblox.log")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_game_in_a_log() {
        let line = |universe: &str| {
            format!(
                "2026-01-02T03:04:05.678Z,9.1,1f,6 [FLog::GameJoinLoadTime] Report \
                 game_join_loadtime: sid:x, placeid:11, userid:22, universeid:{universe}"
            )
        };
        let log = format!("a\n{}\nb\n{}, more:1\nc", line("33"), line("44"));
        assert_eq!(universe_in(&log), Some(44));
        assert_eq!(universe_in(&line("55")), Some(55));
        assert_eq!(universe_in(&line("")), None);
        assert_eq!(universe_in("nothing"), None);
    }

    #[test]
    fn notes() {
        let game = Game {
            place: 7,
            name: "A game".into(),
        };
        assert_eq!(read_note("5\n7\nA game\n"), Some((5, game)));
        assert_eq!(read_note("5\nx\n"), None);
        assert_eq!(read_note(""), None);
    }
}
