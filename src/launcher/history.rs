use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::files::{data_dir, write_private};

const MOST_SESSIONS: usize = 40;
const LEAST_MINUTES: f64 = 1.0;
const START: &str = "yx: numbers of the start: ";
const NUMBERS: &str = "yx: numbers: ";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    pub ended: u64,
    pub universe: u64,
    pub name: String,
    pub minutes: f64,
    pub pictures: f64,
    pub low: f64,
    pub card: Option<f64>,
    pub card_was_slow: f64,
    pub processors: f64,
    pub megabytes: f64,
    pub size: [u32; 2],
    pub percent: u32,
    pub level: u32,
    pub few_effects: bool,
    pub limited: bool,
    pub hot: f64,
    pub opengl: bool,
    pub tried: bool,
}

fn words(line: &str) -> HashMap<&str, &str> {
    line.split(' ')
        .filter_map(|word| word.split_once('='))
        .collect()
}

fn number(words: &HashMap<&str, &str>, key: &str) -> f64 {
    let value = words.get(key).and_then(|text| text.parse::<f64>().ok());
    value.filter(|value| value.is_finite()).unwrap_or(0.0)
}

fn size(words: &HashMap<&str, &str>) -> [u32; 2] {
    let text = words.get("size").copied().unwrap_or("");
    let (wide, high) = text.split_once('x').unwrap_or(("", ""));
    [wide, high].map(|side| side.parse().unwrap_or(0))
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Start {
    pub level: u32,
    pub few_effects: bool,
    pub limited: bool,
    pub opengl: bool,
    pub tried: bool,
}

impl Start {
    pub fn line(self) -> String {
        let level = self.level;
        let [few, limited] = [self.few_effects, self.limited].map(|value| value as u32);
        let [opengl, tried] = [self.opengl, self.tried].map(|value| value as u32);
        format!("{START}level={level} few={few} limited={limited} opengl={opengl} tried={tried}\n")
    }
}

pub fn session_in(log: &str) -> Option<Session> {
    let mut session = Session::default();
    let mut card = 0.0;
    let mut without_card = false;
    for line in log.lines() {
        if let Some(rest) = line.strip_prefix(START) {
            let words = words(rest);
            session.level = number(&words, "level") as u32;
            session.few_effects = number(&words, "few") > 0.0;
            session.limited = number(&words, "limited") > 0.0;
            session.opengl = number(&words, "opengl") > 0.0;
            session.tried = number(&words, "tried") > 0.0;
        }
        let Some(rest) = line.strip_prefix(NUMBERS) else {
            continue;
        };
        let words = words(rest);
        let minutes = number(&words, "minutes");
        let add = |value: &mut f64, key: &str| *value += minutes * number(&words, key);
        add(&mut session.pictures, "pictures");
        add(&mut session.low, "low");
        add(&mut session.card_was_slow, "slow");
        add(&mut session.processors, "processors");
        add(&mut session.hot, "hot");
        add(&mut card, "card");
        without_card |= !words.contains_key("card");
        session.minutes += minutes;
        session.megabytes = session.megabytes.max(number(&words, "memory"));
        session.size = size(&words);
        session.percent = number(&words, "sharpness") as u32;
    }
    if session.minutes < LEAST_MINUTES {
        return None;
    }
    for value in [
        &mut session.pictures,
        &mut session.low,
        &mut session.card_was_slow,
        &mut session.processors,
        &mut session.hot,
        &mut card,
    ] {
        *value /= session.minutes;
    }
    session.card = (!without_card && card > 0.0).then_some(card);
    Some(session)
}

impl Session {
    fn line(&self) -> String {
        let [wide, high] = self.size;
        let card = self
            .card
            .map_or(String::new(), |card| format!(" card={card:.3}"));
        format!(
            "ended={} universe={} minutes={:.1} pictures={:.1} low={:.1}{card} slow={:.2} \
             processors={:.2} memory={:.0} size={wide}x{high} sharpness={} level={} few={} \
             limited={} hot={:.2} opengl={} tried={} name={}",
            self.ended,
            self.universe,
            self.minutes,
            self.pictures,
            self.low,
            self.card_was_slow,
            self.processors,
            self.megabytes,
            self.percent,
            self.level,
            self.few_effects as u32,
            self.limited as u32,
            self.hot,
            self.opengl as u32,
            self.tried as u32,
            self.name.replace('\n', " ")
        )
    }

    fn read(line: &str) -> Option<Session> {
        let (numbers, name) = line.split_once(" name=")?;
        let words = words(numbers);
        let minutes = number(&words, "minutes");
        (minutes > 0.0).then(|| Session {
            ended: number(&words, "ended") as u64,
            universe: number(&words, "universe") as u64,
            name: name.into(),
            minutes,
            pictures: number(&words, "pictures"),
            low: number(&words, "low"),
            card: words.contains_key("card").then(|| number(&words, "card")),
            card_was_slow: number(&words, "slow"),
            processors: number(&words, "processors"),
            megabytes: number(&words, "memory"),
            size: size(&words),
            percent: number(&words, "sharpness") as u32,
            level: number(&words, "level") as u32,
            few_effects: number(&words, "few") > 0.0,
            limited: number(&words, "limited") > 0.0,
            hot: number(&words, "hot"),
            opengl: number(&words, "opengl") > 0.0,
            tried: number(&words, "tried") > 0.0,
        })
    }
}

fn file() -> PathBuf {
    data_dir().join("games")
}

fn read(text: &str) -> Vec<Session> {
    text.lines().filter_map(Session::read).collect()
}

pub fn load() -> Vec<Session> {
    read(&fs::read_to_string(file()).unwrap_or_default())
}

pub fn harvest(log: &Path, universe: Option<u64>, name: &str, level: Option<u32>) -> Vec<Session> {
    let ended = fs::metadata(log)
        .and_then(|about| about.modified())
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok());
    let text = fs::read(log).unwrap_or_default();
    let session = session_in(&String::from_utf8_lossy(&text));
    let (Some(ended), Some(mut session)) = (ended, session) else {
        return load();
    };
    if level.is_some_and(|level| level != session.level) {
        session.level = 0;
    }
    add(Session {
        ended: ended.as_secs(),
        universe: universe.unwrap_or(0),
        name: name.into(),
        ..session
    })
}

