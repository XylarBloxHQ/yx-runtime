use std::sync::atomic::AtomicIsize;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::OnceLock;

use super::*;
use crate::mac::foundation::{array, error, put_error};
use crate::msg;

const NO_ML: &str = "Core ML models cannot run on this system.";
const NO_PEOPLE: &str = "There is no contact list on this system.";

unsafe fn new(c: &str) -> Id {
    objc_autorelease(create(class(c)))
}

crate::classes! {
    class MLModel: NSObject [()] {
        + "modelWithContentsOfURL:error:" "@@:@^@"
        fn(me: Id, s: Sel, u: Id, e: usize) -> Id {
            once(NO_ML);
            put_error(e, || error("com.apple.CoreML", 3, NO_ML));
            0
        }

        + "modelWithContentsOfURL:configuration:error:" "@@:@@^@"
        fn(me: Id, s: Sel, u: Id, c: Id, e: usize) -> Id {
            once(NO_ML);
            put_error(e, || error("com.apple.CoreML", 3, NO_ML));
            0
        }
    }

    class MLModelConfiguration: NSObject [AtomicIsize] {
        - "setComputeUnits:" "v@:q"
        fn(me: Id, s: Sel, n: isize) {
            ivars::<AtomicIsize>(me).store(n, Relaxed)
        }

        - "computeUnits" "q@:"
        fn(me: Id, s: Sel) -> isize {
            ivars::<AtomicIsize>(me).load(Relaxed)
        }
    }

    class MLPredictionOptions: NSObject [()] {}

    class MLFeatureValue: NSObject [()] {
        + "featureValueWithMultiArray:" "@@:@"
        fn(me: Id, s: Sel, a: Id) -> Id {
            0
        }

        + "featureValueWithPixelBuffer:" "@@:@"
        fn(me: Id, s: Sel, a: Id) -> Id {
            0
        }
    }

    class MLMultiArray: NSObject [()] {
        - "initWithDataPointer:shape:dataType:strides:deallocator:error:" "@@:^v@q@@^@"
        fn(me: Id, s: Sel, p: usize, h: Id, t: isize, r: Id, d: Id, e: usize) -> Id {
            objc_release(me);
            put_error(e, || error("com.apple.CoreML", 0, NO_ML));
            0
        }

        - "initWithShape:dataType:error:" "@@:@q^@"
        fn(me: Id, s: Sel, h: Id, t: isize, e: usize) -> Id {
            objc_release(me);
            put_error(e, || error("com.apple.CoreML", 0, NO_ML));
            0
        }
    }

    class CNContactFetchRequest: NSObject [()] {
        - "initWithKeysToFetch:" "@@:@"
        fn(me: Id, s: Sel, k: Id) -> Id {
            me
        }
    }

    class CNContactStore: NSObject [()] {

        + "authorizationStatusForEntityType:" "q@:q"
        fn(me: Id, s: Sel, t: isize) -> isize {
            1
        }

        - "requestAccessForEntityType:completionHandler:" "v@:q@?"
        fn(me: Id, s: Sel, t: isize, b: Id) {
            answer(b, false, error("CNErrorDomain", 100, NO_PEOPLE))
        }

        - "enumerateContactsWithFetchRequest:error:usingBlock:" "c@:@^@@?"
        fn(me: Id, s: Sel, r: Id, e: usize, b: Id) -> i8 {
            put_error(e, || error("CNErrorDomain", 100, NO_PEOPLE));
            0
        }
    }

    class DCDevice: NSObject [()] {
        + "currentDevice" "@@:"
        fn(me: Id, s: Sel) -> Id {
            static D: OnceLock<Id> = OnceLock::new();
            *D.get_or_init(|| create(class("DCDevice")))
        }

        - "isSupported" "c@:"
        fn(me: Id, s: Sel) -> i8 {
            0
        }

        - "generateTokenWithCompletionHandler:" "v@:@?"
        fn(me: Id, s: Sel, b: Id) {
            if b == 0 {
                return;
            }
            let b = _Block_copy(b);
            on_queue(crate::mac::net::global(), move || {
                call_block!(
                    b,
                    (Id, Id) -> (),
                    0,
                    error(
                        "com.apple.devicecheck.error",
                        1,
                        "DeviceCheck is not supported on this device."
                    )
                );
                _Block_release(b);
            })
        }
    }

    class SMAppService: NSObject [()] {
        + "mainAppService" "@@:"
        fn(me: Id, s: Sel) -> Id {
            new("SMAppService")
        }

        + "loginItemServiceWithIdentifier:" "@@:@"
        fn(me: Id, s: Sel, n: Id) -> Id {
            new("SMAppService")
        }

        - "status" "q@:"
        fn(me: Id, s: Sel) -> isize {
            3
        }

        - "registerAndReturnError:" "c@:^@"
        fn(me: Id, s: Sel, e: usize) -> i8 {
            put_error(e, || {
                error(
                    "SMAppServiceErrorDomain",
                    1,
                    "Login items are not available on this system.",
                )
            });
            0
        }

        - "unregisterAndReturnError:" "c@:^@"
        fn(me: Id, s: Sel, e: usize) -> i8 {
            put_error(e, || {
                error(
                    "SMAppServiceErrorDomain",
                    6,
                    "This login item is not registered.",
                )
            });
            0
        }
    }

    class PHPickerFilter: NSObject [()] {
        + "imagesFilter" "@@:"
        fn(me: Id, s: Sel) -> Id {
            new("PHPickerFilter")
        }

        + "videosFilter" "@@:"
        fn(me: Id, s: Sel) -> Id {
            new("PHPickerFilter")
        }

        + "anyFilterMatchingSubfilters:" "@@:@"
        fn(me: Id, s: Sel, l: Id) -> Id {
            new("PHPickerFilter")
        }
    }

    class PHPickerConfiguration: NSObject [()] {
        - "setFilter:" "v@:@"
        fn(me: Id, s: Sel, f: Id) {}

        - "setSelectionLimit:" "v@:q"
        fn(me: Id, s: Sel, n: isize) {}

        - "setSelection:" "v@:q"
        fn(me: Id, s: Sel, n: isize) {}

        - "setPreferredAssetRepresentationMode:" "v@:q"
        fn(me: Id, s: Sel, n: isize) {}
    }

    class PHPickerViewController: NSResponder [()] {
        - "initWithConfiguration:" "@@:@"
        fn(me: Id, s: Sel, c: Id) -> Id {
            msg!(me, "init", () -> Id)
        }

        - "setDelegate:" "v@:@"
        fn(me: Id, s: Sel, object: Id) {
            if object == 0 {
                return;
            }
            once("there is no photo library here, so the photo picker stays empty");
            objc_retain(object);
            objc_retain(me);
            on_main(move || {
                if responds(object, "picker:didFinishPicking:") {
                    msg!(
                        object,
                        "picker:didFinishPicking:",
                        (Id, Id) -> (),
                        me,
                        array(&[])
                    );
                }
                objc_release(me);
                objc_release(object);
            })
        }
    }
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    string_constants(
        map,
        "CNContactGivenNameKey=givenName CNContactFamilyNameKey=familyName \
         CNContactPhoneNumbersKey=phoneNumbers",
    );
}
