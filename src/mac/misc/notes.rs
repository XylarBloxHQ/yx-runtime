use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::*;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use super::*;
use crate::mac::foundation::{array, error, items, path_of, put_error};
use crate::mac::net::dbus::{pair, strings, text_value as st, var, Bus, Val};
use crate::mac::net::{global, job_block};
use crate::msg;
use crate::util::read_at;

const AT: (&str, &str, &str) = (
    "org.freedesktop.Notifications",
    "/org/freedesktop/Notifications",
    "org.freedesktop.Notifications",
);

const DEFAULT: &str = "com.apple.UNNotificationDefaultActionIdentifier";
const DISMISS: &str = "com.apple.UNNotificationDismissActionIdentifier";
const NONE: &str = "The desktop has no notification service.";

static DELEGATE: AtomicUsize = AtomicUsize::new(0);
static KINDS: Mutex<Id> = Mutex::new(0);
static SHOWN: Mutex<Vec<(String, u32)>> = Mutex::new(vec![]);

fn here() -> bool {
    static H: OnceLock<bool> = OnceLock::new();
    *H.get_or_init(|| {
        Bus::session().is_ok_and(|mut bus| {
            bus.running(AT.0)
                || bus
                    .call(
                        (
                            "org.freedesktop.DBus",
                            "/org/freedesktop/DBus",
                            "org.freedesktop.DBus",
                        ),
                        "ListActivatableNames",
                        &[],
                    )
                    .is_ok_and(|r| {
                        r.first()
                            .is_some_and(|l| l.list().iter().any(|n| n.text() == AT.0))
                    })
        })
    })
}

struct Note {
    key: String,
    title: String,
    text: String,
    sound: bool,
    actions: Vec<(String, String)>,
    tell_close: bool,
    picture: Option<String>,
}

fn plain(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn send(note: &Note) -> Option<(Bus, u32)> {
    let mut session = Bus::session().ok()?;
    session
        .listen("type='signal',interface='org.freedesktop.Notifications'")
        .ok()?;
    let old = SHOWN
        .lock()
        .unwrap()
        .iter()
        .find(|x| x.0 == note.key)
        .map_or(0, |x| x.1);
    let mut args = vec!["default", ""];
    for (k, t) in &note.actions {
        args.push(k);
        args.push(t);
    }
    let mut hints = vec![pair("suppress-sound", var(Val::Bool(!note.sound)))];
    if let Some(p) = &note.picture {
        hints.push(pair("image-path", var(st(p))));
    }
    let values = session
        .call(
            AT,
            "Notify",
            &[
                st("yx"),
                Val::Uint(old),
                st(""),
                st(&note.title),
                st(&plain(&note.text)),
                strings(&args),
                Val::List("{sv}".into(), hints),
                Val::Int(-1),
            ],
        )
        .ok()?;
    let id = values.first()?.number() as u32;
    let mut shown = SHOWN.lock().unwrap();
    shown.retain(|x| x.0 != note.key);
    shown.push((note.key.clone(), id));
    drop(shown);
    Some((session, id))
}

pub fn tell(title: &str, text: &str) {
    let note = Note {
        key: format!("yx {title}"),
        title: title.into(),
        text: text.into(),
        sound: false,
        actions: vec![],
        tell_close: false,
        picture: None,
    };
    std::thread::spawn(move || {
        send(&note);
    });
}

fn wait(note: &Note, bus: &mut Bus, id: u32) -> Option<String> {
    let end = Instant::now() + Duration::from_secs(1800);
    let hit = loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break None;
        }
        let Ok(signal) = bus.signal(Some(left)) else {
            break None;
        };
        if signal.body.first().is_none_or(|v| v.number() as u32 != id) {
            continue;
        }
        match &signal.member[..] {
            "ActionInvoked" => {
                let body = signal.body.get(1).map_or("", |v| v.text());
                break Some(if body == "default" {
                    DEFAULT.into()
                } else {
                    body.to_string()
                });
            }
            "NotificationClosed" => {
                break (note.tell_close && signal.body.get(1).is_some_and(|v| v.number() == 2))
                    .then(|| DISMISS.into())
            }
            _ => {}
        }
    };
    SHOWN.lock().unwrap().retain(|x| x.1 != id);
    hit
}

unsafe fn close(keys: Option<Vec<String>>) {
    let ids: Vec<u32> = SHOWN
        .lock()
        .unwrap()
        .iter()
        .filter(|x| keys.as_ref().is_none_or(|k| k.contains(&x.0)))
        .map(|x| x.1)
        .collect();
    if !ids.is_empty() {
        on_queue(global(), move || {
            if let Ok(mut bus) = Bus::session() {
                for i in ids {
                    bus.call(AT, "CloseNotification", &[Val::Uint(i)]).ok();
                }
            }
        });
    }
}

