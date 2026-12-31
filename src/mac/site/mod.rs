mod address;
mod block;
mod game;
mod group;
mod people;
mod picture;
mod servers;
mod service;
mod things;
mod user;
mod view;

pub use address::Where;
pub use service::Service;
pub use view::{register, show};

use block::{Action, Block, Button, Head, Row, Shape, Tile, Tiles};

#[derive(Default)]
pub struct Found {
    pub blocks: Vec<Block>,
    pub next: Option<String>,
}

impl From<Vec<Block>> for Found {
    fn from(blocks: Vec<Block>) -> Found {
        Found { blocks, next: None }
    }
}

type Answer = Result<Found, String>;
type Loader = fn(&Where, &Service, &str) -> Answer;

fn loaders(page: &Where) -> &'static [Loader] {
    match page {
        Where::Profile(_) => &[
            user::head,
            user::friends,
            user::games,
            user::groups,
            user::favorites,
            user::badges,
        ],
        Where::People(..) => &[people::head, people::list],
        Where::Search(_) => &[people::search_head, people::search],
        Where::Inventory(..) => &[things::inventory_head, things::inventory],
        Where::Favorites(_) => &[things::favorites_head, things::favorites],
        Where::Game(_) => &[game::head, game::passes, game::badges],
        Where::Store(_) => &[game::head, things::passes],
        Where::Servers(_) => &[
            game::head,
            servers::private,
            servers::friends,
            servers::public,
        ],
        Where::Group(_) => &[group::head, group::games, group::roles],
        Where::Groups(_) => &[group::mine],
    }
}
