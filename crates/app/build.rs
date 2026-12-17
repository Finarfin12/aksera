use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=aksera.rc");
    println!("cargo:rerun-if-changed=../../assets/branding/aksera.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let rc_path = manifest_dir.join("aksera.rc");
    let ico_path = manifest_dir.join("../../assets/branding/aksera.ico");
    if !rc_path.exists() || !ico_path.exists() {
        panic!("Missing Aksera icon resource files: {:?} / {:?}", rc_path, ico_path);
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let obj_path = out_dir.join("aksera_icon.o");

    let windres = [
        PathBuf::from("windres"),
        PathBuf::from(r"C:\vektora-tools\mingw64\bin\windres.exe"),
    ]
    .into_iter()
    .find(|candidate| {
        if candidate.is_absolute() {
            candidate.exists()
        } else {
            Command::new(candidate)
                .arg("--version")
                .output()
                .is_ok()
        }
    })
    .expect("windres not found; required to embed aksera.ico into aksera.exe");

    let status = Command::new(&windres)
        .args(["-i"])
        .arg(&rc_path)
        .args(["-o"])
        .arg(&obj_path)
        .args(["-O", "coff"])
        .status()
        .expect("Failed to run windres");

    if !status.success() {
        panic!("windres failed with status: {status}");
    }

    println!("cargo:rustc-link-arg-bin=aksera={}", obj_path.display());
}
