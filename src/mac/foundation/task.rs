use std::cell::Cell;
use std::ffi::c_char;
use std::os::fd::RawFd;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64};
use std::sync::Condvar;

use super::*;
use crate::library::c;
use crate::mac::api;
use crate::mac::graphics::{Point, Rect};

pub struct Handle(AtomicI32, AtomicBool);

impl Default for Handle {
    fn default() -> Handle {
        Handle(AtomicI32::new(-1), AtomicBool::new(false))
    }
}

impl Handle {
    fn close(&self) {
        let f = self.0.swap(-1, AcqRel);
        if f >= 0 {
            unsafe {
                libc_close(f);
            }
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        if self.1.load(Relaxed) {
            self.close();
        }
    }
}

extern "C" {
    #[link_name = "close"]
    fn libc_close(f: i32) -> i32;

    #[link_name = "pipe2"]
    fn libc_pipe2(f: *mut [i32; 2], o: i32) -> i32;

    #[link_name = "lseek"]
    fn libc_lseek(f: i32, o: i64, w: i32) -> i64;

    #[link_name = "ftruncate"]
    fn libc_ftruncate(f: i32, n: i64) -> i32;

    #[link_name = "fsync"]
    fn libc_fsync(f: i32) -> i32;

    #[link_name = "read"]
    fn libc_read(f: i32, b: *mut u8, n: usize) -> isize;

    #[link_name = "write"]
    fn libc_write(f: i32, b: *const u8, n: usize) -> isize;

    #[link_name = "waitpid"]
    fn libc_waitpid(p: i32, s: *mut i32, o: i32) -> i32;

    #[link_name = "kill"]
    fn libc_kill(p: i32, s: i32) -> i32;
}

pub unsafe fn handle(raw_fd: RawFd, close: bool) -> Id {
    let o = create(cls!("NSFileHandle"));
    let h = ivars::<Handle>(o);
    h.0.store(raw_fd, Relaxed);
    h.1.store(close, Relaxed);
    auto(o)
}

unsafe fn fd_of(me: Id) -> i32 {
    ivars::<Handle>(me).0.load(Acquire)
}

unsafe fn opened(p: Id, r: bool, w: bool) -> Result<Id, std::io::Error> {
    let f = std::fs::OpenOptions::new().read(r).write(w).open(text(p))?;
    Ok(handle(std::os::fd::IntoRawFd::into_raw_fd(f), true))
}

unsafe fn opened_url(u: Id, r: bool, w: bool, e: usize) -> Id {
    let path = path_of(u);
    opened(string(&path), r, w).unwrap_or_else(|x| {
        if e != 0 {
            write_at(e, file_error(&x, &path, w));
        }
        0
    })
}

unsafe fn take(f: i32, count: usize, all: bool) -> std::io::Result<Vec<u8>> {
    let mut bytes: Vec<u8> = vec![];
    while bytes.len() < count {
        let at = bytes.len();
        let k = (count - at).min(if all { 1 << 20 } else { 64 << 10 });
        bytes.resize(at + k, 0);
        let result = libc_read(f, bytes.as_mut_ptr().add(at), k);
        bytes.truncate(at + result.max(0) as usize);
        if result < 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error);
        }
        if result == 0 || !all {
            break;
        }
    }
    Ok(bytes)
}

unsafe fn give(f: i32, mut bytes: &[u8]) -> std::io::Result<()> {
    while !bytes.is_empty() {
        let result = libc_write(f, bytes.as_ptr(), bytes.len());
        if result < 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error);
        }
        bytes = &bytes[result as usize..];
    }
    Ok(())
}

unsafe fn must<T>(selector: Sel, r: std::io::Result<T>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => raise(
            "NSFileHandleOperationException",
            &format!("*** -[NSFileHandle {}]: {e}", sel_name(selector)),
        ),
    }
}

unsafe fn seek(me: Id, selector: Sel, o: i64, w: i32) -> u64 {
    let result = libc_lseek(fd_of(me), o, w);
    must(
        selector,
        if result < 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(result as u64)
        },
    )
}

