use std::collections::HashMap;
use std::sync::OnceLock;

use crate::mac::foundation::{array, empty, error, items, mutable_array, put_error, unsigned};
use crate::mac::net::{global, on_queue};
use crate::mac::objc::*;
use crate::{call_block, is, msg};

unsafe fn status(t: Id) -> isize {
    if text(t) == "soun" {
        3
    } else {
        1
    }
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
    class AVCaptureDevice: NSObject [()] {
        + "devices" "@@:"
        fn(me: Id, s: Sel) -> Id {
            empty()
        }

        + "devicesWithMediaType:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            empty()
        }

        + "defaultDeviceWithMediaType:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            0
        }

        + "deviceWithUniqueID:" "@@:@"
        fn(me: Id, s: Sel, t: Id) -> Id {
            0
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
            let y = status(t) == 3;
            let b = _Block_copy(b);
            on_queue(global(), move || {
                call_block!(b, (i32) -> (), y as i32);
                _Block_release(b);
            })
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
