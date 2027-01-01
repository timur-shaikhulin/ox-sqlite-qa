fn main() {
    for v in ["QA_ORIG_LIB_DIR", "QA_SHIM_DIR"] {
        println!("cargo:rerun-if-env-changed={v}");
        println!("cargo:rustc-link-search=native={}", std::env::var(v).expect(v));
    }
    println!("cargo:rustc-link-lib=static=sqlite3_orig");
    println!("cargo:rustc-link-lib=static=nthshim");
    println!("cargo:rustc-link-lib=pthread");
    println!("cargo:rustc-link-lib=dl");
    println!("cargo:rustc-link-lib=m");
}
