use std::cell::Cell;
use std::collections::HashMap as Map;
use std::sync::Arc;

use super::*;
use crate::mac::dispatch;
use crate::{call_block, sys};

#[derive(Default)]
pub struct Note(Cell<[Id; 3]>);

impl Drop for Note {
    fn drop(&mut self) {
        for object in self.0.get() {
            unsafe {
                objc_release(object);
            }
        }
    }
}

unsafe fn note(class: Class, n: Id, object: Id, u: Id) -> Id {
    let x = create(class);
    ivars::<Note>(x).0.set([
        if n == 0 { 0 } else { copy(n) },
        objc_retain(object),
        objc_retain(u),
    ]);
    x
}

enum Ear {
    Method(usize, Sel),
    Block(Id, Id),
    C(usize, usize),
}

unsafe impl Send for Ear {}

unsafe impl Sync for Ear {}

impl Drop for Ear {
    fn drop(&mut self) {
        unsafe {
            match self {
                Ear::Method(w, _) => {
                    objc_destroyWeak(*w);
                    drop(Box::from_raw(*w as *mut usize));
                }
                Ear::Block(b, q) => {
                    _Block_release(*b);
                    objc_release(*q);
                }
                Ear::C(..) => {}
            }
        }
    }
}

struct Entry {
    seq: u64,
    who: Id,
    object: Id,
    ear: Arc<Ear>,
}

#[derive(Default)]
pub struct Center {
    state: Mutex<(u64, Map<String, Vec<Entry>>)>,
    wide: Cell<bool>,
}

unsafe fn center(o: Id) -> &'static Center {
    ivars::<Center>(o)
}

unsafe fn listen(c: Id, who: Id, name: Id, object: Id, ear: Ear) {
    let v = center(c);
    {
        let mut state = v.state.lock().unwrap();
        state.0 += 1;
        let seq = state.0;
        state.1.entry(text(name)).or_default().push(Entry {
            seq,
            who,
            object,
            ear: Arc::new(ear),
        });
    }
    if v.wide.get() {
        mailbox();
    }
}

unsafe fn forget(c: Id, who: Id, name: Option<String>, object: Id) {
    let mut gone = vec![];
    {
        let mut state = center(c).state.lock().unwrap();
        for (n, entries) in state.1.iter_mut() {
            if name.as_ref().is_some_and(|x| x != n) {
                continue;
            }
            let mut i = 0;
            while i < entries.len() {
                if entries[i].who == who && (object == 0 || entries[i].object == object) {
                    gone.push(entries.remove(i));
                } else {
                    i += 1;
                }
            }
        }
        state.1.retain(|_, l| !l.is_empty());
    }
    drop(gone);
}

unsafe fn deliver(c: Id, n: Id) {
    let [name, object, info] = ivars::<Note>(n).0.get();
    let key = text(name);
    let v = center(c);

    let same = |o: Id| o == 0 || o == object || v.wide.get() && object != 0 && equal(o, object);
    let mut list: Vec<(u64, Id, Arc<Ear>)> = {
        let state = v.state.lock().unwrap();
        [key.as_str(), ""]
            .iter()
            .take(if key.is_empty() { 1 } else { 2 })
            .filter_map(|k| state.1.get(*k))
            .flatten()
            .filter(|e| same(e.object))
            .map(|e| (e.seq, e.who, e.ear.clone()))
            .collect()
    };
    list.sort_by_key(|e| e.0);
    let mut dead = vec![];
    for (_, who, ear) in list {
        match &*ear {
            Ear::Method(w, q) => {
                let o = objc_loadWeakRetained(*w);
                if o == 0 {
                    dead.push(who);
                    continue;
                }
                std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel, Id)>(
                    objc_msgSend as *const (),
                )(o, *q, n);
                objc_release(o);
            }
            Ear::Block(b, q) if *q == 0 || super::thread::here(*q) => {
                call_block!(*b, (Id) -> (), n)
            }
            Ear::Block(b, q) => {
                let o = msg!(cls!("NSBlockOperation"), "alloc", () -> Id);
                let (b, n) = (_Block_copy(*b), objc_retain(n));
                let f = make_block(
                    call_later as *const () as usize,
                    Box::into_raw(Box::new((b, n))) as usize,
                    Some(free_later),
                );
                let o = msg!(o, "init", () -> Id);
                msg!(o, "addExecutionBlock:", (Id) -> (), f);
                _Block_release(f);
                msg!(
                    *q,
                    "addOperations:waitUntilFinished:",
                    (Id, i32) -> (),
                    array(&[o]),
                    1
                );
                objc_release(o);
            }
            Ear::C(f, ctx) => std::mem::transmute::<usize, extern "C" fn(Id, usize, Id, Id, Id)>(
                *f,
            )(c, *ctx, name, object, info),
        }
    }
    for w in dead {
        forget(c, w, None, 0);
    }
}

