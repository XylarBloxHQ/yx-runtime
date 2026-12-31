use std::collections::{HashMap, VecDeque};
use std::sync::atomic::Ordering::*;
use std::sync::atomic::{AtomicI32, AtomicI64, AtomicUsize};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use super::pads::{self, all, Field, Pad};
use super::{array, entry, lookup, num, pad_handle, put, sys, Entry};
use crate::mac::objc::{
    cfstr, class, ivars, objc_autorelease, objc_release, objc_retain, string, Id,
};
use crate::{msg, sys as os};

extern "C" {
    fn ioctl(fd: i32, r: usize, a: usize) -> i32;
}

const NOT_OPEN: i32 = 0xe00002cdu32 as i32;
const NOT_PERMITTED: i32 = 0xe00002e2u32 as i32;
const BAD_ARGUMENT: i32 = 0xe00002c2u32 as i32;
const IO_ERROR: i32 = 0xe00002cau32 as i32;
const NO_DEVICE: i32 = 0xe00002c0u32 as i32;

#[derive(Clone, Copy, Default)]
struct Call {
    function: usize,
    ctx: usize,
}

struct Place {
    run_loop: usize,
    mode: Id,
    src: Id,
}

unsafe fn schedule(places: &Mutex<Vec<Place>>, rl: usize, mode: Id, perform: usize, info: usize) {
    let c = [0, info, 0, 0, 0, 0, 0, 0, 0, perform];
    let src = sys!(
        "CFRunLoopSourceCreate",
        (usize, i64, *const usize) -> Id,
        0,
        0,
        c.as_ptr()
    );
    if src == 0 {
        return;
    }
    sys!("CFRunLoopAddSource", (usize, Id, Id) -> (), rl, src, mode);
    places.lock().unwrap().push(Place {
        run_loop: rl,
        mode: objc_retain(mode),
        src,
    });
}

unsafe fn unschedule(places: &Mutex<Vec<Place>>, rl: usize, mode: Id) {
    let mut l = places.lock().unwrap();
    if let Some(i) = l.iter().position(|p| {
        p.run_loop == rl && (p.mode == mode || msg!(p.mode, "isEqual:", (Id) -> bool, mode))
    }) {
        drop_place(l.remove(i));
    }
}

unsafe fn drop_place(place: Place) {
    sys!("CFRunLoopSourceInvalidate", (Id) -> (), place.src);
    objc_release(place.src);
    objc_release(place.mode);
}

unsafe fn wake(places: &Mutex<Vec<Place>>) {
    for p in places.lock().unwrap().iter() {
        sys!("CFRunLoopSourceSignal", (Id) -> (), p.src);
        sys!("CFRunLoopWakeUp", (usize) -> (), p.run_loop);
    }
}

pub unsafe fn props(pad: &Arc<Pad>) -> Id {
    let dict = super::dict();
    let size = |dir: u32| {
        let mut map: HashMap<u32, u32> = HashMap::new();
        for f in pad.fields.iter().filter(|f| f.dir == dir) {
            *map.entry(f.report).or_default() += f.bits;
        }
        map.values()
            .max()
            .map_or(0, |b| b.div_ceil(8) + pad.report_ids as u32)
    };
    for (key, value) in [
        ("VendorID", pad.vid),
        ("ProductID", pad.pid),
        ("VersionNumber", pad.ver),
        (
            "PrimaryUsagePage",
            if pad.hid.is_some() { pad.usage.0 } else { 1 },
        ),
        (
            "PrimaryUsage",
            if pad.hid.is_some() { pad.usage.1 } else { 5 },
        ),
        ("LocationID", pad.id),
        ("MaxInputReportSize", size(1)),
        ("MaxOutputReportSize", size(129)),
        ("MaxFeatureReportSize", size(257)),
    ] {
        put(dict, key, num(value as i64));
    }
    put(dict, "Product", string(&pad.name));
    if !pad.maker.is_empty() {
        put(dict, "Manufacturer", string(&pad.maker));
    }
    put(
        dict,
        "Transport",
        cfstr(match pad.bus {
            3 => "USB",
            5 => "Bluetooth",
            _ => "Virtual",
        }),
    );
    put(dict, "IOProviderClass", cfstr("IOHIDDevice"));
    let u = super::dict();
    put(u, "DeviceUsagePage", lookup(dict, "PrimaryUsagePage"));
    put(u, "DeviceUsage", lookup(dict, "PrimaryUsage"));
    put(dict, "DeviceUsagePairs", array(&[u]));
    if !pad.desc.is_empty() {
        put(
            dict,
            "ReportDescriptor",
            msg!(
                class("NSData"),
                "dataWithBytes:length:",
                (*const u8, usize) -> Id,
                pad.desc.as_ptr(),
                pad.desc.len()
            ),
        );
    }
    dict
}

