use std::collections::HashMap;
use std::sync::Mutex;

use super::net::on_queue;
use super::objc::*;
use crate::call_block;

mod absent;
mod notes;
mod servers;
pub mod web;

pub use notes::tell;

#[derive(Default)]
pub struct Bag(Mutex<Vec<(&'static str, Id)>>);

impl Drop for Bag {
    fn drop(&mut self) {
        for p in self.0.get_mut().unwrap() {
            unsafe { objc_release(p.1) }
        }
    }
}

pub unsafe fn get(object: Id, key: &str) -> Id {
    if object == 0 {
        return 0;
    }
    let l = ivars::<Bag>(object).0.lock().unwrap();
    l.iter()
        .find(|p| p.0 == key)
        .map_or(0, |p| objc_autorelease(objc_retain(p.1)))
}

pub unsafe fn set(object: Id, key: &'static str, value: Id) {
    objc_retain(value);
    let old = {
        let mut l = ivars::<Bag>(object).0.lock().unwrap();
        match l.iter_mut().find(|p| p.0 == key) {
            Some(p) => std::mem::replace(&mut p.1, value),
            None => {
                l.push((key, value));
                0
            }
        }
    };
    objc_release(old);
}

pub unsafe fn filled(c: &str, list: &[(&'static str, Id)]) -> Id {
    let o = objc_autorelease(create(class(c)));
    for (k, v) in list {
        set(o, k, *v);
    }
    o
}

pub unsafe fn on_main(f: impl FnOnce() + Send + 'static) {
    on_queue(super::api("__dispatch_main_q").expect("the main queue"), f)
}

pub unsafe fn answer(b: Id, yes: bool, object: Id) {
    if b == 0 {
        return;
    }
    let b = _Block_copy(b);
    objc_retain(object);
    on_queue(super::net::global(), move || {
        call_block!(b, (i32, Id) -> (), yes as i32, object);
        objc_release(object);
        _Block_release(b);
    });
}

pub fn once(text: &'static str) {
    static SAID: Mutex<Vec<&'static str>> = Mutex::new(vec![]);
    let mut said = SAID.lock().unwrap();
    if !said.contains(&text) {
        said.push(text);
        eprintln!("yx: {text}");
    }
}

pub fn list(v: &mut HashMap<&'static str, usize>) {
    absent::constants(v);
    notes::constants(v);
}

pub fn register() {
    absent::register();
    notes::register();
    servers::register();
    web::register();
}
