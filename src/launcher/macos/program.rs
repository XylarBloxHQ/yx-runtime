use std::fs;
use std::io::{Error, Result};
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};

use super::bundle::{own_bundle, NAME, PROGRAM};
use crate::launcher::renew::{beside, starts, Packed};
use crate::launcher::Fallible;

pub fn archive() -> &'static str {
    "yx-macos.tar.gz"
}

pub fn has_a_better_kind() -> bool {
    false
}

pub fn own_place() -> Option<PathBuf> {
    own_bundle()
}

fn unpack(files: &[Packed], folder: &Path) -> Result<()> {
    for file in files {
        let inside = |part| matches!(part, Component::Normal(_));
        if !Path::new(&file.name).components().all(inside) {
            return Err(Error::other("the archive is damaged"));
        }
        let place = folder.join(&file.name);
        if file.name.ends_with('/') {
            fs::create_dir_all(place)?;
            continue;
        }
        fs::create_dir_all(place.parent().unwrap())?;
        fs::write(&place, file.content)?;
        fs::set_permissions(&place, fs::Permissions::from_mode(file.rights & 0o777))?;
    }
    Ok(())
}

pub fn replace(bundle: &Path, packed: &[Packed], version: &str) -> Fallible<()> {
    let explain = |error: Error| crate::launcher::explain(&error);
    let (new, old) = (beside(bundle, "new"), beside(bundle, "old"));
    let swap = || {
        unpack(packed, &new).map_err(explain)?;
        let app = new.join(NAME);
        if !starts(&app.join(PROGRAM), version) {
            return Err("The new yx does not start here.".into());
        }
        fs::rename(bundle, &old).map_err(explain)?;
        fs::rename(&app, bundle).map_err(|error| {
            fs::rename(&old, bundle).ok();
            explain(error)
        })
    };
    let result = swap();
    for folder in [new, old] {
        fs::remove_dir_all(folder).ok();
    }
    result
}
