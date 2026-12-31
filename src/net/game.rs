use super::curl::{self, Failure};
use crate::json::Json;

const SITE: &str = "https://games.roblox.com";
const PATIENCE: f64 = 12.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Game {
    pub place: u64,
    pub name: String,
}

impl Game {
    pub fn link(&self) -> String {
        format!("roblox://placeId={}", self.place)
    }
}

pub fn site() -> String {
    std::env::var("YX_GAMES").unwrap_or_else(|_| SITE.into())
}

pub fn ask(url: &str, more_headers: Vec<(String, String)>) -> Result<Json, String> {
    let mut headers = vec![(
        "User-Agent".to_string(),
        concat!("yx/", env!("CARGO_PKG_VERSION")).to_string(),
    )];
    headers.extend(more_headers);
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
    let answer = ask(&url, vec![])?;
    match answer.get("data").list().first() {
        Some(game) if game.get("rootPlaceId").number() > 0.0 => Ok(Game {
            place: game.get("rootPlaceId").number() as u64,
            name: game.get("name").text().trim().into(),
        }),
        _ => Err("Roblox does not know this game.".into()),
    }
}