pub unsafe fn fits(pad: &Arc<Pad>, m: Id) -> bool {
    if pad.hid.is_none() {
        return false;
    }
    if m == 0 {
        return true;
    }
    let is = |k: &str, v: u32| {
        let n = lookup(m, k);
        n == 0 || msg!(n, "longLongValue", () -> i64) == v as i64
    };
    let page = |k| is(k, pad.usage.0);
    let usage = |k| is(k, pad.usage.1);
    is("VendorID", pad.vid)
        && is("ProductID", pad.pid)
        && is("VersionNumber", pad.ver)
        && page("DeviceUsagePage")
        && usage("DeviceUsage")
        && page("PrimaryUsagePage")
        && usage("PrimaryUsage")
}

#[derive(Default)]
struct Device {
    pad: OnceLock<Arc<Pad>>,
    me: AtomicUsize,
    props: OnceLock<Id>,
    elems: OnceLock<Vec<Id>>,
    places: Mutex<Vec<Place>>,
    removal: Mutex<Call>,
    report: Mutex<(usize, usize, Call)>,
    raw: OnceLock<Arc<Raw>>,
    service: OnceLock<u32>,
    told: AtomicUsize,
}

struct Raw {
    fd: AtomicI32,
    queue: Mutex<VecDeque<Vec<u8>>>,
    dev: usize,
}

impl pads::Reader for Raw {
    fn ready(&self) {
        let mut b = [0u8; 4096];
        loop {
            let count = unsafe { os::read(self.fd.load(Relaxed), b.as_mut_ptr() as _, b.len()) };
            if count <= 0 {
                if count == 0 || os::errno() != 11 {
                    self.shut();
                }
                break;
            }
            let mut queue = self.queue.lock().unwrap();
            if queue.len() >= 64 {
                queue.pop_front();
            }
            queue.push_back(b[..count as usize].to_vec());
        }
        let devices = DEVICES.lock().unwrap();
        if devices.contains(&self.dev) {
            unsafe {
                wake(&ivars::<Device>(self.dev).places);
            }
        }
    }
}

impl Raw {
    fn shut(&self) {
        let f = self.fd.swap(-1, Relaxed);
        if f >= 0 {
            unsafe {
                os::close(f);
            }
        }
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        self.shut();
    }
}

static DEVICES: Mutex<Vec<usize>> = Mutex::new(Vec::new());
static MANAGERS: Mutex<Vec<Weak<Inner>>> = Mutex::new(Vec::new());

impl Drop for Device {
    fn drop(&mut self) {
        let me = self.me.load(Relaxed);
        DEVICES.lock().unwrap().retain(|d| *d != me);
        unsafe {
            for p in std::mem::take(&mut *self.places.lock().unwrap()) {
                drop_place(p);
            }
            if let Some(p) = self.props.get() {
                objc_release(*p);
            }
            for e in self.elems.get().into_iter().flatten() {
                objc_release(*e);
            }
            if let Some(s) = self.service.get() {
                super::api::IOObjectRelease(*s);
            }
        }
    }
}

#[derive(Default)]
struct Element {
    dev: AtomicUsize,
    number: AtomicUsize,
    field: OnceLock<Field>,
    value: OnceLock<Id>,
    last: AtomicI64,
}

impl Drop for Element {
    fn drop(&mut self) {
        if let Some(value) = self.value.get() {
            unsafe {
                objc_release(*value);
            }
        }
    }
}

#[derive(Default)]
struct Value {
    elem: AtomicUsize,
    value: AtomicI64,
}

#[derive(Default)]
struct Inner {
    me: AtomicUsize,
    fits: Mutex<Option<Vec<Id>>>,
    devs: Mutex<Vec<(Arc<Pad>, Id)>>,
    places: Mutex<Vec<Place>>,
    on: Mutex<Call>,
    off: Mutex<Call>,
    value: Mutex<Call>,
    told: Mutex<Vec<Id>>,
}

