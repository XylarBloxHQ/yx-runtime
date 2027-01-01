pub use super::facts::{computer_name, system};
use crate::mac::appkit::ui::x11;
use crate::mac::appkit::{screen, wl};

pub fn desktop() -> String {
    let name = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or("unknown".into());
    let kind = if wl::lib().is_some() {
        "Wayland"
    } else if x11::desk().is_some() {
        "X11"
    } else {
        "no window possible"
    };
    let screens = screen::sizes().join(" and ");
    format!("{name}, {kind}, {screens}")
}
