use std::cell::Cell;

use super::*;
use crate::mac::cxx::except::UNCAUGHT;

#[derive(Default)]
pub struct Fields(pub [Cell<Id>; 3]);

impl Drop for Fields {
    fn drop(&mut self) {
        for object in &self.0 {
            unsafe {
                objc_release(object.get());
            }
        }
    }
}

#[derive(Default)]
pub struct ErrVars {
    code: Cell<i64>,
    fields: Fields,
}

#[derive(Default)]
pub struct PoolVars(Cell<usize>);

impl Drop for PoolVars {
    fn drop(&mut self) {
        if self.0.get() != 0 {
            unsafe {
                objc_autoreleasePoolPop(self.0.get());
            }
        }
    }
}

pub unsafe fn exception(name: Id, why: Id, info: Id) -> Id {
    let o = create(cls!("NSException"));
    let fields = ivars::<Fields>(o);
    fields.0[0].set(copy(name));
    fields.0[1].set(copy(why));
    fields.0[2].set(copy(info));
    auto(o)
}

pub unsafe fn throw(object: Id) -> ! {
    if let Some(f) = crate::mac::api("_objc_exception_throw") {
        std::mem::transmute::<usize, unsafe extern "C" fn(Id)>(f)(objc_retain(object));
    }
    eprintln!(
        "yx: the program stopped with {}: {}",
        text(msg!(object, "name", () -> Id)),
        text(msg!(object, "reason", () -> Id))
    );
    crate::sys::_exit(134)
}

#[cold]
pub unsafe fn raise(name: &str, why: &str) -> ! {
    throw(exception(string(name), string(why), 0))
}

pub fn error(domain: &str, code: i64, text: &str) -> Id {
    error_with(domain, code, text, &[])
}

pub fn error_with(domain: &str, code: i64, text: &str, more: &[(&str, Id)]) -> Id {
    unsafe {
        let mut list = vec![(cfstr("NSLocalizedDescription"), string(text))];
        if text.is_empty() {
            list.clear();
        }
        list.extend(more.iter().map(|(k, o)| (cfstr(k), *o)));
        auto(new_error(string(domain), code, dict(&list)))
    }
}

unsafe fn new_error(domain: Id, code: i64, info: Id) -> Id {
    let o = create(cls!("NSError"));
    let vars = ivars::<ErrVars>(o);
    vars.code.set(code);
    vars.fields.0[0].set(copy(domain));
    vars.fields.0[1].set(copy(info));
    o
}

pub fn file_error(error: &std::io::Error, path: &str, write: bool) -> Id {
    let n = error.raw_os_error().unwrap_or(5);
    let name = last_part(path);
    let (code, text) = match n {
        2 if write => (4, format!("The file “{name}” doesn’t exist.")),
        2 => (
            260,
            format!("The file “{name}” couldn’t be opened because there is no such file."),
        ),
        13 | 1 if write => (
            513,
            format!("You don’t have permission to save the file “{name}”."),
        ),
        13 | 1 => (
            257,
            format!(
                "The file “{name}” couldn’t be opened because you don’t have permission to view \
                 it."
            ),
        ),
        17 => (
            516,
            format!("A file with the name “{name}” already exists."),
        ),
        28 => (
            640,
            format!("The file “{name}” couldn’t be saved because there isn’t enough space."),
        ),
        30 => (
            642,
            format!("The file “{name}” couldn’t be saved because the volume is read only."),
        ),
        _ if write => (512, format!("The file “{name}” couldn’t be saved.")),
        _ => (256, format!("The file “{name}” couldn’t be opened.")),
    };
    unsafe {
        error_with(
            "NSCocoaErrorDomain",
            code,
            &text,
            &[
                ("NSFilePath", string(path)),
                ("NSUnderlyingError", posix_error(n)),
            ],
        )
    }
}

pub fn posix_error(count: i32) -> Id {
    let text = std::io::Error::from_raw_os_error(count).to_string();
    error(
        "NSPOSIXErrorDomain",
        count as i64,
        text.split(" (os error").next().unwrap(),
    )
}

unsafe fn info(me: Id, key: &str) -> Id {
    let object = ivars::<ErrVars>(me).fields.0[1].get();
    if object == 0 {
        0
    } else {
        msg!(object, "objectForKey:", (Id) -> Id, cfstr(key))
    }
}