#[derive(Default)]
struct Manager(Arc<Inner>);

impl Drop for Inner {
    fn drop(&mut self) {
        unsafe {
            for p in std::mem::take(&mut *self.places.lock().unwrap()) {
                drop_place(p);
            }
            for device in self
                .devs
                .lock()
                .unwrap()
                .iter()
                .map(|d| d.1)
                .chain(self.told.lock().unwrap().iter().copied())
                .chain(self.fits.lock().unwrap().iter().flatten().copied())
            {
                objc_release(device);
            }
        }
    }
}

crate::classes! {
    class YXHIDDevice: NSObject [Device] {}

    class YXHIDElement: NSObject [Element] {}

    class YXHIDValue: NSObject [Value] {}

    class YXHIDManager: NSObject [Manager] {}
}

unsafe fn new(c: &str) -> Id {
    msg!(msg!(class(c), "alloc", () -> Id), "init", () -> Id)
}

unsafe fn device(pad: &Arc<Pad>) -> Id {
    let o = new("YXHIDDevice");
    let device = ivars::<Device>(o);
    let _ = device.pad.set(pad.clone());
    device.me.store(o, Relaxed);
    DEVICES.lock().unwrap().push(o);
    pads::hear(heard);
    o
}

unsafe fn pad(o: Id) -> &'static Arc<Pad> {
    ivars::<Device>(o).pad.get().unwrap()
}

pub unsafe fn pad_of(o: Id) -> Option<Arc<Pad>> {
    crate::mac::objc::try_ivars::<Device>(o)?.pad.get().cloned()
}

unsafe fn elements(object: Id) -> &'static Vec<Id> {
    ivars::<Device>(object).elems.get_or_init(|| {
        pad(object)
            .fields
            .iter()
            .enumerate()
            .map(|(n, field)| {
                let e = new("YXHIDElement");
                let i = ivars::<Element>(e);
                i.dev.store(object, Relaxed);
                i.number.store(n, Relaxed);
                i.last.store(i64::MIN, Relaxed);
                let _ = i.field.set(field.clone());
                e
            })
            .collect()
    })
}

unsafe fn field(e: Id) -> &'static Field {
    ivars::<Element>(e).field.get().unwrap()
}

unsafe fn value(e: Id) -> Id {
    let i = ivars::<Element>(e);
    let value = *i.value.get_or_init(|| {
        let v = new("YXHIDValue");
        ivars::<Value>(v).elem.store(e, Relaxed);
        v
    });
    ivars::<Value>(value)
        .value
        .store(pad(i.dev.load(Relaxed)).field(field(e)) as i64, Relaxed);
    value
}

fn heard(p: Option<&Arc<Pad>>) {
    let managers: Vec<_> = MANAGERS
        .lock()
        .unwrap()
        .iter()
        .filter_map(|m| m.upgrade())
        .collect();
    for inner in &managers {
        unsafe {
            if p.is_none() || inner.value.lock().unwrap().function != 0 {
                wake(&inner.places);
            }
        }
    }
    if p.is_none() {
        let devices = DEVICES.lock().unwrap();
        for d in devices.iter() {
            unsafe {
                if !pad(*d).alive.load(Relaxed) {
                    wake(&ivars::<Device>(*d).places);
                }
            }
        }
    }
}

type Told = unsafe extern "C" fn(usize, i32, Id, Id);