unsafe extern "C" fn call_later(b: usize) {
    let (f, n) = *(read_at::<usize>(b + 32) as *const (Id, Id));
    call_block!(f, (Id) -> (), n);
}

unsafe fn free_later(c: usize) {
    let (f, n) = *Box::from_raw(c as *mut (Id, Id));
    _Block_release(f);
    objc_release(n);
}

unsafe fn send(c: Id, n: Id) {
    if !center(c).wide.get() {
        return deliver(c, n);
    }
    let [name, object, info] = ivars::<Note>(n).0.get();
    let v = array(&[
        name,
        if object == 0 { cfstr("") } else { object },
        if info == 0 {
            msg!(cls!("NSDictionary"), "dictionary", () -> Id)
        } else {
            info
        },
    ]);
    let Some(bytes) = plist_binary(v) else {
        return eprintln!("yx: a distributed notification holds things that cannot be sent");
    };
    let me = unsafe { sys::getpid() }.to_string();
    let n = objc_retain(n);
    dispatch::on_main(move || unsafe {
        deliver(c, n);
        objc_release(n);
    });
    let Ok(entries) = std::fs::read_dir(folder()) else {
        return;
    };
    let Ok(unix_datagram) = std::os::unix::net::UnixDatagram::unbound() else {
        return;
    };
    let _ = unix_datagram.set_nonblocking(true);
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy() != me
            && unix_datagram
                .send_to(&bytes, entry.path())
                .is_err_and(|e| e.kind() == std::io::ErrorKind::ConnectionRefused)
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn folder() -> std::path::PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map_or_else(std::env::temp_dir, Into::into)
        .join("yx-notify")
}

fn mailbox() {
    static O: std::sync::Once = std::sync::Once::new();
    O.call_once(|| {
        let path = folder();
        let _ = std::fs::create_dir(&path);
        let _ =
            std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o700));
        let p = path.join(unsafe { sys::getpid() }.to_string());
        let _ = std::fs::remove_file(&p);
        let Ok(bind) = std::os::unix::net::UnixDatagram::bind(&p) else {
            return;
        };
        let _ = bind.set_nonblocking(true);
        watch(
            std::os::fd::AsRawFd::as_raw_fd(&bind),
            Box::new(move || unsafe {
                let mut bytes = vec![0; 256 << 10];
                while let Ok(count) = bind.recv(&mut bytes) {
                    let Some(v) = plist_read(&bytes[..count]) else {
                        continue;
                    };
                    let list = items(v);
                    if list.len() == 3 {
                        let o = if is!(list[1], "NSString")
                            && msg!(list[1], "length", () -> usize) == 0
                        {
                            0
                        } else {
                            list[1]
                        };
                        let n = note(cls!("NSNotification"), list[0], o, list[2]);
                        deliver(distributed(), n);
                        objc_release(n);
                    }
                }
            }),
        );
    });
}

pub fn default_center() -> Id {
    static C: OnceLock<Id> = OnceLock::new();
    *C.get_or_init(|| unsafe { create(class("NSNotificationCenter")) })
}

fn distributed() -> Id {
    static C: OnceLock<Id> = OnceLock::new();
    *C.get_or_init(|| unsafe {
        let c = create(class("NSDistributedNotificationCenter"));
        center(c).wide.set(true);
        c
    })
}

