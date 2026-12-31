mod art;
mod board;
mod check;
mod desk;
mod hardware;
mod roblox;
mod settings;
mod tune;
mod wall;
mod window;
mod zip;

use std::io::{IsTerminal, Write};
use std::process::exit;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use board::{Act, Board, View, LOOKING, STARTING};
use roblox::Step;

type Fallible<T> = Result<T, String>;

const CLEAR_LINE: &str = "\r\x1b[K";

pub fn wanted(args: &[String]) -> bool {
    match args.first().map(|arg| arg.as_str()) {
        None | Some("play" | "update" | "setup" | "check" | "card") => true,
        Some(arg) => is_link(arg),
    }
}

fn is_link(text: &str) -> bool {
    let text = text.to_lowercase();
    let roblox = text.starts_with("roblox-player:") || text.starts_with("roblox:");
    roblox && !text.contains(char::is_control)
}

pub fn run(args: &[String]) -> ! {
    match args.first().map(|arg| arg.as_str()) {
        Some("check") => check::run(),
        Some("card") => {
            hardware::print_card();
            exit(0)
        }
        _ => {}
    }
    let link = args.iter().find(|arg| is_link(arg)).cloned();
    let board = Board::new(link);
    match args.first().map(|arg| arg.as_str()) {
        None => open(board),
        Some("setup") => setup(board),
        Some("update") => update(board),
        Some(_) => play(board),
    }
}

fn open(board: &'static Board) -> ! {
    std::thread::spawn(|| {
        board.settle_in();
        board.keep_up_to_date();
    });
    show_window(board)
}

fn play(board: &'static Board) -> ! {
    board.act(Act::Play);
    let begun = Instant::now();
    loop {
        let patience = match board.look().0 {
            View::Busy(text, None) if text == STARTING => Duration::from_secs(5),
            View::Busy(text, None) if text == LOOKING => Duration::from_millis(1500),
            _ => break,
        };
        let left = patience.saturating_sub(begun.elapsed());
        if left.is_zero() {
            break;
        }
        std::thread::sleep(left.min(Duration::from_millis(50)));
    }
    show_window(board)
}

fn setup(board: &Board) -> ! {
    match board.setup() {
        Ok(true) => println!("yx is in the menu. It opens the Play links of Roblox's website."),
        Ok(false) => println!("yx is in the menu."),
        Err(error) => fail(&error),
    }
    exit(0)
}

fn update(board: &Board) -> ! {
    if board.running() {
        fail("Roblox is running; close it first");
    }

    let terminal = std::io::stdout().is_terminal();
    let shown = Mutex::new(String::new());
    let tell = |step: Step| {
        board.step(step);
        let View::Busy(text, _) = board.look().0 else {
            return;
        };
        let mut shown = shown.lock().unwrap();
        if *shown == text {
            return;
        }
        if terminal {
            print!("{CLEAR_LINE}{text}");
            std::io::stdout().flush().ok();
        } else if text.split(' ').next() != shown.split(' ').next() {
            println!("{text}");
        }
        *shown = text;
    };
    if let Err(error) = board.update(&tell) {
        fail(&error);
    }

    if terminal {
        print!("{CLEAR_LINE}");
    }
    let version = board.version().unwrap_or_default();
    println!("Roblox {version} is up to date.");
    exit(0)
}

fn show_window(board: &'static Board) -> ! {
    std::thread::spawn(|| board.read_hardware());
    window::run(board);
    if let View::Failed(_) = board.look().0 {
        exit(1);
    }
    let desktops = "Plasma (Wayland), GNOME, Hyprland or Sway";
    eprintln!("yx: this is not a Wayland desktop. yx needs one, such as {desktops}");
    crate::mac::misc::tell(
        "yx needs a Wayland desktop",
        &format!("Log out and choose a Wayland session, such as {desktops}."),
    );
    std::thread::sleep(Duration::from_millis(500));
    exit(1)
}

fn fail(error: &str) -> ! {
    eprintln!("yx: {error}");
    exit(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_words() {
        let ours = |args: &[&str]| {
            let args: Vec<_> = args.iter().map(|arg| arg.to_string()).collect();
            wanted(&args)
        };
        assert!(ours(&[]));
        assert!(ours(&["play"]));
        assert!(ours(&["roblox-player:1+launchmode:play"]));
        assert!(ours(&["Roblox://x"]));
        assert!(!ours(&["game.exe"]));
        assert!(!ours(&["/x/RobloxPlayer.app", "roblox:1"]));
        assert!(!ours(&["roblox"]));
        assert!(!is_link("roblox:a\nb"));
    }
}