crate::classes! {
    class NSException: NSObject [Fields] {
        + "exceptionWithName:reason:userInfo:" "@@:@@@"
        fn(me: Id, s: Sel, n: Id, r: Id, u: Id) -> Id {
            let object = msg!(me, "alloc", () -> Id);
            auto(msg!(
                object,
                "initWithName:reason:userInfo:",
                (Id, Id, Id) -> Id,
                n,
                r,
                u
            ))
        }

        - "initWithName:reason:userInfo:" "@@:@@@"
        fn(me: Id, s: Sel, n: Id, r: Id, u: Id) -> Id {
            let fields = ivars::<Fields>(me);
            fields.0[0].set(copy(n));
            fields.0[1].set(copy(r));
            fields.0[2].set(copy(u));
            me
        }

        - "name" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Fields>(me).0[0].get()
        }

        - "reason" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Fields>(me).0[1].get()
        }

        - "userInfo" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<Fields>(me).0[2].get()
        }

        - "raise" "v@:"
        fn(me: Id, s: Sel) {
            throw(me)
        }

        - "callStackSymbols" "@@:"
        fn(me: Id, s: Sel) -> Id {
            array(&[])
        }

        - "callStackReturnAddresses" "@@:"
        fn(me: Id, s: Sel) -> Id {
            array(&[])
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let fields = ivars::<Fields>(me);
            let r = fields.0[1].get();
            if r != 0 {
                r
            } else {
                fields.0[0].get()
            }
        }

        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, object: Id) -> bool {
            me == object
                || is!(object, "NSException")
                    && (0..3).all(|i| equal(ivars::<Fields>(me).0[i].get(), ivars::<Fields>(object).0[i].get()))
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            hash(ivars::<Fields>(me).0[0].get())
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            objc_retain(me)
        }
    }

    class NSError: NSObject [ErrVars] {
        + "errorWithDomain:code:userInfo:" "@@:@q@"
        fn(me: Id, s: Sel, d: Id, c: i64, u: Id) -> Id {
            let object = msg!(me, "alloc", () -> Id);
            auto(msg!(
                object,
                "initWithDomain:code:userInfo:",
                (Id, i64, Id) -> Id,
                d,
                c,
                u
            ))
        }

        + "supportsSecureCoding" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        - "initWithDomain:code:userInfo:" "@@:@q@"
        fn(me: Id, s: Sel, d: Id, c: i64, u: Id) -> Id {
            let vars = ivars::<ErrVars>(me);
            vars.code.set(c);
            vars.fields.0[0].set(copy(d));
            vars.fields.0[1].set(copy(u));
            me
        }

        - "domain" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<ErrVars>(me).fields.0[0].get()
        }

        - "code" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            ivars::<ErrVars>(me).code.get()
        }

        - "userInfo" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let u = ivars::<ErrVars>(me).fields.0[1].get();
            if u == 0 {
                dict(&[])
            } else {
                u
            }
        }

        - "localizedDescription" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let d = info(me, "NSLocalizedDescription");
            if d != 0 {
                return d;
            }
            let (dom, c) = (
                text(ivars::<ErrVars>(me).fields.0[0].get()),
                ivars::<ErrVars>(me).code.get(),
            );
            let r = info(me, "NSLocalizedFailureReason");
            let rest = if r != 0 {
                text(r)
            } else if dom == "NSPOSIXErrorDomain" {
                text(msg!(
                    posix_error(c as i32),
                    "localizedDescription",
                    () -> Id
                ))
            } else {
                return string(&format!(
                    "The operation couldn’t be completed. ({dom} error {c}.)"
                ));
            };
            string(&format!("The operation couldn’t be completed. {rest}"))
        }

        - "localizedFailureReason" "@@:"
        fn(me: Id, s: Sel) -> Id {
            info(me, "NSLocalizedFailureReason")
        }

        - "localizedRecoverySuggestion" "@@:"
        fn(me: Id, s: Sel) -> Id {
            info(me, "NSLocalizedRecoverySuggestion")
        }

        - "localizedRecoveryOptions" "@@:"
        fn(me: Id, s: Sel) -> Id {
            info(me, "NSLocalizedRecoveryOptions")
        }

        - "recoveryAttempter" "@@:"
        fn(me: Id, s: Sel) -> Id {
            info(me, "NSRecoveryAttempter")
        }

        - "helpAnchor" "@@:"
        fn(me: Id, s: Sel) -> Id {
            info(me, "NSHelpAnchor")
        }

        - "underlyingErrors" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let u = info(me, "NSUnderlyingError");
            if u == 0 {
                array(&[])
            } else {
                array(&[u])
            }
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let vars = ivars::<ErrVars>(me);
            let (d, c, u) = (text(vars.fields.0[0].get()), vars.code.get(), vars.fields.0[1].get());
            let more = if u == 0 {
                "(null)".into()
            } else {
                format!(
                    "{{{}}}",
                    pairs(u)
                        .into_iter()
                        .map(|(k, v)| format!("{}={}", describe(k), describe(v)))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            let t = info(me, "NSLocalizedDescription");
            string(&format!(
                "Error Domain={d} Code={c} \"{}\" UserInfo={more}",
                if t == 0 { "(null)".into() } else { text(t) }
            ))
        }

        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            if me == o {
                return true;
            }
            if !is!(o, "NSError") {
                return false;
            }
            let (vars, b) = (ivars::<ErrVars>(me), ivars::<ErrVars>(o));
            let empty = |u: Id| u == 0 || msg!(u, "count", () -> usize) == 0;
            let (u, v) = (vars.fields.0[1].get(), b.fields.0[1].get());
            vars.code.get() == b.code.get()
                && equal(vars.fields.0[0].get(), b.fields.0[0].get())
                && (empty(u) && empty(v) || equal(u, v))
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            let e = ivars::<ErrVars>(me);
            hash(e.fields.0[0].get()) ^ e.code.get() as usize
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            objc_retain(me)
        }
    }

    class NSAutoreleasePool: NSObject [PoolVars] {
        + "addObject:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            objc_autorelease(o);
        }

        - "init" "@@:"
        fn(me: Id, s: Sel) -> Id {
            ivars::<PoolVars>(me).0.set(objc_autoreleasePoolPush());
            me
        }

        - "drain" "v@:"
        fn(me: Id, s: Sel) {
            objc_release(me);
        }

        - "addObject:" "v@:@"
        fn(me: Id, s: Sel, o: Id) {
            objc_autorelease(o);
        }

        - "autorelease" "@@:"
        fn(me: Id, s: Sel) -> Id {
            raise(
                "NSInvalidArgumentException",
                "Cannot autorelease an autorelease pool",
            )
        }
    }

    class NSAssertionHandler: NSObject [()] {
        + "currentHandler" "@@:"
        fn(me: Id, s: Sel) -> Id {
            static H: AtomicUsize = AtomicUsize::new(0);
            let h = H.load(Acquire);
            if h != 0 {
                return h;
            }
            let object = create(cls!("NSAssertionHandler"));
            match H.compare_exchange(0, object, AcqRel, Acquire) {
                Ok(_) => object,
                Err(h) => {
                    objc_release(object);
                    h
                }
            }
        }
    }
}

