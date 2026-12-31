use std::sync::atomic::AtomicU64;
use std::sync::Arc;

use super::openxr::{self, Handle};
use super::{done, SHOWS};
use crate::mac::appkit::ui::now;
use crate::mac::iokit::pads::{self, Pad};
use crate::order::*;

const SECONDS_FOR_A_NEW_PLACE: f64 = 1.0;
const DEAD: f32 = 0.1;
const NANOSECONDS_OF_SHAKING: i64 = 100_000_000;

const BUTTONS: [(&str, &str, usize); 11] = [
    ("a", "A", pads::A),
    ("b", "B", pads::B),
    ("x", "X", pads::X),
    ("y", "Y", pads::Y),
    ("left_grip", "Left shoulder", pads::LB),
    ("right_grip", "Right shoulder", pads::RB),
    ("left_trigger", "Left trigger", pads::LT),
    ("right_trigger", "Right trigger", pads::RT),
    ("menu", "Menu", pads::MENU),
    ("left_press", "Press the left stick", pads::L3),
    ("right_press", "Press the right stick", pads::R3),
];
const STICKS: [(&str, &str, [usize; 2]); 2] = [
    ("left_stick", "Move", [pads::LX, pads::LY]),
    ("right_stick", "Look around", [pads::RX, pads::RY]),
];
const SHAKES: [(&str, &str); 2] = [
    ("left_shake", "Shake the left hand"),
    ("right_shake", "Shake the right hand"),
];

type Profile = (&'static str, &'static [(&'static str, &'static str)]);

const PROFILES: [Profile; 5] = [
    (
        "oculus/touch_controller",
        &[
            ("left_stick", "left/input/thumbstick"),
            ("right_stick", "right/input/thumbstick"),
            ("left_press", "left/input/thumbstick/click"),
            ("right_press", "right/input/thumbstick/click"),
            ("a", "right/input/a/click"),
            ("b", "right/input/b/click"),
            ("x", "left/input/x/click"),
            ("y", "left/input/y/click"),
            ("left_grip", "left/input/squeeze/value"),
            ("right_grip", "right/input/squeeze/value"),
            ("left_trigger", "left/input/trigger/value"),
            ("right_trigger", "right/input/trigger/value"),
            ("menu", "left/input/menu/click"),
        ],
    ),
    (
        "valve/index_controller",
        &[
            ("left_stick", "left/input/thumbstick"),
            ("right_stick", "right/input/thumbstick"),
            ("left_press", "left/input/thumbstick/click"),
            ("right_press", "right/input/thumbstick/click"),
            ("a", "right/input/a/click"),
            ("b", "right/input/b/click"),
            ("x", "left/input/a/click"),
            ("y", "left/input/b/click"),
            ("left_grip", "left/input/squeeze/value"),
            ("right_grip", "right/input/squeeze/value"),
            ("left_trigger", "left/input/trigger/value"),
            ("right_trigger", "right/input/trigger/value"),
            ("menu", "left/input/trackpad/force"),
        ],
    ),
    (
        "htc/vive_controller",
        &[
            ("left_stick", "left/input/trackpad"),
            ("right_stick", "right/input/trackpad"),
            ("left_press", "left/input/trackpad/click"),
            ("a", "right/input/trackpad/click"),
            ("b", "right/input/menu/click"),
            ("left_grip", "left/input/squeeze/click"),
            ("right_grip", "right/input/squeeze/click"),
            ("left_trigger", "left/input/trigger/value"),
            ("right_trigger", "right/input/trigger/value"),
            ("menu", "left/input/menu/click"),
        ],
    ),
    (
        "microsoft/motion_controller",
        &[
            ("left_stick", "left/input/thumbstick"),
            ("right_stick", "right/input/thumbstick"),
            ("left_press", "left/input/thumbstick/click"),
            ("right_press", "right/input/thumbstick/click"),
            ("a", "right/input/trackpad/click"),
            ("b", "right/input/menu/click"),
            ("x", "left/input/trackpad/click"),
            ("left_grip", "left/input/squeeze/click"),
            ("right_grip", "right/input/squeeze/click"),
            ("left_trigger", "left/input/trigger/value"),
            ("right_trigger", "right/input/trigger/value"),
            ("menu", "left/input/menu/click"),
        ],
    ),
    (
        "khr/simple_controller",
        &[
            ("a", "right/input/select/click"),
            ("b", "left/input/select/click"),
            ("menu", "left/input/menu/click"),
        ],
    ),
];

