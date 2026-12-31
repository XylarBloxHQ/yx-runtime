pub mod cookies;
pub mod curl;
pub mod dbus;
pub mod far;
pub mod games;
pub mod json;
pub mod keychain;
pub mod links;
pub mod near;
pub mod session;
pub mod stream;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use super::objc::*;
use crate::msg;

#[macro_export]
macro_rules! dynlib {
    ($s:ident $p:literal [$($f:literal),*] { $($n:ident: fn($($a:tt)*) $(-> $r:ty)?,)* }) => {
        struct $s { $($n: unsafe extern "C" fn($($a)*) $(-> $r)?,)* }

        impl $s {
            #[allow(clippy::missing_transmute_annotations)]
            fn load() -> Option<$s> {
                let l = [$($f),*].iter().map(|n| $crate::gl::library(n)).find(|l| *l != 0)?;
                Some($s {
                    $(
                        $n: {
                            let a = $crate::gl::symbol(l, concat!($p, stringify!($n)));
                            if a == 0 {
                                return None;
                            }
                            unsafe { std::mem::transmute::<usize, _>(a) }
                        },
                    )*
                })
            }
        }
    };
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/tmp".into()))
                .join(".local/share")
        })
        .join("yx")
}

pub fn write_private(path: &std::path::Path, bytes: &[u8], sync: bool) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let parent = path.parent().unwrap();
    if !parent.is_dir() {
        std::fs::create_dir_all(parent.parent().unwrap())?;
        std::fs::DirBuilder::new().mode(0o700).create(parent)?;
    }
    let t = parent.join(format!(
        ".{}.{}",
        path.file_name().unwrap().to_string_lossy(),
        std::process::id()
    ));
    std::fs::remove_file(&t).ok();
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&t)?;
    file.write_all(bytes)
        .and_then(|_| if sync { file.sync_data() } else { Ok(()) })
        .and_then(|_| std::fs::rename(&t, path))
        .inspect_err(|_| {
            std::fs::remove_file(&t).ok();
        })
}

pub fn program_id() -> String {
    unsafe {
        let object = msg!(class("NSBundle"), "mainBundle", () -> Id);
        let t = text(msg!(object, "bundleIdentifier", () -> Id));
        if !t.is_empty() {
            return t;
        }
        super::images()
            .first()
            .and_then(|m| m.path.file_name())
            .map_or("program".into(), |n| n.to_string_lossy().into_owned())
    }
}

type Job = Box<dyn FnOnce() + Send>;

unsafe extern "C" fn run_job(p: usize) {
    let f = *Box::from_raw(p as *mut Job);
    pooled(f)
}

pub unsafe fn on_queue(queue: Id, f: impl FnOnce() + Send + 'static) {
    let job: Box<Job> = Box::new(Box::new(f));
    let api = super::api("_dispatch_async_f").expect("dispatch_async_f");
    std::mem::transmute::<usize, unsafe extern "C" fn(Id, usize, usize)>(api)(
        queue,
        Box::into_raw(job) as usize,
        run_job as *const () as usize,
    );
}

pub unsafe fn job_block(f: impl FnOnce() + Send + 'static) -> Id {
    unsafe extern "C" fn go(b: usize) {
        let f = (*(crate::util::read_at::<usize>(b + 32) as *const Mutex<Option<Job>>))
            .lock()
            .unwrap()
            .take();
        if let Some(f) = f {
            pooled(f);
        }
    }

    unsafe fn gone(p: usize) {
        drop(Box::from_raw(p as *mut Mutex<Option<Job>>));
    }
    make_block(
        go as *const () as usize,
        Box::into_raw(Box::new(Mutex::new(Some(Box::new(f) as Job)))) as usize,
        Some(gone),
    )
}

pub unsafe fn on_operations(queue: Id, f: impl FnOnce() + Send + 'static) {
    let b = job_block(f);
    msg!(queue, "addOperationWithBlock:", (Id) -> (), b);
    objc_release(b);
}

pub unsafe fn on_run_loop(l: Id, mode: Id, f: impl FnOnce() + Send + 'static) {
    let object = job_block(f);
    let f = |n: &str| super::api(n).expect("run loop");
    std::mem::transmute::<usize, unsafe extern "C" fn(Id, Id, Id)>(f("_CFRunLoopPerformBlock"))(
        l, mode, object,
    );
    std::mem::transmute::<usize, unsafe extern "C" fn(Id)>(f("_CFRunLoopWakeUp"))(l);
    objc_release(object);
}

pub fn list(map: &mut HashMap<&'static str, usize>) {
    stream::constants(map);
    session::constants(map);
    cookies::constants(map);
    keychain::list(map);
    keychain::constants(map);
    links::list(map);
    links::constants(map);
}

pub fn register() {
    stream::register();
    json::register();
    cookies::register();
    session::register();
    session::protocols();
    links::register();
}

pub unsafe fn global() -> Id {
    std::mem::transmute::<usize, unsafe extern "C" fn(isize, usize) -> Id>(
        super::api("_dispatch_get_global_queue").expect("dispatch_get_global_queue"),
    )(0, 0)
}
