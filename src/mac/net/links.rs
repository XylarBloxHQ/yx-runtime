use crate::order::*;
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::atomic::{AtomicU64, AtomicUsize};
use std::sync::{Arc, Mutex, OnceLock};

use super::cookies::dict;
use super::{on_queue, on_run_loop};
use crate::mac::host::links;
use crate::mac::objc::*;
use crate::util::*;
use crate::{call_block, msg};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Other = 0,
    Wifi = 1,
    Mobile = 2,
    Cable = 3,
    Loop = 4,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Link {
    pub index: u32,
    pub name: String,
    pub kind: Kind,
    pub up: bool,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Net {
    pub links: Vec<Link>,
    pub v4: Option<(u32, Option<IpAddr>)>,
    pub v6: Option<(u32, Option<IpAddr>)>,
}

impl Net {
    fn link(&self, i: u32) -> Option<&Link> {
        self.links.iter().find(|l| l.index == i)
    }

    pub fn way(&self) -> Option<&Link> {
        self.v4
            .as_ref()
            .or(self.v6.as_ref())
            .and_then(|w| self.link(w.0))
    }

    pub fn online(&self) -> bool {
        self.v4.is_some() || self.v6.is_some()
    }
}

pub fn look() -> Net {
    let way = |to: IpAddr| {
        let road = links::road_to(to).filter(|road| !road.is_local)?;
        Some((road.link, road.through))
    };
    Net {
        links: links::all(),
        v4: way(Ipv4Addr::new(1, 1, 1, 1).into()),
        v6: way("2606:4700:4700::1111".parse::<Ipv6Addr>().unwrap().into()),
    }
}

type Watcher = Arc<dyn Fn(&Net) + Send + Sync>;

static WATCH: Mutex<Vec<(u64, Watcher)>> = Mutex::new(Vec::new());
static IDS: AtomicU64 = AtomicU64::new(1);

pub fn watch(f: impl Fn(&Net) + Send + Sync + 'static) -> u64 {
    let id = IDS.fetch_add(1, Relaxed);
    WATCH.lock().unwrap().push((id, Arc::new(f)));
    static ON: std::sync::Once = std::sync::Once::new();
    ON.call_once(|| {
        let Some(news) = links::News::open() else {
            return;
        };
        let mut last = look();
        std::thread::Builder::new()
            .name("links".into())
            .stack_size(256 << 10)
            .spawn(move || unsafe {
                crate::mac::system::thread_start();
                while news.wait() {
                    std::thread::sleep(std::time::Duration::from_millis(150));
                    news.skip_the_rest();
                    let new = look();
                    if new == last {
                        continue;
                    }
                    last = new;
                    let watch: Vec<Watcher> =
                        WATCH.lock().unwrap().iter().map(|w| w.1.clone()).collect();
                    for w in watch {
                        w(&last);
                    }
                }
            })
            .ok();
    });
    id
}

pub fn unwatch(id: u64) {
    WATCH.lock().unwrap().retain(|w| w.0 != id);
}

#[derive(Default)]
struct PathVars(OnceLock<Net>);

#[derive(Default)]
struct LinkVars(OnceLock<Link>);

#[derive(Default)]
struct MonitorVars {
    queue: AtomicUsize,
    update: AtomicUsize,
    cancel: AtomicUsize,
    watch: AtomicU64,
    only: AtomicU64,
    state: AtomicU64,
}

unsafe fn new_path(net: &Net) -> Id {
    let o = create(class("OS_nw_path"));
    ivars::<PathVars>(o).0.set(net.clone()).ok();
    o
}

unsafe fn net(o: Id) -> &'static Net {
    ivars::<PathVars>(o).0.get_or_init(Net::default)
}

unsafe fn update(object: Id, net: &Net) {
    let vars = ivars::<MonitorVars>(object);
    let queue = vars.queue.load(Acquire);
    if queue == 0 {
        return;
    }
    let mut n = net.clone();
    let only = vars.only.load(Relaxed);
    if only != 0 && n.way().is_none_or(|l| l.kind as u64 != only - 1) {
        n.v4 = None;
        n.v6 = None;
    }
    let path = new_path(&n);
    objc_retain(object);
    on_queue(queue, move || {
        let v = ivars::<MonitorVars>(object);
        let f = v.update.load(Acquire);
        if f != 0 && v.state.load(Acquire) == 1 {
            call_block!(f, (Id) -> (), path);
        }
        objc_release(path);
        objc_release(object);
    });
}

