use std::cell::RefCell;

use super::*;
use crate::mac::appkit::{app, desk};
use crate::mac::dispatch::on_main;
use crate::mac::graphics::pen::{mix, Pen, BACK, DARK, FULL, LINE, SOFT, TEXT};
use crate::mac::graphics::{cg, Point, Rect};
use crate::mac::net::games::{self, Game, Kind, Server};
use crate::msg;

const WIDEST: f64 = 860.0;
const MARGIN: f64 = 24.0;
const HEAD: f64 = 88.0;
const ROW: f64 = 62.0;
const GAP: f64 = 8.0;
const TITLE: f64 = 44.0;
const NOTE: f64 = 34.0;
const WHEEL_STEP: f64 = 70.0;

const RESIZES_WITH_PARENT: usize = 2 | 16;
const WATCH_MOUSE: usize = 1 | 2 | 0x80 | 0x200;

const KINDS: [(Kind, &str); 3] = [
    (Kind::Private, "Private servers"),
    (Kind::Friends, "Servers with your friends"),
    (Kind::Public, "Public servers"),
];

mod key {
    pub const ESCAPE: u16 = 53;
    pub const HOME: u16 = 115;
    pub const PAGE_UP: u16 = 116;
    pub const END: u16 = 119;
    pub const PAGE_DOWN: u16 = 121;
    pub const DOWN: u16 = 125;
    pub const UP: u16 = 126;
}

#[derive(Clone, Default, PartialEq)]
enum Part {
    #[default]
    Waiting,
    Failed(String),
    Found(Vec<Server>),
}

#[derive(Clone, Copy, PartialEq)]
enum Spot {
    Again,
    Browser,
    Join(usize, usize),
}

enum Item {
    Title(&'static str),
    Note(String),
    Row(usize, usize),
}

#[derive(Default)]
struct Page {
    address: String,
    universe: u64,
    game: Option<Game>,
    parts: [Part; 3],
    round: usize,
    scroll: f64,
    mouse: Option<(f64, f64)>,
    pressed: Option<Spot>,
}

#[derive(Default)]
pub struct List(RefCell<Page>);

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect { x, y, w, h }
}

fn inside(place: Rect, (x, y): (f64, f64)) -> bool {
    x >= place.x && y >= place.y && x < place.x + place.w && y < place.y + place.h
}

impl Page {
    fn items(&self) -> Vec<(f64, Item)> {
        let mut y = HEAD;
        let mut items = vec![];
        let mut add = |height: f64, item: Item| {
            items.push((y, item));
            y += height;
        };
        for (index, (kind, title)) in KINDS.iter().enumerate() {
            let part = &self.parts[index];
            let nothing = match (part, kind) {
                (Part::Found(list), _) if !list.is_empty() => None,
                (_, Kind::Friends) => continue,
                (Part::Waiting, _) => Some("Looking…"),
                (Part::Failed(reason), _) => Some(reason.as_str()),
                (_, Kind::Private) => {
                    Some("You have none in this game yet. Open it in your browser to make one.")
                }
                _ => Some("Nobody plays this at the moment."),
            };
            add(TITLE, Item::Title(title));
            if let Some(text) = nothing {
                add(NOTE, Item::Note(text.into()));
            }
            if let Part::Found(list) = part {
                for row in 0..list.len() {
                    add(ROW + GAP, Item::Row(index, row));
                }
            }
        }
        items
    }

    fn height(&self) -> f64 {
        let end = self.items().last().map_or(HEAD, |(y, item)| {
            y + match item {
                Item::Title(_) => TITLE,
                Item::Note(_) => NOTE,
                Item::Row(..) => ROW + GAP,
            }
        });
        end + MARGIN
    }

    fn column(width: f64) -> (f64, f64) {
        let wide = (width - 2.0 * MARGIN).clamp(0.0, WIDEST);
        ((width - wide) / 2.0, wide)
    }

