#![allow(non_snake_case, clippy::too_many_arguments)]

use std::ffi::{c_char, CString};
use std::path::{Path, PathBuf};

use crate::files::config_dir;
use crate::json::Json;
use crate::library::{library, symbol};
use crate::mac::vk::{chained, funcs, plain};

pub type Handle = u64;

pub const HEADSET: u32 = 1;
pub const BOTH_EYES: u32 = 2;
pub const VIEW: u32 = 1;
pub const LOCAL: u32 = 2;
pub const FLOAT: u32 = 2;
pub const VECTOR: u32 = 3;
pub const VIBRATION: u32 = 100;
pub const DRAWN_AND_COPIED_INTO: u64 = 0x11;
pub const PLACE_KNOWN: u64 = 3;

pub mod event {
    pub const THE_SOFTWARE_ENDS: i32 = 17;
    pub const NEW_STATE: i32 = 18;
    pub const NEW_ROOM: i32 = 40;
}

pub mod state {
    pub const READY: u32 = 2;
    pub const STOPPING: u32 = 6;
    pub const LOSS_PENDING: u32 = 7;
    pub const EXITING: u32 = 8;
}

plain! {
    ApplicationInfo {
        name: [u8; 128], version: u32, engine: [u8; 128], engine_version: u32, api: u64
    }
    SystemGraphicsProperties { height: u32, width: u32, layers: u32 }
    SystemTrackingProperties { turns: u32, moves: u32 }
    Quaternionf { x: f32, y: f32, z: f32, w: f32 }
    Vector3f { x: f32, y: f32, z: f32 }
    Vector2f { x: f32, y: f32 }
    Posef { turn: Quaternionf, at: Vector3f }
    Extent2Df { w: f32, h: f32 }
    Rect2Di { x: i32, y: i32, w: i32, h: i32 }
    SwapchainSubImage { chain: Handle, area: Rect2Di, layer: u32 }
    Fovf { left: f32, right: f32, up: f32, down: f32 }
    ActionSuggestedBinding { action: Handle, path: u64 }
    ActiveActionSet { set: Handle, path: u64 }
}

chained! {
    ExtensionProperties = 2 { name: [u8; 128], version: u32 }
    InstanceCreateInfo = 3 {
        flags: u64, app: ApplicationInfo, layer_count: u32, layers: usize, ext_count: u32,
        exts: *const usize
    }
    SystemGetInfo = 4 { form: u32 }
    SystemProperties = 5 {
        id: u64, vendor: u32, name: [u8; 256], graphics: SystemGraphicsProperties,
        tracking: SystemTrackingProperties
    }
    ViewLocateInfo = 6 { views: u32, time: i64, space: Handle }
    View = 7 { place: Posef, sight: Fovf }
    ViewState = 11 { flags: u64 }
    SessionCreateInfo = 8 { flags: u64, system: u64 }
    SwapchainCreateInfo = 9 {
        flags: u64, usage: u64, format: i64, samples: u32, w: u32, h: u32, faces: u32, layers: u32,
        levels: u32
    }
    SessionBeginInfo = 10 { views: u32 }
    FrameEndInfo = 12 { time: i64, blend: u32, count: u32, layers: *const usize }
    HapticVibration = 13 { duration: i64, frequency: f32, strength: f32 }
    EventDataBuffer = 16 { data: [u8; 4000] }
    EventDataSessionStateChanged = 18 { session: Handle, state: u32, time: i64 }
    ActionStateFloat = 24 { value: f32, changed: u32, since: i64, active: u32 }
    ActionStateVector2f = 25 { value: Vector2f, changed: u32, since: i64, active: u32 }
    ActionSetCreateInfo = 28 { name: [u8; 64], label: [u8; 128], priority: u32 }
    ActionCreateInfo = 29 {
        name: [u8; 64], kind: u32, path_count: u32, paths: usize, label: [u8; 128]
    }
    FrameWaitInfo = 33 { }
    CompositionLayerProjection = 35 {
        flags: u64, space: Handle, count: u32, views: *const CompositionLayerProjectionView
    }
    CompositionLayerProjectionView = 48 { place: Posef, sight: Fovf, picture: SwapchainSubImage }
    CompositionLayerQuad = 36 {
        flags: u64, space: Handle, eyes: u32, picture: SwapchainSubImage, place: Posef,
        size: Extent2Df
    }
    ReferenceSpaceCreateInfo = 37 { kind: u32, place: Posef }
    SpaceLocation = 42 { flags: u64, place: Posef }
    FrameState = 44 { time: i64, period: i64, draw: u32 }
    FrameBeginInfo = 46 { }
    InteractionProfileSuggestedBinding = 51 {
        profile: u64, count: u32, bindings: *const ActionSuggestedBinding
    }
    SwapchainImageAcquireInfo = 55 { }
    SwapchainImageWaitInfo = 56 { timeout: i64 }
    SwapchainImageReleaseInfo = 57 { }
    ActionStateGetInfo = 58 { action: Handle, path: u64 }
    HapticActionInfo = 59 { action: Handle, path: u64 }
    SessionActionSetsAttachInfo = 60 { count: u32, sets: *const Handle }
    ActionsSyncInfo = 61 { count: u32, sets: *const ActiveActionSet }
    GraphicsBindingVulkanKHR = 1000025000 {
        inst: usize, phys: usize, dev: usize, family: u32, queue: u32
    }
    SwapchainImageVulkanKHR = 1000025001 { image: Handle }
    GraphicsRequirementsVulkanKHR = 1000025002 { least: u64, most: u64 }
}

