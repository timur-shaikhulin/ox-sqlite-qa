use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=src/va_shim.c");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let obj = out_dir.join("va_shim.o");
    let lib = out_dir.join("libva_shim.a");
    let status = Command::new("gcc")
        .args(["-O2", "-c", "src/va_shim.c", "-o"])
        .arg(&obj)
        .status()
        .expect("run gcc");
    assert!(status.success(), "gcc failed");
    let status = Command::new("ar")
        .args(["rcs"])
        .arg(&lib)
        .arg(&obj)
        .status()
        .expect("run ar");
    assert!(status.success(), "ar failed");
    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=va_shim");
}
