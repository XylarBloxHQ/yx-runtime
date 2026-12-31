use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::games::{self, Kind, Server};
use crate::files::{data_dir, write_private};
use crate::mac::appkit::app;
use crate::mac::dispatch::on_main;
use crate::mac::foundation::{date::days, home};
use crate::mac::misc::tell;
use crate::mac::site::Service;

const FAR: f64 = 60.0;
const FARTHER_THAN_NEAREST: f64 = 25.0;
const MOST_SERVERS: usize = 6;
const JUST_JOINED: f64 = 60.0;
const SWITCH_TIME: Duration = Duration::from_secs(10);
const LOG_TIME: Duration = Duration::from_millis(400);
const BETWEEN_LOOKS: Duration = Duration::from_millis(25);
const BETWEEN_JOINS: f64 = 0.45;
const A_MOMENT: f64 = 0.02;
const LOG_END: u64 = 1 << 19;

const CHOSEN_BY_ROBLOX: &str = "joinGamePostStandard";

#[derive(Clone, Debug, PartialEq)]
struct Join {
    how: String,
    place: u64,
    server: String,
    time: f64,
}

#[derive(Default)]
struct Search {
    seen: Vec<(String, f64)>,
    others: Vec<Server>,
    asked: Option<String>,
    over: bool,
}

static SEARCH: Mutex<Option<Search>> = Mutex::new(None);

fn time_of(line: &str) -> Option<f64> {
    let (date, rest) = line.split_once('T')?;
    let (time, _) = rest.split_once('Z')?;
    let mut date = date.split('-').map(|part| part.parse::<i64>());
    let days = days(date.next()?.ok()?, date.next()?.ok()?, date.next()?.ok()?);
    let seconds = time.split(':').try_fold(0.0, |sum, part| {
        part.parse::<f64>().ok().map(|part| sum * 60.0 + part)
    })?;
    Some(days as f64 * 86400.0 + seconds)
}

fn now() -> f64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0.0, |now| now.as_secs_f64())
}

fn last_join(log: &str) -> Option<Join> {
    let mut how = "";
    let mut last = None;
    for line in log.lines() {
        if let Some((_, rest)) = line.split_once("GameJoinUtil::") {
            let name = rest.split(|letter: char| !letter.is_alphabetic()).next()?;
            let starts = [
                "joinGamePost",
                "initiateTeleport",
                "makePlaceLauncherRequestForTeleport",
            ];
            if starts.iter().any(|start| name.starts_with(start)) {
                how = name;
            }
        } else if let Some((_, rest)) = line.split_once("! Joining game '") {
            let (server, rest) = rest.split_once("' place ")?;
            last = Some(Join {
                how: how.into(),
                place: rest.split(' ').next()?.parse().ok()?,
                server: server.into(),
                time: time_of(line)?,
            });
        }
    }
    last
}

fn log_of_the_app() -> Option<PathBuf> {
    fs::read_dir(PathBuf::from(home()).join("Library/Logs/Roblox"))
        .ok()?
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.contains("_Player_") && !name.contains("CrashHandler")
        })
        .max_by_key(|entry| entry.metadata().and_then(|data| data.modified()).ok())
        .map(|entry| entry.path())
}

fn current_join() -> Option<Join> {
    let mut file = File::open(log_of_the_app()?).ok()?;
    let start = file.metadata().ok()?.len().saturating_sub(LOG_END);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut end = vec![];
    file.read_to_end(&mut end).ok()?;
    let join = last_join(&String::from_utf8_lossy(&end))?;
    (now() - join.time < JUST_JOINED).then_some(join)
}

fn within(time: Duration, wanted: impl Fn(&Join) -> bool) -> Option<Join> {
    let begun = Instant::now();
    loop {
        let join = current_join().filter(&wanted);
        if join.is_some() || begun.elapsed() > time {
            return join;
        }
        std::thread::sleep(BETWEEN_LOOKS);
    }
}

mod memory {
    use super::*;

    const HOURS: f64 = 6.0;
    const MOST_LINES: usize = 300;

