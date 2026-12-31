#![allow(dead_code)]

#[path = "../../../src/mac/air/mod.rs"]
mod air;
mod compare;
mod interp;

use std::collections::BTreeMap;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(|s| s.as_str()) {
        Some("check") => check(&a[1..]),
        Some("time") => time(&a[1..]),
        Some("compare") => compare(&a[1..]),
        _ => eprintln!("airtest check OUT [uniform] files…"),
    }
}

fn check(a: &[String]) {
    let uniform = a[1] == "uniform";
    let files = &a[1 + uniform as usize..];
    let mut bad: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let (mut good, mut words) = (0, 0);
    let mut times = vec![];
    for f in files {
        let name = std::path::Path::new(f)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .to_string();
        let d = std::fs::read(f).unwrap();
        let t = std::time::Instant::now();
        let r = std::panic::catch_unwind(|| {
            let l = air::open(&d)?;
            let mut v = vec![];
            for (n, s) in l.names() {
                v.push(l.translate(
                    &n,
                    &air::Options {
                        uniform,
                        push_base: if s == air::Stage::Fragment { 96 } else { 0 },
                        ..Default::default()
                    },
                )?);
            }
            Ok::<_, String>(v)
        })
        .unwrap_or(Err("panic".into()));
        times.push((t.elapsed(), name.clone()));
        match r {
            Ok(l) => {
                for x in l {
                    good += 1;
                    words += x.spirv.len();
                    if a[0] != "-" {
                        let b: Vec<u8> = x.spirv.iter().flat_map(|w| w.to_le_bytes()).collect();
                        std::fs::write(format!("{}/{name}.spv", a[0]), b).unwrap();
                    }
                }
            }
            Err(e) => bad.entry(e).or_default().push(name),
        }
    }
    times.sort();
    let sum: std::time::Duration = times.iter().map(|t| t.0).sum();
    if let Some(l) = times.last() {
        println!(
            "good {good}, bad {}, {words} words, {sum:?} in all, middle {:?}, slowest {:?} ({})",
            bad.values().map(|v| v.len()).sum::<usize>(),
            times[times.len() / 2].0,
            l.0,
            l.1
        );
    }
    for (e, v) in bad {
        println!("{} x {e}: {}", v.len(), v[..v.len().min(400)].join(" "));
    }
}

fn compare(a: &[String]) {
    let uniform = a[1] == "uniform";
    let mut g = compare::Gpu::new(&a[0]);
    let mut n = BTreeMap::<String, Vec<String>>::new();
    let (mut same, mut numbers, mut unsure) = (0, 0, 0);
    for f in &a[1 + uniform as usize..] {
        let name = std::path::Path::new(f)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .to_string();
        let l = air::open(&std::fs::read(f).unwrap()).unwrap();
        for (e, s) in l.names() {
            for seed in 1..=if s == air::Stage::Compute { 4 } else { 2 } {
                match g.compare(&l, &e, s, uniform, seed) {
                    Ok(compare::Res::Same(k, u)) => {
                        same += 1;
                        numbers += k;
                        unsure += u;
                        if u > k {
                            println!("SHAKY {name}/{seed} {u} of {}", u + k);
                        }
                    }
                    Ok(compare::Res::Skip(w)) => n
                        .entry(format!("skipped: {w}"))
                        .or_default()
                        .push(name.clone()),
                    Ok(compare::Res::Differs(a, b, u, w)) => {
                        unsure += u;
                        println!("DIFF {name}/{seed} {b} of {}: {w}", a + b);
                        n.entry("differs".into()).or_default().push(name.clone());
                    }
                    Err(e) => n
                        .entry(format!("error: {e}"))
                        .or_default()
                        .push(name.clone()),
                }
            }
        }
    }
    println!("same {same} ({numbers} numbers), unsure {unsure}");
    for (k, v) in n {
        println!("{} x {k}: {}", v.len(), v[..v.len().min(400)].join(" "));
    }
}

fn time(a: &[String]) {
    let mut g = compare::Gpu::new(&a[0]);
    let mut q = vec![];
    for f in &a[1..] {
        let name = std::path::Path::new(f)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .to_string();
        let l = air::open(&std::fs::read(f).unwrap()).unwrap();
        let (e, s) = l.names()[0].clone();
        if s != air::Stage::Fragment {
            continue;
        }
        let mut t = [0.0; 2];
        for u in 0..2 {
            g.time = Some(0.0);
            if let Ok(compare::Res::Same(..)) = g.compare(&l, &e, s, u == 1, 2) {
                t[u] = g.time.unwrap() / 1e6;
            }
        }
        if t[0] > 0.0 && t[1] > 0.0 {
            println!(
                "{name} address {:.3} ms, uniform {:.3} ms, {:.2}",
                t[0],
                t[1],
                t[1] / t[0]
            );
            q.push(t);
        }
    }
    let s = |k: usize| q.iter().map(|t| t[k]).sum::<f64>();
    println!(
        "{} shaders: address {:.2} ms, uniform {:.2} ms",
        q.len(),
        s(0),
        s(1)
    );
}
