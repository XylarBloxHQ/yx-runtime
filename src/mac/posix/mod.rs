pub mod files;
pub mod info;
pub mod jump;
pub mod kq;
pub mod mach;
pub mod net;
mod ports;
pub mod signal;
pub mod spawn;
pub mod text;

use std::collections::HashMap;

use super::native;

const SAME: &str = "grantpt unlockpt ptsname chmod chown lchown clock flock getpriority \
                    setpriority gethostbyname if_indextoname if_nametoindex in6addr_any \
                    in6addr_loopback listen localeconv sem_close sem_post sem_trywait sem_unlink \
                    sem_wait setgid setegid seteuid setuid setgroups setsid shutdown ttyname \
                    ttyname_r utime inet_addr inet_ntoa inet_aton htons getopt getopt_long optarg \
                    optind opterr optopt tzname daylight timezone wcsncmp wcscat wcschr wcsrchr \
                    wcsstr mkfifo mlockall munlockall chroot initgroups tcdrain tcflow tcflush \
                    alarm";

#[macro_export]
macro_rules! placeholder {
    ($($t:tt)*) => {{
        static S: std::sync::Once = std::sync::Once::new();
        S.call_once(|| eprintln!("yx: {}", format!($($t)*)));
    }};
}

pub use text::write_whole_lines;

pub fn list(map: &mut HashMap<&'static str, usize>) {
    for name in SAME.split(' ') {
        let a = native(name);
        if a != 0 {
            map.insert(name, a);
        }
    }
    map.extend(super::host::own_functions());
    for f in [
        files::list as fn(&mut HashMap<&'static str, usize>),
        files::more,
        info::list,
        info::more,
        jump::list,
        kq::list,
        mach::list,
        mach::more,
        net::list,
        net::more,
        signal::list,
        spawn::list,
        text::list,
        text::more,
    ] {
        f(map);
    }
}

#[cfg(test)]
#[test]
fn every_function_that_is_the_same_exists() {
    let own = super::host::own_functions();
    let is_own = |name: &&str| own.iter().any(|own| own.0 == *name);
    let names = SAME.split_whitespace().filter(|name| !is_own(name));
    let missing: Vec<&str> = names.filter(|name| native(name) == 0).collect();
    assert_eq!(missing, Vec::<&str>::new());
}