unsafe fn failed(place: String, file: Id, line: i64, f: Id, var_args: VarArgs) -> ! {
    let why = if f == 0 {
        String::new()
    } else {
        super::format::format(&chars(f), var_args)
            .chars()
            .str()
            .into_owned()
    };
    eprintln!(
        "*** Assertion failure in {place}, {}:{line}",
        last_part(&text(file))
    );
    raise("NSInternalInconsistencyException", &why)
}

crate::variadic! { register_more,
    NSException {
        + "raise:format:" "v@:@@"
        fn(me: Id, s: Sel, n: Id, f: Id; va) {
            throw(exception(n, body(super::format::format(&chars(f), va)), 0))
        }

        + "raise:format:arguments:" "v@:@@[1{__va_list_tag=II^v^v}]"
        fn(me: Id, s: Sel, n: Id, f: Id, a: usize; va) {
            throw(exception(
                n,
                body(super::format::format(&chars(f), VarArgs::from_list(a))),
                0,
            ))
        }
    }
    NSAssertionHandler {
        - "handleFailureInMethod:object:file:lineNumber:description:" "v@::@@q@"
        fn(me: Id, s: Sel, q: Sel, o: Id, file: Id, line: i64, f: Id; va) {
            let meta = is_class(o);
            let name = if o == 0 {
                "nil"
            } else if meta {
                runtime_of(o).name
            } else {
                runtime_of(isa(o)).name
            };
            failed(
                format!("{}[{name} {}]", if meta { '+' } else { '-' }, sel_name(q)),
                file,
                line,
                f,
                va,
            )
        }

        - "handleFailureInFunction:file:lineNumber:description:" "v@:@@q@"
        fn(me: Id, s: Sel, q: Id, file: Id, line: i64, f: Id; va) {
            failed(text(q), file, line, f, va)
        }
    }
}