unsafe fn tell<T>(r: std::io::Result<T>, e: usize, write: bool) -> Option<T> {
    r.map_err(|x| {
        if e != 0 {
            write_at(e, file_error(&x, "", write))
        }
    })
    .ok()
}

#[derive(Default)]
struct Job {
    state: u8,
    pid: i32,
    status: i32,
    signal: bool,
}

#[derive(Default)]
struct Task {
    path: Slot,
    args: Slot,
    env: Slot,
    dir: Slot,
    streams: [Slot; 3],
    ended: Slot,
    job: Mutex<Job>,
    bell: Condvar,
}

#[derive(Default)]
struct Slot(AtomicUsize);

impl Slot {
    unsafe fn put(&self, o: Id) {
        objc_release(self.0.swap(objc_retain(o), AcqRel));
    }

    unsafe fn copy(&self, o: Id) {
        objc_release(self.0.swap(if o == 0 { 0 } else { copy(o) }, AcqRel));
    }

    fn get(&self) -> Id {
        self.0.load(Acquire)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        unsafe {
            objc_release(self.0.load(Relaxed));
        }
    }
}

unsafe fn task(me: Id) -> &'static Task {
    ivars(me)
}

unsafe fn unstarted(me: Id) -> &'static Task {
    let t = task(me);
    let state = t.job.lock().unwrap().state;
    if state != 0 {
        raise("NSInvalidArgumentException", "task already launched");
    }
    t
}

unsafe fn launch(me: Id) -> Result<(), i32> {
    let t = unstarted(me);
    let c = |s: String| std::ffi::CString::new(s.replace('\0', "")).unwrap();
    if t.path.get() == 0 {
        return Err(2);
    }
    let path = text(t.path.get());
    {
        use std::os::unix::fs::PermissionsExt;
        let info = std::fs::metadata(&path).map_err(|_| 2)?;
        if !info.is_file() || info.permissions().mode() & 0o111 == 0 {
            return Err(13);
        }
    }
    let path = c(path);
    let args: Vec<_> = items(t.args.get())
        .into_iter()
        .map(|a| c(text(a)))
        .collect();
    let mut list = vec![path.as_ptr() as usize];
    list.extend(args.iter().map(|a| a.as_ptr() as usize));
    list.push(0);
    let env: Vec<_> = if t.env.get() == 0 {
        vec![]
    } else {
        pairs(t.env.get())
            .into_iter()
            .map(|(k, v)| c(format!("{}={}", text(k), text(v))))
            .collect()
    };
    let mut e: Vec<usize> = env.iter().map(|x| x.as_ptr() as usize).collect();
    e.push(0);
    let f = |n: &str| api(n).expect("posix_spawn is part of this program");
    let (mut acts, mut attr) = (0usize, 0usize);
    let (a, at) = (
        &mut acts as *mut usize as usize,
        &mut attr as *mut usize as usize,
    );
    c!(f("_posix_spawn_file_actions_init"), (usize) -> i32, a);
    c!(f("_posix_spawnattr_init"), (usize) -> i32, at);
    c!(
        f("_posix_spawnattr_setflags"),
        (usize, i16) -> i32,
        at,
        0x4000
    );
    let mut close = vec![];
    let mut from = [0, 1, 2];
    for (i, slot) in t.streams.iter().enumerate() {
        let o = slot.get();
        if o == 0 {
            continue;
        }
        let h = if is!(o, "NSPipe") {
            let e = ivars::<[Slot; 2]>(o)[(i > 0) as usize].get();
            close.push(e);
            e
        } else {
            o
        };
        from[i] = fd_of(h);
    }

    for (i, x) in from.iter().enumerate() {
        if *x != i as i32 && *x >= 0 {
            c!(
                f("_posix_spawn_file_actions_adddup2"),
                (usize, i32, i32) -> i32,
                a,
                *x,
                200 + i as i32
            );
        }
    }
    for (i, x) in from.iter().enumerate() {
        let i = i as i32;
        c!(
            f("_posix_spawn_file_actions_adddup2"),
            (usize, i32, i32) -> i32,
            a,
            if *x != i && *x >= 0 { 200 + i } else { i },
            i
        );
    }
    let dir = (t.dir.get() != 0).then(|| c(text(t.dir.get())));
    if let Some(d) = &dir {
        c!(
            f("_posix_spawn_file_actions_addchdir_np"),
            (usize, *const c_char) -> i32,
            a,
            d.as_ptr()
        );
    }
    let mut pid = 0i32;
    let result = c!(
        f("_posix_spawn"),
        (*mut i32, *const c_char, usize, usize, *const usize, *const usize) -> i32,
        &mut pid,
        path.as_ptr(),
        a,
        at,
        list.as_ptr(),
        if t.env.get() == 0 {
            std::ptr::null()
        } else {
            e.as_ptr()
        }
    );
    c!(f("_posix_spawn_file_actions_destroy"), (usize) -> i32, a);
    c!(f("_posix_spawnattr_destroy"), (usize) -> i32, at);
    if result != 0 {
        return Err(result);
    }
    {
        let mut j = t.job.lock().unwrap();
        j.state = 1;
        j.pid = pid;
    }
    for h in close {
        ivars::<Handle>(h).close();
    }
    objc_retain(me);
    let w = std::thread::Builder::new()
        .stack_size(256 << 10)
        .spawn(move || {
            crate::mac::system::thread_start();
            let mut s = 0;
            while libc_waitpid(pid, &mut s, 0) < 0
                && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted
            {
            }
            let t = task(me);
            {
                let mut j = t.job.lock().unwrap();
                j.state = 2;
                j.signal = s & 127 != 0;
                j.status = if j.signal { s & 127 } else { s >> 8 & 255 };
            }
            t.bell.notify_all();
            pooled(|| {
                let b = t.ended.get();
                if b != 0 {
                    crate::call_block!(b, (Id) -> (), me);
                }
                perform_on(main_loop(), me, sel("_taskEnded"), 0, false, 0);
            });
            objc_release(me);
        });
    if w.is_err() {
        objc_release(me);
        return Err(35);
    }
    Ok(())
}