unsafe fn swap(a: &AtomicUsize, v: Id) {
    objc_release(a.swap(v, AcqRel));
}

#[derive(Default)]
struct ReachVars {
    to: OnceLock<IpAddr>,
    call: AtomicUsize,
    info: AtomicUsize,
    drop_info: AtomicUsize,
    watch: AtomicU64,
    last: AtomicU64,
}

impl Drop for ReachVars {
    fn drop(&mut self) {
        unwatch(self.watch.load(Relaxed));
        let (f, i) = (self.drop_info.load(Relaxed), self.info.load(Relaxed));
        if f != 0 && i != 0 {
            unsafe {
                std::mem::transmute::<usize, unsafe extern "C" fn(usize)>(f)(i);
            }
        }
    }
}

fn flags(to: IpAddr) -> u32 {
    if to.is_unspecified() {
        return if look().online() { 2 } else { 0 };
    }
    match links::road_to(to) {
        Some(road) if road.is_local => 0x1_0002,
        Some(road) if road.through.is_none() => 0x2_0002,
        Some(_) => 2,
        None => 0,
    }
}

unsafe fn follow(t: Id, run: impl Fn(super::Job) + Send + Sync + 'static) -> bool {
    let vars = ivars::<ReachVars>(t);
    let Some(to) = vars.to.get().copied() else {
        return false;
    };
    vars.last.store(flags(to) as u64, Relaxed);
    let mut weak = Box::new(0usize);
    objc_initWeak(&mut *weak as *mut usize as usize, t);
    let weak = Box::into_raw(weak) as usize;
    let id = watch(move |_| {
        let object = objc_loadWeakRetained(weak);
        if object == 0 {
            return;
        }
        let f = flags(to);
        let v = ivars::<ReachVars>(object);
        if v.last.swap(f as u64, Relaxed) == f as u64 {
            objc_release(object);
            return;
        }
        run(Box::new(move || {
            let v = ivars::<ReachVars>(object);
            let c = v.call.load(Acquire);
            if c != 0 && v.watch.load(Relaxed) != 0 {
                std::mem::transmute::<usize, unsafe extern "C" fn(Id, u32, usize)>(c)(
                    object,
                    f,
                    v.info.load(Relaxed),
                );
            }
            objc_release(object);
        }));
    });
    unwatch(vars.watch.swap(id, Relaxed));
    true
}

#[derive(Default)]
struct ServiceVars(OnceLock<Link>, OnceLock<Id>);

impl Drop for ServiceVars {
    fn drop(&mut self) {
        if let Some(o) = self.1.get() {
            unsafe {
                objc_release(*o);
            }
        }
    }
}

#[derive(Default)]
struct PrefsVars(AtomicUsize);

impl Drop for PrefsVars {
    fn drop(&mut self) {
        unsafe {
            objc_release(self.0.load(Relaxed));
        }
    }
}

fn type_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Wifi => "IEEE80211",
        Kind::Cable => "Ethernet",
        Kind::Mobile => "WWAN",
        Kind::Loop => "Loopback",
        Kind::Other => "Other",
    }
}

unsafe fn proxies() -> Id {
    let env = |name: &str| {
        std::env::var(name)
            .or_else(|_| std::env::var(name.to_uppercase()))
            .ok()
            .filter(|v| !v.is_empty())
    };
    let num = |n: i32| msg!(class("NSNumber"), "numberWithInt:", (i32) -> Id, n);
    let mut list = vec![];
    for (value, key) in [("http_proxy", "HTTP"), ("https_proxy", "HTTPS")] {
        let Some(path) = env(value).or_else(|| env("all_proxy")) else {
            continue;
        };
        let p = path
            .split_once("://")
            .map_or(path.as_str(), |x| x.1)
            .split('/')
            .next()
            .unwrap()
            .rsplit('@')
            .next()
            .unwrap()
            .to_string();
        let (h, port) = p
            .rsplit_once(':')
            .and_then(|(h, n)| Some((h.to_string(), n.parse::<i32>().ok()?)))
            .unwrap_or((p.clone(), 1080));
        list.extend([
            (cfstr(&format!("{key}Enable")), num(1)),
            (cfstr(&format!("{key}Proxy")), string(&h)),
            (cfstr(&format!("{key}Port")), num(port)),
        ]);
    }
    if let Some(name) = env("no_proxy") {
        list.push((
            cfstr("ExceptionsList"),
            super::cookies::array(name.split(',').map(|h| string(h.trim()))),
        ));
    }
    dict(list)
}