crate::apis_c! {
    fn NSSetUncaughtExceptionHandler(f: usize) {
        UNCAUGHT.store(f, Release)
    }

    fn NSGetUncaughtExceptionHandler() -> usize {
        UNCAUGHT.load(Acquire)
    }

    fn CFErrorCreate(a: Id, d: Id, c: isize, u: Id) -> Id {
        new_error(d, c as i64, u)
    }

    fn CFErrorGetDomain(e: Id) -> Id {
        msg!(e, "domain", () -> Id)
    }

    fn CFErrorGetCode(e: Id) -> isize {
        msg!(e, "code", () -> i64) as isize
    }

    fn CFErrorCopyUserInfo(e: Id) -> Id {
        objc_retain(msg!(e, "userInfo", () -> Id))
    }

    fn CFErrorCopyDescription(e: Id) -> Id {
        objc_retain(msg!(e, "localizedDescription", () -> Id))
    }

    fn CFErrorCopyFailureReason(e: Id) -> Id {
        objc_retain(msg!(e, "localizedFailureReason", () -> Id))
    }
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    string_constants(
        map,
        "NSCocoaErrorDomain NSPOSIXErrorDomain NSOSStatusErrorDomain NSMachErrorDomain \
         NSUnderlyingErrorKey=NSUnderlyingError NSLocalizedDescriptionKey=NSLocalizedDescription \
         NSLocalizedFailureReasonErrorKey=NSLocalizedFailureReason \
         NSLocalizedRecoverySuggestionErrorKey=NSLocalizedRecoverySuggestion \
         NSLocalizedRecoveryOptionsErrorKey=NSLocalizedRecoveryOptions \
         NSRecoveryAttempterErrorKey=NSRecoveryAttempter NSHelpAnchorErrorKey=NSHelpAnchor \
         NSDebugDescriptionErrorKey=NSDebugDescription \
         NSLocalizedFailureErrorKey=NSLocalizedFailure NSStringEncodingErrorKey=NSStringEncoding \
         NSURLErrorKey=NSURL NSFilePathErrorKey=NSFilePath
        kCFErrorDomainCocoa=NSCocoaErrorDomain kCFErrorDomainPOSIX=NSPOSIXErrorDomain \
         kCFErrorDomainOSStatus=NSOSStatusErrorDomain kCFErrorDomainMach=NSMachErrorDomain \
         kCFErrorUnderlyingErrorKey=NSUnderlyingError \
         kCFErrorLocalizedDescriptionKey=NSLocalizedDescription \
         kCFErrorLocalizedFailureReasonKey=NSLocalizedFailureReason \
         kCFErrorLocalizedRecoverySuggestionKey=NSLocalizedRecoverySuggestion \
         kCFErrorDescriptionKey=NSDescription kCFErrorURLKey=NSURL kCFErrorFilePathKey=NSFilePath
        NSGenericException NSRangeException NSInvalidArgumentException \
         NSInternalInconsistencyException NSMallocException NSObjectInaccessibleException \
         NSObjectNotAvailableException NSDestinationInvalidException NSPortTimeoutException \
         NSInvalidSendPortException NSInvalidReceivePortException NSFileHandleOperationException \
         NSUndefinedKeyException=NSUnknownKeyException NSParseErrorException NSOldStyleException \
         NSInvocationOperationVoidResultException NSInvocationOperationCancelledException \
         NSInconsistentArchiveException NSInvalidArchiveOperationException \
         NSInvalidUnarchiveOperationException",
    );

    let t = Box::leak(Box::new([
        map.get("objc_ehtype_vtable").map_or(0, |v| v + 16),
        c"NSException".as_ptr() as usize,
        class("NSException"),
    ]))
    .as_ptr() as usize;
    map.insert("OBJC_EHTYPE_$_NSException", t);
}
