use std::f64::consts::TAU;

use super::board::{Act, Board, View};
use super::settings::{Rate, Settings, Start};
use super::system::pane;
use super::tune::Mode;
use super::wall::{Mood, Wall, STEP};
use crate::graphics::draw::{Canvas, Path};
use crate::graphics::pen::{mix, Pen, BACK, DARK, FULL, LINE, SOFT, TEXT};
use crate::graphics::{Point, Rect};

#[cfg(test)]
mod pictures;

const WIDTH: f64 = 720.0;
const HEIGHT: f64 = 676.0;
const PANEL_X: f64 = 410.0;
const PANEL_WIDTH: f64 = 270.0;
const LAST_GAME: f64 = 44.0;
const SECOND_BAR: f64 = 44.0;
const ROW: f64 = 36.0;
const BLOCKS: (f64, f64) = (40.0, 54.0);
const TEXT_BELOW_THE_BLOCKS: f64 = 514.0;

const SECONDS_UNTIL_REST: f64 = 20.0;
const ON_MACOS: bool = cfg!(target_os = "macos");

mod key {
    pub const RETURN: u16 = 0x24;
    pub const TAB: u16 = 0x30;
    pub const SPACE: u16 = 0x31;
    pub const ESCAPE: u16 = 0x35;
    pub const ENTER: u16 = 0x4c;
    pub const LEFT: u16 = 0x7b;
    pub const RIGHT: u16 = 0x7c;
    pub const DOWN: u16 = 0x7d;
    pub const UP: u16 = 0x7e;
}

pub enum Input {
    Close,
    Redraw,
    Leave,
    Move(f64, f64),
    Button(bool, f64, f64),
    Key(u16, bool),
    #[cfg(target_os = "macos")]
    Link(String),
}

#[derive(Clone, Copy)]
pub struct Size {
    pub wide: i32,
    pub high: i32,
    pub scale: f64,
}

impl Size {
    fn in_points(self) -> (f64, f64) {
        (self.wide as f64 / self.scale, self.high as f64 / self.scale)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Spot {
    Play,
    LastGame,
    Quality,
    Balanced,
    Fps,
    FarView,
    ShortView,
    Metal,
    OpenGl,
    Unlimited,
    Limited,
    AnyServer,
    NearServer,
    InWindow,
    InVr,
    OpensLauncher,
    OpensRoblox,
    OpensBoth,
    Links,
    Close,
}

const MODES: [Spot; 3] = [Spot::Quality, Spot::Balanced, Spot::Fps];
const VIEWS: [Spot; 2] = [Spot::FarView, Spot::ShortView];
const OPENS: [Spot; 3] = [Spot::OpensLauncher, Spot::OpensRoblox, Spot::OpensBoth];
type Row = (&'static str, &'static [Spot]);
const GRAPHICS: Row = ("Graphics", &[Spot::Metal, Spot::OpenGl]);
const FRAME_RATE: Row = ("Frame rate", &[Spot::Unlimited, Spot::Limited]);
const SERVERS: Row = ("Servers", &[Spot::AnyServer, Spot::NearServer]);
const PLAY_IN: Row = ("Play in", &[Spot::InWindow, Spot::InVr]);
const YX_OPENS: Row = ("yx opens", &OPENS);
const ROWS: &[Row] = if ON_MACOS {
    &[FRAME_RATE, YX_OPENS]
} else {
    &[GRAPHICS, FRAME_RATE, SERVERS, PLAY_IN, YX_OPENS]
};
const GROUPS_ABOVE: [&[Spot]; 4] = [&[Spot::Play], &[Spot::LastGame], &MODES, &VIEWS];
const LIMITS: [Rate; 8] = [
    Rate::Screen,
    Rate::Most(60),
    Rate::Most(90),
    Rate::Most(120),
    Rate::Most(144),
    Rate::Most(165),
    Rate::Most(240),
    Rate::Most(360),
];

fn mode_of(spot: Spot) -> Option<Mode> {
    match spot {
        Spot::Quality => Some(Mode::Quality),
        Spot::Balanced => Some(Mode::Balanced),
        Spot::Fps => Some(Mode::Fps),
        _ => None,
    }
}

fn start_of(spot: Spot) -> Start {
    match spot {
        Spot::OpensRoblox => Start::Roblox,
        Spot::OpensBoth => Start::Both,
        _ => Start::Launcher,
    }
}

fn limit_after(rate: Rate) -> Rate {
    let index = LIMITS.iter().position(|limit| *limit == rate);
    LIMITS[index.map_or(0, |index| (index + 1) % LIMITS.len())]
}

fn chosen(spot: Spot, settings: &Settings) -> bool {
    match spot {
        Spot::Quality | Spot::Balanced | Spot::Fps => settings.mode == mode_of(spot),
        Spot::FarView => settings.far_view,
        Spot::ShortView => !settings.far_view,
        Spot::Metal => !settings.opengl,
        Spot::OpenGl => settings.opengl,
        Spot::Unlimited => settings.rate == Rate::Unlimited,
        Spot::Limited => settings.rate != Rate::Unlimited,
        Spot::AnyServer => !settings.near_servers,
        Spot::NearServer => settings.near_servers,
        Spot::InWindow => !settings.vr,
        Spot::InVr => settings.vr,
        Spot::OpensLauncher | Spot::OpensRoblox | Spot::OpensBoth => {
            settings.start == start_of(spot)
        }
        Spot::Links => settings.links,
        Spot::Play | Spot::LastGame | Spot::Close => false,
    }
}

fn groups() -> Vec<&'static [Spot]> {
    let rows = ROWS.iter().map(|(_, options)| *options);
    let links: &[Spot] = &[Spot::Links];
    GROUPS_ABOVE
        .into_iter()
        .chain(rows)
        .chain([links])
        .collect()
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect { x, y, w, h }
}

fn grown(r: Rect, by: f64) -> Rect {
    rect(r.x - by, r.y - by, r.w + 2.0 * by, r.h + 2.0 * by)
}

fn contains(r: Rect, x: f64, y: f64) -> bool {
    x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h
}

fn grey(level: f64) -> u32 {
    0xff00_0000 | (level * 255.0).round() as u32 * 0x01_0101
}

struct Layout {
    x: f64,
    y: f64,
    right: f64,
    last_game: f64,
    open: f64,
}

impl Layout {
    fn new(width: f64, height: f64, bars: &Bars) -> Layout {
        let on_grid = |v: f64| (v / STEP).floor() * STEP;
        let x = if width < WIDTH {
            width - WIDTH
        } else {
            (width - WIDTH) / 2.0
        };
        let y = ((height - HEIGHT) / 2.0).max(0.0);
        Layout {
            x: on_grid(x),
            y: on_grid(y),
            right: width,
            last_game: bars.last_game,
            open: bars.open,
        }
    }

