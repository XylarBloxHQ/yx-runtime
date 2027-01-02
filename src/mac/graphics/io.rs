use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use super::cg;
use super::codec::{self, Pic};
use crate::mac::foundation;
use crate::mac::objc::*;
use crate::{classes, msg};

#[derive(Default)]
pub struct Source {
    bytes: RefCell<Vec<u8>>,
    info: Cell<Option<(&'static str, i32, i32)>>,
    pic: RefCell<Option<Arc<Pic>>>,
}

#[derive(Default)]
pub struct Goal {
    path: RefCell<String>,
    data: Cell<Id>,
    kind: RefCell<String>,
    pic: RefCell<Option<Arc<Pic>>>,
    quality: Cell<f64>,
    under: Cell<[f64; 3]>,
}

classes! {
    class CGImageSource: NSObject [Source] {}

    class CGImageDestination: NSObject [Goal] {
        - "dealloc" "v@:"
        fn(me: Id, s: Sel) {
            objc_release(ivars::<Goal>(me).data.replace(0));
            crate::parent!("CGImageDestination", me, "dealloc", () -> ())
        }
    }
}

fn src(object: Id) -> Option<&'static Source> {
    if object == 0 {
        None
    } else {
        unsafe { try_ivars::<Source>(object) }
    }
}

unsafe fn source(bytes: Vec<u8>) -> Id {
    let o = create(class("CGImageSource"));
    let source = ivars::<Source>(o);
    source.info.set(codec::peek(&bytes));
    *source.bytes.borrow_mut() = bytes;
    o
}

unsafe fn option(object: Id, key: &str) -> Id {
    if object == 0 {
        0
    } else {
        msg!(object, "objectForKey:", (Id) -> Id, cfstr(key))
    }
}

unsafe fn yes(d: Id, k: &str) -> bool {
    let v = option(d, k);
    v != 0 && msg!(v, "boolValue", () -> i8) != 0
}

unsafe fn picture(object: Id, options: Id) -> Option<Arc<Pic>> {
    let source = src(object)?;
    if let Some(p) = source.pic.borrow().clone() {
        return Some(p);
    }
    let picture = Arc::new(codec::read(&source.bytes.borrow())?);
    let v = option(options, "kCGImageSourceShouldCache");
    if v == 0 || msg!(v, "boolValue", () -> i8) != 0 {
        *source.pic.borrow_mut() = Some(picture.clone());
    }
    Some(picture)
}

unsafe fn path(object: Id) -> String {
    if object == 0 {
        String::new()
    } else {
        text(msg!(object, "path", () -> Id))
    }
}

unsafe fn goal(kind: Id) -> Id {
    let key = text(kind);
    if !matches!(key.as_str(), "public.png" | "public.jpeg") {
        eprintln!("yx: ImageIO: pictures of the kind {key} cannot be written");
        return 0;
    }
    let o = create(class("CGImageDestination"));
    *ivars::<Goal>(o).kind.borrow_mut() = key;
    ivars::<Goal>(o).quality.set(0.8);
    ivars::<Goal>(o).under.set([1.0; 3]);
    o
}

mod f {
    use super::*;