unsafe fn mac_address(a: *const u8) -> Option<IpAddr> {
    if a.is_null() {
        return None;
    }
    match *a.add(1) {
        2 => Some(Ipv4Addr::from(read_at::<[u8; 4]>(a as usize + 4)).into()),
        30 => Some(Ipv6Addr::from(read_at::<[u8; 16]>(a as usize + 8)).into()),
        _ => None,
    }
}

crate::apis_c! {
    fn nw_path_monitor_create() -> Id {
        create(class("OS_nw_path_monitor"))
    }

    fn nw_path_monitor_create_with_type(k: u32) -> Id {
        let m = create(class("OS_nw_path_monitor"));
        ivars::<MonitorVars>(m).only.store(k as u64 + 1, Relaxed);
        m
    }

    fn nw_path_monitor_set_queue(m: Id, q: Id) {
        swap(&ivars::<MonitorVars>(m).queue, objc_retain(q));
    }

    fn nw_path_monitor_set_update_handler(m: Id, b: Id) {
        swap(&ivars::<MonitorVars>(m).update, _Block_copy(b));
    }

    fn nw_path_monitor_set_cancel_handler(m: Id, b: Id) {
        swap(&ivars::<MonitorVars>(m).cancel, _Block_copy(b));
    }

    fn nw_path_monitor_start(object: Id) {
        let vars = ivars::<MonitorVars>(object);
        if vars.state.compare_exchange(0, 1, AcqRel, Relaxed).is_err() {
            return;
        }
        objc_retain(object);
        vars.watch.store(watch(move |n| update(object, n)), Release);
        update(object, &look());
    }

    fn nw_path_monitor_cancel(object: Id) {
        let vars = ivars::<MonitorVars>(object);
        if vars.state.swap(2, AcqRel) != 1 {
            return;
        }
        unwatch(vars.watch.load(Acquire));
        let (q, c) = (vars.queue.load(Acquire), vars.cancel.load(Acquire));
        if q != 0 {
            on_queue(q, move || {
                if c != 0 {
                    call_block!(c, () -> ());
                }
                objc_release(object);
            });
        } else {
            objc_release(object);
        }
    }

    fn nw_path_get_status(p: Id) -> u32 {
        if net(p).online() {
            1
        } else {
            2
        }
    }

    fn nw_path_is_expensive(p: Id) -> bool {
        net(p).way().is_some_and(|l| l.kind == Kind::Mobile)
    }

    fn nw_path_is_constrained(p: Id) -> bool {
        false
    }

    fn nw_path_has_ipv4(p: Id) -> bool {
        net(p).v4.is_some()
    }

    fn nw_path_has_ipv6(p: Id) -> bool {
        net(p).v6.is_some()
    }

    fn nw_path_has_dns(p: Id) -> bool {
        net(p).online()
    }

    fn nw_path_uses_interface_type(p: Id, k: u32) -> bool {
        net(p).way().is_some_and(|l| l.kind as u32 == k)
    }

    fn nw_path_is_equal(a: Id, b: Id) -> bool {
        net(a) == net(b)
    }

    fn nw_path_enumerate_interfaces(p: Id, b: Id) {
        let n = net(p);
        let first = n.way().map(|l| l.index);
        let mut links: Vec<&Link> = n
            .links
            .iter()
            .filter(|l| l.up && l.kind != Kind::Loop)
            .collect();
        links.sort_by_key(|l| Some(l.index) != first);
        for x in links {
            let object = create(class("OS_nw_interface"));
            ivars::<LinkVars>(object).0.set(x.clone()).ok();
            objc_autorelease(object);
            if !call_block!(b, (Id) -> bool, object) {
                break;
            }
        }
    }

    fn nw_interface_get_type(i: Id) -> u32 {
        ivars::<LinkVars>(i).0.get().map_or(0, |l| l.kind as u32)
    }

    fn nw_interface_get_index(i: Id) -> u32 {
        ivars::<LinkVars>(i).0.get().map_or(0, |l| l.index)
    }

    fn nw_interface_get_name(i: Id) -> usize {
        static N: Mutex<Vec<(String, usize)>> = Mutex::new(Vec::new());
        let name = ivars::<LinkVars>(i)
            .0
            .get()
            .map_or(String::new(), |l| l.name.clone());
        let mut t = N.lock().unwrap();
        if let Some(x) = t.iter().find(|x| x.0 == name) {
            return x.1;
        }
        let p = std::ffi::CString::new(name.clone()).unwrap().into_raw() as usize;
        t.push((name, p));
        p
    }

    fn nw_retain(o: Id) -> Id {
        objc_retain(o)
    }

    fn nw_release(o: Id) {
        objc_release(o)
    }

    fn SCNetworkReachabilityCreateWithAddress(z: usize, a: *const u8) -> Id {
        let Some(to) = mac_address(a) else { return 0 };
        let o = create(class("__SCNetworkReachability"));
        ivars::<ReachVars>(o).to.set(to).ok();
        o
    }

    fn SCNetworkReachabilityCreateWithName(z: usize, n: *const u8) -> Id {
        let o = create(class("__SCNetworkReachability"));
        let name = astr(n);
        ivars::<ReachVars>(o)
            .to
            .set(
                name.parse().unwrap_or(
                    if name == "localhost" {
                        Ipv4Addr::LOCALHOST
                    } else {
                        Ipv4Addr::UNSPECIFIED
                    }
                    .into(),
                ),
            )
            .ok();
        o
    }

    fn SCNetworkReachabilityGetFlags(t: Id, f: *mut u32) -> bool {
        *f = ivars::<ReachVars>(t).to.get().map_or(0, |a| flags(*a));
        true
    }

    fn SCNetworkReachabilitySetCallback(t: Id, f: usize, c: usize) -> bool {
        let vars = ivars::<ReachVars>(t);
        let (mut i, mut d) = (0, 0);
        if c != 0 {
            i = read_at(c + 8);
            d = read_at(c + 24);
            let r: usize = read_at(c + 16);
            if r != 0 && i != 0 {
                i = std::mem::transmute::<usize, unsafe extern "C" fn(usize) -> usize>(r)(i);
            }
        }
        vars.call.store(f, Release);
        let (oi, od) = (vars.info.swap(i, AcqRel), vars.drop_info.swap(d, AcqRel));
        if od != 0 && oi != 0 {
            std::mem::transmute::<usize, unsafe extern "C" fn(usize)>(od)(oi);
        }
        true
    }

    fn SCNetworkReachabilityScheduleWithRunLoop(t: Id, l: Id, m: Id) -> bool {
        let (l, m) = (objc_retain(l), objc_retain(m));
        follow(t, move |f| on_run_loop(l, m, f))
    }

    fn SCNetworkReachabilityUnscheduleFromRunLoop(t: Id, l: Id, m: Id) -> bool {
        unwatch(ivars::<ReachVars>(t).watch.swap(0, Relaxed));
        true
    }

    fn SCNetworkReachabilitySetDispatchQueue(t: Id, q: Id) -> bool {
        if q == 0 {
            unwatch(ivars::<ReachVars>(t).watch.swap(0, Relaxed));
            return true;
        }
        let q = objc_retain(q);
        follow(t, move |f| on_queue(q, f))
    }

    fn SCDynamicStoreCreate(z: usize, n: Id, f: usize, c: usize) -> Id {
        create(class("__SCDynamicStore"))
    }

    fn SCDynamicStoreKeyCreateNetworkGlobalEntity(z: usize, d: Id, e: Id) -> Id {
        objc_retain(string(&format!("{}/Network/Global/{}", text(d), text(e))))
    }

    fn SCDynamicStoreCopyValue(s: Id, k: Id) -> Id {
        let net = look();
        let w = match text(k).as_str() {
            "State:/Network/Global/IPv4" => net.v4,
            "State:/Network/Global/IPv6" => net.v6,
            _ => return 0,
        };
        let Some((link, ip_addr)) = w.and_then(|w| Some((net.link(w.0)?, w.1))) else {
            return 0;
        };
        objc_retain(dict([
            (cfstr("PrimaryInterface"), string(&link.name)),
            (cfstr("PrimaryService"), string(&link.name)),
            (cfstr("Router"), ip_addr.map_or(0, |r| string(&r.to_string()))),
        ]))
    }

    fn SCDynamicStoreCopyProxies(s: Id) -> Id {
        objc_retain(proxies())
    }

    fn SCPreferencesCreate(z: usize, n: Id, p: Id) -> Id {
        create(class("__SCPreferences"))
    }

    fn SCPreferencesGetValue(p: Id, k: Id) -> Id {
        if text(k) != "NetworkServices" {
            return 0;
        }
        let vars = ivars::<PrefsVars>(p);
        let list = look()
            .links
            .into_iter()
            .filter(|l| l.kind != Kind::Loop)
            .map(|link| {
                let i = dict([
                    (cfstr("DeviceName"), string(&link.name)),
                    (
                        cfstr("Hardware"),
                        cfstr(if link.kind == Kind::Wifi {
                            "AirPort"
                        } else {
                            "Ethernet"
                        }),
                    ),
                    (cfstr("Type"), cfstr("Ethernet")),
                    (cfstr("UserDefinedName"), string(&link.name)),
                ]);
                (
                    string(&link.name),
                    dict([
                        (cfstr("Interface"), i),
                        (cfstr("UserDefinedName"), string(&link.name)),
                    ]),
                )
            })
            .collect::<Vec<_>>();
        let d = objc_retain(dict(list));
        objc_release(vars.0.swap(d, AcqRel));
        d
    }

    fn SCNetworkServiceCopy(p: Id, id: Id) -> Id {
        let name = text(id);
        let Some(links) = look().links.into_iter().find(|l| l.name == name) else {
            return 0;
        };
        let o = create(class("__SCNetworkService"));
        ivars::<ServiceVars>(o).0.set(links).ok();
        o
    }

    fn SCNetworkServiceGetInterface(s: Id) -> Id {
        let vars = ivars::<ServiceVars>(s);
        *vars.1.get_or_init(|| {
            let o = create(class("__SCNetworkInterface"));
            if let Some(l) = vars.0.get() {
                ivars::<LinkVars>(o).0.set(l.clone()).ok();
            }
            o
        })
    }

    fn SCNetworkInterfaceGetInterfaceType(i: Id) -> Id {
        ivars::<LinkVars>(i)
            .0
            .get()
            .map_or(0, |l| cfstr(type_name(l.kind)))
    }

    fn SCNetworkInterfaceGetBSDName(i: Id) -> Id {
        ivars::<LinkVars>(i).0.get().map_or(0, |l| cfstr(&l.name))
    }

    fn SCError() -> i32 {
        0
    }
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    string_constants(
        map,
        "kSCDynamicStoreDomainState=State: kSCDynamicStoreDomainSetup=Setup: \
         kSCDynamicStorePropNetPrimaryInterface=PrimaryInterface \
         kSCDynamicStorePropNetPrimaryService=PrimaryService kSCEntNetIPv4=IPv4 \
         kSCEntNetIPv6=IPv6 kSCEntNetInterface=Interface kSCNetworkInterfaceTypeEthernet=Ethernet \
         kSCNetworkInterfaceTypeIEEE80211=IEEE80211 kSCNetworkInterfaceTypeWWAN=WWAN \
         kSCPrefNetworkServices=NetworkServices kSCPropNetInterfaceDeviceName=DeviceName \
         kSCPropNetInterfaceType=Type kSCPropNetInterfaceHardware=Hardware \
         kSCPropUserDefinedName=UserDefinedName",
    );
}

