pub mod bundle;
pub mod check;
pub mod desk;
pub mod hardware;
pub mod pane;
pub mod player;
pub mod program;
pub mod report;
pub mod state;
mod test_events;

use std::path::Path;

pub const IS_INSTALLED: &str = "yx is an app on this Mac.";
pub const WHAT_A_WINDOW_NEEDS: &str = "Log in to the Mac's own desktop first.";

const NOT_ALLOWED: i32 = 1;

extern "C" {
    fn sync();
}

pub fn tell(title: &str, text: &str) {
    eprintln!("yx: {title}. {text}");
}

pub fn write_to_the_disk(_folder: &Path) {
    unsafe { sync() }
}

pub fn vr_software() -> Option<String> {
    None
}

pub fn explain(error: &std::io::Error) -> Option<String> {
    (error.raw_os_error() == Some(NOT_ALLOWED)).then(|| {
        "macOS does not let yx change apps. Allow it in System Settings, Privacy & Security, App \
         Management."
            .into()
    })
}