    crate::apis_c! {
        fn CGImageSourceGetTypeID() -> usize {
            foundation::type_id("CGImageSource")
        }

        fn CGImageDestinationGetTypeID() -> usize {
            foundation::type_id("CGImageDestination")
        }

        fn CGImageSourceCreateWithURL(u: Id, options: Id) -> Id {
            match std::fs::read(path(u)) {
                Ok(b) => source(b),
                Err(_) => 0,
            }
        }

        fn CGImageSourceCreateWithData(d: Id, options: Id) -> Id {
            if d == 0 {
                0
            } else {
                source(foundation::bytes(d).to_vec())
            }
        }

        fn CGImageSourceGetCount(o: Id) -> usize {
            src(o).is_some_and(|s| s.info.get().is_some()) as usize
        }

        fn CGImageSourceGetPrimaryImageIndex(o: Id) -> usize {
            0
        }

        fn CGImageSourceGetType(o: Id) -> Id {
            src(o).and_then(|s| s.info.get()).map_or(0, |i| cfstr(i.0))
        }

        fn CGImageSourceGetStatus(o: Id) -> i32 {
            if src(o).is_some_and(|s| s.info.get().is_some()) {
                0
            } else {
                -4
            }
        }

        fn CGImageSourceCopyPropertiesAtIndex(o: Id, count: usize, options: Id) -> Id {
            let Some((_, w, h)) = src(o).and_then(|s| s.info.get()).filter(|_| count == 0) else {
                return 0;
            };
            let turn = codec::orientation(&src(o).unwrap().bytes.borrow());
            let mut list = vec![
                (cfstr("PixelWidth"), foundation::integer(w as i64)),
                (cfstr("PixelHeight"), foundation::integer(h as i64)),
                (cfstr("Depth"), foundation::integer(8)),
                (cfstr("ColorModel"), cfstr("RGB")),
            ];
            if turn != 1 {
                list.push((cfstr("Orientation"), foundation::integer(turn as i64)));
            }
            objc_retain(foundation::dict(&list))
        }

        fn CGImageSourceCreateImageAtIndex(o: Id, n: usize, options: Id) -> Id {
            if n != 0 {
                return 0;
            }
            match picture(o, options) {
                Some(p) => cg::image(p),
                None => 0,
            }
        }

        fn CGImageSourceCreateThumbnailAtIndex(o: Id, n: usize, options: Id) -> Id {
            if n != 0
                || !(yes(options, "kCGImageSourceCreateThumbnailFromImageAlways")
                    || yes(options, "kCGImageSourceCreateThumbnailFromImageIfAbsent"))
            {
                return 0;
            }
            let Some(p) = picture(o, options) else {
                return 0;
            };
            let object = option(options, "kCGImageSourceThumbnailMaxPixelSize");
            let m = if object == 0 {
                0.0
            } else {
                msg!(object, "doubleValue", () -> f64)
            };
            let k = if m > 0.0 {
                (m / p.w.max(p.h).max(1) as f64).min(1.0)
            } else {
                1.0
            };
            let (w, h) = (
                ((p.w as f64 * k).round() as i32).max(1),
                ((p.h as f64 * k).round() as i32).max(1),
            );
            let picture = if (w, h) == (p.w, p.h) {
                p
            } else {
                Arc::new(p.resized(w, h))
            };
            if yes(options, "kCGImageSourceCreateThumbnailWithTransform") {
                let turn = codec::orientation(&src(o).unwrap().bytes.borrow());
                if (2..=8).contains(&turn) {
                    return cg::image(picture.turned(turn));
                }
            }
            cg::image(picture)
        }

        fn CGImageDestinationCreateWithURL(u: Id, kind: Id, n: usize, options: Id) -> Id {
            let o = goal(kind);
            if o != 0 {
                *ivars::<Goal>(o).path.borrow_mut() = path(u);
            }
            o
        }

        fn CGImageDestinationCreateWithData(d: Id, kind: Id, n: usize, options: Id) -> Id {
            let o = goal(kind);
            if o != 0 {
                ivars::<Goal>(o).data.set(objc_retain(d));
            }
            o
        }

        fn CGImageDestinationSetProperties(o: Id, options: Id) {}

        fn CGImageDestinationAddImage(o: Id, i: Id, options: Id) {
            let goal = ivars::<Goal>(o);
            *goal.pic.borrow_mut() = cg::picture(i);
            let object = option(options, "kCGImageDestinationLossyCompressionQuality");
            if object != 0 {
                goal.quality.set(msg!(object, "doubleValue", () -> f64));
            }
            if let Some(c) = cg::value(option(options, "kCGImageDestinationBackgroundColor")) {
                goal.under.set([c[0], c[1], c[2]]);
            }
        }

        fn CGImageDestinationAddImageFromSource(o: Id, s: Id, n: usize, options: Id) {
            let i = CGImageSourceCreateImageAtIndex(s, n, 0);
            if i != 0 {
                CGImageDestinationAddImage(o, i, options);
                objc_release(i);
            }
        }

        fn CGImageDestinationFinalize(o: Id) -> bool {
            if o == 0 {
                return false;
            }
            let goal = ivars::<Goal>(o);
            let Some(picture) = goal.pic.borrow().clone() else {
                return false;
            };
            let Some(bytes) = (if *goal.kind.borrow() == "public.png" {
                Some(codec::to_png(&picture))
            } else {
                codec::to_jpeg(&picture, goal.quality.get(), goal.under.get())
            }) else {
                return false;
            };
            if goal.data.get() != 0 {
                msg!(
                    goal.data.get(),
                    "appendBytes:length:",
                    (*const u8, usize) -> (),
                    bytes.as_ptr(),
                    bytes.len()
                );
                return true;
            }
            let path = goal.path.borrow();
            std::fs::write(&*path, bytes)
                .map_err(|e| eprintln!("yx: ImageIO: {path}: {e}"))
                .is_ok()
        }
    }
}

pub fn setup() {
    register();
}

pub fn list(map: &mut HashMap<&'static str, usize>) {
    f::list(map);
    string_constants(
        map,
        "kCGImageDestinationBackgroundColor kCGImageDestinationLossyCompressionQuality \
         kCGImageDestinationOptimizeColorForSharing kCGImageDestinationImageMaxPixelSize \
         kCGImageSourceCreateThumbnailFromImageAlways \
         kCGImageSourceCreateThumbnailFromImageIfAbsent \
         kCGImageSourceCreateThumbnailWithTransform kCGImageSourceShouldCache \
         kCGImageSourceShouldCacheImmediately kCGImageSourceThumbnailMaxPixelSize \
         kCGImageSourceTypeIdentifierHint kCGImagePropertyPixelHeight=PixelHeight \
         kCGImagePropertyPixelWidth=PixelWidth kCGImagePropertyOrientation=Orientation \
         kCGImagePropertyDepth=Depth kCGImagePropertyColorModel=ColorModel \
         kCGImagePropertyDPIWidth=DPIWidth kCGImagePropertyDPIHeight=DPIHeight",
    );
}
