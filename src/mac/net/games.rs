use super::cookies::{self, Cookie};
use super::curl::{self, Failure};
use crate::json::Json;

const SITE: &str = "https://games.roblox.com";
const PATIENCE: f64 = 12.0;
const MOST_PAGES: usize = 4;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Private,
    Friends,
    Public,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Game {
    pub place: u64,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub enum Signal {
    Low,
    Medium,
    High,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Server {
    pub id: String,
    pub code: String,
    pub name: String,
    pub owner: String,
    pub people: Vec<String>,
    pub playing: u32,
    pub room: u32,
    pub ping: f64,
    pub signal: Option<Signal>,
}

impl Game {
    pub fn link(&self) -> String {
        format!("roblox://placeId={}", self.place)
    }
}

impl Server {
    fn read(json: &Json) -> Server {
        let name_of = |person: &Json| {
            let shown = person.get("displayName").text();
            let name = if shown.is_empty() {
                person.get("name").text()
            } else {
                shown
            };
            name.to_string()
        };
        Server {
            id: json.get("id").text().into(),
            code: json.get("accessCode").text().into(),
            name: json.get("name").text().into(),
            owner: name_of(json.get("owner")),
            people: json
                .get("players")
                .list()
                .iter()
                .map(name_of)
                .filter(|name| !name.is_empty())
                .collect(),
            playing: json.get("playing").number() as u32,
            room: json.get("maxPlayers").number() as u32,
            ping: json.get("ping").number(),
            signal: match json.get("pingSignalLevel").text() {
                "Low" => Some(Signal::Low),
                "Medium" => Some(Signal::Medium),
                "High" => Some(Signal::High),
                _ => None,
            },
        }
    }

    pub fn link(&self, place: u64) -> String {
        if self.code.is_empty() {
            format!("roblox://placeId={place}&gameInstanceId={}", self.id)
        } else {
            format!("roblox://placeId={place}&accessCode={}", self.code)
        }
    }
}

fn site() -> String {
    std::env::var("YX_GAMES").unwrap_or_else(|_| SITE.into())
}

fn ask(path: &str, more: &[Cookie]) -> Result<Json, String> {
    let url = site() + path;
    let known = unsafe { cookies::jar(cookies::shared()) }.matching(&url);
    ask_with(&url, known, more)
}

fn ask_with(url: &str, mut known: Vec<Cookie>, more: &[Cookie]) -> Result<Json, String> {
    for cookie in more.iter().filter(|cookie| cookie.fits(url)) {
        if known.iter().all(|other| other.name != cookie.name) {
            known.push(cookie.clone());
        }
    }
    let mut headers = vec![(
        "User-Agent".to_string(),
        concat!("yx/", env!("CARGO_PKG_VERSION")).to_string(),
    )];
    if !known.is_empty() {
        headers.push(("Cookie".into(), cookies::header(&known)));
    }
    let (head, body) = curl::get(url, headers, PATIENCE).map_err(|failure| match failure {
        Failure::Timeout => "Roblox did not answer in time.".to_string(),
        _ => "Roblox cannot be reached.".to_string(),
    })?;
    match head.status {
        200 => String::from_utf8(body)
            .ok()
            .and_then(|text| Json::read(&text))
            .ok_or_else(|| "Roblox gave an answer that makes no sense.".into()),
        401 => Err("Roblox shows this only when you are signed in.".into()),
        429 => Err("Roblox wants a short break before the next look.".into()),
        status => Err(format!("Roblox answered with error {status}.")),
    }
}

pub fn game(universe: u64) -> Result<Game, String> {
    let url = format!("{}/v1/games?universeIds={universe}", site());
    let answer = ask_with(&url, vec![], &[])?;
    match answer.get("data").list().first() {
        Some(game) if game.get("rootPlaceId").number() > 0.0 => Ok(Game {
            place: game.get("rootPlaceId").number() as u64,
            name: game.get("name").text().trim().into(),
        }),
        _ => Err("Roblox does not know this game.".into()),
    }
}

pub fn best_first(mut servers: Vec<Server>) -> Vec<Server> {
    servers.sort_by(|a, b| {
        b.signal
            .partial_cmp(&a.signal)
            .unwrap()
            .then(a.ping.total_cmp(&b.ping))
    });
    servers
}

pub fn servers(place: u64, kind: Kind, more: &[Cookie]) -> Result<Vec<Server>, String> {
    let (path, cursor) = match kind {
        Kind::Private => ("private-servers?", "exclusiveStartKeyCursor"),
        Kind::Friends => ("servers/Friend?limit=25", "cursor"),
        Kind::Public => (
            "servers/Public?sortOrder=Desc&excludeFullGames=true&limit=100",
            "cursor",
        ),
    };
    let path = format!("/v1/games/{place}/{path}");
    let mut answer = ask(&path, more)?;
    let mut servers = vec![];
    for page in 1.. {
        servers.extend(answer.get("data").list().iter().map(Server::read));
        let next = answer.get("nextPageCursor").text();
        if next.is_empty() || kind == Kind::Public || page == MOST_PAGES {
            break;
        }
        let mark = next.replace('+', "%2B").replace('=', "%3D");
        match ask(&format!("{path}&{cursor}={mark}"), more) {
            Ok(more) => answer = more,
            Err(_) => break,
        }
    }
    Ok(servers)
}

pub fn universe_of(page: &str) -> Option<u64> {
    let rest = page
        .split(['?', '#'])
        .next()?
        .trim_end_matches('/')
        .strip_prefix("https://www.roblox.com/games/")?;
    let (section, number) = rest.split_once('/')?;
    matches!(
        section,
        "servers-section" | "servers-section-preopen-create-vip"
    )
    .then(|| number.parse().ok())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_of_servers() {
        let site = "https://www.roblox.com/games/";
        for (page, universe) in [
            ("servers-section/123", Some(123)),
            ("servers-section/123?theme=dark#top", Some(123)),
            ("servers-section-preopen-create-vip/9/", Some(9)),
            ("store-section/123", None),
            ("123/name", None),
            ("servers-section/x", None),
        ] {
            assert_eq!(universe_of(&format!("{site}{page}")), universe, "{page}");
        }
        assert_eq!(
            universe_of("https://example.org/games/servers-section/1"),
            None
        );
    }

    #[test]
    fn servers_and_their_links() {
        let list = Json::read(
            r#"[{"id":null,"maxPlayers":12,"playing":0,"players":[],"name":"Mine",
                 "accessCode":"11-22","owner":{"name":"me","displayName":"Me"}},
                {"id":"aa-bb","maxPlayers":8,"playing":8,"ping":45,"pingSignalLevel":"High",
                 "players":[{"name":"friend","displayName":""},{}]}]"#,
        )
        .unwrap();
        let [private, public] = [0, 1].map(|i| Server::read(&list.list()[i]));
        assert_eq!(
            (private.name.as_str(), private.owner.as_str()),
            ("Mine", "Me")
        );
        assert_eq!(private.link(7), "roblox://placeId=7&accessCode=11-22");
        assert_eq!(public.link(7), "roblox://placeId=7&gameInstanceId=aa-bb");
        assert_eq!(public.people, ["friend"]);
        assert_eq!((public.ping, public.signal), (45.0, Some(Signal::High)));
    }

    #[test]
    fn good_connections_come_first() {
        use Signal::*;
        let list = [
            ("far", 40.0, Some(Low)),
            ("slow", 90.0, Some(High)),
            ("unknown", 10.0, None),
            ("fast", 30.0, Some(High)),
        ];
        let list = best_first(
            list.map(|(name, ping, signal)| Server {
                name: name.into(),
                ping,
                signal,
                ..Server::default()
            })
            .to_vec(),
        );
        let names: Vec<_> = list.iter().map(|server| server.name.as_str()).collect();
        assert_eq!(names, ["fast", "slow", "far", "unknown"]);
    }
}
