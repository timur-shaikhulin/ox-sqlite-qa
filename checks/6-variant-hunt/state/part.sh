#!/usr/bin/env bash
# Variant hunt, lens "a setting or state is lost or differs after first use".
# Builds one program that does the same thing on the original SQLite (C API,
# the calls rusqlite makes) and on ox-rusqlite / ox-sqlite, and writes
# state.tsv: SAME|DIFF|FLAKY <TAB> case <TAB> original <TAB> ox
# info.txt: the same columns for what follows from the documented design
# (instances of their own: heap limits; memory an instance keeps), not judged.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
: "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_crate=$(realpath "$oxsrc/$OX_CRATE_DIR")
ox_rusqlite=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"

mkdir -p "$work/crate"
cp -r "$here/Cargo.toml" "$here/build.rs" "$here/src" "$work/crate/"
cat >>"$work/crate/Cargo.toml" <<EOT

[dependencies]
ox-sqlite = { path = "$ox_crate" }
ox-rusqlite = { path = "$ox_rusqlite", features = ["backup"] }
EOT
QA_ORIG_LIB_DIR="$root/build/orig" CARGO_TARGET_DIR="$work/target" \
  timeout 3600 cargo build --release --manifest-path "$work/crate/Cargo.toml"
bin="$work/target/release/state-diff"

mkdir -p "$work/run"
tsv="$RESULTS_DIR/state.tsv"
info="$RESULTS_DIR/info.txt"
: >"$tsv"
: >"$info"
# One process per case: an abort or a hang loses that case only, and the
# original's process-wide state starts fresh.
run_case() { # name output
  local rc=0
  timeout -k 10 600 "$bin" cases "$work/run" "$2" "$1" 2>"$RESULTS_DIR/case-$1.err" || rc=$?
  if [ "$rc" != 0 ]; then
    printf 'DIFF\t%s.harness_exit\t0\t%s\n' "$1" "$rc" >>"$2"
  fi
}
for c in memory hard_heap_limit busy_timeout_readback two_writers wal_checkpoint_waits \
  read_only shared_memory_uri backup deserialize_no_freeonclose; do
  run_case "$c" "$tsv"
done
run_case heap_limit_scope "$info"

# Child processes: many connections under a limit on the address space, and
# memory kept after a large statement. Both engines get the same limit.
child() { # side limit_kb mode arg
  local side=$1 limit=$2 mode=$3 arg=$4 out st=0
  # (no core dumps: an abort here is expected on a failed allocation)
  out=$( (ulimit -c 0; ulimit -v "$limit"; exec timeout -k 10 120 "$bin" "$mode" "$side" "$arg") 2>"$RESULTS_DIR/$mode-$side-$limit.err") || st=$?
  printf '%s exit=%s' "$(printf '%s\n' "$out" | tail -n 1)" "$st"
}
row() { # case orig1 ox orig2 [output]
  local v=DIFF
  if [ "$2" != "$4" ]; then v=FLAKY; elif [ "$2" = "$3" ]; then v=SAME; fi
  printf '%s\t%s\t%s\t%s\n' "$v" "$1" "$2" "$3" >>"${4:-$tsv}"
}
for limit in unlimited 16777216 8388608 4194304; do
  o1=$(child orig "$limit" many 100)
  x=$(child ox "$limit" many 100)
  o2=$(child orig "$limit" many 100)
  row "many_connections_ulimit_v_$limit" "$o1" "$x" "$o2"
done
o1=$(child orig unlimited rss 600000000)
x=$(child ox unlimited rss 600000000)
o2=$(child orig unlimited rss 600000000)
row rss_kept_after_large_statement "$o1" "$x" "$o2" "$info"

head -c 4000 "$RESULTS_DIR"/*.err || true
cat "$tsv"
echo "--- info (documented design, not judged)"
cat "$info"
exit 0
