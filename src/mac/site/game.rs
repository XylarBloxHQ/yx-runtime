use super::picture::Kind;
use super::service::{day, short};
use super::things::{badge_tiles, passes_of};
use super::user::{section, title_with_more};
use super::*;
use crate::json::Json;
use crate::words::say;

const PREVIEW: usize = 6;

pub fn universe_of(page: &Where, service: &Service) -> Result<u64, String> {
    match page {
        Where::Store(universe) | Where::Servers(universe) => Ok(*universe),
        Where::Game(place) => {
            let path = format!("/universes/v1/places/{place}/universe");
            let universe = service.get_once("apis", &path)?;
            match universe.get("universeId").number() as u64 {
                0 => Err(say!("Roblox does not know this game.")),
                universe => Ok(universe),
            }
        }
        _ => Err(String::new()),
    }
}

pub fn game(page: &Where, service: &Service) -> Result<Json, String> {
    let universe = universe_of(page, service)?;
    let answer = service.get_once("games", &format!("/v1/games?universeIds={universe}"))?;
    let game = answer.get("data").list().first();
    game.filter(|game| game.get("rootPlaceId").number() > 0.0)
        .cloned()
        .ok_or_else(|| say!("Roblox does not know this game."))
}

pub fn place_of(game: &Json) -> u64 {
    game.get("rootPlaceId").number() as u64
}

fn tabs(game: &Json, now: &Where) -> Block {
    let universe = game.get("id").number() as u64;
    let choice = |label: String, page: Where| {
        let is_here = std::mem::discriminant(&page) == std::mem::discriminant(now);
        (label, Action::Go(page), is_here)
    };
    Block::Choices(vec![
        choice(say!("About"), Where::Game(place_of(game))),
        choice(say!("Servers"), Where::Servers(universe)),
        choice(say!("Store"), Where::Store(universe)),
    ])
}

fn creator_page(creator: &Json) -> Option<Where> {
    let id = creator.get("id").number() as u64;
    match creator.get("type").text() {
        _ if id == 0 => None,
        "Group" => Some(Where::Group(id)),
        _ => Some(Where::Profile(id)),
    }
}

fn liked(service: &Service, universe: u64) -> Option<u32> {
    let path = format!("/v1/games/votes?universeIds={universe}");
    let answer = service.get("games", &path).ok()?;
    let votes = answer.get("data").list().first()?;
    let [up, down] = ["upVotes", "downVotes"].map(|key| votes.get(key).number());
    (up + down > 0.0).then(|| (100.0 * up / (up + down)) as u32)
}

pub fn head(page: &Where, service: &Service, _: &str) -> Answer {
    let game = game(page, service)?;
    let universe = game.get("id").number() as u64;
    let creator = game.get("creator");
    let link = format!("roblox://placeId={}", place_of(&game));
    let play = Button::strong(say!("Play"), Action::Join(link));
    if !matches!(page, Where::Game(_)) {
        let row = Row {
            picture: Some((Kind::Game, universe)),
            title: game.get("name").text().trim().into(),
            about: say!("{} are playing", short(game.get("playing").number())),
            buttons: vec![play],
            ..Row::default()
        };
        return Ok(vec![Block::Row(row), tabs(&game, page)].into());
    }
    let mut numbers = vec![
        (short(game.get("playing").number()), say!("playing"), None),
        (short(game.get("visits").number()), say!("visits"), None),
    ];
    if let Some(percent) = liked(service, universe) {
        numbers.push((format!("{percent} %"), say!("like it"), None));
    }
    let mut buttons = vec![play];
    if let Some(page) = creator_page(creator) {
        buttons.push(Button::quiet(say!("Creator"), Action::Go(page)));
    }
    let head = Head {
        picture: Some((Kind::Wide, universe)),
        shape: Shape::Wide,
        title: game.get("name").text().trim().into(),
        under: say!("by {}", creator.get("name").text()),
        about: say!(
            "Up to {} players  ·  updated {}",
            game.get("maxPlayers").number(),
            day(game.get("updated").text())
        ),
        numbers,
        buttons,
    };
    let mut blocks = vec![Block::Head(head), tabs(&game, page)];
    let description = game.get("description").text().trim();
    if !description.is_empty() {
        blocks.push(Block::Text(description.into()));
    }
    Ok(blocks.into())
}

pub fn passes(page: &Where, service: &Service, _: &str) -> Answer {
    let universe = universe_of(page, service)?;
    let mut tiles = passes_of(service, universe)?;
    if tiles.is_empty() {
        return Ok(Found::default());
    }
    tiles.truncate(PREVIEW);
    let title = title_with_more(say!("Passes"), Where::Store(universe));
    Ok(vec![title, Block::Grid(Tiles::Things, tiles)].into())
}

pub fn badges(page: &Where, service: &Service, _: &str) -> Answer {
    let universe = universe_of(page, service)?;
    let path = format!("/v1/universes/{universe}/badges?limit=50&sortOrder=Asc");
    let json = service.get("badges", &path)?;
    let mut tiles = badge_tiles(&json);
    for (tile, badge) in tiles.iter_mut().zip(json.get("data").list()) {
        let count = badge.get("statistics").get("awardedCount").number();
        tile.about = say!("won {} times", short(count));
    }
    Ok(section(say!("Badges"), Tiles::Things, tiles))
}
