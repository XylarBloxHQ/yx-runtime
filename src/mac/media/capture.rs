use std::collections::HashMap;
use std::sync::OnceLock;

use super::microphone;
use crate::mac::audio::hal::{self, Device};
use crate::mac::foundation::{array, empty, error, items, mutable_array, put_error, unsigned};
use crate::mac::net::{global, on_queue};
use crate::mac::objc::*;
use crate::{call_block, is, msg};

const NOT_POSSIBLE_HERE: isize = 1;

unsafe fn is_sound(kind: Id) -> bool {
    text(kind) == "soun"
}

unsafe fn status(kind: Id) -> isize {
    if is_sound(kind) {
        microphone::permission()
    } else {
        NOT_POSSIBLE_HERE
    }
}

#[derive(Default)]
pub struct Which(OnceLock<Device>);

unsafe fn which(object: Id) -> &'static Device {
    ivars::<Which>(object).0.get_or_init(Device::default)
}

unsafe fn object_for(device: Device) -> Id {
    let object = objc_autorelease(create(class("AVCaptureDevice")));
    ivars::<Which>(object).0.set(device).ok();
    object
}

unsafe fn microphones() -> Id {
    let (all, _) = hal::microphones();
    array(
        &all.into_iter()
            .map(|device| object_for(device))
            .collect::<Vec<_>>(),
    )
}

#[derive(Default)]
pub struct Outputs(OnceLock<Id>);

unsafe fn outputs(object: Id) -> Id {
    *ivars::<Outputs>(object)
        .0
        .get_or_init(|| objc_retain(mutable_array(&[])))
}

impl Drop for Outputs {
    fn drop(&mut self) {
        unsafe { objc_release(self.0.get().copied().unwrap_or(0)) }
    }
}

