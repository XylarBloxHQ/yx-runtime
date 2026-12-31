use super::block::Deed;
use super::picture::Kind;
use super::service::short;
use super::things::game_tiles;
use super::user::section;
use super::*;
use crate::json::Json;
use crate::words::say;

fn id_of(page: &Where) -> Result<u64, String> {
    match page {
        Where::Group(id) => Ok(*id),
        _ => Err(String::new()),
    }
}

fn roles_of(service: &Service, user: u64) -> Result<Json, String> {
    service.get_once("groups", &format!("/v1/users/{user}/groups/roles"))
}

pub fn tiles_of(service: &Service, user: u64) -> Result<Vec<Tile>, String> {
    let answer = roles_of(service, user)?;
    let tile = |entry: &Json| {
        let group = entry.get("group");
        let id = group.get("id").number() as u64;
        Tile {
            picture: (Kind::Group, id),
            title: group.get("name").text().into(),
            about: entry.get("role").get("name").text().into(),
            action: Action::Go(Where::Group(id)),
        }
    };
    Ok(answer.get("data").list().iter().map(tile).collect())
}

fn membership(service: &Service, group: u64) -> Option<bool> {
    let me = service.me().ok().filter(|me| *me != 0)?;
    let answer = roles_of(service, me).ok()?;
    let mut all = answer.get("data").list().iter();
    Some(all.any(|entry| entry.get("group").get("id").number() as u64 == group))
}

pub fn head(page: &Where, service: &Service, _: &str) -> Answer {
    let id = id_of(page)?;
    let group = service.get_once("groups", &format!("/v1/groups/{id}"))?;
    let owner = group.get("owner");
    let owner_name = user::shown_name(&Json::Map(vec![
        ("displayName".into(), owner.get("displayName").clone()),
        ("name".into(), owner.get("username").clone()),
    ]));
    let mut buttons = vec![];
    match membership(service, id) {
        Some(true) => buttons.push(Button::quiet(
            say!("Leave"),
            Action::Do(Deed::LeaveGroup(id)),
        )),
        Some(false) => buttons.push(Button::strong(
            say!("Join"),
            Action::Do(Deed::JoinGroup(id)),
        )),
        None => {}
    }
    let owner_id = owner.get("userId").number() as u64;
    if owner_id != 0 {
        let action = Action::Go(Where::Profile(owner_id));
        buttons.push(Button::quiet(say!("Owner"), action));
    }
    let forum = format!("{}#!/forums", page.address());
    buttons.push(Button::quiet(say!("Forum"), Action::Browser(forum)));
    let members = short(group.get("memberCount").number());
    let head = Head {
        picture: Some((Kind::Group, id)),
        title: group.get("name").text().into(),
        under: if owner_name.is_empty() {
            String::new()
        } else {
            say!("by {}", owner_name)
        },
        numbers: vec![(members, say!("members"), None)],
        buttons,
        ..Head::default()
    };
    let mut blocks = vec![Block::Head(head)];
    let shout = group.get("shout").get("body").text().trim();
    for text in [shout, group.get("description").text().trim()] {
        if !text.is_empty() {
            blocks.push(Block::Text(text.into()));
        }
    }
    Ok(blocks.into())
}

pub fn games(page: &Where, service: &Service, _: &str) -> Answer {
    let id = id_of(page)?;
    let path = format!("/v2/groups/{id}/gamesV2?accessFilter=2&limit=50&sortOrder=Desc");
    let tiles = game_tiles(&service.get("games", &path)?);
    Ok(section(say!("Games"), Tiles::Games, tiles))
}

pub fn roles(page: &Where, service: &Service, _: &str) -> Answer {
    let id = id_of(page)?;
    let json = service.get("groups", &format!("/v1/groups/{id}/roles"))?;
    let mut blocks = vec![];
    for role in json.get("roles").list().iter().rev() {
        let count = role.get("memberCount").number();
        if role.get("rank").number() > 0.0 && count > 0.0 {
            blocks.push(Block::Row(Row {
                title: role.get("name").text().into(),
                about: say!("Members: {}", short(count)),
                ..Row::default()
            }));
        }
    }
    if !blocks.is_empty() {
        blocks.insert(0, Block::Title(say!("Roles"), None));
    }
    Ok(blocks.into())
}

pub fn mine(page: &Where, service: &Service, _: &str) -> Answer {
    let id = user::id_of(page, service)?;
    let tiles = tiles_of(service, id)?;
    let title = Block::Title(say!("Your communities"), None);
    if tiles.is_empty() {
        let note = Block::Note(say!("Nothing here yet."));
        return Ok(vec![title, note].into());
    }
    Ok(vec![title, Block::Grid(Tiles::Things, tiles)].into())
}