crate::classes! {
    class OS_nw_path: NSObject [PathVars] {}

    class OS_nw_interface: NSObject [LinkVars] {}

    class OS_nw_path_monitor: NSObject [MonitorVars] {}

    class __SCNetworkReachability: NSObject [ReachVars] {}

    class __SCDynamicStore: NSObject [()] {}

    class __SCPreferences: NSObject [PrefsVars] {}

    class __SCNetworkService: NSObject [ServiceVars] {}

    class __SCNetworkInterface: NSObject [LinkVars] {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_ip_says() {
        let n = look();
        assert!(n
            .links
            .iter()
            .any(|l| l.name.starts_with("lo") && l.kind == Kind::Loop));
        let r = std::process::Command::new("ip")
            .args(["route", "get", "1.1.1.1"])
            .output()
            .unwrap();
        let r = String::from_utf8_lossy(&r.stdout).into_owned();
        match r
            .split(" dev ")
            .nth(1)
            .map(|r| r.split(' ').next().unwrap())
        {
            Some(d) => assert!(
                n.v4.as_ref()
                    .and_then(|w| n.link(w.0))
                    .is_some_and(|l| l.name == d),
                "{n:?} but ip says {r}"
            ),
            None => assert!(n.v4.is_none()),
        }
        assert_eq!(flags(Ipv4Addr::LOCALHOST.into()), 0x1_0002);
    }
}
