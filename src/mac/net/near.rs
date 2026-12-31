use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::games::{self, Kind, Server};
use crate::mac::appkit::app;
use crate::mac::dispatch::on_main;
use crate::mac::foundation::{date::days, home};
use crate::mac::misc::tell;

const FAR: f64 = 60.0;
const FARTHER_THAN_NEAREST: f64 = 25.0;
const MOST_SERVERS: usize = 4;
const JUST_JOINED: f64 = 60.0;
const SWITCH_TIME: Duration = Duration::from_secs(10);
const LOG_END: u64 = 1 << 20;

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
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    (now.as_secs_f64() - join.time < JUST_JOINED).then_some(join)
}

impl Search {
    fn next(&mut self, others: Vec<Server>) -> Option<String> {
        let (here, _) = self.seen.last()?;
        let known = |id: &str| self.seen.iter().any(|(seen, _)| seen == id);
        if !self.over && self.seen.len() < MOST_SERVERS {
            let other = games::best_first(others).into_iter().find(|server| {
                !server.id.is_empty() && !known(&server.id) && server.playing + 1 < server.room
            });
            if let Some(server) = other {
                return Some(server.id);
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

fn moves_to(server: &str) -> bool {
    let begun = Instant::now();
    while begun.elapsed() < SWITCH_TIME {
        if current_join().is_some_and(|join| join.server == server) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    false
}

fn friends_are_in(join: &Join) -> bool {
    games::servers(join.place, Kind::Friends, &[])
        .is_ok_and(|servers| servers.iter().any(|server| server.id == join.server))
}

fn judge(ms: f64, nearest: f64) {
    let far = ms >= FAR && ms >= nearest + FARTHER_THAN_NEAREST;
    let mut current = SEARCH.lock().unwrap();
    let before = current.take();
    let join = if wanted() { current_join() } else { None };
    let ours = |join: &Join| {
        let asked = before.as_ref().and_then(|search| search.asked.as_ref());
        asked == Some(&join.server)
    };
    let ours = join.as_ref().is_some_and(ours);

    if !far {
        if let Some(search) = before.filter(|_| ours) {
            let first = search.first_time();
            tell(
                "Closer server found",
                &format!("It answers after {ms:.0} ms, the first one took {first:.0} ms."),
            );
        }
        return;
    }
    if ours && before.as_ref().is_some_and(|search| search.over) {
        return;
    }
    let join = join.filter(|join| ours || join.how == CHOSEN_BY_ROBLOX && !friends_are_in(join));
    let Some(join) = join else {
        return tell_far(ms, nearest, 0);
    };

    let mut search = before.filter(|_| ours).unwrap_or_default();
    search.seen.push((join.server.clone(), ms));
    let others = games::servers(join.place, Kind::Public, &[]).unwrap_or_else(|reason| {
        eprintln!("yx: no list of servers to look for a closer one: {reason}");
        vec![]
    });
    let tried = search.seen.len();
    let Some(server) = search.next(others) else {
        return tell_far(ms, nearest, tried);
    };
    if tried == 1 {
        tell(
            "Looking for a closer server",
            &format!(
                "This one answers after {ms:.0} ms, your nearest Roblox location after \
                 {nearest:.0} ms."
            ),
        );
    }

    eprintln!("yx: this server is far away, so yx asks Roblox for another one");
    let target = Server {
        id: server.clone(),
        ..Server::default()
    };
    let link = target.link(join.place);
    on_main(move || unsafe { app::again(&link, "") });
    if moves_to(&server) {
        if let Some((_, best)) = search.best().filter(|_| search.over) {
            tell_far(*best, nearest, tried);
        }
        search.asked = Some(server);
        *current = Some(search);
    } else {
        eprintln!("yx: Roblox did not change the server");
        tell_far(ms, nearest, 0);
    }
}

pub fn measured(ms: f64, nearest: f64) {
    std::thread::spawn(move || judge(ms, nearest));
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
        let mut search = Search::default();
        for (here, ms, next) in [
            ("first", 120.0, Some("other")),
            ("other", 90.0, Some("far")),
            ("far", 200.0, Some("other")),
            ("other", 95.0, None),
        ] {
            search.seen.push((here.into(), ms));
            assert_eq!(search.next(servers()).as_deref(), next, "from {here}");
        }
    }

    #[test]
    fn stops_after_a_few_servers() {
        let mut search = Search::default();
        let many = |_| Server {
            room: 9,
            ..Server::default()
        };
        let mut list: Vec<Server> = (0..20).map(many).collect();
        for (index, server) in list.iter_mut().enumerate() {
            server.id = format!("server {index}");
        }
        let mut here = "start".to_string();
        let mut count = 0;
        while let Some(next) = {
            search.seen.push((here.clone(), 100.0 + count as f64));
            search.next(list.clone())
        } {
            here = next;
            count += 1;
        }
        assert_eq!((here.as_str(), count), ("start", MOST_SERVERS));
    }
}