type In<T> = *const T;
type Out<T> = *mut T;

funcs! {
    CreateInstance(i: In<InstanceCreateInfo>, o: Out<Handle>) -> i32;
    EnumerateInstanceExtensionProperties(l: usize, room: u32, n: Out<u32>, o: Out<ExtensionProperties>) -> i32;
    GetSystem(i: Handle, g: In<SystemGetInfo>, o: Out<u64>) -> i32;
    GetSystemProperties(i: Handle, s: u64, o: Out<SystemProperties>) -> i32;
    EnumerateEnvironmentBlendModes(i: Handle, s: u64, v: u32, room: u32, n: Out<u32>, o: Out<u32>) -> i32;
    GetVulkanInstanceExtensionsKHR(i: Handle, s: u64, room: u32, n: Out<u32>, o: Out<u8>) -> i32;
    GetVulkanDeviceExtensionsKHR(i: Handle, s: u64, room: u32, n: Out<u32>, o: Out<u8>) -> i32;
    GetVulkanGraphicsDeviceKHR(i: Handle, s: u64, v: usize, o: Out<usize>) -> i32;
    GetVulkanGraphicsRequirementsKHR(i: Handle, s: u64, o: Out<GraphicsRequirementsVulkanKHR>) -> i32;
    CreateSession(i: Handle, c: In<SessionCreateInfo>, o: Out<Handle>) -> i32;
    DestroySession(s: Handle) -> i32;
    PollEvent(i: Handle, o: Out<EventDataBuffer>) -> i32;
    BeginSession(s: Handle, b: In<SessionBeginInfo>) -> i32;
    EndSession(s: Handle) -> i32;
    CreateReferenceSpace(s: Handle, c: In<ReferenceSpaceCreateInfo>, o: Out<Handle>) -> i32;
    LocateSpace(a: Handle, b: Handle, time: i64, o: Out<SpaceLocation>) -> i32;
    LocateViews(s: Handle, i: In<ViewLocateInfo>, f: Out<ViewState>, room: u32, n: Out<u32>, o: Out<View>) -> i32;
    EnumerateSwapchainFormats(s: Handle, room: u32, n: Out<u32>, o: Out<i64>) -> i32;
    CreateSwapchain(s: Handle, c: In<SwapchainCreateInfo>, o: Out<Handle>) -> i32;
    DestroySwapchain(c: Handle) -> i32;
    EnumerateSwapchainImages(c: Handle, room: u32, n: Out<u32>, o: Out<SwapchainImageVulkanKHR>) -> i32;
    AcquireSwapchainImage(c: Handle, a: In<SwapchainImageAcquireInfo>, o: Out<u32>) -> i32;
    WaitSwapchainImage(c: Handle, w: In<SwapchainImageWaitInfo>) -> i32;
    ReleaseSwapchainImage(c: Handle, r: In<SwapchainImageReleaseInfo>) -> i32;
    WaitFrame(s: Handle, w: In<FrameWaitInfo>, o: Out<FrameState>) -> i32;
    BeginFrame(s: Handle, b: In<FrameBeginInfo>) -> i32;
    EndFrame(s: Handle, e: In<FrameEndInfo>) -> i32;
    StringToPath(i: Handle, t: *const c_char, o: Out<u64>) -> i32;
    CreateActionSet(i: Handle, c: In<ActionSetCreateInfo>, o: Out<Handle>) -> i32;
    CreateAction(s: Handle, c: In<ActionCreateInfo>, o: Out<Handle>) -> i32;
    SuggestInteractionProfileBindings(i: Handle, b: In<InteractionProfileSuggestedBinding>) -> i32;
    AttachSessionActionSets(s: Handle, a: In<SessionActionSetsAttachInfo>) -> i32;
    SyncActions(s: Handle, a: In<ActionsSyncInfo>) -> i32;
    GetActionStateFloat(s: Handle, g: In<ActionStateGetInfo>, o: Out<ActionStateFloat>) -> i32;
    GetActionStateVector2f(s: Handle, g: In<ActionStateGetInfo>, o: Out<ActionStateVector2f>) -> i32;
    ApplyHapticFeedback(s: Handle, a: In<HapticActionInfo>, v: In<HapticVibration>) -> i32;
    StopHapticFeedback(s: Handle, a: In<HapticActionInfo>) -> i32;
}