unsafe fn job<R>(me: Id, f: impl FnOnce(&Job) -> R) -> R {
    f(&task(me).job.lock().unwrap())
}

unsafe fn over<R>(me: Id, f: impl FnOnce(&Job) -> R) -> R {
    if job(me, |j| j.state) != 2 {
        raise(
            "NSInvalidArgumentException",
            "task still running or not launched",
        );
    }
    job(me, f)
}

unsafe fn signal(me: Id, s: i32) {
    let j = task(me).job.lock().unwrap();
    if j.state == 1 {
        libc_kill(j.pid, s);
    }
}

#[derive(Default)]
struct Activity {
    name: Slot,
    block: Slot,
    every: Cell<f64>,
    slack: Cell<f64>,
    repeats: Cell<bool>,
    quality: Cell<isize>,
    run: AtomicU64,
}

unsafe fn plan(me: Id) {
    struct Due(Id, u64);
    let activity = ivars::<Activity>(me);
    let d = Box::into_raw(Box::new(Due(objc_retain(me), activity.run.load(Acquire)))) as usize;

    unsafe extern "C" fn due(pointer: usize) {
        let due = Box::from_raw(pointer as *mut Due);
        let a = ivars::<Activity>(due.0);
        let b = a.block.get();
        if a.run.load(Acquire) != due.1 || b == 0 {
            objc_release(due.0);
            return;
        }

        unsafe extern "C" fn finished(b: usize, how: isize) {
            let d = &*(read_at::<usize>(b + 32) as *const Due);
            let a = ivars::<Activity>(d.0);
            if a.run
                .compare_exchange(d.1, d.1 + 1, AcqRel, Relaxed)
                .is_ok()
                && (how == 2 || a.repeats.get())
            {
                plan(d.0);
            }
        }

        unsafe fn gone(p: usize) {
            let d = Box::from_raw(p as *mut Due);
            objc_release(d.0);
        }
        pooled(|| {
            let done = make_block(
                finished as *const () as usize,
                Box::into_raw(due) as usize,
                Some(gone),
            );
            crate::call_block!(b, (Id) -> (), done);
            objc_release(done);
        });
    }
    let q = c!(
        api("_dispatch_get_global_queue").unwrap(),
        (isize, usize) -> Id,
        -2,
        0
    );
    let t = c!(
        api("_dispatch_time").unwrap(),
        (u64, i64) -> u64,
        0,
        (activity.every.get().clamp(0.0, 1e9) * 1e9) as i64
    );
    c!(
        api("_dispatch_after_f").unwrap(),
        (u64, Id, usize, usize) -> (),
        t,
        q,
        d,
        due as *const () as usize
    );
}