unsafe fn present(object: Id, done: Id) {
    let c = get(object, "content");
    let t = |k: &str| text(get(c, k));
    let name = t("category");
    let k = {
        let all = *KINDS.lock().unwrap();
        objc_autorelease(objc_retain(all))
    };
    let kind = if k == 0 {
        0
    } else {
        items(msg!(k, "allObjects", () -> Id))
            .into_iter()
            .find(|x| text(get(*x, "id")) == name)
            .unwrap_or(0)
    };
    let list = |a: Id| if a == 0 { vec![] } else { items(a) };
    let actions = list(get(kind, "actions"))
        .into_iter()
        .map(|a| (text(get(a, "id")), text(get(a, "title"))))
        .collect();
    let (more, body) = (t("subtitle"), t("body"));
    let picture = list(get(c, "attachments"))
        .first()
        .map(|a| text(get(*a, "path")))
        .filter(|p| !p.is_empty());
    let note = Note {
        key: text(get(object, "id")),
        title: t("title"),
        text: if more.is_empty() {
            body
        } else {
            format!("{more}\n{body}")
        },
        sound: get(c, "sound") != 0,
        actions,
        tell_close: kind != 0 && ivars::<Kind>(kind).0.load(Relaxed) & 1 != 0,
        picture,
    };
    objc_retain(object);
    let done = if done == 0 { 0 } else { _Block_copy(done) };
    std::thread::Builder::new()
        .name("notification".into())
        .stack_size(256 << 10)
        .spawn(move || {
            let sent = send(&note);
            let ok = sent.is_some();
            if done != 0 {
                pooled(|| {
                    call_block!(
                        done,
                        (Id) -> (),
                        if ok {
                            0
                        } else {
                            error("UNErrorDomain", 1, NONE)
                        }
                    );
                    _Block_release(done);
                });
            }
            let hit = sent.and_then(|(mut b, id)| wait(&note, &mut b, id));
            on_main(move || {
                const TELL: &str = "userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:";
                let delegate = DELEGATE.load(SeqCst);
                if let Some(a) = hit {
                    if delegate != 0 && responds(delegate, TELL) {
                        let r = filled(
                            "UNNotificationResponse",
                            &[
                                ("action", string(&a)),
                                ("notification", filled("UNNotification", &[("request", object)])),
                            ],
                        );
                        msg!(
                            delegate,
                            "userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:",
                            (Id, Id, Id) -> (),
                            center(),
                            r,
                            objc_autorelease(job_block(|| ()))
                        );
                    }
                }
                objc_release(object);
            });
        })
        .ok();
}

fn center() -> Id {
    static C: OnceLock<Id> = OnceLock::new();
    *C.get_or_init(|| unsafe { create(class("UNUserNotificationCenter")) })
}

unsafe extern "C" fn wanted(b: usize, o: usize) {
    let k: [usize; 2] = read_at(read_at::<usize>(b + 32));
    if o != 0 {
        present(k[0], k[1]);
    } else if k[1] != 0 {
        call_block!(k[1], (Id) -> (), 0);
    }
}

unsafe fn unwanted(pointer: usize) {
    let k = Box::from_raw(pointer as *mut [usize; 2]);
    objc_release(k[0]);
    if k[1] != 0 {
        _Block_release(k[1]);
    }
}

unsafe fn put(object: Id, key: &'static str, value: Id) {
    let c = if value == 0 {
        0
    } else {
        objc_autorelease(msg!(value, "copy", () -> Id))
    };
    set(object, key, c)
}

unsafe fn copy_as(object: Id, c: &str) -> Id {
    let n = create(class(c));
    if object != 0 {
        for key in [
            "title",
            "subtitle",
            "body",
            "info",
            "category",
            "attachments",
            "sound",
        ] {
            set(n, key, get(object, key));
        }
    }
    n
}

#[derive(Default)]
pub struct Kind(AtomicUsize);

fn may() -> isize {
    if here() {
        2
    } else {
        1
    }
}

