mod controls;
pub mod openxr;

use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, MutexGuard, Once, OnceLock};
use std::time::{Duration, Instant};

pub use self::controls::shake;
use self::controls::Controls;
use self::openxr::{event, state, Functions, Handle, Posef, Quaternionf, Runtime, Vector3f};
use super::metal::Graphics;
use super::vk;
use crate::order::*;

const WIDTH: f32 = 3.2;
const MOST_HEIGHT: f32 = 1.9;
const DISTANCE: f32 = 2.5;
const SECONDS_UNTIL_A_NEW_SIZE_COUNTS: f64 = 0.2;
const NANOSECONDS_FOR_A_PICTURE: i64 = 50_000_000;

const NOT_RUNNING: i32 = -51;
const NO_HEADSET: i32 = -35;
const LOST: [i32; 3] = [3, -13, -17];

const PLAIN_BGRA: i32 = 44;
const BGRA: i32 = 50;
const PLAIN_RGBA: i32 = 37;
const RGBA: i32 = 43;

const BACKDROP_SIZE: u32 = 64;
const PATIENCE_WITH_THE_CARD: Duration = Duration::from_secs(1);
const NEARLY_BLACK: [f32; 4] = [0.002, 0.002, 0.002, 1.0];

pub struct Headset {
    functions: Functions,
    instance: Handle,
    system: u64,
    name: String,
    largest: (u32, u32),
    pub instance_extensions: Vec<String>,
    pub device_extensions: Vec<String>,
}

fn done(result: i32, what: &str) -> Result<(), String> {
    if LOST.contains(&result) {
        return Err("the headset is gone".into());
    }
    if result < 0 {
        return Err(format!("{what} failed ({result})"));
    }
    Ok(())
}

fn text_of(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|byte| *byte == 0);
    String::from_utf8_lossy(&bytes[..end.unwrap_or(bytes.len())]).into_owned()
}

unsafe fn list<T: Clone>(empty: T, ask: impl Fn(u32, *mut u32, *mut T) -> i32) -> Vec<T> {
    let mut count = 0;
    if ask(0, &mut count, std::ptr::null_mut()) < 0 {
        return vec![];
    }
    let mut items = vec![empty; count as usize];
    if ask(count, &mut count, items.as_mut_ptr()) < 0 {
        return vec![];
    }
    items.truncate(count as usize);
    items
}

fn words(text: &[u8]) -> Vec<String> {
    let text = text_of(text);
    text.split_whitespace().map(String::from).collect()
}

pub fn wanted() -> bool {
    static WANTED: OnceLock<bool> = OnceLock::new();
    *WANTED.get_or_init(|| std::env::var("YX_VR").as_deref() == Ok("on"))
}

pub fn headset() -> Option<&'static Headset> {
    static HEADSET: OnceLock<Option<Headset>> = OnceLock::new();
    let open = || {
        if !wanted() {
            return None;
        }
        let opened = unsafe { Headset::open() };
        opened.inspect_err(|why| say_why(why)).ok()
    };
    HEADSET.get_or_init(open).as_ref()
}

fn say_why(why: &str) {
    eprintln!("yx: VR: {why}, so Roblox goes on without the headset");
    super::misc::tell(
        "Roblox runs without the headset",
        &format!("Because {why}."),
    );
}