unsafe fn no_script() -> Id {
    let object = msg!(class("NSMutableDictionary"), "dictionary", () -> Id);
    for (key, v) in [
        ("NSAppleScriptErrorNumber", integer(-1753)),
        (
            "NSAppleScriptErrorMessage",
            string("AppleScript is not supported here."),
        ),
    ] {
        msg!(object, "setObject:forKey:", (Id, Id) -> (), v, cfstr(key));
    }
    object
}

#[derive(Default)]
struct Predicate {
    block: Slot,
    yes: Cell<bool>,
}

unsafe fn test(me: Id, object: Id, with: Id) -> bool {
    let predicate = ivars::<Predicate>(me);
    if predicate.block.get() != 0 {
        crate::call_block!(predicate.block.get(), (Id, Id) -> bool, object, with)
    } else {
        predicate.yes.get()
    }
}

crate::classes! {
    class NSFileHandle: NSObject [Handle] {
        + "fileHandleForReadingAtPath:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            if p == 0 {
                0
            } else {
                opened(p, true, false).unwrap_or(0)
            }
        }

        + "fileHandleForWritingAtPath:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            if p == 0 {
                0
            } else {
                opened(p, false, true).unwrap_or(0)
            }
        }

        + "fileHandleForUpdatingAtPath:" "@@:@"
        fn(me: Id, s: Sel, p: Id) -> Id {
            if p == 0 {
                0
            } else {
                opened(p, true, true).unwrap_or(0)
            }
        }

        + "fileHandleForReadingFromURL:error:" "@@:@^@"
        fn(me: Id, s: Sel, u: Id, e: usize) -> Id {
            opened_url(u, true, false, e)
        }

        + "fileHandleForWritingToURL:error:" "@@:@^@"
        fn(me: Id, s: Sel, u: Id, e: usize) -> Id {
            opened_url(u, false, true, e)
        }

        + "fileHandleForUpdatingURL:error:" "@@:@^@"
        fn(me: Id, s: Sel, u: Id, e: usize) -> Id {
            opened_url(u, true, true, e)
        }

        + "fileHandleWithStandardInput" "@@:"
        fn(me: Id, s: Sel) -> Id {
            handle(0, false)
        }

        + "fileHandleWithStandardOutput" "@@:"
        fn(me: Id, s: Sel) -> Id {
            handle(1, false)
        }

        + "fileHandleWithStandardError" "@@:"
        fn(me: Id, s: Sel) -> Id {
            handle(2, false)
        }

        + "fileHandleWithNullDevice" "@@:"
        fn(me: Id, s: Sel) -> Id {
            opened(cfstr("/dev/null"), true, true).unwrap_or(0)
        }

        - "initWithFileDescriptor:" "@@:i"
        fn(me: Id, s: Sel, f: i32) -> Id {
            ivars::<Handle>(me).0.store(f, Release);
            me
        }

        - "initWithFileDescriptor:closeOnDealloc:" "@@:ic"
        fn(me: Id, s: Sel, f: i32, c: bool) -> Id {
            let h = ivars::<Handle>(me);
            h.0.store(f, Release);
            h.1.store(c, Release);
            me
        }

        - "fileDescriptor" "i@:"
        fn(me: Id, s: Sel) -> i32 {
            fd_of(me)
        }

        - "availableData" "@@:"
        fn(me: Id, s: Sel) -> Id {
            data(&must(s, take(fd_of(me), usize::MAX, false)))
        }

        - "readDataToEndOfFile" "@@:"
        fn(me: Id, s: Sel) -> Id {
            data(&must(s, take(fd_of(me), usize::MAX, true)))
        }

        - "readDataOfLength:" "@@:Q"
        fn(me: Id, s: Sel, n: usize) -> Id {
            data(&must(s, take(fd_of(me), n, true)))
        }

        - "readDataToEndOfFileAndReturnError:" "@@:^@"
        fn(me: Id, s: Sel, e: usize) -> Id {
            tell(take(fd_of(me), usize::MAX, true), e, false).map_or(0, |b| data(&b))
        }

        - "readDataUpToLength:error:" "@@:Q^@"
        fn(me: Id, s: Sel, n: usize, e: usize) -> Id {
            tell(take(fd_of(me), n, true), e, false).map_or(0, |b| data(&b))
        }

        - "writeData:" "v@:@"
        fn(me: Id, s: Sel, d: Id) {
            must(s, give(fd_of(me), bytes(d)))
        }

        - "writeData:error:" "c@:@^@"
        fn(me: Id, s: Sel, d: Id, e: usize) -> bool {
            tell(give(fd_of(me), bytes(d)), e, true).is_some()
        }

        - "seekToEndOfFile" "Q@:"
        fn(me: Id, s: Sel) -> u64 {
            seek(me, s, 0, 2)
        }

        - "seekToFileOffset:" "v@:Q"
        fn(me: Id, s: Sel, o: u64) {
            seek(me, s, o as i64, 0);
        }

        - "offsetInFile" "Q@:"
        fn(me: Id, s: Sel) -> u64 {
            seek(me, s, 0, 1)
        }

        - "truncateFileAtOffset:" "v@:Q"
        fn(me: Id, s: Sel, o: u64) {
            if libc_ftruncate(fd_of(me), o as i64) < 0 {
                must::<()>(s, Err(std::io::Error::last_os_error()));
            }
            seek(me, s, o as i64, 0);
        }

        - "synchronizeFile" "v@:"
        fn(me: Id, s: Sel) {
            libc_fsync(fd_of(me));
        }

        - "closeFile" "v@:"
        fn(me: Id, s: Sel) {
            ivars::<Handle>(me).close()
        }

        - "closeAndReturnError:" "c@:^@"
        fn(me: Id, s: Sel, e: usize) -> bool {
            ivars::<Handle>(me).close();
            true
        }
    }

    class NSPipe: NSObject [[Slot; 2]] {
        + "pipe" "@@:"
        fn(me: Id, s: Sel) -> Id {
            auto(msg!(msg!(me, "alloc", () -> Id), "init", () -> Id))
        }

        - "init" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let mut p = [0; 2];
            if libc_pipe2(&mut p, 0o2000000) < 0 {
                objc_release(me);
                return 0;
            }
            for i in 0..2 {
                ivars::<[Slot; 2]>(me)[i].put(handle(p[i], true));
            }
            me
        }

        - "fileHandleForReading" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<[Slot; 2]>(me)[0].get()
        }

        - "fileHandleForWriting" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<[Slot; 2]>(me)[1].get()
        }
    }

    class NSTask: NSObject [Task] {
        + "launchedTaskWithLaunchPath:arguments:" "@@:@@"
        fn(me: Id, s: Sel, p: Id, a: Id) -> Id {
            let object = auto(create(me));
            msg!(object, "setLaunchPath:", (Id) -> (), p);
            msg!(object, "setArguments:", (Id) -> (), a);
            msg!(object, "launch", () -> ());
            object
        }

        + "launchedTaskWithExecutableURL:arguments:error:terminationHandler:" "@@:@@^@@?"
        fn(me: Id, s: Sel, u: Id, a: Id, e: usize, b: Id) -> Id {
            let object = auto(create(me));
            msg!(object, "setExecutableURL:", (Id) -> (), u);
            msg!(object, "setArguments:", (Id) -> (), a);
            msg!(object, "setTerminationHandler:", (Id) -> (), b);
            if msg!(object, "launchAndReturnError:", (usize) -> bool, e) {
                object
            } else {
                0
            }
        }

        - "setLaunchPath:" "v@:@"
        fn(me: Id, s: Sel, p: Id) {
            unstarted(me).path.copy(p)
        }

        - "launchPath" "@@:"
        fn(me: Id, s: Sel) -> Id {
            task(me).path.get()
        }

        - "setExecutableURL:" "v@:@"
        fn(me: Id, s: Sel, u: Id) {
            unstarted(me)
                .path
                .put(if u == 0 { 0 } else { string(&path_of(u)) })
        }

        - "executableURL" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let path = task(me).path.get();
            if path == 0 {
                0
            } else {
                file_url(&text(path), Some(false))
            }
        }

        - "setArguments:" "v@:@"
        fn(me: Id, s: Sel, a: Id) {
            unstarted(me).args.copy(a)
        }

        - "arguments" "@@:"
        fn(me: Id, s: Sel) -> Id {
            task(me).args.get()
        }

        - "setEnvironment:" "v@:@"
        fn(me: Id, s: Sel, a: Id) {
            unstarted(me).env.copy(a)
        }

        - "environment" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let env = task(me).env.get();
            if env != 0 {
                env
            } else {
                msg!(
                    msg!(cls!("NSProcessInfo"), "processInfo", () -> Id),
                    "environment",
                    () -> Id
                )
            }
        }

        - "setCurrentDirectoryPath:" "v@:@"
        fn(me: Id, s: Sel, a: Id) {
            unstarted(me).dir.copy(a)
        }

        - "setCurrentDirectoryURL:" "v@:@"
        fn(me: Id, s: Sel, u: Id) {
            unstarted(me)
                .dir
                .put(if u == 0 { 0 } else { string(&path_of(u)) })
        }

        - "currentDirectoryPath" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let dir = task(me).dir.get();
            if dir != 0 {
                dir
            } else {
                string(
                    &std::env::current_dir()
                        .unwrap_or_default()
                        .to_string_lossy(),
                )
            }
        }

        - "setStandardInput:" "v@:@"
        fn(me: Id, s: Sel, a: Id) {
            unstarted(me).streams[0].put(a)
        }

        - "setStandardOutput:" "v@:@"
        fn(me: Id, s: Sel, a: Id) {
            unstarted(me).streams[1].put(a)
        }

        - "setStandardError:" "v@:@"
        fn(me: Id, s: Sel, a: Id) {
            unstarted(me).streams[2].put(a)
        }

        - "standardInput" "@@:"
        fn(me: Id, s: Sel) -> Id {
            task(me).streams[0].get()
        }

        - "standardOutput" "@@:"
        fn(me: Id, s: Sel) -> Id {
            task(me).streams[1].get()
        }

        - "standardError" "@@:"
        fn(me: Id, s: Sel) -> Id {
            task(me).streams[2].get()
        }

        - "setQualityOfService:" "v@:q"
        fn(me: Id, s: Sel, q: isize) {}

        - "setTerminationHandler:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            task(me).ended.copy(b)
        }

        - "terminationHandler" "@?@:"
        fn(me: Id, s: Sel) -> Id {
            task(me).ended.get()
        }

        - "launch" "v@:"
        fn(me: Id, s: Sel) {
            if launch(me).is_err() {
                raise("NSInvalidArgumentException", "launch path not accessible");
            }
        }

        - "launchAndReturnError:" "c@:^@"
        fn(me: Id, s: Sel, e: usize) -> bool {
            match launch(me) {
                Ok(()) => true,
                Err(number) => {
                    if e != 0 {
                        write_at(
                            e,
                            match number {
                                2 => error("NSCocoaErrorDomain", 4, "The file doesn’t exist."),
                                13 => error(
                                    "NSCocoaErrorDomain",
                                    257,
                                    "The file couldn’t be opened because you don’t have \
                                     permission to view it.",
                                ),
                                n => posix_error(n),
                            },
                        );
                    }
                    false
                }
            }
        }

        - "isRunning" "c@:"
        fn(me: Id, s: Sel) -> bool {
            job(me, |j| j.state == 1)
        }

        - "processIdentifier" "i@:"
        fn(me: Id, s: Sel) -> i32 {
            job(me, |j| j.pid)
        }

        - "terminationStatus" "i@:"
        fn(me: Id, s: Sel) -> i32 {
            over(me, |j| j.status)
        }

        - "terminationReason" "q@:"
        fn(me: Id, s: Sel) -> isize {
            over(me, |j| 1 + j.signal as isize)
        }

        - "terminate" "v@:"
        fn(me: Id, s: Sel) {
            signal(me, 15)
        }

        - "interrupt" "v@:"
        fn(me: Id, s: Sel) {
            signal(me, 2)
        }

        - "waitUntilExit" "v@:"
        fn(me: Id, s: Sel) {
            if crate::mac::system::is_main() {
                while job(me, |j| j.state) == 1 {
                    run_mode(cfstr("kCFRunLoopDefaultMode"), 1.0, true);
                }
                return;
            }
            let t = task(me);
            let mut j = t.job.lock().unwrap();
            while j.state == 1 {
                j = t.bell.wait(j).unwrap();
            }
        }

        - "_taskEnded" "v@:"
        fn(me: Id, s: Sel) {
            post("NSTaskDidTerminateNotification", me, 0);
        }
    }

    class NSPredicate: NSObject [Predicate] {
        + "predicateWithBlock:" "@@:@?"
        fn(me: Id, s: Sel, b: Id) -> Id {
            let o = create(me);
            ivars::<Predicate>(o).block.copy(b);
            auto(o)
        }

        + "predicateWithValue:" "@@:c"
        fn(me: Id, s: Sel, b: bool) -> Id {
            let o = create(me);
            ivars::<Predicate>(o).yes.set(b);
            auto(o)
        }

        - "evaluateWithObject:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            test(me, o, 0)
        }

        - "evaluateWithObject:substitutionVariables:" "c@:@@"
        fn(me: Id, s: Sel, o: Id, v: Id) -> bool {
            test(me, o, v)
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            objc_retain(me)
        }
    }

    class NSBackgroundActivityScheduler: NSObject [Activity] {
        - "initWithIdentifier:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            let activity = ivars::<Activity>(me);
            activity.name.copy(n);
            activity.every.set(600.0);
            me
        }

        - "identifier" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Activity>(me).name.get()
        }

        - "interval" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            ivars::<Activity>(me).every.get()
        }

        - "setInterval:" "v@:d"
        fn(me: Id, s: Sel, v: f64) {
            ivars::<Activity>(me).every.set(v)
        }

        - "tolerance" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            ivars::<Activity>(me).slack.get()
        }

        - "setTolerance:" "v@:d"
        fn(me: Id, s: Sel, v: f64) {
            ivars::<Activity>(me).slack.set(v)
        }

        - "repeats" "c@:"
        fn(me: Id, s: Sel) -> bool {
            ivars::<Activity>(me).repeats.get()
        }

        - "setRepeats:" "v@:c"
        fn(me: Id, s: Sel, v: bool) {
            ivars::<Activity>(me).repeats.set(v)
        }

        - "qualityOfService" "q@:"
        fn(me: Id, s: Sel) -> isize {
            ivars::<Activity>(me).quality.get()
        }

        - "setQualityOfService:" "v@:q"
        fn(me: Id, s: Sel, v: isize) {
            ivars::<Activity>(me).quality.set(v)
        }

        - "shouldDefer" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "scheduleWithBlock:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            let activity = ivars::<Activity>(me);
            activity.block.copy(b);
            activity.run.fetch_add(1, AcqRel);
            plan(me)
        }

        - "invalidate" "v@:"
        fn(me: Id, s: Sel) {
            let a = ivars::<Activity>(me);
            a.run.fetch_add(1, AcqRel);
        }
    }

    class NSAppleEventManager: NSObject [()] {
        + "sharedAppleEventManager" "@@:"
        fn(me: Id, s: Sel) -> Id {
            static M: OnceLock<Id> = OnceLock::new();
            *M.get_or_init(|| create(class("NSAppleEventManager")))
        }

        - "currentAppleEvent" "@@:"
        fn(me: Id, s: Sel) -> Id {
            0
        }

        - "currentReplyAppleEvent" "@@:"
        fn(me: Id, s: Sel) -> Id {
            0
        }

        - "setEventHandler:andSelector:forEventClass:andEventID:" "v@:@:II"
        fn(me: Id, s: Sel, o: Id, h: Sel, c: u32, i: u32) {
            crate::partly!("Apple events do not exist here, so a handler for them is never called")
        }

        - "removeEventHandlerForEventClass:andEventID:" "v@:II"
        fn(me: Id, s: Sel, c: u32, i: u32) {}
    }

    class NSAppleScript: NSObject [()] {
        - "initWithContentsOfURL:error:" "@@:@^@"
        fn(me: Id, s: Sel, u: Id, e: usize) -> Id {
            crate::partly!("AppleScript is not supported");
            if e != 0 {
                write_at(e, no_script());
            }
            objc_release(me);
            0
        }

        - "initWithSource:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            me
        }

        - "compileAndReturnError:" "c@:^@"
        fn(me: Id, s: Sel, e: usize) -> bool {
            crate::partly!("AppleScript is not supported");
            if e != 0 {
                write_at(e, no_script());
            }
            false
        }

        - "executeAndReturnError:" "@@:^@"
        fn(me: Id, s: Sel, e: usize) -> Id {
            crate::partly!("AppleScript is not supported");
            if e != 0 {
                write_at(e, no_script());
            }
            0
        }

        - "executeAppleEvent:error:" "@@:@^@"
        fn(me: Id, s: Sel, x: Id, e: usize) -> Id {
            crate::partly!("AppleScript is not supported");
            if e != 0 {
                write_at(e, no_script());
            }
            0
        }
    }

    class NSAppleEventDescriptor: NSObject [Slot] {
        + "nullDescriptor" "@@:"
        fn(me: Id, s: Sel) -> Id {
            auto(create(me))
        }

        + "listDescriptor" "@@:"
        fn(me: Id, s: Sel) -> Id {
            auto(create(me))
        }

        + "recordDescriptor" "@@:"
        fn(me: Id, s: Sel) -> Id {
            auto(create(me))
        }

        + "currentProcessDescriptor" "@@:"
        fn(me: Id, s: Sel) -> Id {
            auto(create(me))
        }

        + "descriptorWithString:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            let o = create(me);
            ivars::<Slot>(o).copy(t);
            auto(o)
        }

        + "descriptorWithProcessIdentifier:" "@@:i"
        fn(me: Id, s: Sel, p: i32) -> Id {
            auto(create(me))
        }

        + "descriptorWithBundleIdentifier:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            auto(create(me))
        }

        + "appleEventWithEventClass:eventID:targetDescriptor:returnID:transactionID:" "@@:II@si"
        fn(me: Id, s: Sel, c: u32, i: u32, t: Id, r: i16, n: i32) -> Id {
            auto(create(me))
        }

        - "setParamDescriptor:forKeyword:" "v@:@I"
        fn(me: Id, s: Sel, x: Id, k: u32) {}

        - "setDescriptor:forKeyword:" "v@:@I"
        fn(me: Id, s: Sel, x: Id, k: u32) {}

        - "insertDescriptor:atIndex:" "v@:@q"
        fn(me: Id, s: Sel, x: Id, i: isize) {}

        - "paramDescriptorForKeyword:" "@@:I"
        fn(me: Id, s: Sel, k: u32) -> Id {
            0
        }

        - "stringValue" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Slot>(me).get()
        }
    }
}

crate::apis_c! {
    fn NSInsetRect(r: Rect, x: f64, y: f64) -> Rect {
        Rect {
            x: r.x + x,
            y: r.y + y,
            w: r.w - 2.0 * x,
            h: r.h - 2.0 * y,
        }
    }

    fn NSPointInRect(p: Point, r: Rect) -> bool {
        p.x >= r.x && p.x < r.x + r.w && p.y >= r.y && p.y < r.y + r.h
    }
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    let z = Box::leak(Box::new([0f64; 4])) as *const _ as usize;
    for n in ["NSZeroRect", "NSZeroSize", "NSZeroPoint"] {
        map.insert(n, z);
    }
    string_constants(
        map,
        "NSTaskDidTerminateNotification NSFileHandleOperationException NSAppleScriptErrorNumber \
         NSAppleScriptErrorMessage NSAppleScriptErrorBriefMessage NSAppleScriptErrorAppName \
         NSAppleScriptErrorRange",
    );
}