    fn file() -> PathBuf {
        data_dir().join("servers")
    }

    pub fn read(text: &str, place: u64, now: f64) -> Vec<(String, f64)> {
        text.lines()
            .filter_map(|line| {
                let mut words = line.split(' ');
                let same = words.next()?.parse::<u64>().ok()? == place;
                let (server, ms) = (words.next()?, words.next()?.parse().ok()?);
                let time: f64 = words.next()?.parse().ok()?;
                (same && now - time < HOURS * 3600.0).then(|| (server.to_string(), ms))
            })
            .collect()
    }

    pub fn known(place: u64) -> Vec<(String, f64)> {
        let text = fs::read_to_string(file()).unwrap_or_default();
        read(&text, place, now())
    }

    pub fn keep(place: u64, server: &str, ms: f64) {
        let text = fs::read_to_string(file()).unwrap_or_default();
        let mut lines: Vec<&str> = text
            .lines()
            .filter(|line| line.split(' ').nth(1) != Some(server))
            .collect();
        let new = format!("{place} {server} {ms:.0} {:.0}", now());
        lines.push(&new);
        lines.drain(..lines.len().saturating_sub(MOST_LINES));
        let text = lines.join("\n") + "\n";
        if let Err(error) = write_private(&file(), text.as_bytes(), false) {
            eprintln!("yx: {}: {error}", file().display());
        }
    }
}

fn is_far(ms: f64, nearest: f64) -> bool {
    ms >= FAR && ms >= nearest + FARTHER_THAN_NEAREST
}

fn worth_a_try(servers: Vec<Server>, known: &[(String, f64)], nearest: f64) -> Vec<Server> {
    let time_of = |server: &Server| {
        let known = known.iter().rev().find(|(id, _)| *id == server.id);
        known.map(|(_, ms)| *ms)
    };
    let (mut near, rest): (Vec<_>, Vec<_>) = games::best_first(servers)
        .into_iter()
        .filter(|server| !server.id.is_empty() && server.playing + 1 < server.room)
        .filter(|server| time_of(server).is_none_or(|ms| !is_far(ms, nearest)))
        .partition(|server| time_of(server).is_some());
    near.extend(rest);
    near
}

impl Search {
    fn next(&mut self) -> Option<String> {
        let (here, _) = self.seen.last()?;
        if !self.over && self.seen.len() < MOST_SERVERS {
            let new = |server: &&Server| self.seen.iter().all(|(seen, _)| *seen != server.id);
            if let Some(server) = self.others.iter().find(new) {
                return Some(server.id.clone());
            }
        }
        self.over = true;
        let (best, _) = self.best()?;
        (best != here).then(|| best.clone())
    }

    fn best(&self) -> Option<&(String, f64)> {
        self.seen.iter().min_by(|a, b| a.1.total_cmp(&b.1))
    }

    fn first_time(&self) -> f64 {
        self.seen.first().map_or(0.0, |(_, ms)| *ms)
    }
}

fn wanted() -> bool {
    std::env::var("YX_SERVERS").is_ok_and(|servers| servers == "near")
}

fn tell_far(ms: f64, nearest: f64, tried: usize) {
    let advice = match tried {
        0 | 1 => "Roblox picks the server; the game's page lists others under Servers.".into(),
        tried => format!("It is the closest of the {tried} servers that yx tried."),
    };
    tell(
        "This server is far away",
        &format!(
            "It answers after {ms:.0} ms, your nearest Roblox location after {nearest:.0} ms. \
             {advice}"
        ),
    );
}

enum Others {
    Listed(Vec<Server>),
    WithFriends,
    Unsure,
}