    fn button(&self, spot: Spot, width: f64) -> Rect {
        let (left, wide) = Page::column(width);
        let right = left + wide;
        match spot {
            Spot::Browser => rect(right - 142.0, 30.0 - self.scroll, 142.0, 34.0),
            Spot::Again => rect(right - 142.0 - 8.0 - 96.0, 30.0 - self.scroll, 96.0, 34.0),
            Spot::Join(part, row) => {
                let y = self
                    .items()
                    .iter()
                    .find(|(_, item)| matches!(item, Item::Row(p, r) if (*p, *r) == (part, row)))
                    .map_or(-1000.0, |(y, _)| *y);
                rect(right - 92.0, y - self.scroll + 14.0, 78.0, 34.0)
            }
        }
    }

    fn spot(&self, at: (f64, f64), width: f64) -> Option<Spot> {
        let rows = self.items().into_iter().filter_map(|(_, item)| match item {
            Item::Row(part, row) => Some(Spot::Join(part, row)),
            _ => None,
        });
        [Spot::Again, Spot::Browser]
            .into_iter()
            .chain(rows)
            .find(|spot| inside(self.button(*spot, width), at))
    }

    fn scroll_by(&mut self, step: f64, height: f64) {
        let most = (self.height() - height).max(0.0);
        self.scroll = (self.scroll + step).clamp(0.0, most);
    }

    fn server(&self, part: usize, row: usize) -> Option<&Server> {
        match &self.parts[part] {
            Part::Found(list) => list.get(row),
            _ => None,
        }
    }

    fn draw(&self, pen: &mut Pen, width: f64, height: f64) {
        pen.fill(rect(0.0, 0.0, width, height), 0.0, BACK);
        let (left, wide) = Page::column(width);
        let name = self.game.as_ref().map_or("", |game| &game.name);
        let name = pen.fitted(21.0, true, name, wide - 270.0);
        pen.text(left, 54.0 - self.scroll, 0.0, 21.0, true, &name, FULL);
        self.draw_button(pen, Spot::Again, width, "Look again", false);
        self.draw_button(pen, Spot::Browser, width, "Open in browser", false);

        for (y, item) in self.items() {
            let y = y - self.scroll;
            if y > height || y + ROW + GAP < 0.0 {
                continue;
            }
            match item {
                Item::Title(title) => pen.text(left, y + 29.0, 0.0, 15.0, true, title, TEXT),
                Item::Note(note) => {
                    let note = pen.fitted(13.0, false, &note, wide);
                    pen.text(left, y + 14.0, 0.0, 13.0, false, &note, SOFT)
                }
                Item::Row(part, row) => {
                    let Some(server) = self.server(part, row) else {
                        continue;
                    };
                    pen.fill(rect(left, y, wide, ROW), 12.0, DARK);
                    let (title, about) = describe(server, KINDS[part].0);
                    let room = wide - 130.0;
                    let title = pen.fitted(15.0, true, &title, room);
                    let about = pen.fitted(13.0, false, &about, room);
                    pen.text(left + 18.0, y + 27.0, 0.0, 15.0, true, &title, TEXT);
                    pen.text(left + 18.0, y + 46.0, 0.0, 13.0, false, &about, SOFT);
                    self.draw_button(pen, Spot::Join(part, row), width, "Join", true);
                }
            }
        }
    }

    fn draw_button(&self, pen: &mut Pen, spot: Spot, width: f64, label: &str, strong: bool) {
        let place = self.button(spot, width);
        let over = self.mouse.is_some_and(|at| inside(place, at));
        let held = over && self.pressed == Some(spot);
        let (back, text) = match (strong, over) {
            (true, _) if held => (mix(FULL, BACK, 0.4), BACK),
            (true, true) => (mix(FULL, BACK, 0.15), BACK),
            (true, false) => (FULL, BACK),
            (false, _) if held => (mix(LINE, FULL, 0.3), FULL),
            (false, true) => (mix(LINE, FULL, 0.15), FULL),
            (false, false) => (LINE, TEXT),
        };
        pen.fill(place, place.h / 2.0, back);
        let (x, y) = (place.x + place.w / 2.0, place.y + 22.0);
        pen.text(x, y, 0.5, 13.0, true, label, text);
    }
}