pub unsafe fn post(name: &str, object: Id, user_info: Id) {
    let c = default_center();
    {
        let state = center(c).state.lock().unwrap();
        if !state.1.contains_key(name) && !state.1.contains_key("") {
            return;
        }
    }
    let n = note(cls!("NSNotification"), cfstr(name), object, user_info);
    deliver(c, n);
    objc_release(n);
}

unsafe fn weak(object: Id) -> usize {
    let w = Box::into_raw(Box::new(0usize)) as usize;
    objc_initWeak(w, object);
    w
}

crate::classes! {
    class NSNotification: NSObject [Note] {
        + "notificationWithName:object:" "@@:@@"
        fn(me: Id, s: Sel, n: Id, o: Id) -> Id {
            auto(note(me, n, o, 0))
        }

        + "notificationWithName:object:userInfo:" "@@:@@@"
        fn(me: Id, s: Sel, n: Id, o: Id, u: Id) -> Id {
            auto(note(me, n, o, u))
        }

        - "initWithName:object:userInfo:" "@@:@@@"
        fn(me: Id, s: Sel, n: Id, o: Id, u: Id) -> Id {
            ivars::<Note>(me)
                .0
                .set([copy(n), objc_retain(o), objc_retain(u)]);
            me
        }

        - "name" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Note>(me).0.get()[0]
        }

        - "object" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Note>(me).0.get()[1]
        }

        - "userInfo" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Note>(me).0.get()[2]
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            objc_retain(me)
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let [n, object, u] = ivars::<Note>(me).0.get();
            let mut t = format!("NSConcreteNotification {me:#x} {{name = {}", text(n));
            if object != 0 {
                t += &format!("; object = {}", describe(object));
            }
            if u != 0 {
                t += &format!("; userInfo = {}", describe(u));
            }
            string(&(t + "}"))
        }
    }

    class NSNotificationCenter: NSObject [Center] {
        + "defaultCenter" "@@:"
        fn(me: Id, s: Sel) -> Id {
            default_center()
        }

        - "addObserver:selector:name:object:" "v@:@:@@"
        fn(me: Id, s: Sel, o: Id, q: Sel, n: Id, x: Id) {
            if o != 0 {
                listen(me, o, n, x, Ear::Method(weak(o), q))
            }
        }

        - "addObserverForName:object:queue:usingBlock:" "@@:@@@@?"
        fn(me: Id, s: Sel, n: Id, x: Id, q: Id, b: Id) -> Id {
            let object = auto(create(cls!("__NSObserver")));
            objc_retain(object);
            listen(me, object, n, x, Ear::Block(_Block_copy(b), objc_retain(q)));
            object
        }

        - "removeObserver:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            drop_observer(me, o, None, 0)
        }

        - "removeObserver:name:object:" "v@:@@@"
        fn(me: Id, s: Sel, o: Id, n: Id, x: Id) {
            drop_observer(me, o, (n != 0).then(|| text(n)), x)
        }

        - "postNotification:" "v@:@"
        fn(me: Id, s: Sel, n: Id) {
            send(me, n)
        }

        - "postNotificationName:object:" "v@:@@"
        fn(me: Id, s: Sel, n: Id, o: Id) {
            let n = note(cls!("NSNotification"), n, o, 0);
            send(me, n);
            objc_release(n);
        }

        - "postNotificationName:object:userInfo:" "v@:@@@"
        fn(me: Id, s: Sel, n: Id, o: Id, u: Id) {
            let n = note(cls!("NSNotification"), n, o, u);
            send(me, n);
            objc_release(n);
        }
    }

    class __NSObserver: NSObject [()] {}

    class NSDistributedNotificationCenter: NSNotificationCenter [()] {
        + "defaultCenter" "@@:"
        fn(me: Id, s: Sel) -> Id {
            distributed()
        }

        + "notificationCenterForType:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            distributed()
        }

        - "addObserver:selector:name:object:suspensionBehavior:" "v@:@:@@Q"
        fn(me: Id, s: Sel, o: Id, q: Sel, n: Id, x: Id, b: usize) {
            if o != 0 {
                listen(me, o, n, x, Ear::Method(weak(o), q))
            }
        }

        - "postNotificationName:object:userInfo:deliverImmediately:" "v@:@@@c"
        fn(me: Id, s: Sel, n: Id, o: Id, u: Id, now: i8) {
            let n = note(cls!("NSNotification"), n, o, u);
            send(me, n);
            objc_release(n);
        }

        - "postNotificationName:object:userInfo:options:" "v@:@@@Q"
        fn(me: Id, s: Sel, n: Id, o: Id, u: Id, now: usize) {
            let n = note(cls!("NSNotification"), n, o, u);
            send(me, n);
            objc_release(n);
        }

        - "suspended" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "setSuspended:" "v@:c"
        fn(me: Id, s: Sel, v: i8) {}
    }

    class NSNotificationQueue: NSObject [()] {
        + "defaultQueue" "@@:"
        fn(me: Id, s: Sel) -> Id {
            static Q: OnceLock<Id> = OnceLock::new();
            *Q.get_or_init(|| create(cls!("NSNotificationQueue")))
        }

        - "enqueueNotification:postingStyle:" "v@:@Q"
        fn(me: Id, s: Sel, n: Id, k: usize) {
            if k == 3 {
                send(default_center(), n)
            } else {
                perform_on(
                    current_loop(),
                    default_center(),
                    sel("postNotification:"),
                    n,
                    false,
                    0,
                )
            }
        }

        - "enqueueNotification:postingStyle:coalesceMask:forModes:" "v@:@QQ@"
        fn(me: Id, s: Sel, n: Id, k: usize, c: usize, m: Id) {
            if k == 3 {
                send(default_center(), n)
            } else {
                let object = current_loop();
                if c != 0 {
                    msg!(
                        object,
                        "cancelPerformSelector:target:argument:",
                        (Sel, Id, Id) -> (),
                        sel("postNotification:"),
                        default_center(),
                        n
                    );
                }
                perform_on(object, default_center(), sel("postNotification:"), n, false, m)
            }
        }
    }
}