impl Inner {
    unsafe fn refresh(&self) {
        let fits_any = |pad: &Arc<Pad>| {
            self.fits
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|l| l.is_empty() || l.iter().any(|m| fits(pad, *m)))
        };
        let now: Vec<_> = all().into_iter().filter(|p| fits_any(p)).collect();
        let mut devices = self.devs.lock().unwrap();
        devices.retain(|d| {
            now.iter().any(|p| Arc::ptr_eq(p, &d.0)) || {
                objc_autorelease(d.1);
                false
            }
        });
        for pad in now {
            if !devices.iter().any(|d| Arc::ptr_eq(&d.0, &pad)) {
                let o = device(&pad);
                devices.push((pad, o));
            }
        }
    }

    unsafe fn work(&self) {
        self.refresh();
        let me = self.me.load(Relaxed);
        let now: Vec<Id> = self
            .devs
            .lock()
            .unwrap()
            .iter()
            .map(|d| objc_retain(d.1))
            .collect();
        let old = std::mem::replace(&mut *self.told.lock().unwrap(), now.clone());
        let (on, off, val) = (
            *self.on.lock().unwrap(),
            *self.off.lock().unwrap(),
            *self.value.lock().unwrap(),
        );
        for d in now.iter().filter(|d| !old.contains(d)) {
            if val.function != 0 {
                pad(*d).watched.store(true, Relaxed);
            }
            if on.function != 0 {
                std::mem::transmute::<usize, Told>(on.function)(on.ctx, 0, me, *d);
            }
        }
        for d in &old {
            if !now.contains(d) && off.function != 0 {
                std::mem::transmute::<usize, Told>(off.function)(off.ctx, 0, me, *d);
            }
            objc_release(*d);
        }
        if val.function != 0 {
            for d in &now {
                for element in elements(*d) {
                    if field(*element).dir != 1 {
                        continue;
                    }
                    let v = value(*element);
                    let n = ivars::<Value>(v).value.load(Relaxed);
                    let was = ivars::<Element>(*element).last.swap(n, Relaxed);
                    if was != n && was != i64::MIN {
                        std::mem::transmute::<usize, Told>(val.function)(val.ctx, 0, *d, v);
                    }
                }
            }
        }
    }
}

unsafe extern "C" fn manager_work(inner: *const Weak<Inner>) {
    if let Some(m) = (*inner).upgrade() {
        m.work();
    }
}

unsafe extern "C" fn device_work(object: Id) {
    if !DEVICES.lock().unwrap().contains(&object) {
        return;
    }
    let device = ivars::<Device>(object);
    objc_retain(object);
    if let Some(raw) = device.raw.get() {
        loop {
            let Some(queue) = raw.queue.lock().unwrap().pop_front() else {
                break;
            };
            let (buf, len, call) = *device.report.lock().unwrap();
            if call.function == 0 {
                continue;
            }
            let n = queue.len().min(len);
            std::ptr::copy_nonoverlapping(queue.as_ptr(), buf as *mut u8, n);
            let id = if pad(object).report_ids {
                queue[0] as u32
            } else {
                0
            };
            std::mem::transmute::<usize, unsafe extern "C" fn(usize, i32, Id, u32, u32, usize, i64)>(
                call.function,
            )(call.ctx, 0, object, 0, id, buf, n as i64);
        }
    }
    if !pad(object).alive.load(Relaxed) && device.told.swap(1, Relaxed) == 0 {
        let removal = *device.removal.lock().unwrap();
        if removal.function != 0 {
            std::mem::transmute::<usize, unsafe extern "C" fn(usize, i32, Id)>(removal.function)(
                removal.ctx,
                0,
                object,
            );
        }
    }
    objc_release(object);
}

unsafe fn set_fits(inner: &Inner, list: Vec<Id>) {
    let old = inner.fits.lock().unwrap().replace(list);
    for d in old.into_iter().flatten() {
        objc_release(d);
    }
    inner.refresh();
    wake(&inner.places);
}

fn set(c: &Mutex<Call>, f: usize, ctx: usize) {
    *c.lock().unwrap() = Call { function: f, ctx };
}

