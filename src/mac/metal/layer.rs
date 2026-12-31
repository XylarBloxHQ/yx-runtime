use std::collections::VecDeque;
use std::sync::Arc;

use super::resource::*;
use super::sync::{self, Trash};
use super::track::{Track, GENERAL};
use super::*;
use crate::mac::appkit;
use crate::mac::appkit::ui::{now, x11};
use crate::mac::appkit::wl::Eye;
use crate::mac::net::far;
use crate::mac::vr;

struct Surf {
    vk: Handle,
    eye: Option<Mutex<Box<Eye>>>,
    unseen: AtomicBool,
    looked: AtomicU64,
    area: appkit::Surface,
}

unsafe impl Send for Surf {}

unsafe impl Sync for Surf {}

impl Drop for Surf {
    fn drop(&mut self) {
        unsafe { vk::DestroySurfaceKHR(gpu().inst, self.vk, 0) }
    }
}

const NO_SUCH_EXTENSION: i32 = -7;
const COPIED_FROM: u32 = 1;

pub fn driver_knows_this_desktop() -> bool {
    vk::has(if x11::on().is_some() {
        "CreateXlibSurfaceKHR"
    } else {
        "CreateWaylandSurfaceKHR"
    })
}

const WHEN_NOBODY_LOOKS: f64 = 30.0;
const LEAST_IN_MENUS: f64 = 120.0;

impl Surf {
    fn enough_pictures(&self) -> Option<f64> {
        if vr::shows() {
            None
        } else if self.unseen.load(Relaxed) {
            Some(WHEN_NOBODY_LOOKS)
        } else {
            far::only_menus().then(|| (2.0 * self.area.refresh()).max(LEAST_IN_MENUS))
        }
    }

    unsafe fn new(area: appkit::Surface) -> Result<Surf, i32> {
        if !driver_knows_this_desktop() {
            return Err(NO_SUCH_EXTENSION);
        }
        let (inst, mut surface) = (gpu().inst, 0);
        let on_x11 = x11::on().is_some();
        let result = if on_x11 {
            let window = vk::XlibSurfaceCreateInfoKHR {
                display: area.display,
                window: area.surface,
                ..Default::default()
            };
            vk::CreateXlibSurfaceKHR(inst, &window, 0, &mut surface)
        } else {
            let window = vk::WaylandSurfaceCreateInfoKHR {
                display: area.display,
                surface: area.surface,
                ..Default::default()
            };
            vk::CreateWaylandSurfaceKHR(inst, &window, 0, &mut surface)
        };
        if result != 0 {
            return Err(result);
        }
        Ok(Surf {
            vk: surface,
            eye: (!on_x11).then(|| Mutex::new(Eye::new(area.surface))),
            unseen: AtomicBool::new(false),
            looked: AtomicU64::new(0),
            area,
        })
    }

