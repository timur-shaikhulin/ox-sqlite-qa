#!/usr/bin/env bash
# patch_ox.sh SRC DEST: a scratch copy of ox-sqlite's checkout in which the Nth allocation can be
# made to fail. It has no public way for that (sqlite3_config takes no allocator from Rust). The
# place is the one that SQLITE_CONFIG_MALLOC changes in C: the malloc() and realloc() below
# sqlite3MemMalloc and sqlite3MemRealloc. Nothing else of the engine is changed.
set -euo pipefail
cp -r "$1" "$2"
crate=$2/crates/ox-sqlite
one() { # OLD NEW: exactly one place in the whole engine
  local files
  files=$(grep -rlF -- "$1" "$crate/src/engine") || { echo "patch_ox: no '$1'"; exit 1; }
  [ "$(grep -rhoF -- "$1" "$crate/src/engine" | wc -l)" = 1 ] || { echo "patch_ox: '$1' is there more than once"; exit 1; }
  sed -i "s/$1/$2/" "$files"
  echo "patched $(basename "$files"): $1 -> $2"
}
one 'crt::c::malloc(' 'crt::c::nth_malloc('
one 'crt::c::realloc(' 'crt::c::nth_realloc('
cat >>"$crate/src/crt/c.rs" <<'EOT'

pub fn nth_malloc(mem: &mut [u8], m: &mut Core, n: u64) -> Ptr {
    if crate::nth_fault::fails() { Ptr::NULL } else { malloc(mem, m, n) }
}
pub fn nth_realloc(mem: &mut [u8], m: &mut Core, p: Ptr, n: u64) -> Ptr {
    if crate::nth_fault::fails() { Ptr::NULL } else { realloc(mem, m, p, n) }
}
EOT
cat >>"$crate/src/lib.rs" <<'EOT'

#[doc(hidden)]
#[allow(missing_docs)]
pub mod nth_fault {
    use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};
    static ARMED: AtomicBool = AtomicBool::new(false);
    static STAY: AtomicBool = AtomicBool::new(false);
    static AT: AtomicI64 = AtomicI64::new(0);
    static COUNT: AtomicI64 = AtomicI64::new(0);
    static FIRED: AtomicI64 = AtomicI64::new(0);
    pub fn arm(n: i64, stay: bool) {
        AT.store(n, Relaxed);
        STAY.store(stay, Relaxed);
        COUNT.store(0, Relaxed);
        FIRED.store(0, Relaxed);
        ARMED.store(true, Relaxed);
    }
    pub fn disarm() { ARMED.store(false, Relaxed) }
    pub fn count() -> i64 { COUNT.load(Relaxed) }
    pub fn fired() -> i64 { FIRED.load(Relaxed) }
    pub(crate) fn fails() -> bool {
        if !ARMED.load(Relaxed) { return false; }
        let n = COUNT.fetch_add(1, Relaxed) + 1;
        let hit = n == AT.load(Relaxed) || (STAY.load(Relaxed) && n > AT.load(Relaxed));
        if hit { FIRED.fetch_add(1, Relaxed); }
        hit
    }
}
EOT