fn others(join: &Join, nearest: f64) -> Others {
    let place = join.place;
    let service = Arc::new(Service::new(vec![]));
    let asked = service.clone();
    let friends = std::thread::spawn(move || games::servers(&asked, place, Kind::Friends));
    let others = games::servers(&service, place, Kind::Public);
    let friends = friends.join().unwrap_or_else(|_| Err(String::new()));
    match friends {
        Ok(servers) if servers.iter().any(|server| server.id == join.server) => {
            eprintln!("yx: friends are on this server, so it stays");
            return Others::WithFriends;
        }
        Ok(_) => {}
        Err(reason) => {
            eprintln!("yx: friends could be on this server, so it stays: {reason}");
            return Others::Unsure;
        }
    }
    let others = others.unwrap_or_else(|reason| {
        eprintln!("yx: no list of servers to look for a closer one: {reason}");
        vec![]
    });
    let known = memory::known(place);
    let count = others.len();
    let others = worth_a_try(others, &known, nearest);
    let good = |server: &&Server| server.signal == Some(games::Signal::High);
    eprintln!(
        "yx: {} of {count} listed servers are worth a try, {} of them with a good signal, {} known",
        others.len(),
        others.iter().filter(good).count(),
        known.len()
    );
    Others::Listed(others)
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    BeforeConnecting,
    Connected,
}

impl Search {
    fn decide(&mut self, join: &Join, ms: f64, nearest: f64) -> Option<String> {
        let ours = self.asked.as_ref() == Some(&join.server);
        if !is_far(ms, nearest) {
            if ours {
                let first = self.first_time();
                tell(
                    "Closer server found",
                    &format!("It answers after {ms:.0} ms, the first one took {first:.0} ms."),
                );
            }
            self.over = true;
        }
        if self.over {
            return None;
        }
        if !ours {
            self.over = true;
            if join.how != CHOSEN_BY_ROBLOX {
                return None;
            }
            if !wanted() {
                tell_far(ms, nearest, 0);
                return None;
            }
            match others(join, nearest) {
                Others::Listed(others) => self.others = others,
                Others::WithFriends => return None,
                Others::Unsure => {
                    tell_far(ms, nearest, 0);
                    return None;
                }
            }
            self.over = false;
        }
        let next = self.next();
        if next.is_none() {
            tell_far(ms, nearest, self.seen.len());
        }
        next
    }

    fn go_to(&mut self, server: String, join: &Join, ms: f64, nearest: f64) {
        eprintln!(
            "yx: this server answers after about {ms:.0} ms, so yx asks Roblox for a closer one"
        );
        let early = BETWEEN_JOINS - (now() - join.time);
        if early > 0.0 {
            std::thread::sleep(Duration::from_secs_f64(early.min(BETWEEN_JOINS)));
        }
        let target = Server {
            id: server.clone(),
            ..Server::default()
        };
        let link = target.link(join.place);
        on_main(move || unsafe { app::again(&link, "") });
        let there = within(SWITCH_TIME, |join| join.server == server).is_some();
        self.asked = Some(server);
        if !there {
            eprintln!("yx: Roblox did not change the server");
            self.over = true;
            tell_far(ms, nearest, 0);
        } else if let Some((_, best)) = self.best().filter(|_| self.over) {
            tell_far(*best, nearest, self.seen.len());
        }
    }
}

fn judge(ms: f64, nearest: f64, begun: f64, stage: Stage) {
    let mut current = SEARCH.lock().unwrap();
    let judged = |join: &Join| {
        let last = current.as_ref().and_then(|search| search.seen.last());
        last.is_some_and(|(server, _)| *server == join.server)
    };
    let wanted = |join: &Join| stage == Stage::Connected || !judged(join);
    let Some(join) = within(LOG_TIME, wanted) else {
        if stage == Stage::Connected && is_far(ms, nearest) {
            tell_far(ms, nearest, 0);
        }
        return;
    };
    if join.time > begun + A_MOMENT {
        return;
    }
    memory::keep(join.place, &join.server, ms);
    if judged(&join) {
        return;
    }
    let ours = |search: &Search| search.asked.as_ref() == Some(&join.server);
    let mut search = current.take().filter(ours).unwrap_or_default();
    search.seen.push((join.server.clone(), ms));
    if let Some(server) = search.decide(&join, ms, nearest) {
        search.go_to(server, &join, ms, nearest);
    }
    *current = Some(search);
}