crate::classes! {

    class UNNotificationSettings: NSObject [()] {
        - "authorizationStatus" "q@:"
        fn(me: Id, s: Sel) -> isize {
            may()
        }

        - "alertSetting" "q@:"
        fn(me: Id, s: Sel) -> isize {
            may()
        }

        - "soundSetting" "q@:"
        fn(me: Id, s: Sel) -> isize {
            may()
        }

        - "badgeSetting" "q@:"
        fn(me: Id, s: Sel) -> isize {
            0
        }
    }

    class UNNotificationSound: NSObject [()] {
        + "defaultSound" "@@:"
        fn(me: Id, s: Sel) -> Id {
            objc_autorelease(create(class("UNNotificationSound")))
        }

        + "soundNamed:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            objc_autorelease(create(class("UNNotificationSound")))
        }
    }

    class UNNotificationContent: NSObject [Bag] {
        - "title" "@@:"
        fn(me: Id, s: Sel) -> Id {
            get(me, "title")
        }

        - "subtitle" "@@:"
        fn(me: Id, s: Sel) -> Id {
            get(me, "subtitle")
        }

        - "body" "@@:"
        fn(me: Id, s: Sel) -> Id {
            get(me, "body")
        }

        - "userInfo" "@@:"
        fn(me: Id, s: Sel) -> Id {
            get(me, "info")
        }

        - "categoryIdentifier" "@@:"
        fn(me: Id, s: Sel) -> Id {
            get(me, "category")
        }

        - "attachments" "@@:"
        fn(me: Id, s: Sel) -> Id {
            get(me, "attachments")
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            copy_as(me, "UNNotificationContent")
        }

        - "mutableCopyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            copy_as(me, "UNMutableNotificationContent")
        }
    }

    class UNMutableNotificationContent: UNNotificationContent [()] {
        - "setTitle:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {
            put(me, "title", v)
        }

        - "setSubtitle:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {
            put(me, "subtitle", v)
        }

        - "setBody:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {
            put(me, "body", v)
        }

        - "setUserInfo:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {
            put(me, "info", v)
        }

        - "setCategoryIdentifier:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {
            put(me, "category", v)
        }

        - "setAttachments:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {
            put(me, "attachments", v)
        }

        - "setSound:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {
            set(me, "sound", v)
        }

        - "setBadge:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {}

        - "setThreadIdentifier:" "v@:@"
        fn(me: Id, s: Sel, v: Id) {}
    }

    class UNNotificationAttachment: NSObject [Bag] {
        + "attachmentWithIdentifier:URL:options:error:" "@@:@@@^@"
        fn(me: Id, s: Sel, i: Id, u: Id, o: Id, e: usize) -> Id {
            let path = path_of(u);
            if !std::path::Path::new(&path).exists() {
                put_error(e, || {
                    error("UNErrorDomain", 100, "The attachment file does not exist.")
                });
                return 0;
            }
            filled(
                "UNNotificationAttachment",
                &[("id", i), ("path", string(&path))],
            )
        }
    }

    class UNNotificationAction: NSObject [Bag] {
        + "actionWithIdentifier:title:options:" "@@:@@Q"
        fn(me: Id, s: Sel, i: Id, t: Id, o: usize) -> Id {
            filled("UNNotificationAction", &[("id", i), ("title", t)])
        }

        - "identifier" "@@:"
        fn(me: Id, s: Sel) -> Id {
            get(me, "id")
        }
    }

    class __YXNoteKind: NSObject [Bag] {}

    class UNNotificationCategory: __YXNoteKind [Kind] {
        + "categoryWithIdentifier:actions:intentIdentifiers:options:" "@@:@@@Q"
        fn(me: Id, s: Sel, i: Id, a: Id, n: Id, o: usize) -> Id {
            let c = filled("UNNotificationCategory", &[("id", i), ("actions", a)]);
            ivars::<Kind>(c).0.store(o, Relaxed);
            c
        }

        - "identifier" "@@:"
        fn(me: Id, s: Sel) -> Id {
            get(me, "id")
        }
    }

    class UNNotificationRequest: NSObject [Bag] {
        + "requestWithIdentifier:content:trigger:" "@@:@@@"
        fn(me: Id, s: Sel, i: Id, c: Id, t: Id) -> Id {
            filled(
                "UNNotificationRequest",
                &[
                    ("id", i),
                    (
                        "content",
                        objc_autorelease(copy_as(c, "UNNotificationContent")),
                    ),
                    ("trigger", t),
                ],
            )
        }

        - "identifier" "@@:"
        fn(me: Id, s: Sel) -> Id {
            get(me, "id")
        }

        - "content" "@@:"
        fn(me: Id, s: Sel) -> Id {
            get(me, "content")
        }

        - "trigger" "@@:"
        fn(me: Id, s: Sel) -> Id {
            get(me, "trigger")
        }
    }

    class UNNotification: NSObject [Bag] {
        - "request" "@@:"
        fn(me: Id, s: Sel) -> Id {
            get(me, "request")
        }
    }

    class UNNotificationResponse: NSObject [Bag] {
        - "actionIdentifier" "@@:"
        fn(me: Id, s: Sel) -> Id {
            get(me, "action")
        }

        - "notification" "@@:"
        fn(me: Id, s: Sel) -> Id {
            get(me, "notification")
        }
    }

    class UNUserNotificationCenter: NSObject [()] {
        + "currentNotificationCenter" "@@:"
        fn(me: Id, s: Sel) -> Id {
            center()
        }

        - "delegate" "@@:"
        fn(me: Id, s: Sel) -> Id {
            DELEGATE.load(SeqCst)
        }

        - "setDelegate:" "v@:@"
        fn(me: Id, s: Sel, d: Id) {
            DELEGATE.store(d, SeqCst)
        }

        - "requestAuthorizationWithOptions:completionHandler:" "v@:Q@?"
        fn(me: Id, s: Sel, o: usize, b: Id) {
            if b == 0 {
                return;
            }
            let b = _Block_copy(b);
            on_queue(global(), move || {
                let y = here();
                call_block!(
                    b,
                    (i8, Id) -> (),
                    y as i8,
                    if y {
                        0
                    } else {
                        error("UNErrorDomain", 1, NONE)
                    }
                );
                _Block_release(b);
            })
        }

        - "getNotificationSettingsWithCompletionHandler:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            let b = _Block_copy(b);
            on_queue(global(), move || {
                here();
                call_block!(
                    b,
                    (Id) -> (),
                    objc_autorelease(create(class("UNNotificationSettings")))
                );
                _Block_release(b);
            })
        }

        - "setNotificationCategories:" "v@:@"
        fn(me: Id, s: Sel, c: Id) {
            objc_retain(c);
            let old = std::mem::replace(&mut *KINDS.lock().unwrap(), c);
            objc_release(old);
        }

        - "addNotificationRequest:withCompletionHandler:" "v@:@@?"
        fn(me: Id, s: Sel, r: Id, b: Id) {
            if get(r, "trigger") != 0 {
                once("notifications for later are shown at once");
            }
            let r = objc_retain(r);
            let b = if b == 0 { 0 } else { _Block_copy(b) };
            on_main(move || {
                const ASK: &str =
                    "userNotificationCenter:willPresentNotification:withCompletionHandler:";
                let delegate = DELEGATE.load(SeqCst);
                let app = read_at::<usize>(
                    crate::mac::api("_NSApp").unwrap_or(&0usize as *const usize as usize),
                );
                let front = app != 0 && msg!(app, "isActive", () -> i8) != 0;
                let q = objc_autorelease(make_block(
                    wanted as *const () as usize,
                    Box::into_raw(Box::new([r, b])) as usize,
                    Some(unwanted),
                ));
                if !front {
                    present(r, b);
                } else if delegate != 0 && responds(delegate, ASK) {
                    msg!(
                        delegate,
                        "userNotificationCenter:willPresentNotification:withCompletionHandler:",
                        (Id, Id, Id) -> (),
                        center(),
                        filled("UNNotification", &[("request", r)]),
                        q
                    );
                } else if b != 0 {
                    call_block!(b, (Id) -> (), 0);
                }
            })
        }

        - "removeDeliveredNotificationsWithIdentifiers:" "v@:@"
        fn(me: Id, s: Sel, l: Id) {
            close(Some(items(l).into_iter().map(|x| text(x)).collect()))
        }

        - "removeAllDeliveredNotifications" "v@:"
        fn(me: Id, s: Sel) {
            close(None)
        }

        - "removePendingNotificationRequestsWithIdentifiers:" "v@:@"
        fn(me: Id, s: Sel, l: Id) {}

        - "removeAllPendingNotificationRequests" "v@:"
        fn(me: Id, s: Sel) {}

        - "getDeliveredNotificationsWithCompletionHandler:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            crate::partly!("the list of notifications on the screen is always empty");
            let b = _Block_copy(b);
            on_queue(global(), move || {
                call_block!(b, (Id) -> (), array(&[]));
                _Block_release(b);
            })
        }
    }
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    map.insert(
        "UNNotificationDefaultActionIdentifier",
        cell(cfstr(DEFAULT)),
    );
    map.insert(
        "UNNotificationDismissActionIdentifier",
        cell(cfstr(DISMISS)),
    );
}