    fn panel(&self) -> f64 {
        self.x + PANEL_X
    }

    fn below_the_buttons(&self, y: f64) -> f64 {
        self.y + y + LAST_GAME * self.last_game
    }

    fn below_the_bars(&self, y: f64) -> f64 {
        self.below_the_buttons(y) + SECOND_BAR * self.open
    }

    fn row(&self, index: usize) -> f64 {
        self.below_the_bars(326.0 + ROW * index as f64)
    }

    fn bar(&self, spots: &[Spot]) -> Rect {
        let y = if spots == VIEWS { 284.0 } else { 240.0 };
        rect(self.panel(), self.below_the_buttons(y), PANEL_WIDTH, 36.0)
    }

    fn part(&self, spots: &[Spot], index: f64) -> Rect {
        let bar = self.bar(spots);
        let wide = bar.w / spots.len() as f64;
        rect(bar.x + index * wide, bar.y, wide, bar.h)
    }

    fn place(&self, spot: Spot) -> Rect {
        let x = self.panel();
        let index = |spots: &[Spot]| spots.iter().position(|other| *other == spot);
        if let Some(index) = index(&MODES) {
            return self.part(&MODES, index as f64);
        }
        if let Some(index) = index(&VIEWS) {
            return if self.open > 0.9 {
                self.part(&VIEWS, index as f64)
            } else {
                rect(x, self.y, 0.0, 0.0)
            };
        }
        for (row, (_, options)) in ROWS.iter().enumerate() {
            if let Some(column) = index(options) {
                let wide = if options.len() > 2 { 66.0 } else { 80.0 };
                let left = x + PANEL_WIDTH - wide * (options.len() - column) as f64;
                return rect(left, self.row(row) + 4.0, wide, 28.0);
            }
        }
        match spot {
            Spot::Play => rect(x, self.y + 170.0, PANEL_WIDTH, 52.0),
            Spot::LastGame if self.last_game < 0.9 => rect(x, self.y, 0.0, 0.0),
            Spot::LastGame => rect(x, self.y + 233.0, PANEL_WIDTH, 36.0),
            Spot::Close if ON_MACOS => rect(x, self.y, 0.0, 0.0),
            Spot::Close => rect(self.right - 44.0, 12.0, 32.0, 32.0),
            _ => rect(x, self.row(ROWS.len()), PANEL_WIDTH, ROW),
        }
    }

