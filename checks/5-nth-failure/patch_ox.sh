#!/usr/bin/env bash
# patch_ox.sh SRC DEST [plants]: a scratch copy of ox-sqlite's checkout in which the Nth allocation can be
# made to fail. It has no public way for that (sqlite3_config takes no allocator from Rust). The
# place is the one that SQLITE_CONFIG_MALLOC changes in C: the malloc() and realloc() below
# sqlite3MemMalloc and sqlite3MemRealloc. Nothing else of the engine is changed, but with `plants`:
# two bugs that the self-test switches on, to see that the check finds them.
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

[ "${3:-}" = plants ] || exit 0
python3 -I - "$crate/src/engine" <<'EOT'
import glob, sys
def one(fn, old, new):
    """`old`, which is once in the body of the function `fn`"""
    hits = [(p, t) for p in glob.glob(sys.argv[1] + "/**/*.rs", recursive=True) for t in [open(p).read()] if f"pub fn {fn}(" in t]
    assert len(hits) == 1, (fn, len(hits))
    path, text = hits[0]
    start = text.index(f"pub fn {fn}("); end = text.index("\n}\n", start)
    body = text[start:end]
    assert body.count(old) == 1, (fn, old, body.count(old))
    open(path, "w").write(text[:start] + body.replace(old, new) + text[end:])
    print("planted in", fn)
w = "call::u32_Ptr_Ptr_u32_u64(mem, rt, xWrite, id, aData, pageSize_4 as u32, pageSize_4.wrapping_mul(pgno.wrapping_sub(1) as u64))"
one("pager_playback_one_page", "rc = " + w, "rc = if crate::nth_plant::leaves_out() { 0 } else { " + w + " }")
for s in ("xSync, id_5, syncFlags as u32)", "xSync_2, id_7, flags)"):
    one("syncJournal", "call::u32_Ptr_u32(mem, rt, " + s, "crate::nth_plant::hides(call::u32_Ptr_u32(mem, rt, " + s + ")")
EOT
cat >>"$crate/src/lib.rs" <<'EOT'

#[doc(hidden)]
#[allow(missing_docs)]
pub mod nth_plant {
    use std::sync::atomic::{AtomicI64, Ordering::Relaxed};
    static ON: AtomicI64 = AtomicI64::new(0);
    static PAGES: AtomicI64 = AtomicI64::new(0);
    pub fn set(n: i64) { ON.store(n, Relaxed) }
    /// 1: of the pages that a rollback writes back, each fifth is left out
    pub(crate) fn leaves_out() -> bool { ON.load(Relaxed) == 1 && PAGES.fetch_add(1, Relaxed) % 5 == 4 }
    /// 2: the sync of the journal failed, and that is not told
    pub(crate) fn hides(rc: u32) -> u32 { if ON.load(Relaxed) == 2 { 0 } else { rc } }
}
EOT