static SHAKING: AtomicU64 = AtomicU64::new(0);

pub fn shake(strong: f32, weak: f32) -> bool {
    let bits = (strong.to_bits() as u64) << 32 | weak.to_bits() as u64;
    SHAKING.store(bits, Relaxed);
    SHOWS.load(Relaxed)
}

pub fn take_off() {
    pads::wear(None);
}

pub struct Controls {
    session: Handle,
    set: Handle,
    buttons: [Handle; BUTTONS.len()],
    sticks: [Handle; STICKS.len()],
    shakes: [Handle; SHAKES.len()],
    pad: Option<Arc<Pad>>,
    pressed_since: Option<f64>,
    shaking: [bool; 2],
}

unsafe fn path(instance: Handle, text: &str) -> u64 {
    let text = std::ffi::CString::new(text).unwrap();
    let mut path = 0;
    openxr::StringToPath(instance, text.as_ptr(), &mut path);
    path
}

impl Controls {
    pub unsafe fn new(instance: Handle, session: Handle) -> Result<Controls, String> {
        const WHAT: &str = "setting up the controllers";
        let mut set = 0;
        let wish = openxr::ActionSetCreateInfo {
            name: openxr::put_text("roblox"),
            label: openxr::put_text("Roblox"),
            ..Default::default()
        };
        done(openxr::CreateActionSet(instance, &wish, &mut set), WHAT)?;
        let action = |kind, name, label| {
            let wish = openxr::ActionCreateInfo {
                name: openxr::put_text(name),
                label: openxr::put_text(label),
                kind,
                ..Default::default()
            };
            let mut action = 0;
            done(openxr::CreateAction(set, &wish, &mut action), WHAT).map(|_| action)
        };
        let mut controls = Controls {
            session,
            set,
            buttons: Default::default(),
            sticks: Default::default(),
            shakes: Default::default(),
            pad: None,
            pressed_since: None,
            shaking: [false; 2],
        };
        for (to, (name, label, _)) in controls.buttons.iter_mut().zip(BUTTONS) {
            *to = action(openxr::FLOAT, name, label)?;
        }
        for (to, (name, label, _)) in controls.sticks.iter_mut().zip(STICKS) {
            *to = action(openxr::VECTOR, name, label)?;
        }
        for (to, (name, label)) in controls.shakes.iter_mut().zip(SHAKES) {
            *to = action(openxr::VIBRATION, name, label)?;
        }

        for (profile, inputs) in PROFILES {
            let outputs = [
                ("left_shake", "left/output/haptic"),
                ("right_shake", "right/output/haptic"),
            ];
            let bindings: Vec<_> = inputs
                .iter()
                .chain(&outputs)
                .map(|(name, part)| openxr::ActionSuggestedBinding {
                    action: controls.named(name),
                    path: path(instance, &format!("/user/hand/{part}")),
                })
                .collect();
            openxr::SuggestInteractionProfileBindings(
                instance,
                &openxr::InteractionProfileSuggestedBinding {
                    profile: path(instance, &format!("/interaction_profiles/{profile}")),
                    count: bindings.len() as u32,
                    bindings: bindings.as_ptr(),
                    ..Default::default()
                },
            );
        }
        let sets = openxr::SessionActionSetsAttachInfo {
            count: 1,
            sets: &set,
            ..Default::default()
        };
        done(openxr::AttachSessionActionSets(session, &sets), WHAT)?;
        Ok(controls)
    }

