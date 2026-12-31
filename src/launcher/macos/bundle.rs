use std::fs;
use std::io::Result;
use std::path::{Path, PathBuf};

use crate::launcher::art::mac_icon;

pub const IDENTIFIER: &str = "io.github.usbstarzz-ux.yx";
pub const NAME: &str = "yx.app";
pub const PROGRAM: &str = "Contents/MacOS/yx";

pub fn own_bundle() -> Option<PathBuf> {
    let program = fs::canonicalize(std::env::current_exe().ok()?).ok()?;
    let bundle = program.ancestors().nth(3)?;
    (bundle.join(PROGRAM) == program && bundle.join("Contents/Info.plist").is_file())
        .then(|| bundle.to_path_buf())
}

fn information() -> String {
    let entries: String = [
        ("CFBundleDisplayName", "yx"),
        ("CFBundleExecutable", "yx"),
        ("CFBundleIconFile", "yx"),
        ("CFBundleIdentifier", IDENTIFIER),
        ("CFBundleInfoDictionaryVersion", "6.0"),
        ("CFBundleName", "yx"),
        ("CFBundlePackageType", "APPL"),
        ("CFBundleShortVersionString", env!("CARGO_PKG_VERSION")),
        ("CFBundleVersion", env!("CARGO_PKG_VERSION")),
        ("LSApplicationCategoryType", "public.app-category.games"),
        ("LSMinimumSystemVersion", "11.0"),
        ("NSPrincipalClass", "NSApplication"),
    ]
    .into_iter()
    .map(|(key, value)| format!("\t<key>{key}</key>\n\t<string>{value}</string>\n"))
    .collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n{entries}\
         \t<key>CFBundleURLTypes</key>\n\t<array>\n\t\t<dict>\n\
         \t\t\t<key>CFBundleURLName</key>\n\t\t\t<string>Roblox</string>\n\
         \t\t\t<key>CFBundleURLSchemes</key>\n\t\t\t<array>\n\
         \t\t\t\t<string>roblox-player</string>\n\t\t\t\t<string>roblox</string>\n\
         \t\t\t</array>\n\t\t</dict>\n\t</array>\n\
         \t<key>NSHighResolutionCapable</key>\n\t<true/>\n</dict>\n</plist>\n"
    )
}

pub fn write(folder: &Path) -> Result<()> {
    let contents = folder.join(NAME).join("Contents");
    fs::create_dir_all(contents.join("MacOS"))?;
    fs::create_dir_all(contents.join("Resources"))?;
    fs::write(contents.join("Info.plist"), information())?;
    fs::write(contents.join("Resources/yx.icns"), mac_icon())?;
    fs::copy(std::env::current_exe()?, folder.join(NAME).join(PROGRAM))?;
    Ok(())
}