    fn switch(&self) -> Rect {
        let row = self.place(Spot::Links);
        rect(row.x + row.w - 44.0, row.y + 6.0, 44.0, 24.0)
    }

    fn spot(&self, x: f64, y: f64) -> Option<Spot> {
        groups()
            .into_iter()
            .flatten()
            .chain(&[Spot::Close])
            .copied()
            .find(|spot| contains(self.place(*spot), x, y))
    }
}

#[derive(Clone, Copy, Default)]
struct Bars {
    lit: f64,
    mode: f64,
    open: f64,
    view: f64,
    last_game: f64,
}

impl Bars {
    fn goal(board: &Board, now: &Bars) -> Bars {
        let settings = &board.settings();
        let index = |spots: &[Spot]| spots.iter().position(|spot| chosen(*spot, settings));
        let mode = index(&MODES).map(|index| index as f64);
        Bars {
            lit: mode.is_some() as u32 as f64,
            mode: mode.unwrap_or(now.mode),
            open: (settings.mode == Some(Mode::Fps)) as u32 as f64,
            view: index(&VIEWS).unwrap_or(0) as f64,
            last_game: board.past().game.is_some() as u32 as f64,
        }
    }

    fn values(&mut self) -> [&mut f64; 5] {
        [
            &mut self.lit,
            &mut self.mode,
            &mut self.open,
            &mut self.view,
            &mut self.last_game,
        ]
    }
}

struct Window {
    board: &'static Board,
    hovered: Option<Spot>,
    pressed: Option<Spot>,
    focused: Option<usize>,
    mouse: Option<(f64, f64)>,
    last_input: f64,

    still: bool,
    mood: Mood,
    pace: f64,
    push: f64,
    turn: f64,
    bars: Bars,
    sliding: bool,
    last_frame: f64,

    dirty: bool,
    pixels: Vec<u32>,
    wall: Wall,
    lit: Vec<u8>,
}

impl Window {
    fn new(board: &'static Board) -> Window {
        let now = pane::now();
        let bars = Bars::goal(board, &Bars::default());
        Window {
            board,
            hovered: None,
            pressed: None,
            focused: None,
            mouse: None,
            last_input: now,
            still: std::env::var_os("YX_STILL").is_some(),
            mood: Mood::default(),
            pace: 1.0,
            push: 0.0,
            turn: 0.0,
            bars,
            sliding: false,
            last_frame: now,
            dirty: true,
            pixels: vec![],
            wall: Wall::new(0, 0),
            lit: vec![],
        }
    }

    fn busy(&self) -> bool {
        matches!(self.board.look().0, View::Busy(..))
    }

    fn usable(&self, spot: Spot) -> bool {
        !matches!(spot, Spot::Play | Spot::LastGame) || !self.busy()
    }

    fn awake(&self) -> bool {
        let quiet = pane::now() - self.last_input;
        let playing = self.board.look().0 == View::Playing;
        self.busy() || !playing && quiet < SECONDS_UNTIL_REST
    }

    fn moves(&self) -> bool {
        let quiet = pane::now() - self.last_input;
        !self.still && (self.awake() || self.pace > 0.004 || quiet < 2.0)
    }

    fn layout(&self, width: f64, height: f64) -> Layout {
        Layout::new(width, height, &self.bars)
    }

    fn slide(&mut self, passed: f64) {
        let mut goal = Bars::goal(self.board, &self.bars);
        if self.bars.lit < 0.01 {
            self.bars.mode = goal.mode;
        }
        self.sliding = false;
        for (value, goal) in self.bars.values().into_iter().zip(goal.values()) {
            *value += (*goal - *value) * (1.0 - (-passed * 14.0).exp());
            if self.still || (*goal - *value).abs() < 0.004 {
                *value = *goal;
            } else {
                self.sliding = true;
            }
        }
    }

