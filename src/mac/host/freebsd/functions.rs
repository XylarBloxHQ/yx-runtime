use std::ffi::c_int;

use crate::mac::objc::cell;
use crate::util::*;

extern "C" fn exp10(power: f64) -> f64 {
    10f64.powf(power)
}

extern "C" fn exp10f(power: f32) -> f32 {
    10f64.powf(power as f64) as f32
}

unsafe extern "C" fn clock() -> u64 {
    extern "C" {
        fn clock_gettime(clock: c_int, time: *mut [i64; 2]) -> c_int;
    }
    const TIME_OF_THIS_PROGRAM: c_int = 15;
    let mut time = [0; 2];
    clock_gettime(TIME_OF_THIS_PROGRAM, &mut time);
    time[0] as u64 * 1_000_000 + time[1] as u64 / 1000
}

unsafe extern "C" fn sem_unlink(name: *const u8) -> c_int {
    extern "C" {
        #[link_name = "sem_unlink"]
        fn forget(name: *const u8) -> c_int;
    }
    let name = super::name_for_all(&astr(name));
    forget(name.as_ptr() as *const u8)
}

pub unsafe fn at_the_end_of_the_thread(function: usize, object: usize) {
    extern "C" {
        fn __cxa_thread_atexit_impl(function: usize, object: usize, library: usize) -> c_int;
    }
    static THIS_PROGRAM: u8 = 0;
    type Work = (unsafe extern "C" fn(usize), usize);
    unsafe extern "C" fn run(work: usize) {
        let (function, object) = *Box::from_raw(work as *mut Work);
        function(object)
    }
    let work: Work = (std::mem::transmute::<usize, _>(function), object);
    let work = Box::into_raw(Box::new(work)) as usize;
    let library = &raw const THIS_PROGRAM as usize;
    __cxa_thread_atexit_impl(run as *const () as usize, work, library);
}

fn seconds_west_and_summer_time() -> [i64; 2] {
    extern "C" {
        fn tzset();
        fn localtime_r(time: *const i64, parts: *mut [i64; 7]) -> usize;
    }
    const HALF_A_YEAR: i64 = 182 * 86400;
    const NEW_YEAR: i64 = 1_767_225_600;
    const IS_SUMMER: usize = 8;
    const SECONDS_EAST: usize = 5;
    unsafe { tzset() };
    let times = [NEW_YEAR, NEW_YEAR + HALF_A_YEAR].map(|time| {
        let mut parts = [0; 7];
        unsafe { localtime_r(&time, &mut parts) };
        let is_summer = (parts[IS_SUMMER / 2] as i32) > 0;
        (is_summer, parts[SECONDS_EAST])
    });
    let normal = times.iter().find(|time| !time.0).unwrap_or(&times[0]);
    [-normal.1, times.iter().any(|time| time.0) as i64]
}

pub fn own_functions() -> Vec<(&'static str, usize)> {
    let [west, summer] = seconds_west_and_summer_time();
    vec![
        ("__exp10", exp10 as *const () as usize),
        ("__exp10f", exp10f as *const () as usize),
        ("clock", clock as *const () as usize),
        ("sem_unlink", sem_unlink as *const () as usize),
        ("timezone", cell(west as usize)),
        ("daylight", cell(summer as usize)),
    ]
}
