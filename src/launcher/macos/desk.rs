use std::io::{Error, Result};

use super::bundle::{own_bundle, IDENTIFIER};
use crate::apple::objc::{class, in_a_pool, send, string, text_of, Id};

const KINDS: [&str; 2] = ["roblox-player", "roblox"];

#[link(name = "CoreServices", kind = "framework")]
extern "C" {
    fn LSRegisterURL(place: Id, again: u8) -> i32;
    fn LSCopyDefaultHandlerForURLScheme(kind: Id) -> Id;
    fn LSSetDefaultHandlerForURLScheme(kind: Id, program: Id) -> i32;
}

fn check(result: i32) -> Result<()> {
    if result == 0 {
        return Ok(());
    }
    Err(Error::other(format!("macOS answered with error {result}")))
}

pub fn in_menu() -> bool {
    own_bundle().is_some()
}

pub fn menu(_links: bool) -> Result<()> {
    let Some(bundle) = own_bundle() else {
        return Ok(());
    };
    in_a_pool(|| unsafe {
        let place = send!(
            class("NSURL"),
            "fileURLWithPath:",
            (Id) -> Id,
            string(&bundle.to_string_lossy())
        );
        check(LSRegisterURL(place, 0))
    })
}

pub fn links_go_to() -> Option<String> {
    in_a_pool(|| unsafe {
        let program = LSCopyDefaultHandlerForURLScheme(string(KINDS[0]));
        (program != 0).then(|| text_of(send!(program, "autorelease", () -> Id)))
    })
}

pub fn links_are_ours() -> bool {
    links_go_to().is_some_and(|program| program.eq_ignore_ascii_case(IDENTIFIER))
}

pub fn take_links(on: bool, before: Option<&str>) -> Result<()> {
    if own_bundle().is_none() {
        return Err(Error::other("yx has to be started as an app for that"));
    }
    menu(on)?;
    let program = if on { Some(IDENTIFIER) } else { before };
    let Some(program) = program else {
        return Ok(());
    };
    in_a_pool(|| {
        KINDS.iter().try_for_each(|kind| {
            check(unsafe { LSSetDefaultHandlerForURLScheme(string(kind), string(program)) })
        })
    })
}