    fn animate(&mut self, width: f64, height: f64) {
        let now = pane::now();
        let passed = (now - self.last_frame).clamp(0.0, 0.05);
        self.last_frame = now;
        let sliding = self.sliding;
        self.slide(passed);
        self.dirty |= sliding || self.sliding;
        if self.still {
            self.mood.time = 9.0;
            return;
        }
        let approach = |value: &mut f64, goal: f64, speed: f64| {
            *value += (goal - *value) * (1.0 - (-passed * speed).exp());
        };

        let (busy, awake) = (self.busy(), self.awake());
        let mood = &mut self.mood;
        approach(&mut self.pace, if awake { 1.0 } else { 0.0 }, 3.0);
        mood.time += passed * self.pace;

        let (x, y) = self.mouse.map_or((0.0, 0.0), |(x, y)| {
            (x / width * 2.0 - 1.0, y / height * 2.0 - 1.0)
        });
        approach(&mut mood.x, x, 5.0);
        approach(&mut mood.y, y, 5.0);

        let play = Some(Spot::Play);
        let focused = self.focused.map(|group| groups()[group][0]);
        let open = if busy {
            0.75
        } else if self.pressed == play {
            -0.08
        } else if self.hovered == play || focused == play {
            0.5
        } else {
            0.0
        };
        self.push += ((open - mood.open) * 190.0 - self.push * 16.0) * passed;
        mood.open += self.push * passed;

        approach(&mut self.turn, if busy { 2.6 } else { 0.0 }, 2.0);
        mood.spin += self.turn * passed;
        if !busy {
            let upright = (mood.spin / TAU).round() * TAU;
            approach(&mut mood.spin, upright, 2.5);
        }
    }

    fn draw(&mut self) -> bool {
        let Some(size) = pane::size().filter(|size| size.wide > 0 && size.high > 0) else {
            return true;
        };
        let (width, height) = size.in_points();
        self.animate(width, height);
        self.paint(size);
        pane::show(&self.pixels, size)
    }

    fn paint(&mut self, size: Size) {
        let (width, height) = size.in_points();
        let (wide, high) = (size.wide, size.high);
        let layout = self.layout(width, height);
        let columns = (width / STEP).ceil() as usize;
        let rows = (height / STEP).ceil() as usize;
        if (self.wall.width, self.wall.height) != (columns, rows) {
            self.wall = Wall::new(columns, rows);
        }

        let mut pixels = std::mem::take(&mut self.pixels);
        let count = (wide * high) as usize;
        let redraw = self.dirty || pixels.len() != count;
        if redraw {
            pixels.clear();
            pixels.resize(count, grey(BACK[0]));
            self.lit.clear();
            self.lit.resize(columns * rows, 255);
            let canvas = Canvas::on_pixels(&mut pixels, wide, high);
            self.draw_panel(&canvas, size.scale, &layout);
        }
        let whole = (wide as usize, high as usize);
        self.draw_wall(&mut pixels, whole, size.scale, &layout);
        self.pixels = pixels;
    }

    fn draw_wall(&mut self, pixels: &mut [u32], size: (usize, usize), scale: f64, layout: &Layout) {
        let (left, top) = ((layout.x / STEP) as i32, (layout.y / STEP) as i32);
        let columns = self.wall.width;
        let heap = (left as f64 + BLOCKS.0, top as f64 + BLOCKS.1);
        self.wall.draw(&self.mood, heap, 13.0);

        let share: Vec<f64> = (0..columns)
            .map(|column| ((layout.panel() / STEP - 2.0 - column as f64) / 12.0).clamp(0.0, 1.0))
            .collect();
        for (i, lamp) in self.wall.lamps.iter_mut().enumerate() {
            let share = share[i % columns] * above_the_text(i / columns, top);
            if share == 0.0 {
                *lamp = 0.0;
                continue;
            }
            let glow = self.mouse.map_or(0.0, |(x, y)| {
                let dx = (i % columns) as f64 + 0.5 - x / STEP;
                let dy = (i / columns) as f64 + 0.5 - y / STEP;
                (1.0 - (dx * dx + dy * dy) / 260.0).max(0.0).powi(2) * 0.1
            });
            *lamp = ((*lamp as f64 + glow) * share) as f32;
        }

        let written = self.mood.time * 45.0 - 10.0;
        self.wall
            .name(left as f64 + 83.5, top as f64 + 5.5, 11.0, written);
        if let View::Busy(_, Some(part)) = self.board.look().0 {
            let percent = format!("{}%", (part * 100.0) as u32);
            self.wall.write(left + 6, top + 84, &percent);
        }

        let step = STEP * scale;
        for (i, (lamp, lit)) in self.wall.lamps.iter().zip(&mut self.lit).enumerate() {
            let level = (lamp.min(1.0) * 200.0).round() as u8;
            if *lit == level {
                continue;
            }
            let (column, row) = (i % columns, i / columns);
            let share = share[column] * above_the_text(row, top);
            let first = *lit == 255;
            *lit = level;
            if first && level == 0 && share == 0.0 {
                continue;
            }
            let power = level as f64 / 200.0;
            let light = 0.13 * share + 0.87 * power.powf(0.58);
            let radius = (0.15 + 0.34 * power.sqrt()) * step;
            draw_lamp(pixels, size, (column, row), step, radius, light);
        }
    }

