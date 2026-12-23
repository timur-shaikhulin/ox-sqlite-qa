fn main() {
    println!("cargo:rerun-if-env-changed=QA_ORIG_LIB_DIR");
    let dir = std::env::var("QA_ORIG_LIB_DIR")
        .expect("QA_ORIG_LIB_DIR must be set to directory containing libsqlite3_orig.a");
    println!("cargo:rustc-link-search=native={dir}");
    println!("cargo:rustc-link-lib=static=sqlite3_orig");
    println!("cargo:rustc-link-lib=pthread");
    println!("cargo:rustc-link-lib=dl");
    println!("cargo:rustc-link-lib=m");
}