crate::apis_c! {
    fn IOHIDManagerCreate(a: usize, o: u32) -> Id {
        let m = new("YXHIDManager");
        let i = &ivars::<Manager>(m).0;
        i.me.store(m, Relaxed);
        let mut managers = MANAGERS.lock().unwrap();
        managers.retain(|m| m.strong_count() > 0);
        managers.push(Arc::downgrade(i));
        pads::hear(heard);
        m
    }

    fn IOHIDManagerOpen(m: Id, o: u32) -> i32 {
        0
    }

    fn IOHIDManagerClose(m: Id, o: u32) -> i32 {
        0
    }

    fn IOHIDManagerSetDeviceMatching(m: Id, d: Id) {
        set_fits(
            &ivars::<Manager>(m).0,
            if d == 0 { vec![] } else { vec![objc_retain(d)] },
        );
    }

    fn IOHIDManagerSetDeviceMatchingMultiple(m: Id, object: Id) {
        let n = msg!(object, "count", () -> usize);
        set_fits(
            &ivars::<Manager>(m).0,
            (0..n)
                .map(|i| objc_retain(msg!(object, "objectAtIndex:", (usize) -> Id, i)))
                .collect(),
        );
    }

    fn IOHIDManagerCopyDevices(m: Id) -> Id {
        let inner = &ivars::<Manager>(m).0;
        inner.refresh();
        let devices: Vec<Id> = inner.devs.lock().unwrap().iter().map(|d| d.1).collect();
        if devices.is_empty() {
            return 0;
        }
        objc_retain(msg!(class("NSSet"), "setWithArray:", (Id) -> Id, array(&devices)))
    }

    fn IOHIDManagerRegisterDeviceMatchingCallback(m: Id, f: usize, ctx: usize) {
        let m = &ivars::<Manager>(m).0;
        set(&m.on, f, ctx);
        wake(&m.places);
    }

    fn IOHIDManagerRegisterDeviceRemovalCallback(m: Id, f: usize, ctx: usize) {
        set(&ivars::<Manager>(m).0.off, f, ctx);
    }

    fn IOHIDManagerRegisterInputValueCallback(m: Id, f: usize, ctx: usize) {
        set(&ivars::<Manager>(m).0.value, f, ctx);
    }

    fn IOHIDManagerScheduleWithRunLoop(m: Id, rl: usize, mode: Id) {
        let inner = &ivars::<Manager>(m).0;
        schedule(
            &inner.places,
            rl,
            mode,
            manager_work as *const () as usize,
            Box::into_raw(Box::new(Arc::downgrade(inner))) as usize,
        );
        wake(&inner.places);
    }

    fn IOHIDManagerUnscheduleFromRunLoop(m: Id, rl: usize, mode: Id) {
        unschedule(&ivars::<Manager>(m).0.places, rl, mode);
    }

    fn IOHIDDeviceCreate(a: usize, service: u32) -> Id {
        match entry(service) {
            Some(Entry::Pad(p, 0)) if p.hid.is_some() => device(&p),
            _ => 0,
        }
    }

    fn IOHIDDeviceGetService(d: Id) -> u32 {
        if d == 0 {
            return 0;
        }
        *ivars::<Device>(d).service.get_or_init(|| pad_handle(pad(d)))
    }

    fn IOHIDDeviceGetProperty(d: Id, k: Id) -> Id {
        if d == 0 {
            return 0;
        }
        msg!(
            *ivars::<Device>(d)
                .props
                .get_or_init(|| objc_retain(props(pad(d)))),
            "objectForKey:",
            (Id) -> Id,
            k
        )
    }

    fn IOHIDDeviceOpen(d: Id, o: u32) -> i32 {
        if d == 0 {
            return BAD_ARGUMENT;
        }
        let i = ivars::<Device>(d);
        if !pad(d).alive.load(Relaxed) {
            return NO_DEVICE;
        }
        if let Some(raw) = i.raw.get() {
            if raw.fd.load(Relaxed) >= 0 {
                return 0;
            }
        }
        let Some(fd) = pad(d).open_raw() else {
            return NOT_PERMITTED;
        };
        let raw = i.raw.get_or_init(|| {
            Arc::new(Raw {
                fd: AtomicI32::new(-1),
                queue: Mutex::default(),
                dev: d,
            })
        });
        raw.fd.store(fd, Relaxed);
        let w: Weak<Raw> = Arc::downgrade(raw);
        pads::read_with(fd, w);
        0
    }

    fn IOHIDDeviceClose(d: Id, o: u32) -> i32 {
        if let Some(r) = ivars::<Device>(d).raw.get() {
            r.shut();
        }
        0
    }

    fn IOHIDDeviceScheduleWithRunLoop(d: Id, rl: usize, mode: Id) {
        schedule(
            &ivars::<Device>(d).places,
            rl,
            mode,
            device_work as *const () as usize,
            d,
        );
    }

    fn IOHIDDeviceUnscheduleFromRunLoop(d: Id, rl: usize, mode: Id) {
        unschedule(&ivars::<Device>(d).places, rl, mode);
    }

    fn IOHIDDeviceRegisterRemovalCallback(d: Id, f: usize, ctx: usize) {
        set(&ivars::<Device>(d).removal, f, ctx);
    }

    fn IOHIDDeviceRegisterInputReportCallback(d: Id, buf: usize, len: i64, f: usize, ctx: usize) {
        *ivars::<Device>(d).report.lock().unwrap() = (buf, len.max(0) as usize, Call { function: f, ctx });
    }

    fn IOHIDDeviceSetReport(d: Id, kind: u32, id: i64, b: *const u8, n: i64) -> i32 {
        let fd = ivars::<Device>(d).raw.get().map_or(-1, |r| r.fd.load(Relaxed));
        if fd < 0 {
            return NOT_OPEN;
        }
        let mut bytes = if id == 0 { vec![0] } else { vec![] };
        bytes.extend_from_slice(std::slice::from_raw_parts(b, n.max(0) as usize));
        let len = bytes.len();
        let result = if kind == 2 {
            ioctl(fd, 0xC000_4806 | len << 16, bytes.as_mut_ptr() as usize) as isize
        } else {
            os::write(fd, bytes.as_ptr() as _, len)
        };
        if result < 0 {
            IO_ERROR
        } else {
            0
        }
    }

    fn IOHIDDeviceGetReport(d: Id, kind: u32, id: i64, b: *mut u8, n: *mut i64) -> i32 {
        let fd = ivars::<Device>(d).raw.get().map_or(-1, |r| r.fd.load(Relaxed));
        if fd < 0 {
            return NOT_OPEN;
        }
        let skip = (id == 0) as usize;
        let len = (*n).max(0) as usize + skip;
        let mut bytes = vec![0u8; len];
        bytes[0] = id as u8;
        let nr = match kind {
            0 => 0x0a,
            1 => 0x0b,
            _ => 0x07,
        };
        let result = ioctl(fd, 0xC000_4800 | nr | len << 16, bytes.as_mut_ptr() as usize);
        if result < 0 {
            return IO_ERROR;
        }
        let k = (result as usize).min(len).saturating_sub(skip);
        std::ptr::copy_nonoverlapping(bytes.as_ptr().add(skip), b, k);
        *n = k as i64;
        0
    }

    fn IOHIDDeviceCopyMatchingElements(d: Id, m: Id, o: u32) -> Id {
        if d == 0 {
            return 0;
        }
        let is = |key: &str, value: u32| {
            if m == 0 {
                return true;
            }
            let n = lookup(m, key);
            n == 0 || msg!(n, "longLongValue", () -> i64) == value as i64
        };
        let list: Vec<Id> = elements(d)
            .iter()
            .copied()
            .filter(|e| {
                let f = field(*e);
                is("UsagePage", f.page) && is("Usage", f.usage) && is("Type", kind(f))
            })
            .collect();
        objc_retain(array(&list))
    }

    fn IOHIDDeviceGetValue(d: Id, e: Id, out: *mut Id) -> i32 {
        if d == 0 || e == 0 {
            return BAD_ARGUMENT;
        }
        if !pad(d).alive.load(Relaxed) {
            return NO_DEVICE;
        }
        *out = value(e);
        0
    }

    fn IOHIDElementGetTypeID() -> usize {
        static T: OnceLock<usize> = OnceLock::new();
        *T.get_or_init(|| {
            let object = new("YXHIDElement");
            let t = sys!("CFGetTypeID", (Id) -> usize, object);
            objc_release(object);
            t
        })
    }

    fn IOHIDElementGetType(e: Id) -> u32 {
        kind(field(e))
    }

    fn IOHIDElementGetUsagePage(e: Id) -> u32 {
        field(e).page
    }

    fn IOHIDElementGetUsage(e: Id) -> u32 {
        field(e).usage
    }

    fn IOHIDElementGetLogicalMin(e: Id) -> i64 {
        field(e).min as i64
    }

    fn IOHIDElementGetLogicalMax(e: Id) -> i64 {
        field(e).max as i64
    }

    fn IOHIDElementGetCookie(e: Id) -> u32 {
        ivars::<Element>(e).number.load(Relaxed) as u32 + 1
    }

    fn IOHIDElementGetDevice(e: Id) -> Id {
        ivars::<Element>(e).dev.load(Relaxed)
    }

    fn IOHIDElementGetChildren(e: Id) -> Id {
        0
    }

    fn IOHIDValueGetElement(v: Id) -> Id {
        ivars::<Value>(v).elem.load(Relaxed)
    }

    fn IOHIDValueGetIntegerValue(v: Id) -> i64 {
        ivars::<Value>(v).value.load(Relaxed)
    }
}

fn kind(field: &Field) -> u32 {
    if field.dir != 1 {
        field.dir
    } else if field.page == 9 || field.bits == 1 {
        2
    } else {
        1
    }
}
