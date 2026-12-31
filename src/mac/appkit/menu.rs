use super::base::*;
use super::{app, event};
use crate::props;

#[derive(Default)]
pub struct Menu {
    title: Own,
    items: RefCell<Vec<Own>>,
    delegate: Weak,
    up: Cell<Id>,
    by_hand: Cell<bool>,
    font: Own,
    min: Cell<f64>,
}

pub struct Item {
    title: Own,
    fancy: Own,
    action: Cell<Sel>,
    target: Weak,
    key: Own,
    mods: Cell<usize>,
    sub: Own,
    off: Cell<bool>,
    hidden: Cell<bool>,
    state: Cell<i64>,
    tag: Cell<i64>,
    object: Own,
    image: Own,
    tip: Own,
    line: Cell<bool>,
    menu: Cell<Id>,
    indent: Cell<i64>,
    other: Cell<bool>,
    view: Own,
}

impl Default for Item {
    fn default() -> Item {
        Item {
            title: Own::default(),
            fancy: Own::default(),
            action: Cell::new(0),
            target: Weak::default(),
            key: Own::default(),
            mods: Cell::new(1 << 20),
            sub: Own::default(),
            off: Cell::new(false),
            hidden: Cell::new(false),
            state: Cell::new(0),
            tag: Cell::new(0),
            object: Own::default(),
            image: Own::default(),
            tip: Own::default(),
            line: Cell::new(false),
            menu: Cell::new(0),
            indent: Cell::new(0),
            other: Cell::new(false),
            view: Own::default(),
        }
    }
}

fn menu_of(o: Id) -> &'static Menu {
    unsafe { ivars::<Menu>(o) }
}

fn item_of(o: Id) -> &'static Item {
    unsafe { ivars::<Item>(o) }
}

fn items(o: Id) -> Vec<Id> {
    menu_of(o).items.borrow().iter().map(|x| x.get()).collect()
}

unsafe fn insert(object: Id, x: Id, at: usize) {
    if x == 0 {
        return;
    }
    let n = menu_of(object).items.borrow().len();
    menu_of(object)
        .items
        .borrow_mut()
        .insert(at.min(n), Own::new(x));
    item_of(x).menu.set(object);
    let s = item_of(x).sub.get();
    if s != 0 {
        menu_of(s).up.set(object);
    }
}

unsafe fn remove(object: Id, at: usize) {
    if at < menu_of(object).items.borrow().len() {
        let x = menu_of(object).items.borrow_mut().remove(at);
        item_of(x.get()).menu.set(0);
        objc_autorelease(objc_retain(x.get()));
    }
}

unsafe fn make(t: Id, selector: Sel, key: Id) -> Id {
    objc_autorelease(msg!(
        msg!(class("NSMenuItem"), "alloc", () -> Id),
        "initWithTitle:action:keyEquivalent:",
        (Id, Sel, Id) -> Id,
        t,
        selector,
        key
    ))
}

unsafe fn usable(x: Id) -> bool {
    let item = item_of(x);
    if item.off.get() || item.action.get() == 0 {
        return false;
    }
    if item.menu.get() != 0 && menu_of(item.menu.get()).by_hand.get() {
        return true;
    }
    let target = app::target(item.action.get(), item.target.get());
    if target == 0 || !responds(target, &sel_name(item.action.get())) {
        return false;
    }
    if responds(target, "validateMenuItem:") {
        return msg!(target, "validateMenuItem:", (Id) -> i8, x) != 0;
    }
    if responds(target, "validateUserInterfaceItem:") {
        return msg!(target, "validateUserInterfaceItem:", (Id) -> i8, x) != 0;
    }
    true
}

unsafe fn press(object: Id, key: &str, flags: usize) -> bool {
    const SHIFT: usize = 1 << 17;
    const ALL: usize = 0xf << 17;
    let low = key.to_lowercase();
    for x in items(object) {
        let item = item_of(x);
        if item.sub.get() != 0 {
            if press(item.sub.get(), key, flags) {
                return true;
            }
            continue;
        }
        let k = text(item.key.get());
        if k.is_empty() || item.hidden.get() {
            continue;
        }
        let up = k.chars().all(|c| c.is_alphabetic()) && k != k.to_lowercase();
        let want = item.mods.get() & ALL | if up { SHIFT } else { 0 };
        if k.to_lowercase() == low && want == flags & ALL && usable(x) {
            perform(x);
            return true;
        }
    }
    false
}

unsafe fn perform(x: Id) {
    let item = item_of(x);
    msg!(
        app::shared(),
        "sendAction:to:from:",
        (Sel, Id, Id) -> i8,
        item.action.get(),
        item.target.get(),
        x
    );
}

pub fn setup() {
    register();
    menus();
    menu_items();
}