fn describe(server: &Server, kind: Kind) -> (String, String) {
    let players = match (server.playing, server.room) {
        (0, _) => "empty".to_string(),
        (playing, room) => format!("{playing} of {room} players"),
    };
    let distance = match server.signal {
        Some(games::Signal::High) => "good connection".to_string(),
        Some(games::Signal::Medium) => "fair connection".to_string(),
        Some(games::Signal::Low) => "weak connection".to_string(),
        None if server.ping > 0.0 => format!("{:.0} ms average ping", server.ping),
        None => String::new(),
    };
    let join = |parts: &[&str]| {
        parts
            .iter()
            .filter(|part| !part.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join("  ·  ")
    };
    let people = server.people.join(", ");
    match kind {
        Kind::Private => {
            let owner = if server.owner.is_empty() {
                String::new()
            } else {
                format!("by {}", server.owner)
            };
            (server.name.clone(), join(&[&owner, &players, &people]))
        }
        Kind::Friends if !people.is_empty() => (people, join(&[&players, &distance])),
        _ => (players, distance),
    }
}

unsafe fn page(me: Id) -> std::cell::RefMut<'static, Page> {
    let list: &'static List = &*(ivars::<List>(me) as *const List);
    list.0.borrow_mut()
}

unsafe fn redraw(me: Id) {
    msg!(me, "setNeedsDisplay:", (i8) -> (), 1);
}

unsafe fn size(me: Id) -> (f64, f64) {
    let bounds = msg!(me, "bounds", () -> Rect);
    (bounds.w, bounds.h)
}

fn later(me: Id, round: usize, change: impl FnOnce(&mut Page) + Send + 'static) {
    on_main(move || unsafe {
        if page(me).round == round {
            change(&mut page(me));
            redraw(me);
        }
        objc_release(me);
    });
}

fn best_first(mut servers: Vec<Server>) -> Vec<Server> {
    servers.sort_by(|a, b| {
        b.signal
            .partial_cmp(&a.signal)
            .unwrap()
            .then(a.ping.total_cmp(&b.ping))
    });
    servers
}

unsafe fn look(me: Id) {
    let (universe, round) = {
        let mut page = page(me);
        page.round += 1;
        page.parts = Default::default();
        page.scroll = 0.0;
        (page.universe, page.round)
    };
    redraw(me);
    objc_retain(me);
    std::thread::spawn(move || {
        let game = match games::game(universe) {
            Ok(game) => game,
            Err(reason) => {
                return later(me, round, move |page| {
                    page.parts = std::array::from_fn(|_| Part::Failed(reason.clone()));
                })
            }
        };
        for (index, (kind, _)) in KINDS.into_iter().enumerate() {
            objc_retain(me);
            std::thread::spawn(move || {
                let part = match games::servers(game.place, kind) {
                    Ok(list) if kind == Kind::Private => Part::Found(list),
                    Ok(list) => Part::Found(best_first(list)),
                    Err(reason) => Part::Failed(reason),
                };
                later(me, round, move |page| page.parts[index] = part);
            });
        }
        later(me, round, move |page| page.game = Some(game));
    });
}

