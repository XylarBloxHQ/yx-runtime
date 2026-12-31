use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::order::Relaxed;

const LIST: &str = "__EGL_VENDOR_LIBRARY_FILENAMES";
const FOLDERS: [&str; 3] = [
    "/etc/glvnd/egl_vendor.d",
    "/usr/share/glvnd/egl_vendor.d",
    "/run/opengl-driver/share/glvnd/egl_vendor.d",
];
const NVIDIA: &str = "0x10de";
const NVIDIAS_OWN_KERNEL_DRIVER: &str = "/proc/driver/nvidia/version";

static SET: AtomicBool = AtomicBool::new(false);

fn only_nvidia(cards: &Path) -> bool {
    let vendors: Vec<String> = std::fs::read_dir(cards)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|card| std::fs::read_to_string(card.path().join("device/vendor")).ok())
        .collect();
    !vendors.is_empty() && vendors.iter().all(|vendor| vendor.trim() == NVIDIA)
}

fn nvidia_driver(folders: &[&str]) -> Option<PathBuf> {
    folders
        .iter()
        .filter_map(|folder| std::fs::read_dir(folder).ok())
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            name.contains("nvidia") && name.ends_with(".json")
        })
}

pub fn only_for_these_cards() {
    let chosen = [LIST, "__EGL_VENDOR_LIBRARY_DIRS"];
    if chosen.iter().any(|name| std::env::var_os(name).is_some()) {
        return;
    }
    if !Path::new(NVIDIAS_OWN_KERNEL_DRIVER).exists() || !only_nvidia(Path::new("/sys/class/drm")) {
        return;
    }
    if let Some(file) = nvidia_driver(&FOLDERS) {
        std::env::set_var(LIST, file);
        SET.store(true, Relaxed);
    }
}

pub fn all_welcome() {
    if SET.swap(false, Relaxed) {
        std::env::remove_var(LIST);
    }
}

#[cfg(test)]
#[test]
fn finds_the_cards_and_their_driver() {
    let folder = std::env::temp_dir().join(format!("yx-drivers-{}", std::process::id()));
    let put = |file: &str, text: &str| {
        let file = folder.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    let vendors = folder.join("vendors");
    let list = [vendors.to_str().unwrap()];

    assert!(!only_nvidia(&folder.join("cards")));
    put("cards/card0/device/vendor", "0x10de\n");
    put("cards/version", "drm 1.1.0");
    assert!(only_nvidia(&folder.join("cards")));
    put("cards/card1/device/vendor", "0x1002\n");
    assert!(!only_nvidia(&folder.join("cards")));

    put("vendors/50_mesa.json", "{}");
    assert!(nvidia_driver(&list).is_none());
    put("vendors/10_nvidia.json", "{}");
    assert!(nvidia_driver(&list).unwrap().ends_with("10_nvidia.json"));
    std::fs::remove_dir_all(folder).unwrap();
}