impl Headset {
    unsafe fn open() -> Result<Headset, String> {
        const VULKAN: &str = "XR_KHR_vulkan_enable";
        let runtime = Runtime::find()
            .ok_or("no VR software is set up here, like SteamVR, Monado or WiVRn")?;
        let name = &runtime.name;
        let functions = runtime
            .load()
            .ok_or_else(|| format!("{name} cannot be loaded"))?;
        let known = list(openxr::ExtensionProperties::default(), |room, count, to| {
            openxr::EnumerateInstanceExtensionProperties(0, room, count, to)
        });
        if !known.iter().any(|known| text_of(&known.name) == VULKAN) {
            return Err(format!("{name} does not work with Vulkan"));
        }

        let extension = format!("{VULKAN}\0");
        let extensions = [extension.as_ptr() as usize];
        let wish = openxr::InstanceCreateInfo {
            app: openxr::ApplicationInfo {
                name: openxr::put_text("yx"),
                engine: openxr::put_text("yx"),
                api: openxr::version(1, 0, 0),
                ..Default::default()
            },
            ext_count: 1,
            exts: extensions.as_ptr(),
            ..Default::default()
        };
        let mut instance = 0;
        match openxr::CreateInstance(&wish, &mut instance) {
            NOT_RUNNING => return Err(format!("{name} is not running")),
            result => done(result, &format!("starting {name}"))?,
        }
        functions.load(instance);

        let mut system = 0;
        let form = openxr::SystemGetInfo {
            form: openxr::HEADSET,
            ..Default::default()
        };
        match openxr::GetSystem(instance, &form, &mut system) {
            NO_HEADSET => return Err(format!("{name} finds no headset")),
            result => done(result, "looking for the headset")?,
        }
        if !openxr::has_all() {
            return Err(format!("{name} lacks something yx needs"));
        }
        let mut about = openxr::SystemProperties::default();
        done(
            openxr::GetSystemProperties(instance, system, &mut about),
            "asking the headset",
        )?;
        let instance_extensions = words(&list(0, |room, count, to| {
            openxr::GetVulkanInstanceExtensionsKHR(instance, system, room, count, to)
        }));
        let device_extensions = words(&list(0, |room, count, to| {
            openxr::GetVulkanDeviceExtensionsKHR(instance, system, room, count, to)
        }));
        Ok(Headset {
            functions,
            instance,
            system,
            name: text_of(&about.name),
            largest: (about.graphics.width, about.graphics.height),
            instance_extensions,
            device_extensions,
        })
    }