crate::classes! {
    class AVCaptureDevice: NSObject [Which] {
        + "devices" "@@:"
        fn(me: Id, s: Sel) -> Id {
            microphones()
        }

        + "devicesWithMediaType:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            if is_sound(t) {
                microphones()
            } else {
                empty()
            }
        }

        + "defaultDeviceWithMediaType:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            let (all, usual) = hal::microphones();
            let device = all.into_iter().find(|device| device.name == usual);
            match device.filter(|_| is_sound(t)) {
                Some(device) => object_for(device),
                None => 0,
            }
        }

        + "deviceWithUniqueID:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            let name = text(t);
            let device = hal::microphones().0.into_iter().find(|device| device.name == name);
            device.map_or(0, |device| object_for(device))
        }

        - "uniqueID" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&which(me).name)
        }

        - "localizedName" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&which(me).title)
        }

        - "modelID" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&which(me).title)
        }

        - "manufacturer" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&which(me).maker)
        }

        - "hasMediaType:" "c@:@"
        fn(me: Id, s: Sel, t: Id) -> i32 {
            is_sound(t) as i32
        }

        - "isConnected" "c@:"
        fn(me: Id, s: Sel) -> i32 {
            let name = &which(me).name;
            hal::microphones().0.iter().any(|device| device.name == *name) as i32
        }

        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, other: Id) -> i32 {
            (is!(other, "AVCaptureDevice") && which(other).name == which(me).name) as i32
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            msg!(string(&which(me).name), "hash", () -> usize)
        }

        + "authorizationStatusForMediaType:" "q@:@"
        fn(me: Id, s: Sel, t: Id) -> isize {
            status(t)
        }

        + "requestAccessForMediaType:completionHandler:" "v@:@@?"
        fn(me: Id, s: Sel, t: Id, b: Id) {
            if b == 0 {
                return;
            }
            let b = _Block_copy(b);
            let answer = move |allowed: bool| {
                on_queue(global(), move || {
                    call_block!(b, (i32) -> (), allowed as i32);
                    _Block_release(b);
                })
            };
            if is_sound(t) {
                microphone::ask(answer);
            } else {
                answer(false);
            }
        }
    }

    class AVCaptureInput: NSObject [()] {}

    class AVCaptureDeviceInput: AVCaptureInput [()] {
        + "deviceInputWithDevice:error:" "@@:@^@"
        fn(me: Id, s: Sel, d: Id, e: usize) -> Id {
            put_error(e, || {
                error("AVFoundationErrorDomain", -11814, "There is no camera.")
            });
            0
        }

        - "initWithDevice:error:" "@@:@^@"
        fn(me: Id, s: Sel, d: Id, e: usize) -> Id {
            objc_release(me);
            put_error(e, || {
                error("AVFoundationErrorDomain", -11814, "There is no camera.")
            });
            0
        }
    }

    class AVCaptureOutput: NSObject [()] {
        - "connections" "@@:"
        fn(me: Id, s: Sel) -> Id {
            empty()
        }

        - "connectionWithMediaType:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            0
        }
    }

    class AVCaptureVideoDataOutput: AVCaptureOutput [()] {
        - "setSampleBufferDelegate:queue:" "v@:@@"
        fn(me: Id, s: Sel, d: Id, q: Id) {}

        - "setVideoSettings:" "v@:@"
        fn(me: Id, s: Sel, d: Id) {}

        - "videoSettings" "@@:"
        fn(me: Id, s: Sel) -> Id {
            0
        }

        - "setAlwaysDiscardsLateVideoFrames:" "v@:c"
        fn(me: Id, s: Sel, v: i8) {}

        - "availableVideoCVPixelFormatTypes" "@@:"
        fn(me: Id, s: Sel) -> Id {
            array(&[b"420v", b"420f", b"BGRA"].map(|c| unsigned(u32::from_be_bytes(*c) as u64)))
        }
    }

    class AVCaptureSession: NSObject [Outputs] {
        - "canAddInput:" "c@:@"
        fn(me: Id, s: Sel, i: Id) -> i32 {
            0
        }

        - "addInput:" "v@:@"
        fn(me: Id, s: Sel, i: Id) {}

        - "removeInput:" "v@:@"
        fn(me: Id, s: Sel, i: Id) {}

        - "inputs" "@@:"
        fn(me: Id, s: Sel) -> Id {
            empty()
        }

        - "canAddOutput:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> i32 {
            is!(o, "AVCaptureOutput") as i32
        }

        - "addOutput:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            if o != 0 {
                msg!(outputs(me), "addObject:", (Id) -> (), o);
            }
        }

        - "removeOutput:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            msg!(outputs(me), "removeObject:", (Id) -> (), o);
        }

        - "outputs" "@@:"
        fn(me: Id, s: Sel) -> Id {
            array(&items(outputs(me)))
        }

        - "beginConfiguration" "v@:"
        fn(me: Id, s: Sel) {}

        - "commitConfiguration" "v@:"
        fn(me: Id, s: Sel) {}

        - "canSetSessionPreset:" "c@:@"
        fn(me: Id, s: Sel, p: Id) -> i32 {
            0
        }

        - "setSessionPreset:" "v@:@"
        fn(me: Id, s: Sel, p: Id) {}

        - "setUsesApplicationAudioSession:" "v@:c"
        fn(me: Id, s: Sel, v: i8) {}

        - "startRunning" "v@:"
        fn(me: Id, s: Sel) {
            crate::partly!("a camera session was started, but there is no camera");
        }

        - "stopRunning" "v@:"
        fn(me: Id, s: Sel) {}

        - "isRunning" "c@:"
        fn(me: Id, s: Sel) -> i32 {
            0
        }
    }
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    string_constants(
        map,
        "AVMediaTypeVideo=vide AVMediaTypeAudio=soun AVCaptureDeviceWasConnectedNotification \
         AVCaptureDeviceWasDisconnectedNotification AVCaptureSessionDidStartRunningNotification \
         AVCaptureSessionDidStopRunningNotification AVCaptureSessionRuntimeErrorNotification \
         AVCaptureSessionErrorKey",
    );
}