#[repr(C)]
struct LoaderInfo {
    kind: u32,
    version: u32,
    size: usize,
    least: u32,
    most: u32,
    least_api: u64,
    most_api: u64,
}

#[repr(C)]
#[derive(Default)]
struct RuntimeRequest {
    kind: u32,
    version: u32,
    size: usize,
    interface: u32,
    api: u64,
    get: Option<Get>,
}

type Get = unsafe extern "C" fn(Handle, *const c_char, *mut usize) -> i32;

pub const fn version(major: u64, minor: u64, patch: u64) -> u64 {
    major << 48 | minor << 32 | patch
}

pub struct Runtime {
    pub name: String,
    library: String,
    negotiate: String,
}

fn places() -> Vec<PathBuf> {
    if let Some(file) = std::env::var_os("XR_RUNTIME_JSON") {
        return vec![file.into()];
    }
    let shared = std::env::var("XDG_CONFIG_DIRS").unwrap_or_default();
    let shared = if shared.is_empty() {
        "/etc/xdg"
    } else {
        &shared
    };
    let names = [
        format!("active_runtime.{}.json", std::env::consts::ARCH),
        "active_runtime.json".into(),
    ];
    std::iter::once(config_dir())
        .chain(shared.split(':').map(PathBuf::from))
        .chain(["/etc".into()])
        .flat_map(|folder| {
            names
                .each_ref()
                .map(|name| folder.join("openxr/1").join(name))
        })
        .collect()
}

impl Runtime {
    pub fn find() -> Option<Runtime> {
        places().iter().find_map(|file| {
            let text = std::fs::read_to_string(file).ok()?;
            Runtime::read(&text, &std::fs::canonicalize(file).ok()?)
        })
    }

