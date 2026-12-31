use super::base::*;
use super::control::text_size;
use super::{app, desk, look, ui, window};
use crate::mac::foundation;
use crate::mac::net::dbus::{self, Bus, Val};
use crate::props;

#[derive(Default)]
pub struct Alert {
    title: Own,
    info: Own,
    buttons: RefCell<Vec<Own>>,
    extra: Own,
    style: Cell<usize>,
    icon: Own,
    delegate: Weak,
    win: Own,
    check: Own,
    help: Cell<bool>,
    code: Cell<isize>,
}

fn alert_of(o: Id) -> &'static Alert {
    unsafe { ivars::<Alert>(o) }
}

unsafe fn add_button(object: Id, t: Id) -> Id {
    let buttons = alert_of(object).buttons.borrow().len();
    let b = msg!(
        class("NSButton"),
        "buttonWithTitle:target:action:",
        (Id, Id, Sel) -> Id,
        t,
        object,
        sel("yxPressed:")
    );
    msg!(b, "setTag:", (isize) -> (), 1000 + buttons as isize);
    if buttons == 0 {
        msg!(b, "setKeyEquivalent:", (Id) -> (), cfstr("\r"));
    } else if matches!(text(t).as_str(), "Cancel" | "Abbrechen") {
        msg!(b, "setKeyEquivalent:", (Id) -> (), cfstr("\u{1b}"));
    }
    alert_of(object).buttons.borrow_mut().push(Own::new(b));
    b
}

unsafe fn build(object: Id) -> Id {
    let alert = alert_of(object);
    if alert.buttons.borrow().is_empty() {
        add_button(object, cfstr("OK"));
    }
    let buttons: Vec<Id> = alert.buttons.borrow().iter().map(|b| b.get()).collect();
    let size = |x: Id| msg!(x, "frame", () -> Rect).size();
    let extra = alert.extra.get();
    const M: f64 = 20.0;
    for b in &buttons {
        msg!(*b, "sizeToFit", () -> ());
        let z = size(*b);
        msg!(
            *b,
            "setFrameSize:",
            (Size) -> (),
            Size {
                w: z.w.max(76.0),
                h: 28.0
            }
        );
    }
    let row: f64 = buttons.iter().map(|b| size(*b).w + 10.0).sum::<f64>() - 10.0;
    let wide = 420.0f64.max(row + 2.0 * M).max(if extra != 0 {
        size(extra).w + 2.0 * M
    } else {
        0.0
    });
    let inner = wide - 2.0 * M;
    let bold = look::font("sans-serif", 14.0, true);
    let small = look::font("sans-serif", 12.0, false);
    let label = |t: Id, f: Id| {
        let z = text_size(&text(t), f, inner);
        let x = msg!(
            class("NSTextField"),
            "wrappingLabelWithString:",
            (Id) -> Id,
            t
        );
        msg!(x, "setFont:", (Id) -> (), f);
        msg!(x, "setFrameSize:", (Size) -> (), Size { w: inner, h: z.h });
        x
    };
    let mut rows = vec![];
    if alert.title.get() != 0 && !text(alert.title.get()).is_empty() {
        rows.push(label(alert.title.get(), bold));
    }
    if alert.info.get() != 0 && !text(alert.info.get()).is_empty() {
        rows.push(label(alert.info.get(), small));
    }
    if extra != 0 {
        rows.push(extra);
    }
    if alert.help.get() {
        rows.push(alert.check.get());
    }
    let high = M + rows.iter().map(|r| size(*r).h + 12.0).sum::<f64>() + 8.0 + 28.0 + M;
    let win = msg!(
        msg!(class("NSPanel"), "alloc", () -> Id),
        "initWithContentRect:styleMask:backing:defer:",
        (Rect, usize, usize, i8) -> Id,
        Rect {
            x: 0.0,
            y: 0.0,
            w: wide,
            h: high
        },
        1,
        2,
        0
    );
    msg!(win, "setReleasedWhenClosed:", (i32) -> (), 0);
    msg!(win, "setTitle:", (Id) -> (), string(&app::name()));
    let content = window::content(win);
    let mut y = high - M;
    for r in rows {
        y -= size(r).h;
        msg!(r, "setFrameOrigin:", (Point) -> (), Point { x: M, y });
        msg!(content, "addSubview:", (Id) -> (), r);
        y -= 12.0;
    }
    let mut x = wide - M;
    for b in buttons {
        x -= size(b).w;
        msg!(b, "setFrameOrigin:", (Point) -> (), Point { x, y: M });
        msg!(content, "addSubview:", (Id) -> (), b);
        x -= 10.0;
    }
    msg!(win, "center", () -> ());
    alert.win.adopt(win);
    win
}

