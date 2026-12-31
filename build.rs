use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rustc-check-cfg=cfg(yx_blood_raster)");
    let target = env::var("TARGET").expect("Cargo provides TARGET");
    if !matches!(
        target.as_str(),
        "x86_64-unknown-linux-gnu" | "aarch64-unknown-linux-gnu"
    ) {
        return;
    }
    println!("cargo:rerun-if-env-changed=BLOOD");
    println!("cargo:rerun-if-env-changed=BLOOD_CC");
    println!("cargo:rerun-if-env-changed=BLOOD_CACHE_DIR");
    println!("cargo:rerun-if-changed=blood/raster");
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo provides OUT_DIR"));
    let package = output.join("blood-raster");
    fs::create_dir_all(&package).expect("create the Blood build directory");
    for name in ["package.blood", "coverage.blood"] {
        fs::copy(PathBuf::from("blood/raster").join(name), package.join(name))
            .expect("stage the Blood raster source");
    }

    let compiler = env::var_os("BLOOD").unwrap_or_else(|| "blood".into());
    let version = Command::new(&compiler)
        .arg("--version")
        .output()
        .expect("run Blood 0.0.28 from PATH or an absolute BLOOD path");
    assert!(
        version.status.success() && version.stdout.starts_with(b"blood 0.0.28 "),
        "The Linux build requires Blood 0.0.28"
    );
    let mut command = Command::new(compiler);
    let status = command
        .current_dir(&package)
        .env("BLOOD_CPU", "generic")
        .env("BLOOD_TOOLCHAIN", "local")
        .args([
            "build",
            "yx_raster",
            "--release",
            "--offline",
            "--emit",
            "staticlib",
            "--rt-prefix",
            "yx_blood_rt",
            "--target",
            &target,
            "-o",
        ])
        .arg(output.join("libyx_blood.a"))
        .status()
        .expect("run Blood 0.0.28 from PATH or an absolute BLOOD path");
    assert!(status.success(), "The Blood raster library did not build");
    println!("cargo:rustc-link-search=native={}", output.display());
    println!("cargo:rustc-link-lib=static=yx_blood");
    println!("cargo:rustc-cfg=yx_blood_raster");
}