    fn look(&self) {
        let time = now();
        if let Some(eye) = &self.eye {
            let sees = eye.lock().unwrap().sees(time);
            return self.unseen.store(!sees, Relaxed);
        }
        if !self.area.visible() {
            return self.unseen.store(true, Relaxed);
        }
        if time - f64::from_bits(self.looked.load(Relaxed)) > 0.5 {
            self.looked.store(time.to_bits(), Relaxed);
            let sees = x11::on().is_none_or(|desk| desk.is_on_the_screen(self.area.surface));
            self.unseen.store(!sees, Relaxed);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Want {
    w: u32,
    h: u32,
    format: usize,
    mode: u32,
    count: u32,
    only: bool,
}

struct Picture {
    image: Handle,
    format: i32,
    size: vk::Extent2D,
    drawn_on: Option<(Handle, vk::Extent2D)>,
    tex: Id,
    fresh: bool,
    ready: Handle,
    drawn: Handle,
    shown: Handle,
    was_shown: bool,
}

struct Chain {
    vk: Handle,
    surf: Arc<Surf>,
    want: Want,
    room: usize,
    pics: Vec<Box<Picture>>,
    state: Mutex<Turn>,
    free: Condvar,
    broken: AtomicBool,
    wait: bool,
}

#[derive(Default)]
struct Turn {
    out: usize,
    spare: Vec<u32>,
    id: u64,
    last: f64,
    due: f64,
}

unsafe impl Send for Chain {}

unsafe impl Sync for Chain {}

struct Old {
    vk: Handle,
    pics: Vec<Box<Picture>>,
    surf: Arc<Surf>,
}

unsafe impl Send for Old {}

static OLD: Mutex<Vec<Old>> = Mutex::new(vec![]);
static OLDS: AtomicUsize = AtomicUsize::new(0);

impl Drop for Chain {
    fn drop(&mut self) {
        let old = Old {
            vk: self.vk,
            pics: std::mem::take(&mut self.pics),
            surf: self.surf.clone(),
        };
        unsafe {
            for p in &old.pics {
                objc_release(p.tex);
            }
            sync::trash(Trash::Call(Box::new(move || {
                OLD.lock().unwrap().push(old);
                OLDS.fetch_add(1, Release);
                sweep();
            })));
        }
    }
}

unsafe fn sweep() {
    if OLDS.load(Acquire) == 0 {
        return;
    }
    let g = gpu();
    let mut gone = vec![];
    {
        let mut old = OLD.lock().unwrap();
        let mut i = 0;
        while i < old.len() {
            let o = &old[i];
            let pictures: Vec<Handle> = o
                .pics
                .iter()
                .filter(|p| p.was_shown)
                .map(|p| p.shown)
                .collect();
            let wait = if o.surf.area.alive() { 0 } else { 100_000_000 };
            if pictures.is_empty()
                || vk::WaitForFences(g.dev, pictures.len() as u32, pictures.as_ptr(), 1, wait) == 0
                || wait > 0
            {
                gone.push(old.swap_remove(i));
                OLDS.fetch_sub(1, Release);
            } else {
                i += 1;
            }
        }
    }
    for old in gone {
        vk::DestroySwapchainKHR(g.dev, old.vk, 0);
        for picture in &old.pics {
            vk::DestroyFence(g.dev, picture.shown, 0);
            for s in [picture.ready, picture.drawn] {
                if s != 0 {
                    vk::DestroySemaphore(g.dev, s, 0);
                }
            }
        }
    }
}

unsafe fn semaphore() -> Handle {
    let mut s = 0;
    vk::CreateSemaphore(gpu().dev, &vk::SemaphoreCreateInfo::default(), 0, &mut s);
    s
}

static SEMS: Mutex<Vec<Handle>> = Mutex::new(vec![]);

pub struct MetalLayer {
    device: Obj,
    format: usize,
    only: bool,
    size: Option<(f64, f64)>,
    count: usize,
    sync: bool,
    transaction: bool,
    timeout: bool,
    edr: bool,
    space: Obj,
    live: Mutex<Live>,
}

#[derive(Default)]
struct Live {
    surf: Option<Arc<Surf>>,
    chain: Option<Arc<Chain>>,
}

impl Default for MetalLayer {
    fn default() -> Self {
        MetalLayer {
            device: Obj(0),
            format: 80,
            only: true,
            size: None,
            count: 3,
            sync: true,
            transaction: false,
            timeout: true,
            edr: false,
            space: Obj(0),
            live: Mutex::default(),
        }
    }
}

unsafe fn layer_of(object: Id) -> &'static mut MetalLayer {
    unsafe fn at_(p: usize) -> &'static mut MetalLayer {
        &mut *(p as *mut MetalLayer)
    }
    at_(ivars::<MetalLayer>(object) as *const MetalLayer as usize)
}

unsafe fn size(object: Id) -> (f64, f64) {
    layer_of(object).size.unwrap_or_else(|| {
        let d = ivars::<appkit::layer::Layer>(object);
        let (b, k) = (d.bounds.get(), d.scale.get());
        ((b.w * k).round(), (b.h * k).round())
    })
}

unsafe fn chain(me: Id, live: &mut Live) -> Option<Arc<Chain>> {
    let layer = layer_of(me);
    let g = gpu();
    if live.surf.as_ref().is_some_and(|s| !s.area.alive()) {
        live.chain = None;
        live.surf = None;
    }
    if live.surf.is_none() {
        let surf = match Surf::new(appkit::surface(me)?) {
            Ok(surf) => surf,
            Err(result) => {
                once!("no Vulkan surface for the window ({result})");
                return None;
            }
        };
        let mut ok = 0;
        vk::GetPhysicalDeviceSurfaceSupportKHR(g.phys, 0, surf.vk, &mut ok);
        if ok == 0 {
            once!("the card cannot show pictures in this window");
            return None;
        }
        live.surf = Some(Arc::new(surf));
    }
    let surf = live.surf.clone()?;
    let (w, h) = size(me);
    static FORCE: OnceLock<Option<bool>> = OnceLock::new();
    let force = FORCE.get_or_init(|| match std::env::var("YX_SYNC").as_deref() {
        Ok("off") => Some(false),
        Ok("on") => Some(true),
        _ => None,
    });
    let want = Want {
        w: w as u32,
        h: h as u32,
        format: layer.format,
        mode: if force.unwrap_or(layer.sync && appkit::screen::wish() <= surf.area.refresh() + 0.5)
        {
            2
        } else {
            0
        },
        count: layer.count as u32,
        only: layer.only,
    };
    if want.w == 0 || want.h == 0 {
        return None;
    }
    if let Some(chain) = &live.chain {
        if chain.want == want && !chain.broken.load(Acquire) {
            return Some(chain.clone());
        }
    }
    let mut number = 0;
    vk::GetPhysicalDeviceSurfacePresentModesKHR(g.phys, surf.vk, &mut number, std::ptr::null_mut());
    let mut modes = vec![0; number as usize];
    vk::GetPhysicalDeviceSurfacePresentModesKHR(g.phys, surf.vk, &mut number, modes.as_mut_ptr());
    let mode = if want.mode == 0 {
        if modes.contains(&0) {
            0
        } else if modes.contains(&1) {
            1
        } else {
            2
        }
    } else {
        2
    };
    let present = vk::SurfacePresentModeKHR {
        mode,
        ..Default::default()
    };
    let mut wait = vk::SurfaceCapabilitiesPresentWait2KHR::default();
    let mut id = vk::SurfaceCapabilitiesPresentId2KHR {
        next: &raw mut wait as usize,
        ..Default::default()
    };
    let mut caps = vk::SurfaceCapabilities2KHR {
        next: if g.has.present_wait {
            &raw mut id as usize
        } else {
            0
        },
        ..Default::default()
    };
    vk::GetPhysicalDeviceSurfaceCapabilities2KHR(
        g.phys,
        &vk::PhysicalDeviceSurfaceInfo2KHR {
            next: &raw const present as usize,
            surface: surf.vk,
            ..Default::default()
        },
        &mut caps,
    );
    let capabilities = caps.caps;
    let can_wait = id.ok & wait.ok != 0;
    let extent = if capabilities.extent.w != u32::MAX {
        capabilities.extent
    } else {
        vk::Extent2D {
            w: want.w.min(capabilities.max_extent.w),
            h: want.h.min(capabilities.max_extent.h),
        }
    };
    if extent.w == 0 || extent.h == 0 {
        return None;
    }
    let copied = if vr::wanted() { COPIED_FROM } else { 0 };
    let stretched = (extent.w, extent.h) != (want.w, want.h) || copied & !capabilities.usage != 0;
    let format = format::format(layer.format)?;
    let mut n = 0;
    vk::GetPhysicalDeviceSurfaceFormatsKHR(g.phys, surf.vk, &mut n, std::ptr::null_mut());
    let mut formats = vec![vk::SurfaceFormatKHR::default(); n as usize];
    vk::GetPhysicalDeviceSurfaceFormatsKHR(g.phys, surf.vk, &mut n, formats.as_mut_ptr());
    if !formats
        .iter()
        .any(|x| x.format == format.vk && x.space == 0)
    {
        once!("the screen cannot show the pixel format {}", layer.format);
        return None;
    }
    let mut count = capabilities.min_images + 2;
    if capabilities.max_images > 0 {
        count = count.min(capabilities.max_images);
    }
    let used = if layer.only {
        0x10 | copied
    } else {
        0x17 | if format::abilities(format.vk) & 2 != 0 {
            8
        } else {
            0
        }
    } & capabilities.usage;
    let used = if stretched { 2 } else { used };
    let old = live.chain.take();
    let _turn = old.as_ref().map(|o| o.state.lock().unwrap());
    let mut sc = 0;
    let result = vk::CreateSwapchainKHR(
        g.dev,
        &vk::SwapchainCreateInfoKHR {
            flags: if can_wait { 0xc0 } else { 0 },
            surface: surf.vk,
            images: count,
            format: format.vk,
            extent,
            layers: 1,
            usage: used,
            transform: capabilities.transform,
            alpha: if capabilities.alpha & 1 != 0 {
                1
            } else {
                1 << capabilities.alpha.trailing_zeros()
            },
            mode,
            clipped: 1,
            old: old.as_ref().map_or(0, |o| o.vk),
            ..Default::default()
        },
        0,
        &mut sc,
    );
    drop(_turn);
    if result != 0 {
        once!("no swapchain ({result})");
        return None;
    }
    let mut n = 0;
    vk::GetSwapchainImagesKHR(g.dev, sc, &mut n, std::ptr::null_mut());
    let mut images = vec![0; n as usize];
    vk::GetSwapchainImagesKHR(g.dev, sc, &mut n, images.as_mut_ptr());
    let pics = images
        .into_iter()
        .map(|image| {
            let mut picture = Box::new(Picture {
                image,
                format: format.vk,
                size: extent,
                drawn_on: None,
                tex: 0,
                fresh: false,
                ready: 0,
                drawn: semaphore(),
                shown: 0,
                was_shown: false,
            });
            vk::CreateFence(
                g.dev,
                &vk::FenceCreateInfo::default(),
                0,
                &mut picture.shown,
            );
            let swap = &raw const *picture as usize;
            let (w, h) = (want.w as usize, want.h as usize);
            if stretched {
                let (texture, own) = stand_in(layer.format, w, h, swap);
                let size = vk::Extent2D {
                    w: want.w,
                    h: want.h,
                };
                picture.tex = texture;
                picture.drawn_on = Some((own, size));
            } else {
                picture.tex = swap_texture(image, layer.format, w, h, used, swap);
            }
            picture
        })
        .collect::<Vec<_>>();
    if pics.iter().any(|picture| picture.tex == 0) {
        once!("no memory for the window's pictures");
        return None;
    }
    let chain = Arc::new(Chain {
        vk: sc,
        surf,
        want,
        room: (n - capabilities.min_images + 1).min(want.count) as usize,
        pics,
        state: Mutex::default(),
        free: Condvar::new(),
        broken: AtomicBool::new(false),
        wait: can_wait,
    });
    live.chain = Some(chain.clone());
    Some(chain)
}

unsafe fn next(me: Id) -> Id {
    if object_missing() {
        return 0;
    }
    let end = now() + 1.0;
    for _ in 0..4 {
        let Some(c) = chain(me, &mut layer_of(me).live.lock().unwrap()) else {
            std::thread::sleep(std::time::Duration::from_millis(4));
            return 0;
        };

        let enough = c.surf.enough_pictures();
        stats::aside(enough.is_some());
        if let (0, Some(enough)) = (c.want.mode, enough) {
            let time = now();
            let at = {
                let mut state = c.state.lock().unwrap();
                let at = state.due.max(time);
                state.due = at + 1.0 / enough;
                at
            };
            std::thread::sleep(std::time::Duration::from_secs_f64((at - time).min(0.1)));
        }
        let mut state = c.state.lock().unwrap();
        let k = if let Some(k) = state.spare.pop() {
            k
        } else {
            while state.out >= c.room {
                let left = end - now();
                if left <= 0.0 {
                    return 0;
                }
                state = c
                    .free
                    .wait_timeout(state, std::time::Duration::from_secs_f64(left))
                    .unwrap()
                    .0;
            }
            let sem = SEMS.lock().unwrap().pop().unwrap_or_else(|| semaphore());
            let mut k = 0;

            let result = loop {
                let r = vk::AcquireNextImageKHR(gpu().dev, c.vk, 4_000_000, sem, 0, &mut k);
                if r != 2 || now() > end {
                    break r;
                }
                drop(state);
                std::thread::yield_now();
                state = c.state.lock().unwrap();
            };
            if result != 0 && result != 1000001003 {
                SEMS.lock().unwrap().push(sem);
                if result == 2 {
                    return 0;
                }
                c.broken.store(true, Release);
                continue;
            }
            if result != 0 {
                c.broken.store(true, Release);
            }
            let picture = &*c.pics[k as usize] as *const Picture as *mut Picture;
            let was = std::mem::replace(&mut (*picture).ready, sem);
            if was != 0 {
                sync::trash(Trash::Call(Box::new(move || {
                    SEMS.lock().unwrap().push(was)
                })));
            }
            (*picture).fresh = true;
            state.out += 1;
            k
        };
        state.id += 1;
        let id = state.id;
        drop(state);
        return objc_autorelease(make(
            "YXMetalDrawable",
            Drawable {
                chain: Some(c),
                image: k,
                layer: Obj::keep(me),
                id,
                asked: AtomicBool::new(false),
                time: AtomicU64::new(0),
                then: Mutex::default(),
            },
        ));
    }
    0
}

fn object_missing() -> bool {
    device::object() == 0
}

pub struct Drawable {
    chain: Option<Arc<Chain>>,
    image: u32,
    layer: Obj,
    id: u64,
    asked: AtomicBool,
    time: AtomicU64,
    then: Mutex<Vec<Id>>,
}

impl Default for Drawable {
    fn default() -> Self {
        Drawable {
            chain: None,
            image: 0,
            layer: Obj(0),
            id: 0,
            asked: AtomicBool::new(false),
            time: AtomicU64::new(0),
            then: Mutex::default(),
        }
    }
}

impl Drop for Drawable {
    fn drop(&mut self) {
        for b in self.then.lock().unwrap().drain(..) {
            unsafe { objc_release(b) }
        }
        if let Some(chain) = &self.chain {
            if !self.asked.load(Acquire) {
                chain.state.lock().unwrap().spare.push(self.image);
            }
        }
    }
}

unsafe fn pic(d: Id) -> *mut Picture {
    let d = &*data_of::<Drawable>(d);
    &*d.chain.as_ref().unwrap().pics[d.image as usize] as *const Picture as *mut Picture
}

pub unsafe fn ask(d: Id) -> bool {
    !(*data_of::<Drawable>(d)).asked.swap(true, AcqRel)
}

pub unsafe fn picture(d: Id) -> usize {
    pic(d) as usize
}

pub unsafe fn first_use(w: usize) -> Option<Handle> {
    let p = &mut *(w as *mut Picture);
    std::mem::take(&mut p.fresh).then_some(p.ready)
}

pub unsafe fn track(w: usize) -> *mut Track {
    let picture = &*(w as *const Picture);
    (*data_of::<Tex>(picture.tex)).track
}

pub unsafe fn last_use(commands: usize, w: usize) -> Handle {
    const ON_THE_SCREEN: u32 = 1000001002;
    const COPIES: u64 = 0x1000;
    const EVERYTHING: u64 = 0x1f80;
    let picture = &*(w as *const Picture);
    let track = &mut *track(w);
    if vr::wanted() {
        track.change(commands, GENERAL, EVERYTHING, EVERYTHING);
        let (image, size) = picture.drawn_on.unwrap_or((picture.image, picture.size));
        vr::draw(commands, image, size, picture.format);
    }
    let Some((own, size)) = picture.drawn_on else {
        track.change(commands, ON_THE_SCREEN, EVERYTHING, 0);
        return picture.drawn;
    };
    let whole = |size: vk::Extent2D| {
        [
            vk::Offset3D::default(),
            vk::Offset3D {
                x: size.w as i32,
                y: size.h as i32,
                z: 1,
            },
        ]
    };
    let layers = vk::ImageSubresourceLayers {
        aspect: 1,
        level: 0,
        layer: 0,
        layers: 1,
    };
    let now = track.layout;
    sync::layout(commands, own, 1, now, GENERAL, EVERYTHING, COPIES);
    track.layout = GENERAL;
    sync::layout(commands, picture.image, 1, 0, GENERAL, EVERYTHING, COPIES);
    vk::CmdBlitImage(
        commands,
        own,
        GENERAL,
        picture.image,
        GENERAL,
        1,
        &vk::ImageBlit {
            src: layers,
            from: whole(size),
            dst: layers,
            to: whole(picture.size),
        },
        1,
    );
    sync::layout(
        commands,
        picture.image,
        1,
        GENERAL,
        ON_THE_SCREEN,
        COPIES,
        0,
    );
    picture.drawn
}

pub unsafe fn image(w: usize) -> Handle {
    let picture = &*(w as *const Picture);
    picture.drawn_on.map_or(picture.image, |(own, _)| own)
}

static SHOWN: AtomicU64 = AtomicU64::new(0);

pub fn shown() -> u64 {
    SHOWN.load(Relaxed)
}

pub unsafe fn show(object: Id, at_: f64, after: f64) {
    let x = &*data_of::<Drawable>(object);
    let chain = x.chain.as_ref().unwrap();
    let picture = &mut *pic(object);
    let g = gpu();
    let mut state = chain.state.lock().unwrap();
    let when = if after > 0.0 {
        at_.max(state.last + after)
    } else {
        at_
    };
    if when > 0.0 {
        drop(state);
        let left = when - now();
        if left > 0.0 {
            std::thread::sleep(std::time::Duration::from_secs_f64(left.min(0.5)));
        }
        state = chain.state.lock().unwrap();
    }
    if picture.was_shown {
        vk::WaitForFences(g.dev, 1, &picture.shown, 1, 1_000_000_000);
        vk::ResetFences(g.dev, 1, &picture.shown);
    }
    picture.was_shown = true;
    if chain.want.mode == 0 {
        chain.surf.look();
    }
    if let Some(desk) = x11::on() {
        desk.stay_awake();
    }
    let fence = vk::SwapchainPresentFenceInfoKHR {
        count: 1,
        fences: &picture.shown,
        ..Default::default()
    };
    let ids = vk::PresentId2KHR {
        next: &raw const fence as usize,
        count: 1,
        ids: &x.id,
        ..Default::default()
    };
    let turn = vr::queue();
    let result = vk::QueuePresentKHR(
        g.queue,
        &vk::PresentInfoKHR {
            next: if chain.wait {
                &raw const ids as usize
            } else {
                ids.next
            },
            wait_count: 1,
            waits: &picture.drawn,
            count: 1,
            chains: &chain.vk,
            images: &x.image,
            ..Default::default()
        },
    );
    drop(turn);
    if result != 0 {
        chain.broken.store(true, Release);
        if result < 0 && result != -1000001004 {
            once!("showing a picture failed ({result})");
        }
    } else {
        SHOWN.fetch_add(1, Relaxed);
        crate::mac::appkit::door::shown();
    }
    state.last = now();
    state.out -= 1;
    drop(state);
    chain.free.notify_one();
    sweep();
    if x.then.lock().unwrap().is_empty() {
        x.time.store(now().to_bits(), Release);
        return;
    }
    if chain.wait && result >= 0 {
        later(objc_retain(object));
    } else {
        told(object, now());
    }
}

unsafe fn told(d: Id, time: f64) {
    let x = &*data_of::<Drawable>(d);
    x.time.store(time.to_bits(), Release);
    for b in std::mem::take(&mut *x.then.lock().unwrap()) {
        call_block!(b, (Id) -> (), d);
        objc_release(b);
    }
}

fn later(d: Id) {
    static Q: (Mutex<(VecDeque<Id>, bool)>, Condvar) =
        (Mutex::new((VecDeque::new(), false)), Condvar::new());
    let mut q = Q.0.lock().unwrap();
    q.0.push_back(d);
    if !q.1 {
        q.1 = true;
        sync::thread("Metal shown", || loop {
            let object = {
                let mut q = Q.0.lock().unwrap();
                while q.0.is_empty() {
                    q = Q.1.wait(q).unwrap();
                }
                q.0.pop_front().unwrap()
            };
            unsafe {
                let x = &*data_of::<Drawable>(object);
                let result = vk::WaitForPresent2KHR(
                    gpu().dev,
                    x.chain.as_ref().unwrap().vk,
                    &vk::PresentWait2InfoKHR {
                        id: x.id,
                        timeout: 100_000_000,
                        ..Default::default()
                    },
                );
                pooled(|| told(object, if result == 0 { now() } else { 0.0 }));
                objc_release(object);
            }
        });
    }
    Q.1.notify_one();
}

pub fn list(_: &mut HashMap<&'static str, usize>) {}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Dims {
    w: f64,
    h: f64,
}

crate::classes! {
    class CAMetalLayer: CALayer [MetalLayer] {
        - "device" "@@:"
        fn(me: Id, s: Sel) -> Id {
            layer_of(me).device.0
        }

        - "setDevice:" "v@:@"
        fn(me: Id, s: Sel, d: Id) {
            layer_of(me).device = Obj::keep(d);
        }

        - "preferredDevice" "@@:"
        fn(me: Id, s: Sel) -> Id {
            device::object()
        }

        - "pixelFormat" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            layer_of(me).format
        }

        - "setPixelFormat:" "v@:Q"
        fn(me: Id, s: Sel, f: usize) {
            layer_of(me).format = f;
        }

        - "framebufferOnly" "c@:"
        fn(me: Id, s: Sel) -> bool {
            layer_of(me).only
        }

        - "setFramebufferOnly:" "v@:c"
        fn(me: Id, s: Sel, v: u8) {
            layer_of(me).only = v != 0;
        }

        - "drawableSize" "{CGSize=dd}@:"
        fn(me: Id, s: Sel) -> Dims {
            let (w, h) = size(me);
            Dims { w, h }
        }

        - "setDrawableSize:" "v@:{CGSize=dd}"
        fn(me: Id, s: Sel, d: Dims) {
            layer_of(me).size = Some((d.w, d.h));
        }

        - "maximumDrawableCount" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            layer_of(me).count
        }