    fn draw_panel(&self, canvas: &Canvas, scale: f64, layout: &Layout) {
        let mut pen = Pen::new(canvas, scale);
        let (view, note) = self.board.look();
        self.draw_note(&mut pen, layout, &view, &note);
        self.draw_button(&mut pen, layout.place(Spot::Play), &view);
        self.draw_last_game(&mut pen, layout);
        self.draw_modes(&mut pen, layout);
        self.draw_options(&mut pen, layout);
        self.draw_hardware(&mut pen, layout);
        if !ON_MACOS {
            self.draw_close(&mut pen, layout.place(Spot::Close));
        }
        self.draw_focus(&mut pen, layout);
    }

    fn draw_note(&self, pen: &mut Pen, layout: &Layout, view: &View, note: &str) {
        let (text, color) = match view {
            View::Failed(reason) => (reason.as_str(), TEXT),
            _ => (note, SOFT),
        };
        let mut lines = pen.wrapped(13.0, text, PANEL_WIDTH);
        if let Some(news) = self.board.news() {
            lines.extend(pen.wrapped(13.0, &news, PANEL_WIDTH));
        }
        for (i, line) in lines.iter().take(3).enumerate() {
            let y = layout.y + 126.0 + i as f64 * 17.0;
            pen.text(layout.panel(), y, 0.0, 13.0, false, line, color);
        }
    }

    fn draw_button(&self, pen: &mut Pen, button: Rect, view: &View) {
        let round = button.h / 2.0;
        let (x, y) = (button.x + button.w / 2.0, button.y + round + 6.0);
        if let View::Busy(text, part) = view {
            pen.fill(button, round, DARK);
            pen.text(x, y, 0.5, 15.0, true, text, TEXT);
            if let Some(part) = part {
                let done = button.w * part.clamp(0.0, 1.0);
                let state = pen.state.clone();
                pen.clip(&Path::rounded(button, round));
                pen.clip(&Path::rect(rect(button.x, button.y, done, button.h)));
                pen.fill(button, 0.0, FULL);
                pen.text(x, y, 0.5, 15.0, true, text, BACK);
                pen.state = state;
            }
            return;
        }

        let hovered = self.hovered == Some(Spot::Play);
        if hovered && self.pressed == Some(Spot::Play) {
            pen.fill(button, round, mix(FULL, BACK, 0.3));
        } else {
            pen.fill(button, round, FULL);
            if hovered {
                pen.ring(grown(button, 4.5), round + 4.5, 1.5, FULL);
            }
        }
        let failed = matches!(view, View::Failed(_));
        let label = if *view == View::Playing {
            "Show Roblox"
        } else if failed && self.board.stuck() {
            "Restart Roblox"
        } else if failed {
            "Try again"
        } else if self.board.installed() {
            "Play"
        } else {
            "Install and play"
        };
        pen.text(x, y, 0.5, 17.0, true, label, BACK);
    }

    fn draw_last_game(&self, pen: &mut Pen, layout: &Layout) {
        let share = layout.last_game;
        let Some(game) = self.board.past().game.filter(|_| share > 0.0) else {
            return;
        };
        let place = rect(layout.panel(), layout.y + 233.0, PANEL_WIDTH, 36.0);
        let state = pen.state.clone();
        pen.clip(&Path::rect(rect(
            place.x - 1.0,
            place.y - 1.0,
            place.w + 2.0,
            (place.h + 2.0) * share,
        )));
        let hovered = self.hovered == Some(Spot::LastGame) && !self.busy();
        if hovered {
            pen.fill(place, 18.0, DARK);
        }
        pen.ring(grown(place, -0.5), 17.5, 1.0, LINE);
        let color = if self.busy() { SOFT } else { TEXT };
        let label = pen.fitted(
            13.0,
            false,
            &format!("Back to {}", game.name),
            place.w - 32.0,
        );
        let color = if hovered { FULL } else { color };
        let middle = place.x + place.w / 2.0;
        pen.text(middle, place.y + 23.0, 0.5, 13.0, false, &label, color);
        pen.state = state;
    }

