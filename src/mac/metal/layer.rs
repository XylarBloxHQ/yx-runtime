use std::collections::VecDeque;
use std::sync::Arc;

use super::desc::TexDesc;
use super::resource::*;
use super::sync::{self, Trash};
use super::track::{Track, GENERAL};
use super::*;
use crate::mac::appkit;
use crate::mac::appkit::ui::{now, x11};
use crate::mac::appkit::wl::Eye;
use crate::mac::boost;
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
        } else if far::only_menus() {
            Some((2.0 * self.area.refresh()).max(LEAST_IN_MENUS))
        } else {
            boost::enough_pictures()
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
    tex: Id,
    before: Id,
    fresh: bool,
    ready: Handle,
    drawn: Handle,
    shown: Handle,
    was_shown: bool,
}

impl Picture {
    unsafe fn size_before(&self) -> Option<(usize, usize)> {
        let desc = (self.before != 0).then(|| &(*data_of::<Tex>(self.before)).desc)?;
        Some((desc.width, desc.height))
    }

    unsafe fn fit(&mut self, size: (usize, usize), format: usize, apart: bool) -> bool {
        let straight = !apart && size == (self.size.w as usize, self.size.h as usize);
        if self.size_before() == (!straight).then_some(size) {
            return true;
        }
        let before = if straight {
            0
        } else {
            new_texture(&TexDesc {
                format,
                width: size.0,
                height: size.1,
                usage: 5,
                storage: 2,
                ..Default::default()
            })
        };
        objc_release(std::mem::replace(&mut self.before, before));
        straight || before != 0
    }

    fn drawn_on(&self) -> Id {
        if self.before != 0 {
            self.before
        } else {
            self.tex
        }
    }
}

struct Chain {
    vk: Handle,
    surf: Arc<Surf>,
    want: Want,
    apart: bool,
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
                objc_release(p.before);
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

unsafe fn size_on_the_screen(me: Id, surf: &Surf) -> (f64, f64) {
    let (wide, high) = surf.area.size();
    if appkit::screen::may_be_smaller() && wide > 0 && high > 0 {
        (wide as f64, high as f64)
    } else {
        size(me)
    }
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
    let (w, h) = size_on_the_screen(me, &surf);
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
    if !modes.contains(&mode) {
        once!("the driver shows no pictures in this window");
        return None;
    }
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
    let apart = copied & !capabilities.usage != 0;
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
                tex: 0,
                before: 0,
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
            let (w, h) = (extent.w as usize, extent.h as usize);
            picture.tex = swap_texture(image, layer.format, w, h, used, swap);
            picture
        })
        .collect::<Vec<_>>();
    if pics.iter().any(|picture| picture.tex == 0) {
        once!("no memory for the window's pictures");
        return None;
    }
    if appkit::screen::may_be_smaller() && !finish::can_enlarge(layer.format) {
        once!("the driver cannot enlarge pictures, so they stay at full size");
        live::stay_sharp();
    }
    let chain = Arc::new(Chain {
        vk: sc,
        surf,
        want,
        apart,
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
        let picture = &*c.pics[k as usize] as *const Picture as *mut Picture;
        let (w, h) = size(me);
        stats::drawn_size(w as u32, h as u32);
        if !(*picture).fit((w as usize, h as usize), c.want.format, c.apart) {
            once!("no memory for the picture before the window's");
            c.state.lock().unwrap().spare.push(k);
            return 0;
        }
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
    const EVERYTHING: u64 = 0x1f80;
    let picture = &*(w as *const Picture);
    if vr::wanted() {
        let drawn = &*data_of::<Tex>(picture.drawn_on());
        let size = picture
            .size_before()
            .map_or(picture.size, |(w, h)| vk::Extent2D {
                w: w as u32,
                h: h as u32,
            });
        (*drawn.track).change(commands, GENERAL, EVERYTHING, EVERYTHING);
        vr::draw(commands, drawn.image, size, picture.format);
    }
    (*track(w)).change(commands, ON_THE_SCREEN, EVERYTHING, 0);
    picture.drawn
}

pub unsafe fn image(w: usize) -> Handle {
    (*(w as *const Picture)).image
}

unsafe fn needs_a_last_step(picture: &Picture) -> bool {
    picture.before != 0 || live::counts()
}

pub unsafe fn finish(command: Id) {
    let presents = &(*data_of::<encode::Cmd>(command)).presents;
    if !presents
        .iter()
        .any(|&(drawable, _, _)| needs_a_last_step(&*pic(drawable)))
    {
        return;
    }
    let drawables: Vec<Id> = presents.iter().map(|present| present.0).collect();
    pooled(|| {
        for drawable in drawables {
            let picture = &*pic(drawable);
            if picture.before != 0 {
                finish::enlarge(command, picture.before, picture.tex);
            }
            finish::write(command, picture.tex);
        }
    });
}

unsafe fn present(drawable: Id, at: f64, after: f64) {
    static QUEUE: OnceLock<Id> = OnceLock::new();
    if !needs_a_last_step(&*pic(drawable)) {
        if ask(drawable) {
            sync::present(drawable, at, after);
        }
        return;
    }
    pooled(|| {
        let queue = *QUEUE.get_or_init(|| encode::new_queue());
        let command = msg!(queue, "commandBuffer", () -> Id);
        encode::show(command, drawable, at, after);
        msg!(command, "commit", () -> ());
    })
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
            (*pic(me)).drawn_on()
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
            present(me, 0.0, 0.0);
        }

        - "presentAtTime:" "v@:d"
        fn(me: Id, s: Sel, t: f64) {
            present(me, t, 0.0);
        }

        - "presentAfterMinimumDuration:" "v@:d"
        fn(me: Id, s: Sel, t: f64) {
            present(me, 0.0, t);
        }
    }
}

pub fn setup() {
    register();
}