    fn named(&self, name: &str) -> Handle {
        let names = BUTTONS
            .iter()
            .map(|button| button.0)
            .chain(STICKS.iter().map(|stick| stick.0))
            .chain(SHAKES.iter().map(|shake| shake.0));
        let actions = self.buttons.iter().chain(&self.sticks).chain(&self.shakes);
        names
            .zip(actions)
            .find(|pair| pair.0 == name)
            .map_or(0, |pair| *pair.1)
    }

    pub unsafe fn read(&mut self) -> bool {
        let sets = openxr::ActiveActionSet {
            set: self.set,
            path: 0,
        };
        let sync = openxr::ActionsSyncInfo {
            count: 1,
            sets: &sets,
            ..Default::default()
        };
        if openxr::SyncActions(self.session, &sync) < 0 {
            return false;
        }
        let ask = |action| openxr::ActionStateGetInfo {
            action,
            ..Default::default()
        };
        let mut active = false;
        let mut values = [0.0; pads::COUNT];
        for (action, (_, _, index)) in self.buttons.iter().zip(BUTTONS) {
            let mut state = openxr::ActionStateFloat::default();
            openxr::GetActionStateFloat(self.session, &ask(*action), &mut state);
            active |= state.active != 0;
            values[index] = match index {
                pads::LT | pads::RT => state.value,
                _ => (state.value > 0.5) as u32 as f32,
            };
        }
        for (action, (_, _, places)) in self.sticks.iter().zip(STICKS) {
            let mut state = openxr::ActionStateVector2f::default();
            openxr::GetActionStateVector2f(self.session, &ask(*action), &mut state);
            active |= state.active != 0;
            if state.value.x.hypot(state.value.y) > DEAD {
                values[places[0]] = state.value.x;
                values[places[1]] = state.value.y;
            }
        }
        if active && self.pad.is_none() {
            let pad = Arc::new(Pad::worn("VR controllers"));
            pads::wear(Some(pad.clone()));
            self.pad = Some(pad);
        }
        if let Some(pad) = &self.pad {
            pads::moved(pad, &values);
            self.shake();
        }
        self.wants_a_new_place(&values)
    }

    fn wants_a_new_place(&mut self, values: &[f32]) -> bool {
        if values[pads::L3] == 0.0 || values[pads::R3] == 0.0 {
            self.pressed_since = None;
            return false;
        }
        let since = *self.pressed_since.get_or_insert(now());
        let long_enough = now() - since > SECONDS_FOR_A_NEW_PLACE;
        if long_enough {
            self.pressed_since = Some(f64::INFINITY);
        }
        long_enough
    }

    unsafe fn shake(&mut self) {
        let bits = SHAKING.load(Relaxed);
        let strengths = [(bits >> 32) as u32, bits as u32].map(f32::from_bits);
        for (hand, strength) in strengths.into_iter().enumerate() {
            let place = openxr::HapticActionInfo {
                action: self.shakes[hand],
                ..Default::default()
            };
            if strength > 0.0 {
                let vibration = openxr::HapticVibration {
                    duration: NANOSECONDS_OF_SHAKING,
                    strength: strength.min(1.0),
                    ..Default::default()
                };
                openxr::ApplyHapticFeedback(self.session, &place, &vibration);
            } else if self.shaking[hand] {
                openxr::StopHapticFeedback(self.session, &place);
            }
            self.shaking[hand] = strength > 0.0;
        }
    }
}

#[cfg(test)]
#[test]
fn every_control_has_an_action() {
    let controls = Controls {
        session: 0,
        set: 0,
        buttons: std::array::from_fn(|index| 1 + index as u64),
        sticks: [20, 21],
        shakes: [30, 31],
        pad: None,
        pressed_since: None,
        shaking: [false; 2],
    };
    for (profile, inputs) in PROFILES {
        for (index, (name, _)) in inputs.iter().enumerate() {
            assert_ne!(controls.named(name), 0, "{profile} {name}");
            assert!(!inputs[..index].iter().any(|other| other.0 == *name));
        }
    }
    assert_eq!(controls.named("right_shake"), 31);
}