    fn draw_bar(&self, pen: &mut Pen, layout: &Layout, spots: &[Spot], at: f64, lit: f64) {
        let settings = self.board.settings();
        pen.fill(layout.bar(spots), 18.0, DARK);
        let pill = grown(layout.part(spots, at), -3.0);
        pen.fill(pill, 15.0, mix(DARK, FULL, 0.2 * lit));
        for (index, spot) in spots.iter().enumerate() {
            let label = match spot {
                Spot::Quality => "Quality",
                Spot::Balanced => "Balanced",
                Spot::Fps => "Max FPS",
                Spot::FarView => "Keep max distance",
                _ => "Scale it down",
            };
            let chosen = chosen(*spot, &settings);
            let bright = chosen || self.hovered == Some(*spot);
            let place = layout.part(spots, index as f64);
            let color = if bright { FULL } else { SOFT };
            let middle = place.x + place.w / 2.0;
            pen.text(middle, place.y + 23.0, 0.5, 13.0, chosen, label, color);
        }
    }

    fn draw_modes(&self, pen: &mut Pen, layout: &Layout) {
        let bars = &self.bars;
        self.draw_bar(pen, layout, &MODES, bars.mode, bars.lit);
        if bars.open > 0.0 {
            let state = pen.state.clone();
            let bar = layout.bar(&VIEWS);
            pen.clip(&Path::rect(rect(bar.x, bar.y, bar.w, bar.h * bars.open)));
            self.draw_bar(pen, layout, &VIEWS, bars.view, 1.0);
            pen.state = state;
        }

        let mode = self.board.settings().mode;
        let about = match (mode, self.board.tuning(), self.board.hardware()) {
            (Some(mode), Some(tuning), Some(hardware)) => tuning.about(mode, hardware),
            (Some(_), _, _) => ["Reading your hardware".into(), String::new()],
            _ => [
                "Your settings from Roblox's own menu count".into(),
                "until you pick one of these".into(),
            ],
        };
        for (line, y) in about.iter().zip([297.0, 314.0]) {
            let y = layout.below_the_bars(y);
            pen.text(layout.panel() + 4.0, y, 0.0, 12.0, false, line, SOFT);
        }
    }

    fn draw_options(&self, pen: &mut Pen, layout: &Layout) {
        let settings = self.board.settings();
        let x = layout.panel();
        let limit = match settings.rate {
            Rate::Most(fps) => fps.to_string(),
            _ => "Screen".into(),
        };
        let labels = ROWS.iter().map(|(label, _)| *label);
        for (i, label) in labels
            .chain(["Open Play links from the website"])
            .enumerate()
        {
            let y = layout.row(i);
            pen.fill(rect(x, y, PANEL_WIDTH, 1.0), 0.0, LINE);
            pen.text(x, y + 23.0, 0.0, 14.0, false, label, TEXT);
        }
        for spot in ROWS.iter().flat_map(|(_, options)| *options).copied() {
            let label = match spot {
                Spot::Metal => "Metal",
                Spot::OpenGl => "OpenGL",
                Spot::Unlimited => "Unlimited",
                Spot::Limited => &limit,
                Spot::AnyServer => "Any",
                Spot::NearServer => "Near",
                Spot::InWindow => "Window",
                Spot::InVr => "VR",
                Spot::OpensLauncher => "Launcher",
                Spot::OpensRoblox => "Roblox",
                _ => "Both",
            };
            let place = layout.place(spot);
            let chosen = chosen(spot, &settings);
            if chosen {
                pen.fill(place, 14.0, LINE);
            }
            let bright = chosen || self.hovered == Some(spot);
            let color = if bright { FULL } else { SOFT };
            let middle = place.x + place.w / 2.0;
            pen.text(middle, place.y + 19.0, 0.5, 13.0, chosen, label, color);
        }
        self.draw_switch(pen, layout.switch(), settings.links);

        let color = mix(SOFT, BACK, 0.3);
        let notices = [
            "Independent. Not made or endorsed by Roblox.",
            "Made by yx and no one else",
        ];
        for (notice, y) in notices.into_iter().zip([649.0, 664.0]) {
            pen.text(x, layout.y + y, 0.0, 11.0, false, notice, color);
        }
    }