fn add(mut session: Session) -> Vec<Session> {
    let mut sessions = load();
    match sessions
        .iter_mut()
        .find(|known| known.ended == session.ended)
    {
        Some(known) => {
            if session.name.is_empty() {
                session.name = known.name.clone();
            }
            if known.line() == session.line() {
                return sessions;
            }
            *known = session;
        }
        None => sessions.push(session),
    }
    sessions.sort_by_key(|session| session.ended);
    sessions.drain(..sessions.len().saturating_sub(MOST_SESSIONS));
    let text: String = sessions
        .iter()
        .map(|session| session.line() + "\n")
        .collect();
    if let Err(error) = write_private(&file(), text.as_bytes(), false) {
        eprintln!("yx: {}: {error}", file().display());
    }
    sessions
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "yx: numbers of the start: level=8 few=0 limited=1\nyx: graphics\n\
        yx: numbers: minutes=5.0 pictures=900 low=500 card=0.5 slow=0.1 processors=1.5 \
        memory=1500 size=1920x1080 sharpness=100\nother\n\
        yx: numbers: minutes=1.0 pictures=300 low=200 card=1.1 slow=0.7 processors=2.1 \
        memory=1700 size=1440x810 sharpness=75\n";

    #[test]
    fn a_game_in_the_log() {
        let session = session_in(LOG).unwrap();
        assert_eq!((session.minutes, session.pictures), (6.0, 800.0));
        assert_eq!(session.low, 450.0);
        assert!((session.card.unwrap() - 0.6).abs() < 1e-9);
        assert!((session.card_was_slow - 0.2).abs() < 1e-9);
        assert_eq!(session.megabytes, 1700.0);
        assert_eq!((session.size, session.percent), ([1440, 810], 75));
        assert_eq!((session.level, session.limited), (8, true));
        assert_eq!(session_in("yx: numbers: minutes=0.5 pictures=60"), None);
        assert_eq!(session_in(""), None);
        let without = session_in("yx: numbers: minutes=2 pictures=60 low=50").unwrap();
        assert_eq!(without.card, None);
    }

    #[test]
    fn lines_survive_the_file() {
        let session = Session {
            ended: 1_767_000_000,
            universe: 77,
            name: "A game, with = signs".into(),
            ..session_in(LOG).unwrap()
        };
        let session = Session::read(&session.line()).unwrap();
        assert_eq!(session.name, "A game, with = signs");
        assert_eq!((session.minutes, session.card), (6.0, Some(0.6)));
        assert_eq!(Session::read(&session.line()), Some(session.clone()));
        let without_card = Session {
            card: None,
            ..session
        };
        assert_eq!(
            Session::read(&without_card.line()),
            Some(without_card.clone())
        );
        assert_eq!(Session::read("nonsense"), None);
        assert_eq!(read("x\n\nminutes=0 name=\n").len(), 0);
    }

    #[test]
    fn the_start_line_is_read_back() {
        let start = Start {
            level: 4,
            few_effects: true,
            opengl: true,
            tried: true,
            ..Start::default()
        };
        let log = start.line() + "yx: numbers: minutes=2 pictures=60 low=50 hot=0.25\n";
        let session = session_in(&log).unwrap();
        assert_eq!((session.level, session.hot), (4, 0.25));
        assert!(session.few_effects && session.opengl && session.tried);
        assert!(!session.limited);
        assert_eq!(Session::read(&session.line()), Some(session));
    }
}