        - "setMaximumDrawableCount:" "v@:Q"
        fn(me: Id, s: Sel, n: usize) {
            layer_of(me).count = n.clamp(2, 3);
        }

        - "displaySyncEnabled" "c@:"
        fn(me: Id, s: Sel) -> bool {
            layer_of(me).sync
        }

        - "setDisplaySyncEnabled:" "v@:c"
        fn(me: Id, s: Sel, v: u8) {
            layer_of(me).sync = v != 0;
        }

        - "presentsWithTransaction" "c@:"
        fn(me: Id, s: Sel) -> bool {
            layer_of(me).transaction
        }

        - "setPresentsWithTransaction:" "v@:c"
        fn(me: Id, s: Sel, v: u8) {
            layer_of(me).transaction = v != 0;
        }

        - "allowsNextDrawableTimeout" "c@:"
        fn(me: Id, s: Sel) -> bool {
            layer_of(me).timeout
        }

        - "setAllowsNextDrawableTimeout:" "v@:c"
        fn(me: Id, s: Sel, v: u8) {
            layer_of(me).timeout = v != 0;
        }

        - "wantsExtendedDynamicRangeContent" "c@:"
        fn(me: Id, s: Sel) -> bool {
            layer_of(me).edr
        }

        - "setWantsExtendedDynamicRangeContent:" "v@:c"
        fn(me: Id, s: Sel, v: u8) {
            layer_of(me).edr = v != 0;
        }