    fn draw_hardware(&self, pen: &mut Pen, layout: &Layout) {
        let Some(hardware) = self.board.hardware() else {
            return;
        };
        let x = layout.x + 200.0;
        let last_time = self.board.past().session.map(|session| {
            let (minutes, pictures) = (session.minutes, session.pictures);
            format!("Last time: {minutes:.0} minutes at {pictures:.0} fps")
        });
        for (i, line) in hardware.lines().iter().chain(&last_time).enumerate() {
            let y = layout.y + TEXT_BELOW_THE_BLOCKS + 24.0 + 19.0 * i as f64;
            let first = i == 0;
            let color = if first { TEXT } else { SOFT };
            pen.text(x, y, 0.5, 13.0, first, line, color);
        }
    }

    fn draw_switch(&self, pen: &mut Pen, place: Rect, on: bool) {
        let color = if on {
            FULL
        } else if self.hovered == Some(Spot::Links) {
            mix(LINE, TEXT, 0.2)
        } else {
            LINE
        };
        pen.fill(place, 12.0, color);
        let (x, color) = if on { (23.0, BACK) } else { (3.0, SOFT) };
        pen.fill(rect(place.x + x, place.y + 3.0, 18.0, 18.0), 9.0, color);
    }

    fn draw_close(&self, pen: &mut Pen, place: Rect) {
        let hovered = self.hovered == Some(Spot::Close);
        if hovered {
            pen.fill(place, 16.0, LINE);
        }
        let color = if hovered { FULL } else { SOFT };
        let (x, y) = (place.x + 16.0, place.y + 16.0);
        for rise in [-5.0, 5.0] {
            let from = Point {
                x: x - 5.0,
                y: y - rise,
            };
            let to = Point {
                x: x + 5.0,
                y: y + rise,
            };
            pen.line(from, to, 1.6, color);
        }
    }

    fn draw_focus(&self, pen: &mut Pen, layout: &Layout) {
        let Some(group) = self.focused.map(|group| groups()[group]) else {
            return;
        };
        let place = match group {
            [Spot::Links] => layout.switch(),
            _ => {
                let first = layout.place(group[0]);
                rect(first.x, first.y, first.w * group.len() as f64, first.h)
            }
        };
        pen.ring(grown(place, 4.0), place.h / 2.0 + 4.0, 1.5, FULL);
    }

    fn handle(&mut self, input: Input) {
        match input {
            Input::Close => std::process::exit(0),
            Input::Redraw => self.dirty = true,
            Input::Leave => {
                self.hover(None);
            }
            Input::Move(x, y) => {
                self.hover(Some((x, y)));
            }
            Input::Button(down, x, y) => self.click(down, x, y),
            Input::Key(code, shift) => self.press(code, shift),
            #[cfg(target_os = "macos")]
            Input::Link(link) => self.board.follow(link),
        }
    }

    fn hover(&mut self, mouse: Option<(f64, f64)>) -> Option<Spot> {
        self.mouse = mouse;
        self.last_input = pane::now();
        let spot = mouse.and_then(|(x, y)| {
            let (width, height) = pane::size()?.in_points();
            self.layout(width, height).spot(x, y)
        });
        if spot != self.hovered {
            self.hovered = spot;
            self.dirty = true;
            pane::show_hand(spot.is_some_and(|spot| self.usable(spot)));
        }
        spot
    }

    fn click(&mut self, down: bool, x: f64, y: f64) {
        let spot = self.hover(Some((x, y)));
        self.dirty = true;
        if down {
            self.pressed = spot;
            self.focused = None;
            if spot.is_none() {
                pane::start_move();
            }
        } else if let Some(pressed) = self.pressed.take() {
            if spot == Some(pressed) {
                self.activate(pressed);
            }
        }
    }

    fn press(&mut self, code: u16, shift: bool) {
        self.last_input = pane::now();
        match code {
            key::RETURN | key::ENTER | key::SPACE => self.activate(self.after_the_chosen()),
            key::ESCAPE => std::process::exit(0),
            key::TAB => self.move_focus(shift),
            key::UP => self.move_focus(true),
            key::DOWN => self.move_focus(false),
            key::LEFT => self.step(-1),
            key::RIGHT => self.step(1),
            _ => {}
        }
    }

    fn group(&self) -> &'static [Spot] {
        groups()[self.focused.unwrap_or(0)]
    }

    fn chosen_in(&self, group: &[Spot]) -> Option<usize> {
        let settings = self.board.settings();
        group.iter().position(|spot| chosen(*spot, &settings))
    }