    pub unsafe fn card(&self, vulkan: usize) -> Option<usize> {
        self.functions.load(self.instance);
        let mut needs = openxr::GraphicsRequirementsVulkanKHR::default();
        openxr::GetVulkanGraphicsRequirementsKHR(self.instance, self.system, &mut needs);
        let mut card = 0;
        let result =
            openxr::GetVulkanGraphicsDeviceKHR(self.instance, self.system, vulkan, &mut card);
        (result == 0).then_some(card)
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Shape {
    wide: u32,
    high: u32,
    format: i32,
}

#[derive(Clone, Copy, PartialEq)]
enum Turn {
    Closed,
    Open(vk::Handle),
    Drawn,
    Full,
}

struct Stage {
    game: Shape,
    screen: Shape,
    turn: Turn,
    backdrop: Option<vk::Handle>,
}

static STAGE: Mutex<Stage> = Mutex::new(Stage {
    game: Shape {
        wide: 0,
        high: 0,
        format: 0,
    },
    screen: Shape {
        wide: 0,
        high: 0,
        format: 0,
    },
    turn: Turn::Closed,
    backdrop: None,
});
static BEGUN: AtomicBool = AtomicBool::new(false);
static SHOWS: AtomicBool = AtomicBool::new(false);
static QUEUE: Mutex<()> = Mutex::new(());

pub fn queue() -> Option<MutexGuard<'static, ()>> {
    BEGUN.load(Relaxed).then(|| QUEUE.lock().unwrap())
}

pub fn shows() -> bool {
    SHOWS.load(Relaxed)
}

pub unsafe fn draw(commands: usize, image: vk::Handle, size: vk::Extent2D, format: i32) {
    const EVERYTHING: u64 = 0x1f80;
    const COPIES: u64 = 0x1000;
    const CLEARS: u64 = COPIES;
    const GENERAL: u32 = 1;
    const FOR_DRAWING: u32 = 2;
    const DRAWING: u64 = 0x400;
    const ONE: vk::ImageSubresourceLayers = vk::ImageSubresourceLayers {
        aspect: 1,
        level: 0,
        layer: 0,
        layers: 1,
    };
    static BEGIN: Once = Once::new();
    BEGIN.call_once(|| {
        if let Some(headset) = headset() {
            BEGUN.store(true, Relaxed);
            super::metal::thread("VR", || unsafe { run(headset) });
        }
    });
    if !shows() {
        return;
    }
    let mut stage = STAGE.lock().unwrap();
    stage.game = Shape {
        wide: size.w,
        high: size.h,
        format,
    };
    let Turn::Open(target) = stage.turn else {
        return;
    };
    if stage.game != stage.screen {
        return;
    }
    let change = super::metal::layout;
    if let Some(backdrop) = stage.backdrop.take() {
        let color = NEARLY_BLACK.map(f32::to_bits);
        let whole = vk::ImageSubresourceRange {
            aspect: 1,
            level: 0,
            levels: 1,
            layer: 0,
            layers: 1,
        };
        change(commands, backdrop, 1, 0, GENERAL, COPIES, CLEARS);
        vk::CmdClearColorImage(commands, backdrop, GENERAL, &color, 1, &whole);
        change(commands, backdrop, 1, GENERAL, FOR_DRAWING, CLEARS, DRAWING);
    }
    change(commands, image, 1, GENERAL, GENERAL, EVERYTHING, COPIES);
    change(commands, target, 1, 0, GENERAL, COPIES, COPIES);
    let whole = vk::ImageCopy {
        src: ONE,
        dst: ONE,
        extent: vk::Extent3D {
            w: size.w,
            h: size.h,
            d: 1,
        },
        ..Default::default()
    };
    vk::CmdCopyImage(commands, image, GENERAL, target, GENERAL, 1, &whole);
    change(commands, target, 1, GENERAL, FOR_DRAWING, COPIES, DRAWING);
    stage.turn = Turn::Drawn;
}

fn close_the_stage() {
    let begun = Instant::now();
    loop {
        let mut stage = STAGE.lock().unwrap();
        if stage.turn != Turn::Drawn || begun.elapsed() > PATIENCE_WITH_THE_CARD {
            stage.turn = Turn::Closed;
            stage.backdrop = None;
            return;
        }
        drop(stage);
        std::thread::sleep(Duration::from_millis(1));
    }
}

pub fn submitted() {
    if BEGUN.load(Relaxed) {
        let mut stage = STAGE.lock().unwrap();
        if stage.turn == Turn::Drawn {
            stage.turn = Turn::Full;
        }
    }
}

struct Screen {
    chain: Handle,
    images: Vec<vk::Handle>,
    shape: Shape,
    lit: bool,
}

impl Screen {
    unsafe fn new(session: Handle, shape: Shape, format: i64) -> Result<Screen, String> {
        let wish = openxr::SwapchainCreateInfo {
            usage: openxr::DRAWN_AND_COPIED_INTO,
            format,
            samples: 1,
            w: shape.wide,
            h: shape.high,
            faces: 1,
            layers: 1,
            levels: 1,
            ..Default::default()
        };
        let mut chain = 0;
        done(
            openxr::CreateSwapchain(session, &wish, &mut chain),
            "making the screen",
        )?;
        let images = list(
            openxr::SwapchainImageVulkanKHR::default(),
            |room, count, to| openxr::EnumerateSwapchainImages(chain, room, count, to),
        );
        Ok(Screen {
            chain,
            images: images.into_iter().map(|image| image.image).collect(),
            shape,
            lit: false,
        })
    }

    unsafe fn open(&self) -> Result<vk::Handle, String> {
        let mut index = 0;
        {
            let _turn = QUEUE.lock().unwrap();
            done(
                openxr::AcquireSwapchainImage(self.chain, &Default::default(), &mut index),
                "asking for a picture",
            )?;
        }
        let patience = openxr::SwapchainImageWaitInfo {
            timeout: NANOSECONDS_FOR_A_PICTURE,
            ..Default::default()
        };
        let mut result = 1;
        while result == 1 {
            result = openxr::WaitSwapchainImage(self.chain, &patience);
        }
        done(result, "waiting for a picture")?;
        Ok(self.images[index as usize])
    }

    unsafe fn hand_over(&mut self) -> Result<(), String> {
        let _turn = QUEUE.lock().unwrap();
        self.lit = true;
        done(
            openxr::ReleaseSwapchainImage(self.chain, &Default::default()),
            "handing over a picture",
        )
    }

