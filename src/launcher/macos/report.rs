use super::hardware::{number, pictures_a_second, text};

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGGetActiveDisplayList(most: u32, list: *mut u32, count: *mut u32) -> i32;
    fn CGDisplayPixelsWide(display: u32) -> usize;
    fn CGDisplayPixelsHigh(display: u32) -> usize;
}

pub fn system() -> String {
    let translated = if number(c"sysctl.proc_translated") == 1 {
        ", translated by Rosetta"
    } else {
        ""
    };
    format!(
        "macOS {}, {}{translated}",
        text(c"kern.osproductversion"),
        std::env::consts::ARCH
    )
}

pub fn desktop() -> String {
    let mut displays = [0u32; 8];
    let mut count = 0;
    let sizes: Vec<String> = unsafe {
        CGGetActiveDisplayList(displays.len() as u32, displays.as_mut_ptr(), &mut count);
        displays[..count as usize]
            .iter()
            .map(|display| {
                let size = (CGDisplayPixelsWide(*display), CGDisplayPixelsHigh(*display));
                format!("{}x{}", size.0, size.1)
            })
            .collect()
    };
    let rate = pictures_a_second();
    format!("{}, up to {rate} pictures a second", sizes.join(" and "))
}

pub fn computer_name() -> String {
    let name = text(c"kern.hostname");
    name.trim_end_matches(".local").to_string()
}