    fn after_the_chosen(&self) -> Spot {
        let group = self.group();
        match self.chosen_in(group) {
            Some(index) if group == MODES && index + 1 == group.len() => group[index],
            Some(index) => group[(index + 1) % group.len()],
            None => group[0],
        }
    }

    fn step(&mut self, by: isize) {
        let group = self.group();
        if group.len() < 2 {
            return;
        }
        let next = match self.chosen_in(group) {
            Some(index) => index.checked_add_signed(by),
            None => Some(0),
        };
        if let Some(spot) = next.and_then(|index| group.get(index)) {
            self.activate(*spot);
        }
    }

    fn move_focus(&mut self, back: bool) {
        let groups = groups();
        let count = groups.len();
        let mut next = self.focused;
        loop {
            next = Some(match next {
                None if back => count - 1,
                None => 0,
                Some(i) if back => (i + count - 1) % count,
                Some(i) => (i + 1) % count,
            });
            let there = match next.map(|group| groups[group][0]) {
                Some(Spot::FarView) => self.board.settings().mode == Some(Mode::Fps),
                Some(Spot::LastGame) => self.board.past().game.is_some(),
                _ => true,
            };
            if there {
                break;
            }
        }
        self.focused = next;
        self.dirty = true;
    }

    fn activate(&mut self, spot: Spot) {
        if !self.usable(spot) {
            return;
        }
        let settings = self.board.settings();
        let act = match spot {
            Spot::Play => Act::Play,
            Spot::LastGame => Act::LastGame,
            Spot::Quality | Spot::Balanced | Spot::Fps => {
                let mode = mode_of(spot);
                Act::Mode(mode.filter(|_| settings.mode != mode))
            }
            Spot::FarView => Act::FarView(true),
            Spot::ShortView => Act::FarView(false),
            Spot::Metal => Act::OpenGl(false),
            Spot::OpenGl => Act::OpenGl(true),
            Spot::Unlimited => Act::Rate(Rate::Unlimited),
            Spot::Limited => Act::Rate(limit_after(settings.rate)),
            Spot::AnyServer => Act::NearServers(false),
            Spot::NearServer => Act::NearServers(true),
            Spot::InWindow => Act::Vr(false),
            Spot::InVr => Act::Vr(true),
            Spot::OpensLauncher | Spot::OpensRoblox | Spot::OpensBoth => Act::Start(start_of(spot)),
            Spot::Links => Act::Links(!settings.links),
            Spot::Close => std::process::exit(0),
        };
        self.board.act(act);
        self.dirty = true;
    }
}

fn above_the_text(row: usize, top: i32) -> f64 {
    let y = (row as i32 - top) as f64 * STEP;
    ((TEXT_BELOW_THE_BLOCKS - y) / 60.0).clamp(0.0, 1.0)
}

fn draw_lamp(
    pixels: &mut [u32],
    (wide, high): (usize, usize),
    (column, row): (usize, usize),
    step: f64,
    radius: f64,
    light: f64,
) {
    let edge = |index: usize, end: usize| ((index as f64 * step) as usize).min(end);
    let (x, y) = ((column as f64 + 0.5) * step, (row as f64 + 0.5) * step);
    let light = (light.min(1.0) - BACK[0]).max(0.0);
    for py in edge(row, high)..edge(row + 1, high) {
        for px in edge(column, wide)..edge(column + 1, wide) {
            let (dx, dy) = (px as f64 + 0.5 - x, py as f64 + 0.5 - y);
            let cover = (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
            pixels[py * wide + px] = grey(BACK[0] + light * cover);
        }
    }
}

const FOREVER: i32 = -1;
const UNTIL_THE_NEXT_LOOK: i32 = 250;

pub fn run(board: &'static Board) -> bool {
    if !pane::open("yx", WIDTH as i32, HEIGHT as i32) {
        return false;
    }
    let mut window = Window::new(board);
    loop {
        for input in pane::inputs() {
            window.handle(input);
        }
        if board.changed() {
            window.dirty = true;
        }

        let moves = window.moves();
        let next_frame = window.last_frame + pane::FRAME_TIME;
        let due = window.dirty || moves && pane::now() >= next_frame;
        if due && pane::ready() {
            window.dirty = !window.draw();
        }
        let wait = if !moves && !window.dirty {
            FOREVER
        } else if !pane::ready() {
            UNTIL_THE_NEXT_LOOK
        } else {
            let left = window.last_frame + pane::FRAME_TIME - pane::now();
            (left * 1000.0).ceil().max(1.0) as i32
        };
        pane::wait(&board.bell, wait);
    }
}
