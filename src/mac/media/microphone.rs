use std::fs;
use std::sync::{Mutex, MutexGuard};

use crate::files;
use crate::mac::appkit::window;
use crate::mac::misc::on_main;
use crate::mac::objc::*;
use crate::msg;
use crate::words::say;

const NOT_ASKED: isize = 0;
const REFUSED: isize = 2;
const ALLOWED: isize = 3;
const FIRST_BUTTON: isize = 1000;

type Then = Box<dyn FnOnce(bool) + Send>;

struct State {
    permission: Option<isize>,
    waiting: Vec<Then>,
}

static STATE: Mutex<State> = Mutex::new(State {
    permission: None,
    waiting: Vec::new(),
});

fn state() -> MutexGuard<'static, State> {
    let mut state = STATE.lock().unwrap();
    if !crate::mac::audio::microphone_allowed() {
        state.permission = Some(REFUSED);
    } else if state.permission.is_none() {
        let wished = std::env::var("YX_MICROPHONE").ok();
        let wished = wished.filter(|word| word == "yes" || word == "no");
        let word = wished.or_else(|| fs::read_to_string(files::microphone_answer()).ok());
        state.permission = Some(match word.as_deref().map(str::trim) {
            Some("yes") => ALLOWED,
            Some("no") => REFUSED,
            _ => NOT_ASKED,
        });
    }
    state
}

pub fn permission() -> isize {
    state().permission.unwrap_or(NOT_ASKED)
}

pub fn is_allowed() -> bool {
    permission() == ALLOWED
}

pub fn is_open() -> bool {
    permission() == NOT_ASKED
}

pub unsafe fn ask(then: impl FnOnce(bool) + Send + 'static) {
    let mut state = state();
    if state.permission != Some(NOT_ASKED) {
        let allowed = state.permission == Some(ALLOWED);
        drop(state);
        return then(allowed);
    }
    state.waiting.push(Box::new(then));
    if state.waiting.len() == 1 {
        on_main(|| question());
    }
}

unsafe fn window_for_the_question() -> Id {
    let main = msg!(app_object(), "mainWindow", () -> Id);
    if main != 0 {
        return main;
    }
    let mut all = window::all().into_iter();
    all.find(|window| window::window_of(*window).visible.get())
        .unwrap_or(0)
}

unsafe fn app_object() -> Id {
    msg!(class("NSApplication"), "sharedApplication", () -> Id)
}

unsafe fn question() {
    let alert = objc_autorelease(create(class("NSAlert")));
    let title = say!("May Roblox use your microphone?");
    let text = say!(
        "It is for voice chat: other players can hear you. You can change your answer in yx, under Online."
    );
    msg!(alert, "setMessageText:", (Id) -> (), string(&title));
    msg!(alert, "setInformativeText:", (Id) -> (), string(&text));
    for title in [say!("Allow"), say!("Don't allow")] {
        let button = msg!(alert, "addButtonWithTitle:", (Id) -> Id, string(&title));
        msg!(button, "setKeyEquivalent:", (Id) -> (), string(""));
    }
    let done = make_block(answered as *const () as usize, 0, None);
    msg!(
        alert,
        "beginSheetModalForWindow:completionHandler:",
        (Id, Id) -> (),
        window_for_the_question(),
        done
    );
    objc_release(done);
}

unsafe extern "C" fn answered(_block: Id, code: isize) {
    let allowed = code == FIRST_BUTTON;
    let file = files::microphone_answer();
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder).ok();
    }
    fs::write(file, if allowed { "yes\n" } else { "no\n" }).ok();
    let waiting = {
        let mut state = state();
        state.permission = Some(if allowed { ALLOWED } else { REFUSED });
        std::mem::take(&mut state.waiting)
    };
    for then in waiting {
        then(allowed);
    }
}
