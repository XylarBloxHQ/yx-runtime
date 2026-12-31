use std::ffi::{c_char, c_int};

const USER: c_int = libc::EXTATTR_NAMESPACE_USER;

unsafe fn name(prefixed: *const u8) -> *const c_char {
    // files::attr adds the Linux namespace prefix. FreeBSD passes it separately.
    prefixed.add(b"user.".len()).cast()
}

pub unsafe fn getxattr(path: *const u8, n: *const u8, value: usize, size: usize) -> isize {
    let result = libc::extattr_get_file(path.cast(), USER, name(n), value as *mut _, size);
    get_checked(result, value, size)
}

pub unsafe fn lgetxattr(path: *const u8, n: *const u8, value: usize, size: usize) -> isize {
    let result = libc::extattr_get_link(path.cast(), USER, name(n), value as *mut _, size);
    get_checked(result, value, size)
}

pub unsafe fn fgetxattr(fd: c_int, n: *const u8, value: usize, size: usize) -> isize {
    let result = libc::extattr_get_fd(fd, USER, name(n), value as *mut _, size);
    get_checked(result, value, size)
}

unsafe fn get_checked(result: isize, value: usize, size: usize) -> isize {
    if value != 0 && result >= 0 && result as usize > size {
        *libc::__error() = libc::ERANGE;
        -1
    } else {
        result
    }
}

unsafe fn replace(flags: c_int, set: impl FnOnce() -> isize) -> c_int {
    if flags != 0 {
        // extattr_set_* cannot atomically require creation or replacement.
        *libc::__error() = libc::ENOTSUP;
        return -1;
    }
    if set() < 0 {
        -1
    } else {
        0
    }
}

pub unsafe fn setxattr(
    path: *const u8,
    n: *const u8,
    value: usize,
    size: usize,
    flags: c_int,
) -> c_int {
    replace(flags, || {
        libc::extattr_set_file(path.cast(), USER, name(n), value as *const _, size)
    })
}

pub unsafe fn lsetxattr(
    path: *const u8,
    n: *const u8,
    value: usize,
    size: usize,
    flags: c_int,
) -> c_int {
    replace(flags, || {
        libc::extattr_set_link(path.cast(), USER, name(n), value as *const _, size)
    })
}

pub unsafe fn fsetxattr(fd: c_int, n: *const u8, value: usize, size: usize, flags: c_int) -> c_int {
    replace(flags, || {
        libc::extattr_set_fd(fd, USER, name(n), value as *const _, size)
    })
}

pub unsafe fn removexattr(path: *const u8, n: *const u8) -> c_int {
    libc::extattr_delete_file(path.cast(), USER, name(n))
}

pub unsafe fn lremovexattr(path: *const u8, n: *const u8) -> c_int {
    libc::extattr_delete_link(path.cast(), USER, name(n))
}

pub unsafe fn fremovexattr(fd: c_int, n: *const u8) -> c_int {
    libc::extattr_delete_fd(fd, USER, name(n))
}

pub unsafe fn listxattr(path: *const u8, out: *mut u8, size: usize, nofollow: bool) -> isize {
    let get = if nofollow {
        libc::extattr_list_link
    } else {
        libc::extattr_list_file
    };
    let count = get(path.cast(), USER, std::ptr::null_mut(), 0);
    if count <= 0 {
        return count;
    }
    let mut input = vec![0u8; count as usize];
    let actual = get(path.cast(), USER, input.as_mut_ptr().cast(), input.len());
    if actual < 0 {
        return actual;
    }
    if actual as usize > input.len() {
        *libc::__error() = libc::ERANGE;
        return -1;
    }
    let mut names = &input[..actual as usize];
    let mut used = 0;
    while let Some((&len, remaining)) = names.split_first() {
        let len = usize::from(len);
        if len > remaining.len() || used + 6 + len > size {
            *libc::__error() = libc::ERANGE;
            return -1;
        }
        let next = out.add(used);
        std::ptr::copy_nonoverlapping(b"user.".as_ptr(), next, 5);
        std::ptr::copy_nonoverlapping(remaining.as_ptr(), next.add(5), len);
        next.add(5 + len).write(0);
        used += len + 6;
        names = &remaining[len..];
    }
    used as isize
}