pub fn will_answer_after(ms: f64, nearest: f64) {
    let begun = now();
    if wanted() {
        std::thread::spawn(move || judge(ms, nearest, begun, Stage::BeforeConnecting));
    }
}

pub fn measured(ms: f64, nearest: f64, seconds_ago: f64) {
    let begun = now() - seconds_ago;
    std::thread::spawn(move || judge(ms, nearest, begun, Stage::Connected));
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "\
2026-12-31T03:47:18.124Z,6.1,3f,6,Info [FLog::GameJoinUtil] GameJoinUtil::joinGame
2026-12-31T03:47:18.124Z,6.1,3f,6,Info [FLog::GameJoinUtil] GameJoinUtil::joinGamePostStandard: URL: x
2026-12-31T03:47:18.124Z,6.1,3f,6,Info [FLog::GameJoinUtil] GameJoinUtil::makePlaceLauncherRequest: 0
2026-12-31T03:47:18.611Z,6.6,2e,6 [FLog::Output] ! Joining game 'aa-11' place 4242 at 10.0.0.1
2026-12-31T03:49:00.000Z,9.1,3f,6,Info [FLog::GameJoinUtil] GameJoinUtil::joinGamePostPrivateServer: x
";

    #[test]
    fn the_last_join_in_a_log() {
        let first = last_join(LOG).unwrap();
        assert_eq!((first.how.as_str(), first.place), (CHOSEN_BY_ROBLOX, 4242));
        assert_eq!(first.server, "aa-11");
        assert_eq!(first.time, 1798688838.611);

        let more =
            "2026-12-31T03:49:02.5Z,9,2e,6 [FLog::Output] ! Joining game 'bb' place 7 at x\n";
        let second = last_join(&(LOG.to_string() + more)).unwrap();
        assert_eq!(second.how, "joinGamePostPrivateServer");
        assert_eq!((second.server.as_str(), second.place), ("bb", 7));
        assert_eq!(last_join("nothing here"), None);
    }

    fn servers() -> Vec<Server> {
        [
            ("full", 30, 5.0),
            ("far", 20, 90.0),
            ("first", 10, 1.0),
            ("other", 3, 40.0),
        ]
        .map(|(id, playing, ping)| Server {
            id: id.into(),
            playing,
            room: 30,
            ping,
            ..Server::default()
        })
        .to_vec()
    }

    #[test]
    fn tries_others_and_returns_to_the_best() {
        let mut search = Search {
            others: worth_a_try(servers(), &[], 20.0),
            ..Search::default()
        };
        for (here, ms, next) in [
            ("first", 120.0, Some("other")),
            ("other", 90.0, Some("far")),
            ("far", 200.0, Some("other")),
            ("other", 95.0, None),
        ] {
            search.seen.push((here.into(), ms));
            assert_eq!(search.next().as_deref(), next, "from {here}");
        }
    }

    #[test]
    fn stops_after_a_few_servers() {
        let many = |index| Server {
            id: format!("server {index}"),
            room: 9,
            ..Server::default()
        };
        let mut search = Search {
            others: (0..20).map(many).collect(),
            ..Search::default()
        };
        let mut here = "start".to_string();
        let mut count = 0;
        while let Some(next) = {
            search.seen.push((here.clone(), 100.0 + count as f64));
            search.next()
        } {
            here = next;
            count += 1;
        }
        assert_eq!((here.as_str(), count), ("start", MOST_SERVERS));
    }

    #[test]
    fn known_servers_come_first_or_never() {
        let known = [("far".to_string(), 30.0), ("other".into(), 180.0)];
        let names: Vec<_> = worth_a_try(servers(), &known, 20.0)
            .into_iter()
            .map(|server| server.id)
            .collect();
        assert_eq!(names, ["far", "first"]);
    }

    #[test]
    fn old_servers_are_forgotten() {
        let text = "7 aa 25 1000\n7 bb 90 99000\n8 cc 20 99000\nnonsense\n7 dd x 99000\n";
        assert_eq!(memory::read(text, 7, 100_000.0), [("bb".into(), 90.0)]);
        assert_eq!(memory::read(text, 7, 2000.0).len(), 2);
    }
}