    fn read(text: &str, file: &Path) -> Option<Runtime> {
        const NEGOTIATE: &str = "xrNegotiateLoaderRuntimeInterface";
        let json = Json::read(text)?;
        let runtime = json.get("runtime");
        let library = runtime.get("library_path").text();
        if library.is_empty() {
            return None;
        }
        let or = |text: &str, other: &str| if text.is_empty() { other } else { text }.to_string();
        Some(Runtime {
            name: or(runtime.get("name").text(), "OpenXR"),
            library: if library.contains('/') {
                let folder = file.parent().unwrap_or(Path::new("/"));
                folder.join(library).to_string_lossy().into_owned()
            } else {
                library.into()
            },
            negotiate: or(runtime.get("functions").get(NEGOTIATE).text(), NEGOTIATE),
        })
    }

    unsafe fn ask_for_the_functions(&self) -> Option<Get> {
        if let Ok(loader) = std::env::var("YX_OPENXR_LOADER") {
            let get = symbol(library(&loader), "xrGetInstanceProcAddr");
            return (get != 0).then(|| std::mem::transmute::<usize, Get>(get));
        }
        let negotiate = symbol(library(&self.library), &self.negotiate);
        if negotiate == 0 {
            return None;
        }
        let loader = LoaderInfo {
            kind: 1,
            version: 1,
            size: size_of::<LoaderInfo>(),
            least: 1,
            most: 1,
            least_api: version(1, 0, 0),
            most_api: version(1, 0x3ff, 0xfff),
        };
        let mut request = RuntimeRequest {
            kind: 3,
            version: 1,
            size: size_of::<RuntimeRequest>(),
            ..Default::default()
        };
        let negotiate = std::mem::transmute::<
            usize,
            unsafe extern "C" fn(*const LoaderInfo, *mut RuntimeRequest) -> i32,
        >(negotiate);
        (negotiate(&loader, &mut request) == 0)
            .then_some(request.get)
            .flatten()
    }

    pub unsafe fn load(&self) -> Option<Functions> {
        let functions = Functions(self.ask_for_the_functions()?);
        functions.load(0);
        Some(functions)
    }
}

pub struct Functions(Get);

impl Functions {
    pub unsafe fn load(&self, instance: Handle) {
        const BEFORE_AN_INSTANCE: [&str; 2] =
            ["CreateInstance", "EnumerateInstanceExtensionProperties"];
        for (index, name) in NAMES.iter().enumerate() {
            if BEFORE_AN_INSTANCE.contains(name) != (instance == 0) {
                continue;
            }
            let name = CString::new(format!("xr{name}")).unwrap();
            let mut address = 0;
            if self.0(instance, name.as_ptr(), &mut address) == 0 {
                TABLE[index] = address;
            }
        }
    }
}

pub fn has_all() -> bool {
    unsafe {
        (&raw const TABLE)
            .read()
            .iter()
            .all(|address| *address != 0)
    }
}

