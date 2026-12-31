use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::{mpsc, Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, Instant};
use std::{fs, thread};

thread_local! {
    static T: std::cell::Cell<u32> = const { std::cell::Cell::new(1) };
}

fn main() {
    println!(
        "hello from {} / {}",
        std::env::consts::OS,
        std::env::args().nth(1).unwrap_or_default()
    );
    let mut m = HashMap::new();
    for i in 0..1000u64 {
        m.insert(i, i * i);
    }
    println!("map {}", m.values().sum::<u64>());
    let n = Arc::new((Mutex::new(0u32), Condvar::new()));
    let rw = Arc::new(RwLock::new(0));
    let hs: Vec<_> = (0..8)
        .map(|i| {
            let (n, rw) = (n.clone(), rw.clone());
            thread::spawn(move || {
                T.set(i);
                for _ in 0..1000 {
                    *n.0.lock().unwrap() += 1;
                    *rw.write().unwrap() += 1;
                }
                n.1.notify_all();
                T.get()
            })
        })
        .collect();
    {
        let mut g = n.0.lock().unwrap();
        while *g < 8000 {
            g = n.1.wait(g).unwrap();
        }
    }
    let s: u32 = hs.into_iter().map(|h| h.join().unwrap()).sum();
    println!(
        "threads {} {} {} {}",
        s,
        *n.0.lock().unwrap(),
        *rw.read().unwrap(),
        T.get()
    );
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for i in 0..5 {
            tx.send(i).unwrap();
            thread::sleep(Duration::from_millis(2));
        }
    });
    println!("channel {:?}", rx.iter().collect::<Vec<i32>>());
    let d = std::env::temp_dir().join("yx_rt_test");
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(d.join("a/b")).unwrap();
    fs::File::create(d.join("a/x.txt"))
        .unwrap()
        .write_all("grüße".as_bytes())
        .unwrap();
    fs::rename(d.join("a/x.txt"), d.join("y.txt")).unwrap();
    let mut t = String::new();
    fs::File::open(d.join("y.txt"))
        .unwrap()
        .read_to_string(&mut t)
        .unwrap();
    let mut l: Vec<_> = fs::read_dir(&d)
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            format!(
                "{}:{}",
                e.file_name().to_string_lossy(),
                e.metadata().unwrap().is_dir()
            )
        })
        .collect();
    l.sort();
    println!(
        "fs {} {:?} {} {:?}",
        t,
        l,
        fs::metadata(d.join("y.txt")).unwrap().len(),
        fs::File::open(d.join("nope")).unwrap_err().kind()
    );
    fs::remove_dir_all(&d).unwrap();
    println!("gone {}", !d.exists());
    let i = Instant::now();
    thread::sleep(Duration::from_millis(25));
    println!(
        "time {}",
        i.elapsed().as_millis() >= 25
            && std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs()
                > 1_700_000_000
    );
    let r = std::panic::catch_unwind(|| {
        let v: Vec<i32> = vec![];
        v[std::hint::black_box(3)]
    });
    println!("panic caught {}", r.is_err());
    std::process::exit(3);
}