    fn picture(&self) -> openxr::SwapchainSubImage {
        openxr::SwapchainSubImage {
            chain: self.chain,
            area: openxr::Rect2Di {
                w: self.shape.wide as i32,
                h: self.shape.high as i32,
                ..Default::default()
            },
            layer: 0,
        }
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let _turn = QUEUE.lock().unwrap();
        unsafe {
            vk::QueueWaitIdle(super::metal::graphics().queue);
            openxr::DestroySwapchain(self.chain);
        }
    }
}

struct Session {
    handle: Handle,
    formats: Vec<i64>,
    largest: (u32, u32),
    blend: u32,
    head: Handle,
    room: Handle,
    place: Option<Posef>,
    backdrop: Option<Screen>,
    screen: Option<Screen>,
    changed: (Shape, f64),
}

unsafe fn run(headset: &'static Headset) {
    eprintln!("yx: VR: {}", headset.name);
    let ended = Session::new(headset).and_then(|mut session| {
        let mut controls = Controls::new(headset.instance, session.handle)?;
        session.run(headset.instance, &mut controls)
    });
    SHOWS.store(false, Relaxed);
    controls::take_off();
    if let Err(why) = ended {
        say_why(&why);
    }
}

fn straight_ahead(head: &Posef) -> Posef {
    let turn = head.turn;
    let ahead = (
        -2.0 * (turn.x * turn.z + turn.w * turn.y),
        -1.0 + 2.0 * (turn.x * turn.x + turn.y * turn.y),
    );
    let angle = (-ahead.0).atan2(-ahead.1);
    Posef {
        turn: Quaternionf {
            y: (angle / 2.0).sin(),
            w: (angle / 2.0).cos(),
            ..Default::default()
        },
        at: Vector3f {
            x: head.at.x - angle.sin() * DISTANCE,
            y: head.at.y,
            z: head.at.z - angle.cos() * DISTANCE,
        },
    }
}

fn metres(shape: Shape) -> openxr::Extent2Df {
    let (wide, high) = (shape.wide as f32, shape.high as f32);
    let scale = (WIDTH / wide).min(MOST_HEIGHT / high);
    openxr::Extent2Df {
        w: wide * scale,
        h: high * scale,
    }
}

impl Session {
    unsafe fn new(headset: &Headset) -> Result<Session, String> {
        let Graphics {
            inst, phys, dev, ..
        } = super::metal::graphics();
        let graphics = openxr::GraphicsBindingVulkanKHR {
            inst,
            phys,
            dev,
            ..Default::default()
        };
        let mut handle = 0;
        {
            let _turn = QUEUE.lock().unwrap();
            let wish = openxr::SessionCreateInfo {
                next: &raw const graphics as usize,
                system: headset.system,
                ..Default::default()
            };
            done(
                openxr::CreateSession(headset.instance, &wish, &mut handle),
                "opening the headset",
            )?;
        }
        let space = |kind| {
            let mut space = 0;
            let wish = openxr::ReferenceSpaceCreateInfo {
                kind,
                place: Posef {
                    turn: Quaternionf {
                        w: 1.0,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                ..Default::default()
            };
            done(
                openxr::CreateReferenceSpace(handle, &wish, &mut space),
                "asking for the room",
            )
            .map(|_| space)
        };
        let blends = list(0, |room, count, to| {
            openxr::EnumerateEnvironmentBlendModes(
                headset.instance,
                headset.system,
                openxr::BOTH_EYES,
                room,
                count,
                to,
            )
        });
        Ok(Session {
            handle,
            formats: list(0, |room, count, to| {
                openxr::EnumerateSwapchainFormats(handle, room, count, to)
            }),
            largest: headset.largest,
            blend: blends.first().copied().unwrap_or(1),
            head: space(openxr::VIEW)?,
            room: space(openxr::LOCAL)?,
            place: None,
            backdrop: None,
            screen: None,
            changed: Default::default(),
        })
    }

    unsafe fn hang_the_backdrop(&mut self) -> Result<(), String> {
        let known = |format: &&i32| self.formats.contains(&(**format as i64));
        let Some(format) = [BGRA, RGBA].iter().find(known) else {
            return Ok(());
        };
        let shape = Shape {
            wide: BACKDROP_SIZE,
            high: BACKDROP_SIZE,
            format: *format,
        };
        let backdrop = Screen::new(self.handle, shape, *format as i64)?;
        let image = backdrop.open()?;
        STAGE.lock().unwrap().backdrop = Some(image);
        self.backdrop = Some(backdrop);
        Ok(())
    }

    unsafe fn run(&mut self, instance: Handle, controls: &mut Controls) -> Result<(), String> {
        let mut runs = false;
        loop {
            let mut news = openxr::EventDataBuffer::default();
            while openxr::PollEvent(instance, &mut news) == 0 {
                let at = &raw const news;
                match news.s {
                    event::NEW_STATE => {
                        match (*(at as *const openxr::EventDataSessionStateChanged)).state {
                            state::READY => {
                                let views = openxr::SessionBeginInfo {
                                    views: openxr::BOTH_EYES,
                                    ..Default::default()
                                };
                                done(
                                    openxr::BeginSession(self.handle, &views),
                                    "starting the headset",
                                )?;
                                if self.backdrop.is_none() {
                                    self.hang_the_backdrop()?;
                                }
                                runs = true;
                                SHOWS.store(true, Relaxed);
                            }
                            state::STOPPING => {
                                SHOWS.store(false, Relaxed);
                                runs = false;
                                done(openxr::EndSession(self.handle), "pausing the headset")?;
                            }
                            state::LOSS_PENDING | state::EXITING => {
                                return Err("the headset was turned off".into());
                            }
                            _ => {}
                        }
                    }
                    event::NEW_ROOM => self.place = None,
                    event::THE_SOFTWARE_ENDS => return Err("the VR software ends".into()),
                    _ => {}
                }
                news = Default::default();
            }
            if runs {
                self.frame(controls)?;
            } else {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
    }

    unsafe fn frame(&mut self, controls: &mut Controls) -> Result<(), String> {
        let mut frame = openxr::FrameState::default();
        done(
            openxr::WaitFrame(self.handle, &Default::default(), &mut frame),
            "waiting for the headset",
        )?;
        {
            let _turn = QUEUE.lock().unwrap();
            let begun = openxr::BeginFrame(self.handle, &Default::default());
            done(begun, "starting a picture")?;
        }
        if controls.read() {
            self.place = None;
        }
        if self.place.is_none() {
            self.place = self.in_front_of_the_head(frame.time);
        }
        self.turn_the_page()?;

        let shows = frame.draw != 0;
        let is_lit = |screen: &&Screen| screen.lit && shows;
        let eyes = self.eyes(frame.time);
        let backdrop = self.backdrop.as_ref().filter(is_lit).zip(eyes);
        let views = backdrop.map(|(backdrop, eyes)| {
            eyes.map(|eye| openxr::CompositionLayerProjectionView {
                place: eye.place,
                sight: eye.sight,
                picture: backdrop.picture(),
                ..Default::default()
            })
        });
        let behind = views
            .as_ref()
            .map(|views| openxr::CompositionLayerProjection {
                space: self.room,
                count: views.len() as u32,
                views: views.as_ptr(),
                ..Default::default()
            });
        let screen = self.screen.as_ref().filter(is_lit).zip(self.place);
        let front = screen.map(|(screen, place)| openxr::CompositionLayerQuad {
            space: self.room,
            picture: screen.picture(),
            place,
            size: metres(screen.shape),
            ..Default::default()
        });
        let layers: Vec<usize> = behind
            .iter()
            .map(|layer| layer as *const _ as usize)
            .chain(front.iter().map(|layer| layer as *const _ as usize))
            .collect();
        let end = openxr::FrameEndInfo {
            time: frame.time,
            blend: self.blend,
            count: layers.len() as u32,
            layers: layers.as_ptr(),
            ..Default::default()
        };
        let _turn = QUEUE.lock().unwrap();
        done(openxr::EndFrame(self.handle, &end), "showing a picture")
    }

    unsafe fn eyes(&self, time: i64) -> Option<[openxr::View; 2]> {
        let ask = openxr::ViewLocateInfo {
            views: openxr::BOTH_EYES,
            time,
            space: self.room,
            ..Default::default()
        };
        let mut state = openxr::ViewState::default();
        let mut eyes = [openxr::View::default(); 2];
        let mut count = 0;
        let result = openxr::LocateViews(
            self.handle,
            &ask,
            &mut state,
            2,
            &mut count,
            eyes.as_mut_ptr(),
        );
        let known = state.flags & openxr::PLACE_KNOWN == openxr::PLACE_KNOWN;
        (result == 0 && known && count == 2).then_some(eyes)
    }

    unsafe fn in_front_of_the_head(&self, time: i64) -> Option<Posef> {
        let mut head = openxr::SpaceLocation::default();
        let result = openxr::LocateSpace(self.head, self.room, time, &mut head);
        let known = head.flags & openxr::PLACE_KNOWN == openxr::PLACE_KNOWN;
        (result == 0 && known).then(|| straight_ahead(&head.place))
    }

    unsafe fn turn_the_page(&mut self) -> Result<(), String> {
        let (game, turn) = {
            let stage = STAGE.lock().unwrap();
            (stage.game, stage.turn)
        };
        if let (Turn::Full, Some(screen)) = (turn, &mut self.screen) {
            screen.hand_over()?;
            if let Some(backdrop) = self.backdrop.as_mut().filter(|backdrop| !backdrop.lit) {
                backdrop.hand_over()?;
            }
        }

        let old = self.screen.as_ref().map(|screen| screen.shape);
        let now = super::appkit::ui::now();
        if self.changed.0 != game {
            self.changed = (game, now);
        }
        let new = game.wide > 0
            && old != Some(game)
            && (old.is_none() || now - self.changed.1 > SECONDS_UNTIL_A_NEW_SIZE_COUNTS);
        if new {
            {
                let mut stage = STAGE.lock().unwrap();
                if stage.turn == Turn::Drawn {
                    return Ok(());
                }
                stage.turn = Turn::Closed;
            }
            self.screen = None;
            self.screen = Some(self.new_screen(game)?);
        } else if matches!(turn, Turn::Open(_) | Turn::Drawn) {
            return Ok(());
        }

        let Some(screen) = &self.screen else {
            return Ok(());
        };
        let image = screen.open()?;
        let mut stage = STAGE.lock().unwrap();
        stage.screen = screen.shape;
        stage.turn = Turn::Open(image);
        Ok(())
    }

    unsafe fn new_screen(&self, shape: Shape) -> Result<Screen, String> {
        let format = match shape.format {
            PLAIN_BGRA | BGRA => BGRA,
            PLAIN_RGBA | RGBA => RGBA,
            other => other,
        } as i64;
        if !self.formats.contains(&format) {
            return Err(format!("the headset takes no pictures of kind {format}"));
        }
        let (wide, high) = self.largest;
        if shape.wide > wide || shape.high > high {
            return Err(format!("the headset takes no pictures over {wide}x{high}"));
        }
        Screen::new(self.handle, shape, format)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        close_the_stage();
        self.screen = None;
        self.backdrop = None;
        let _turn = QUEUE.lock().unwrap();
        unsafe {
            openxr::DestroySession(self.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turned(angle: f32) -> Posef {
        Posef {
            turn: Quaternionf {
                y: (angle / 2.0).sin(),
                w: (angle / 2.0).cos(),
                ..Default::default()
            },
            at: Vector3f {
                x: 1.0,
                y: 1.6,
                z: 0.5,
            },
        }
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn the_screen_is_where_you_look() {
        let ahead = straight_ahead(&turned(0.0));
        assert!(close(ahead.at.x, 1.0) && close(ahead.at.z, 0.5 - DISTANCE));
        assert!(close(ahead.at.y, 1.6) && close(ahead.turn.w, 1.0));

        let left = straight_ahead(&turned(std::f32::consts::FRAC_PI_2));
        assert!(close(left.at.x, 1.0 - DISTANCE) && close(left.at.z, 0.5));
        assert!(close(left.turn.y, std::f32::consts::FRAC_PI_4.sin()));

        let mut down = turned(0.0);
        down.turn = Quaternionf {
            x: -0.3,
            w: 0.91_f32.sqrt(),
            ..Default::default()
        };
        assert!(close(straight_ahead(&down).turn.w, 1.0));
    }

    #[test]
    fn the_screen_keeps_its_shape() {
        let shape = |wide, high| {
            metres(Shape {
                wide,
                high,
                format: BGRA,
            })
        };
        let wide = shape(1920, 1080);
        assert!(close(wide.w, WIDTH) && close(wide.h, 1.8));
        let high = shape(1000, 2000);
        assert!(close(high.h, MOST_HEIGHT) && close(high.w, MOST_HEIGHT / 2.0));
    }
}
