pub type Handle = usize;

pub unsafe fn read_at<T: Copy>(p: usize) -> T {
    (p as *const T).read_unaligned()
}

pub unsafe fn write_at<T>(p: usize, v: T) {
    (p as *mut T).write_unaligned(v)
}

pub unsafe fn wlen(p: *const u16) -> usize {
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1
    }
    n
}

pub unsafe fn slen(p: *const u8) -> usize {
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1
    }
    n
}

pub unsafe fn wstr(p: *const u16) -> String {
    if p.is_null() {
        String::new()
    } else {
        wstrn(p, wlen(p))
    }
}

pub unsafe fn wstrn(p: *const u16, count: usize) -> String {
    String::from_utf16_lossy(
        &(0..count)
            .map(|i| p.add(i).read_unaligned())
            .collect::<Vec<_>>(),
    )
}

pub unsafe fn astr(p: *const u8) -> String {
    if p.is_null() {
        String::new()
    } else {
        String::from_utf8_lossy(std::slice::from_raw_parts(p, slen(p))).into_owned()
    }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

pub unsafe fn put_wide(text: &str, buf: *mut u16, cap: u32) -> u32 {
    let w = wide(text);
    if buf.is_null() || w.len() + 1 > cap as usize {
        return w.len() as u32 + 1;
    }
    std::ptr::copy_nonoverlapping(w.as_ptr(), buf, w.len());
    *buf.add(w.len()) = 0;
    w.len() as u32
}

pub unsafe fn put_ansi(text: &str, buf: *mut u8, cap: u32) -> u32 {
    if buf.is_null() || text.len() + 1 > cap as usize {
        return text.len() as u32 + 1;
    }
    std::ptr::copy_nonoverlapping(text.as_ptr(), buf, text.len());
    *buf.add(text.len()) = 0;
    text.len() as u32
}

#[macro_export]
macro_rules! apis {
    ($(fn $n:ident($($a:ident: $t:ty),* $(,)?) $(-> $r:ty)? $b:block)*) => {
        $(
            #[allow(non_snake_case, unused_variables)]
            pub unsafe extern "win64" fn $n($($a: $t),*) $(-> $r)? $b
        )*

        pub fn table(v: &mut std::collections::HashMap<&'static str, usize>) {
            $(v.insert(stringify!($n), $n as *const () as usize);)*
        }
    };
}