props! { menus, NSMenu, Menu {
    w "delegate" "setDelegate:" delegate Id,
    n "supermenu" "setSupermenu:" up usize,
    o "font" "setFont:" font Id,
    n "minimumWidth" "setMinimumWidth:" min f64
} }

props! { menu_items, NSMenuItem, Item {
    w "target" "setTarget:" target Id,
    o "attributedTitle" "setAttributedTitle:" fancy Id,
    n "keyEquivalentModifierMask" "setKeyEquivalentModifierMask:" mods usize,
    b "isHidden" "setHidden:" hidden bool,
    n "state" "setState:" state i64,
    n "tag" "setTag:" tag i64,
    o "representedObject" "setRepresentedObject:" object Id,
    o "image" "setImage:" image Id,
    c "toolTip" "setToolTip:" tip Id,
    n "indentationLevel" "setIndentationLevel:" indent i64,
    b "isAlternate" "setAlternate:" other bool,
    o "view" "setView:" view Id
} }

classes! {
    class NSMenu: NSObject [Menu] {
        - "init" "@@:"
        fn(me: Id, s: Sel) -> Id {
            msg!(me, "initWithTitle:", (Id) -> Id, cfstr(""))
        }

        - "initWithTitle:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            menu_of(me).title.set(t);
            me
        }

        - "title" "@@:"
        fn(me: Id, s: Sel) -> Id {
            menu_of(me).title.get()
        }

        - "setTitle:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            menu_of(me).title.set(t)
        }

        - "autoenablesItems" "c@:"
        fn(me: Id, s: Sel) -> bool {
            !menu_of(me).by_hand.get()
        }

        - "setAutoenablesItems:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            menu_of(me).by_hand.set(on == 0)
        }

        - "addItem:" "v@:@"
        fn(me: Id, s: Sel, x: Id) {
            insert(me, x, usize::MAX)
        }

        - "insertItem:atIndex:" "v@:@q"
        fn(me: Id, s: Sel, x: Id, at: usize) {
            insert(me, x, at)
        }

        - "addItemWithTitle:action:keyEquivalent:" "@@:@:@"
        fn(me: Id, s: Sel, t: Id, a: Sel, k: Id) -> Id {
            let x = make(t, a, k);
            insert(me, x, usize::MAX);
            x
        }

        - "insertItemWithTitle:action:keyEquivalent:atIndex:" "@@:@:@q"
        fn(me: Id, s: Sel, t: Id, a: Sel, k: Id, at: usize) -> Id {
            let x = make(t, a, k);
            insert(me, x, at);
            x
        }

        - "removeItem:" "v@:@"
        fn(me: Id, s: Sel, x: Id) {
            if let Some(n) = items(me).iter().position(|y| *y == x) {
                remove(me, n);
            }
        }

        - "removeItemAtIndex:" "v@:q"
        fn(me: Id, s: Sel, n: usize) {
            remove(me, n)
        }

        - "removeAllItems" "v@:"
        fn(me: Id, s: Sel) {
            for n in (0..items(me).len()).rev() {
                remove(me, n);
            }
        }

        - "itemArray" "@@:"
        fn(me: Id, s: Sel) -> Id {
            list_of(&items(me))
        }

        - "numberOfItems" "q@:"
        fn(me: Id, s: Sel) -> usize {
            menu_of(me).items.borrow().len()
        }

        - "itemAtIndex:" "@@:q"
        fn(me: Id, s: Sel, n: usize) -> Id {
            items(me).get(n).copied().unwrap_or(0)
        }

        - "itemWithTitle:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            items(me)
                .into_iter()
                .find(|x| same(item_of(*x).title.get(), t))
                .unwrap_or(0)
        }

        - "itemWithTag:" "@@:q"
        fn(me: Id, s: Sel, t: i64) -> Id {
            items(me)
                .into_iter()
                .find(|x| item_of(*x).tag.get() == t)
                .unwrap_or(0)
        }

        - "indexOfItem:" "q@:@"
        fn(me: Id, s: Sel, x: Id) -> isize {
            items(me)
                .iter()
                .position(|y| *y == x)
                .map_or(-1, |n| n as isize)
        }

        - "indexOfItemWithTitle:" "q@:@"
        fn(me: Id, s: Sel, t: Id) -> isize {
            items(me)
                .iter()
                .position(|x| same(item_of(*x).title.get(), t))
                .map_or(-1, |n| n as isize)
        }

        - "indexOfItemWithTag:" "q@:q"
        fn(me: Id, s: Sel, t: i64) -> isize {
            items(me)
                .iter()
                .position(|x| item_of(*x).tag.get() == t)
                .map_or(-1, |n| n as isize)
        }

        - "setSubmenu:forItem:" "v@:@@"
        fn(me: Id, s: Sel, o: Id, x: Id) {
            msg!(x, "setSubmenu:", (Id) -> (), o)
        }

        - "update" "v@:"
        fn(me: Id, s: Sel) {
            let delegate = menu_of(me).delegate.get();
            if responds(delegate, "menuNeedsUpdate:") {
                msg!(delegate, "menuNeedsUpdate:", (Id) -> (), me);
            }
        }

        - "performKeyEquivalent:" "c@:@"
        fn(me: Id, s: Sel, e: Id) -> bool {
            let d = event::data(e);
            press(me, &d.plain, d.flags)
        }

        - "performActionForItemAtIndex:" "v@:q"
        fn(me: Id, s: Sel, n: usize) {
            if let Some(x) = items(me).get(n) {
                if usable(*x) {
                    perform(*x);
                }
            }
        }

        - "popUpMenuPositioningItem:atLocation:inView:" "c@:@{CGPoint=dd}@"
        fn(me: Id, s: Sel, x: Id, p: Point, v: Id) -> bool {
            crate::partly!("NSMenu: menus that pop up are not shown");
            false
        }

        - "cancelTracking" "v@:"
        fn(me: Id, s: Sel) {}

        + "popUpContextMenu:withEvent:forView:" "v@:@@@"
        fn(me: Id, s: Sel, o: Id, e: Id, v: Id) {
            crate::partly!("NSMenu: menus that pop up are not shown");
        }

        + "menuBarVisible" "c@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        + "setMenuBarVisible:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {}

        - "dealloc" "v@:"
        fn(me: Id, s: Sel) {
            for x in items(me) {
                item_of(x).menu.set(0);
                let s = item_of(x).sub.get();
                if s != 0 {
                    menu_of(s).up.set(0);
                }
            }
            parent!("NSMenu", me, "dealloc", () -> ())
        }
    }

    class NSMenuItem: NSObject [Item] {
        + "separatorItem" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let x = new("NSMenuItem");
            item_of(x).line.set(true);
            x
        }

        - "init" "@@:"
        fn(me: Id, s: Sel) -> Id {
            msg!(
                me,
                "initWithTitle:action:keyEquivalent:",
                (Id, Sel, Id) -> Id,
                cfstr(""),
                0,
                cfstr("")
            )
        }

        - "initWithTitle:action:keyEquivalent:" "@@:@:@"
        fn(me: Id, s: Sel, t: Id, a: Sel, k: Id) -> Id {
            let item = item_of(me);
            item.title.set(t);
            item.action.set(a);
            item.key.set(k);
            me
        }

        - "title" "@@:"
        fn(me: Id, s: Sel) -> Id {
            item_of(me).title.get()
        }

        - "setTitle:" "v@:@"
        fn(me: Id, s: Sel, t: Id) {
            item_of(me).title.adopt(msg!(t, "copy", () -> Id))
        }

        - "keyEquivalent" "@@:"
        fn(me: Id, s: Sel) -> Id {
            item_of(me).key.get()
        }

        - "setKeyEquivalent:" "v@:@"
        fn(me: Id, s: Sel, k: Id) {
            item_of(me).key.adopt(msg!(k, "copy", () -> Id))
        }

        - "action" ":@:"
        fn(me: Id, s: Sel) -> Sel {
            item_of(me).action.get()
        }

        - "setAction:" "v@::"
        fn(me: Id, s: Sel, a: Sel) {
            item_of(me).action.set(a)
        }

        - "isEnabled" "c@:"
        fn(me: Id, s: Sel) -> bool {
            !item_of(me).off.get()
        }

        - "setEnabled:" "v@:c"
        fn(me: Id, s: Sel, on: i8) {
            item_of(me).off.set(on == 0)
        }

        - "submenu" "@@:"
        fn(me: Id, s: Sel) -> Id {
            item_of(me).sub.get()
        }

        - "hasSubmenu" "c@:"
        fn(me: Id, s: Sel) -> bool {
            item_of(me).sub.get() != 0
        }

        - "setSubmenu:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            let item = item_of(me);
            let old = item.sub.get();
            if old != 0 {
                menu_of(old).up.set(0);
            }
            if o != 0 {
                menu_of(o).up.set(item.menu.get());
            }
            item.sub.set(o);
        }

        - "menu" "@@:"
        fn(me: Id, s: Sel) -> Id {
            item_of(me).menu.get()
        }

        - "parentItem" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let menu = item_of(me).menu.get();
            if menu == 0 || menu_of(menu).up.get() == 0 {
                return 0;
            }
            items(menu_of(menu).up.get())
                .into_iter()
                .find(|x| item_of(*x).sub.get() == menu)
                .unwrap_or(0)
        }

        - "isSeparatorItem" "c@:"
        fn(me: Id, s: Sel) -> bool {
            item_of(me).line.get()
        }

        - "dealloc" "v@:"
        fn(me: Id, s: Sel) {
            let o = item_of(me).sub.get();
            if o != 0 {
                menu_of(o).up.set(0);
            }
            parent!("NSMenuItem", me, "dealloc", () -> ())
        }
    }
}