unsafe fn activate(me: Id, spot: Spot) {
    match spot {
        Spot::Again => look(me),
        Spot::Browser => {
            let address = {
                let page = page(me);
                page.game.as_ref().map_or(page.address.clone(), |game| {
                    format!(
                        "https://www.roblox.com/games/{}/#!/game-instances",
                        game.place
                    )
                })
            };
            desk::open(&address);
        }
        Spot::Join(part, row) => {
            let link = {
                let page = page(me);
                let place = page.game.as_ref().map(|game| game.place);
                place
                    .zip(page.server(part, row))
                    .map(|(place, server)| server.link(place))
            };
            if let Some(link) = link {
                eprintln!("yx: joining a server from the list");
                on_main(move || app::again(&link, ""));
            }
        }
    }
}

pub unsafe fn show(parent: Id, universe: u64, address: &str) -> Id {
    let view = objc_autorelease(msg!(
        msg!(class("__YXServers"), "alloc", () -> Id),
        "initWithFrame:",
        (Rect) -> Id,
        msg!(parent, "bounds", () -> Rect)
    ));
    msg!(view, "setAutoresizingMask:", (usize) -> (), RESIZES_WITH_PARENT);
    let area = objc_autorelease(msg!(
        msg!(class("NSTrackingArea"), "alloc", () -> Id),
        "initWithRect:options:owner:userInfo:",
        (Rect, usize, Id, Id) -> Id,
        msg!(view, "bounds", () -> Rect),
        WATCH_MOUSE,
        view,
        0
    ));
    msg!(view, "addTrackingArea:", (Id) -> (), area);
    {
        let mut page = page(view);
        page.universe = universe;
        page.address = address.into();
    }
    msg!(parent, "addSubview:", (Id) -> (), view);
    look(view);
    view
}

unsafe fn mouse(me: Id, event: Id) -> (f64, f64) {
    let at = msg!(event, "locationInWindow", () -> Point);
    let at = msg!(me, "convertPoint:fromView:", (Point, Id) -> Point, at, 0);
    (at.x, at.y)
}

unsafe fn hover(me: Id, at: Option<(f64, f64)>) -> Option<Spot> {
    let width = size(me).0;
    let (before, now) = {
        let mut page = page(me);
        let before = page.mouse.and_then(|at| page.spot(at, width));
        page.mouse = at;
        (before, at.and_then(|at| page.spot(at, width)))
    };
    if before != now {
        let cursors = class("NSCursor");
        let cursor = if now.is_some() {
            msg!(cursors, "pointingHandCursor", () -> Id)
        } else {
            msg!(cursors, "arrowCursor", () -> Id)
        };
        msg!(cursor, "set", () -> ());
        redraw(me);
    }
    now
}

unsafe fn scroll(me: Id, step: f64) {
    let height = size(me).1;
    page(me).scroll_by(step, height);
    redraw(me);
}