unsafe fn drop_observer(c: Id, object: Id, name: Option<String>, x: Id) {
    if object == 0 {
        return;
    }
    let token = is!(object, "__NSObserver")
        && center(c)
            .state
            .lock()
            .unwrap()
            .1
            .values()
            .flatten()
            .any(|e| e.who == object);
    forget(c, object, name, x);
    if token
        && !center(c)
            .state
            .lock()
            .unwrap()
            .1
            .values()
            .flatten()
            .any(|e| e.who == object)
    {
        objc_release(object);
    }
}

crate::apis_c! {
    fn CFNotificationCenterGetLocalCenter() -> Id {
        default_center()
    }

    fn CFNotificationCenterGetDistributedCenter() -> Id {
        distributed()
    }

    fn CFNotificationCenterGetDarwinNotifyCenter() -> Id {
        distributed()
    }

    fn CFNotificationCenterAddObserver(c: Id, who: usize, f: usize, n: Id, o: Id, b: isize) {
        listen(c, who, n, o, Ear::C(f, who))
    }

    fn CFNotificationCenterRemoveObserver(c: Id, who: usize, n: Id, o: Id) {
        forget(c, who, (n != 0).then(|| text(n)), o)
    }

    fn CFNotificationCenterRemoveEveryObserver(c: Id, who: usize) {
        forget(c, who, None, 0)
    }

    fn CFNotificationCenterPostNotification(c: Id, n: Id, o: Id, u: Id, now: u8) {
        let n = note(cls!("NSNotification"), n, o, u);
        send(c, n);
        objc_release(n);
    }

    fn CFNotificationCenterPostNotificationWithOptions(c: Id, n: Id, o: Id, u: Id, k: usize) {
        let n = note(cls!("NSNotification"), n, o, u);
        send(c, n);
        objc_release(n);
    }
}

pub fn constants(v: &mut HashMap<&'static str, usize>) {
    string_constants(v, "NSLocalNotificationCenterType");
}