pub fn put_text<const SIZE: usize>(text: &str) -> [u8; SIZE] {
    let mut bytes = [0; SIZE];
    bytes[..text.len()].copy_from_slice(text.as_bytes());
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifests() {
        let file = Path::new("/usr/share/openxr/1/openxr_monado.json");
        let read = |text: &str| Runtime::read(text, file);
        let monado = read(
            r#"{"file_format_version": "1.0.0",
                "runtime": {"name": "Monado", "library_path": "libopenxr_monado.so"}}"#,
        )
        .unwrap();
        assert_eq!(monado.name, "Monado");
        assert_eq!(monado.library, "libopenxr_monado.so");
        assert_eq!(monado.negotiate, "xrNegotiateLoaderRuntimeInterface");
        let other = read(
            r#"{"runtime": {"library_path": "../../lib/x.so",
                "functions": {"xrNegotiateLoaderRuntimeInterface": "other"}}}"#,
        )
        .unwrap();
        assert_eq!(other.name, "OpenXR");
        assert_eq!(other.library, "/usr/share/openxr/1/../../lib/x.so");
        assert_eq!(other.negotiate, "other");
        assert!(read("{}").is_none());
        assert!(read("nonsense").is_none());
    }

    fn spelled(name: &str) -> String {
        let mut out = String::new();
        let letters = name.as_bytes();
        for (index, letter) in letters.iter().enumerate() {
            let before = index.checked_sub(1).map(|index| letters[index]);
            if letter.is_ascii_uppercase() && before.is_some_and(|b| !b.is_ascii_uppercase()) {
                out.push('_');
            }
            out.push(letter.to_ascii_uppercase() as char);
        }
        out
    }

    #[test]
    fn official_header() {
        let mut text = String::from(
            "#include <vulkan/vulkan.h>\n#define XR_USE_GRAPHICS_API_VULKAN\n\
             #include <openxr/openxr.h>\n#include <openxr/openxr_platform.h>\n\
             #include <openxr/openxr_loader_negotiation.h>\n",
        );
        let mut check = |what: String| text += &format!("_Static_assert({what}, \"{what}\");\n");
        for (name, size, kind) in plain_sizes().into_iter().chain(chained_sizes()) {
            check(format!("sizeof(Xr{name}) == {size}"));
            if kind >= 0 {
                check(format!("XR_TYPE_{} == {kind}", spelled(name)));
            }
        }
        for (name, size) in [
            ("LoaderInfo", size_of::<LoaderInfo>()),
            ("RuntimeRequest", size_of::<RuntimeRequest>()),
        ] {
            check(format!("sizeof(XrNegotiate{name}) == {size}"));
        }
        for (name, value) in [
            ("XR_FORM_FACTOR_HEAD_MOUNTED_DISPLAY", HEADSET as u64),
            (
                "XR_VIEW_CONFIGURATION_TYPE_PRIMARY_STEREO",
                BOTH_EYES as u64,
            ),
            ("XR_REFERENCE_SPACE_TYPE_VIEW", VIEW as u64),
            ("XR_REFERENCE_SPACE_TYPE_LOCAL", LOCAL as u64),
            ("XR_ACTION_TYPE_FLOAT_INPUT", FLOAT as u64),
            ("XR_ACTION_TYPE_VECTOR2F_INPUT", VECTOR as u64),
            ("XR_ACTION_TYPE_VIBRATION_OUTPUT", VIBRATION as u64),
            ("XR_SESSION_STATE_READY", state::READY as u64),
            ("XR_SESSION_STATE_STOPPING", state::STOPPING as u64),
            ("XR_SESSION_STATE_LOSS_PENDING", state::LOSS_PENDING as u64),
            ("XR_SESSION_STATE_EXITING", state::EXITING as u64),
            (
                "XR_TYPE_EVENT_DATA_INSTANCE_LOSS_PENDING",
                event::THE_SOFTWARE_ENDS as u64,
            ),
            (
                "XR_TYPE_EVENT_DATA_SESSION_STATE_CHANGED",
                event::NEW_STATE as u64,
            ),
            (
                "XR_TYPE_EVENT_DATA_REFERENCE_SPACE_CHANGE_PENDING",
                event::NEW_ROOM as u64,
            ),
            ("XR_MAKE_VERSION(1, 2, 3)", version(1, 2, 3)),
        ] {
            check(format!("{name} == {value}"));
        }
        let file = std::env::temp_dir().join("yx-xr.c");
        std::fs::write(&file, text).unwrap();
        let compiler = std::process::Command::new("cc")
            .arg("-fsyntax-only")
            .args(std::env::var("YX_HEADERS").map(|folder| format!("-I{folder}")))
            .arg(&file)
            .status()
            .unwrap();
        assert!(compiler.success());
    }
}