crate::classes! {
    class __YXServers: NSView [List] {
        - "isFlipped" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        - "isOpaque" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        - "acceptsFirstResponder" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        - "acceptsFirstMouse:" "c@:@"
        fn(me: Id, s: Sel, e: Id) -> bool {
            true
        }

        - "drawRect:" "v@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Rect) {
            let context = crate::mac::appkit::view::target();
            let (width, height) = size(me);
            let page = page(me);
            cg::with(context, |state, canvas| {
                let corner = state.matrix.apply(Point { x: 0.0, y: 0.0 });
                let mut pen = Pen::inside(canvas, state.clone(), state.matrix.scale(), corner);
                page.draw(&mut pen, width, height);
            });
        }

        - "mouseMoved:" "v@:@"
        fn(me: Id, s: Sel, e: Id) {
            hover(me, Some(mouse(me, e)));
        }

        - "mouseDragged:" "v@:@"
        fn(me: Id, s: Sel, e: Id) {
            hover(me, Some(mouse(me, e)));
        }

        - "mouseEntered:" "v@:@"
        fn(me: Id, s: Sel, e: Id) {
            hover(me, Some(mouse(me, e)));
        }

        - "mouseExited:" "v@:@"
        fn(me: Id, s: Sel, e: Id) {
            hover(me, None);
        }

        - "mouseDown:" "v@:@"
        fn(me: Id, s: Sel, e: Id) {
            let spot = hover(me, Some(mouse(me, e)));
            page(me).pressed = spot;
            redraw(me);
        }

        - "mouseUp:" "v@:@"
        fn(me: Id, s: Sel, e: Id) {
            let spot = hover(me, Some(mouse(me, e)));
            let pressed = page(me).pressed.take();
            redraw(me);
            if let Some(spot) = spot.filter(|spot| Some(*spot) == pressed) {
                activate(me, spot);
            }
        }

        - "scrollWheel:" "v@:@"
        fn(me: Id, s: Sel, e: Id) {
            let step = msg!(e, "scrollingDeltaY", () -> f64);
            let precise = msg!(e, "hasPreciseScrollingDeltas", () -> i8) != 0;
            scroll(me, if precise { -step } else { -step * WHEEL_STEP });
        }

        - "keyDown:" "v@:@"
        fn(me: Id, s: Sel, e: Id) {
            let page = size(me).1 - ROW;
            match msg!(e, "keyCode", () -> u16) {
                key::ESCAPE => super::web::close_around(me),
                key::UP => scroll(me, -WHEEL_STEP),
                key::DOWN => scroll(me, WHEEL_STEP),
                key::PAGE_UP => scroll(me, -page),
                key::PAGE_DOWN => scroll(me, page),
                key::HOME => scroll(me, f64::MIN),
                key::END => scroll(me, f64::MAX),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(name: &str, ping: f64, signal: Option<games::Signal>) -> Server {
        Server {
            name: name.into(),
            playing: 3,
            room: 12,
            ping,
            signal,
            ..Server::default()
        }
    }

    #[test]
    fn buttons_sit_on_their_rows_and_scroll_with_them() {
        let mut page = Page {
            parts: [
                Part::Found(vec![server("a", 0.0, None), server("b", 0.0, None)]),
                Part::Found(vec![]),
                Part::Found((0..30).map(|_| server("", 50.0, None)).collect()),
            ],
            ..Page::default()
        };
        let middle = |place: Rect| (place.x + place.w / 2.0, place.y + place.h / 2.0);
        for spot in [
            Spot::Again,
            Spot::Browser,
            Spot::Join(0, 1),
            Spot::Join(2, 4),
        ] {
            let at = middle(page.button(spot, 700.0));
            assert!(page.spot(at, 700.0) == Some(spot));
        }
        let before = page.button(Spot::Join(2, 4), 700.0).y;
        page.scroll_by(100.0, 500.0);
        assert_eq!(page.button(Spot::Join(2, 4), 700.0).y, before - 100.0);
        page.scroll_by(f64::MAX, 500.0);
        assert_eq!(page.scroll, page.height() - 500.0);
        page.scroll_by(f64::MIN, 500.0);
        assert_eq!(page.scroll, 0.0);
    }

    #[test]
    fn the_nearest_servers_come_first() {
        use games::Signal::*;
        let list = best_first(vec![
            server("far", 40.0, Some(Low)),
            server("slow", 90.0, Some(High)),
            server("unknown", 10.0, None),
            server("fast", 30.0, Some(High)),
        ]);
        let names: Vec<_> = list.iter().map(|server| server.name.as_str()).collect();
        assert_eq!(names, ["fast", "slow", "far", "unknown"]);
    }

    #[test]
    fn rows_say_who_and_how_far() {
        let mut private = server("Mine", 0.0, None);
        private.owner = "Me".into();
        let (title, about) = describe(&private, Kind::Private);
        assert_eq!(
            (title.as_str(), about.as_str()),
            ("Mine", "by Me  ·  3 of 12 players")
        );
        let near = server("", 31.0, Some(games::Signal::High));
        assert_eq!(describe(&near, Kind::Public).1, "good connection");
        assert_eq!(
            describe(&server("", 31.0, None), Kind::Public).1,
            "31 ms average ping"
        );
    }
}