        - "colorspace" "^v@:"
        fn(me: Id, s: Sel) -> Id {
            layer_of(me).space.0
        }

        - "setColorspace:" "v@:^v"
        fn(me: Id, s: Sel, c: Id) {
            layer_of(me).space = Obj::keep(c);
        }

        - "nextDrawable" "@@:"
        fn(me: Id, s: Sel) -> Id {
            next(me)
        }
    }

    class YXMetalDrawable: NSObject [Drawable] {
        - "texture" "@@:"
        fn(me: Id, s: Sel) -> Id {
            (*pic(me)).tex
        }

        - "layer" "@@:"
        fn(me: Id, s: Sel) -> Id {
            (*data_of::<Drawable>(me)).layer.0
        }

        - "drawableID" "Q@:"
        fn(me: Id, s: Sel) -> u64 {
            (*data_of::<Drawable>(me)).id
        }

        - "presentedTime" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            f64::from_bits((*data_of::<Drawable>(me)).time.load(Acquire))
        }

        - "addPresentedHandler:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            (*data_of::<Drawable>(me))
                .then
                .lock()
                .unwrap()
                .push(_Block_copy(b));
        }

        - "present" "v@:"
        fn(me: Id, s: Sel) {
            if ask(me) {
                sync::present(me, 0.0, 0.0);
            }
        }

        - "presentAtTime:" "v@:d"
        fn(me: Id, s: Sel, t: f64) {
            if ask(me) {
                sync::present(me, t, 0.0);
            }
        }

        - "presentAfterMinimumDuration:" "v@:d"
        fn(me: Id, s: Sel, t: f64) {
            if ask(me) {
                sync::present(me, 0.0, t);
            }
        }
    }
}

pub fn setup() {
    register();
}
