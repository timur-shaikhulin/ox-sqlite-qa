fn main() {
    println!("cargo:rerun-if-env-changed=QA_ORIG_LIB_DIR");
    if std::env::var_os("CARGO_FEATURE_ORIG").is_some() {
        let dir = std::env::var("QA_ORIG_LIB_DIR")
            .expect("QA_ORIG_LIB_DIR must be set when building with --features orig");
        println!("cargo:rustc-link-search=native={dir}");
        println!("cargo:rustc-link-lib=static=sqlite3_orig");
        println!("cargo:rerun-if-changed={dir}/libsqlite3_orig.a");
        println!("cargo:rustc-link-lib=pthread");
        println!("cargo:rustc-link-lib=dl");
        println!("cargo:rustc-link-lib=m");
    }
}