unsafe fn sheet(object: Id, on: Id, done: Id) {
    if on == 0 || !window::exists(on) {
        let c = msg!(object, "runModal", () -> isize);
        if done != 0 {
            crate::call_block!(done, (isize) -> (), c);
        }
        return;
    }
    objc_retain(object);
    msg!(
        on,
        "beginSheet:completionHandler:",
        (Id, Id) -> (),
        build(object),
        done
    );
}

#[derive(Default)]
pub struct Files {
    title: Own,
    message: Own,
    prompt: Own,
    kinds: Own,
    endings: Own,
    start: Own,
    name: Own,
    many: Cell<bool>,
    no_files: Cell<bool>,
    folders: Cell<bool>,
    hidden: Cell<bool>,
    create: Cell<bool>,
    links: Cell<bool>,
    other: Cell<bool>,
    found: RefCell<Vec<String>>,
    then: RefCell<Option<Box<dyn FnOnce(isize)>>>,
}

fn panel_of(o: Id) -> &'static Files {
    unsafe { ivars::<Files>(o) }
}

fn unescape(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < bytes.len() {
        match (
            bytes[i],
            text.get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok()),
        ) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn ask(save: bool, parent: &str, title: &str, options: Vec<Val>) -> Result<Vec<String>, String> {
    let e = |e| format!("{e:?}");
    let mut session = Bus::session().map_err(e)?;
    const TO: (&str, &str, &str) = (
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.FileChooser",
    );
    session
        .listen("type='signal',interface='org.freedesktop.portal.Request',member='Response'")
        .map_err(e)?;
    let values = session
        .call(
            TO,
            if save { "SaveFile" } else { "OpenFile" },
            &[
                dbus::text_value(parent),
                dbus::text_value(title),
                Val::List("{sv}".into(), options),
            ],
        )
        .map_err(e)?;
    let path = values.first().map_or("", |v| v.text()).to_string();
    loop {
        let signal = session.signal(None).map_err(e)?;
        if signal.path != path || signal.member != "Response" {
            continue;
        }
        if signal.body.first().is_none_or(|v| v.number() != 0) {
            return Ok(vec![]);
        }
        let Some(results) = signal.body.get(1) else {
            return Err("FileChooser returned no results".into());
        };
        return Ok(results
            .list()
            .iter()
            .filter_map(|x| match x {
                Val::Pair(x) if x.0.text() == "uris" => Some(
                    x.1.list()
                        .iter()
                        .filter_map(|u| u.text().strip_prefix("file://").map(unescape))
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
            .flatten()
            .collect());
    }
}

fn portal_parent(preferred: Id) -> (String, usize) {
    let key = if window::exists(preferred) {
        preferred
    } else {
        app::key()
    };
    ui::portal_parent(key)
}

unsafe fn choose(object: Id, preferred: Id, then: impl FnOnce(isize) + 'static) {
    let panel = panel_of(object);
    let save = !is_kind(object, "NSOpenPanel");
    let opt = |k: &str, v: Val| dbus::pair(k, dbus::var(v));
    let mut values = vec![opt("modal", Val::Bool(true))];
    let mut ends: Vec<String> = each(panel.endings.get())
        .into_iter()
        .map(|e| text(e))
        .collect();
    for k in each(panel.kinds.get()) {
        ends.extend(desk::endings(k));
    }
    if !save {
        values.push(opt("multiple", Val::Bool(panel.many.get())));
        values.push(opt(
            "directory",
            Val::Bool(panel.no_files.get() && panel.folders.get()),
        ));
    } else if panel.name.get() != 0 {
        values.push(opt(
            "current_name",
            dbus::text_value(&text(panel.name.get())),
        ));
    }
    if panel.prompt.get() != 0 {
        values.push(opt(
            "accept_label",
            dbus::text_value(&text(panel.prompt.get())),
        ));
    }
    if panel.start.get() != 0 {
        let mut b = text(msg!(panel.start.get(), "path", () -> Id)).into_bytes();
        b.push(0);
        values.push(opt("current_folder", Val::Bytes(b)));
    }
    if !ends.is_empty() && !panel.no_files.get() {
        let mut g: Vec<Val> = vec![];
        for end in &ends {
            let any: String = end
                .chars()
                .map(|letter| {
                    if letter.is_alphabetic() {
                        format!("[{}{}]", letter.to_lowercase(), letter.to_uppercase())
                    } else {
                        letter.to_string()
                    }
                })
                .collect();
            g.push(Val::Struct(vec![
                Val::Uint(0),
                dbus::text_value(&format!("*.{any}")),
            ]));
        }
        let name = ends
            .iter()
            .map(|e| format!("*.{e}"))
            .collect::<Vec<_>>()
            .join(", ");
        values.push(opt(
            "filters",
            Val::List(
                "(sa(us))".into(),
                vec![Val::Struct(vec![
                    dbus::text_value(&name),
                    Val::List("(us)".into(), g),
                ])],
            ),
        ));
    }
    let t = if panel.message.get() != 0 {
        text(panel.message.get())
    } else if panel.title.get() != 0 {
        text(panel.title.get())
    } else if save {
        "Save".into()
    } else {
        "Open".into()
    };
    panel.found.borrow_mut().clear();
    *panel.then.borrow_mut() = Some(Box::new(then));
    objc_retain(object);
    let (parent, exported) = portal_parent(preferred);
    std::thread::spawn(move || {
        let lines = ask(save, &parent, &t, values).unwrap_or_else(|e| {
            eprintln!("yx: the desktop's file dialog did not work: {e}");
            vec![]
        });
        ui::release_portal_parent(exported);
        pooled(|| {
            let list: Vec<Id> = lines.iter().map(|f| string(f)).collect();

            foundation::perform_on(
                foundation::main_loop(),
                object,
                sel("yxChosen:"),
                list_of(&list),
                false,
                0,
            );
        })
    });
}

unsafe fn urls(object: Id) -> Id {
    let found: Vec<Id> = panel_of(object)
        .found
        .borrow()
        .iter()
        .map(|f| msg!(class("NSURL"), "fileURLWithPath:", (Id) -> Id, string(f)))
        .collect();
    list_of(&found)
}

unsafe fn panel(key: Id) -> Id {
    let o = objc_autorelease(create(key));
    let panel = panel_of(o);
    panel.create.set(true);
    panel.links.set(true);
    o
}

pub fn setup() {
    register();
    alerts();
    panels();
}

props! { alerts, NSAlert, Alert {
    c "messageText" "setMessageText:" title Id,
    c "informativeText" "setInformativeText:" info Id,
    o "accessoryView" "setAccessoryView:" extra Id,
    n "alertStyle" "setAlertStyle:" style usize,
    o "icon" "setIcon:" icon Id,
    w "delegate" "setDelegate:" delegate Id,
    b "showsSuppressionButton" "setShowsSuppressionButton:" help bool
} }

props! { panels, NSSavePanel, Files {
    c "title" "setTitle:" title Id,
    c "message" "setMessage:" message Id,
    c "prompt" "setPrompt:" prompt Id,
    o "allowedContentTypes" "setAllowedContentTypes:" kinds Id,
    o "allowedFileTypes" "setAllowedFileTypes:" endings Id,
    o "directoryURL" "setDirectoryURL:" start Id,
    c "nameFieldStringValue" "setNameFieldStringValue:" name Id,
    b "allowsMultipleSelection" "setAllowsMultipleSelection:" many bool,
    b "canChooseDirectories" "setCanChooseDirectories:" folders bool,
    b "showsHiddenFiles" "setShowsHiddenFiles:" hidden bool,
    b "canCreateDirectories" "setCanCreateDirectories:" create bool,
    b "resolvesAliases" "setResolvesAliases:" links bool,
    b "allowsOtherFileTypes" "setAllowsOtherFileTypes:" other bool
} }

classes! {
    class NSAlert: NSObject [Alert] {
        - "init" "@@:"
        fn(me: Id, s: Sel) -> Id {
            alert_of(me).check.set(msg!(
                class("NSButton"),
                "checkboxWithTitle:target:action:",
                (Id, Id, Sel) -> Id,
                cfstr("Do not show this message again"),
                0,
                0
            ));
            me
        }

        + "alertWithError:" "@@:@"
        fn(me: Id, s: Sel, e: Id) -> Id {
            let o = new("NSAlert");
            if e != 0 {
                alert_of(o).title.set(msg!(e, "localizedDescription", () -> Id));
            }
            o
        }

        - "addButtonWithTitle:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            add_button(me, t)
        }

        - "buttons" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let l: Vec<Id> = alert_of(me).buttons.borrow().iter().map(|b| b.get()).collect();
            list_of(&l)
        }

        - "suppressionButton" "@@:"
        fn(me: Id, s: Sel) -> Id {
            alert_of(me).check.get()
        }

        - "window" "@@:"
        fn(me: Id, s: Sel) -> Id {
            if alert_of(me).win.get() == 0 {
                build(me);
            }
            alert_of(me).win.get()
        }

        - "layout" "v@:"
        fn(me: Id, s: Sel) {}

        - "runModal" "q@:"
        fn(me: Id, s: Sel) -> isize {
            objc_retain(me);
            let w = build(me);
            app::modal(w);
            msg!(w, "orderOut:", (Id) -> (), 0);
            alert_of(me).win.set(0);
            objc_autorelease(me);
            alert_of(me).code.get()
        }

        - "beginSheetModalForWindow:completionHandler:" "v@:@@?"
        fn(me: Id, s: Sel, w: Id, b: Id) {
            sheet(me, w, b)
        }

        - "beginSheetModalForWindow:modalDelegate:didEndSelector:contextInfo:" "v@:@@:^v"
        fn(me: Id, s: Sel, w: Id, d: Id, e: Sel, c: usize) {
            let result = msg!(me, "runModal", () -> isize);
            if d != 0 && e != 0 {
                std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel, Id, isize, usize)>(
                    objc_msgSend as *const (),
                )(d, e, me, result, c);
            }
        }

        - "yxPressed:" "v@:@"
        fn(me: Id, s: Sel, b: Id) {
            let c = msg!(b, "tag", () -> isize);
            alert_of(me).code.set(c);
            let w = alert_of(me).win.clone();
            let on = if w.get() != 0 {
                window::window_of(w.get()).above.get()
            } else {
                0
            };
            if on != 0 {
                alert_of(me).win.set(0);
                msg!(on, "endSheet:returnCode:", (Id, isize) -> (), w.get(), c);
                objc_autorelease(me);
            } else {
                app::stop_modal(c);
            }
        }
    }

    class NSSavePanel: NSPanel [Files] {
        + "savePanel" "@@:"
        fn(me: Id, s: Sel) -> Id {
            panel(me)
        }

        - "init" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        - "runModal" "q@:"
        fn(me: Id, s: Sel) -> isize {
            choose(me, 0, |c| {
                app::stop_modal(c);
            });
            app::modal(0)
        }

        - "beginWithCompletionHandler:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            let object = msg!(b, "copy", () -> Id);
            choose(me, 0, move |c| {
                crate::call_block!(object, (isize) -> (), c);
                objc_autorelease(object);
            })
        }

        - "beginSheetModalForWindow:completionHandler:" "v@:@@?"
        fn(me: Id, s: Sel, w: Id, b: Id) {
            let object = msg!(b, "copy", () -> Id);
            choose(me, w, move |c| {
                crate::call_block!(object, (isize) -> (), c);
                objc_autorelease(object);
            })
        }

        - "yxChosen:" "v@:@"
        fn(me: Id, s: Sel, l: Id) {
            *panel_of(me).found.borrow_mut() = each(l).into_iter().map(|f| text(f)).collect();
            let f = panel_of(me).then.borrow_mut().take();
            if let Some(f) = f {
                f((!panel_of(me).found.borrow().is_empty()) as isize);
            }
            objc_autorelease(me);
        }

        - "URL" "@@:"
        fn(me: Id, s: Sel) -> Id {
            each(urls(me)).first().copied().unwrap_or(0)
        }

        - "URLs" "@@:"
        fn(me: Id, s: Sel) -> Id {
            urls(me)
        }

        - "filenames" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let l: Vec<Id> = panel_of(me).found.borrow().iter().map(|f| string(f)).collect();
            list_of(&l)
        }

        - "canChooseFiles" "c@:"
        fn(me: Id, s: Sel) -> bool {
            !panel_of(me).no_files.get()
        }

        - "setCanChooseFiles:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            panel_of(me).no_files.set(on == 0)
        }

        - "setAccessoryView:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            crate::partly!("NSOpenPanel: own views in the file dialog are not shown")
        }

        - "setDelegate:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {}

        - "dealloc" "v@:"
        fn(me: Id, s: Sel) {
            parent!("NSResponder", me, "dealloc", () -> ())
        }
    }

    class NSOpenPanel: NSSavePanel [()] {
        + "openPanel" "@@:"
        fn(me: Id, s: Sel) -> Id {
            panel(me)
        }
    }
}
