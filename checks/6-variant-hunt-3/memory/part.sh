#!/usr/bin/env bash
# Third variant hunt, the allocator and the C runtime. Two probes:
#   probe/           SQLite's C API: one binary with both engines, the original
#                    linked from this repository's libsqlite3_orig.a
#   probe-rusqlite/  collation_needed: rusqlite 0.44.0 over that same library,
#                    and ox-rusqlite
# Everything is in memory, so no VFS and no file lock is involved. Each case
# runs in its own process and directory, twice on each engine.
# Writes to $RESULTS_DIR:
#   memory.tsv  SAME|DIFF|FLAKY <TAB> case <TAB> original <TAB> ox-sqlite
#   info.tsv    times that are shown, not judged
# Names that begin with control_ are expected to be SAME.
# Exit 1 when the original did not get through a case, or a build failed.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
: "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR"
RESULTS_DIR=$(cd "$RESULTS_DIR" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tsv="$RESULTS_DIR/memory.tsv"
info="$RESULTS_DIR/info.tsv"
: >"$tsv"
: >"$info"
ulimit -c 0

oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_crate=$(realpath "$oxsrc/$OX_CRATE_DIR")
ox_rusqlite=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"
mkdir -p "$work/lib"
cp "$root/build/orig/libsqlite3_orig.a" "$work/lib/libsqlite3.a"
broken=0

cp -r "$here/probe" "$work/probe"
printf '\n[dependencies]\nox-sqlite = { path = "%s" }\n' "$ox_crate" >>"$work/probe/Cargo.toml"
QA_ORIG_LIB_DIR="$root/build/orig" CARGO_TARGET_DIR="$work/target" \
  timeout -k 10 600 cargo build --release --manifest-path "$work/probe/Cargo.toml"
probe="$work/target/release/memory-probe"

cp -r "$here/probe-rusqlite" "$work/rusqlite-orig"
cp -r "$here/probe-rusqlite" "$work/rusqlite-ox"
echo 'rusqlite = { version = "=0.44.0", features = ["collation"] }' >>"$work/rusqlite-orig/Cargo.toml"
echo "rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\", features = [\"collation\"] }" >>"$work/rusqlite-ox/Cargo.toml"
SQLITE3_LIB_DIR="$work/lib" SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1 \
  RUSTFLAGS="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl" \
  CARGO_TARGET_DIR="$work/target-rusqlite-orig" \
  timeout -k 10 600 cargo build --release --manifest-path "$work/rusqlite-orig/Cargo.toml"
CARGO_TARGET_DIR="$work/target-rusqlite-ox" \
  timeout -k 10 600 cargo build --release --manifest-path "$work/rusqlite-ox/Cargo.toml"
collation_orig="$work/target-rusqlite-orig/release/collation-probe"
collation_ox="$work/target-rusqlite-ox/release/collation-probe"

# The oldest compiler the crate says it supports: its std has formulas of its
# own for some of the functions that newer ones take from the C library.
msrv=$(sed -n 's/^rust-version *= *"\([0-9.]*\)".*/\1/p' "$ox_crate/Cargo.toml" | head -n 1)
old_probe=""
if [ -n "$msrv" ] && timeout -k 10 300 rustup toolchain install "$msrv" --profile minimal --no-self-update; then
  cp -r "$work/probe" "$work/probe-old"
  rm -f "$work/probe-old/Cargo.lock"
  if RUSTUP_TOOLCHAIN="$msrv" CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS=fallback \
    QA_ORIG_LIB_DIR="$root/build/orig" CARGO_TARGET_DIR="$work/target-old" \
    timeout -k 10 600 cargo build --release --manifest-path "$work/probe-old/Cargo.toml"; then
    old_probe="$work/target-old/release/memory-probe"
  fi
fi

# go LIMIT_KIB|unlimited COMMAND...: its output in one line (tabs stay)
go() {
  local limit=$1 dir out why rc=0
  shift
  dir=$(mktemp -d "$work/run.XXXXXX")
  out=$(
    if [ "$limit" != unlimited ]; then ulimit -v "$limit" || exit 99; fi
    cd "$dir" && exec timeout -k 5 90 "$@" 2>"$dir/err"
  ) || rc=$?
  if [ "$rc" -ne 0 ]; then
    # (the panic's message is the line after "panicked at FILE")
    why=$(grep -m1 -A1 'panicked at' "$dir/err" | tail -n 1 || true)
    [ -n "$why" ] || why=$(tail -n 1 "$dir/err")
    out="exit=$rc $out $(printf '%s' "$why" | tr '\t' ' ' | cut -c1-300)"
    tail -n 3 "$dir/err" >&2 || true
  fi
  rm -rf "$dir"
  printf '%s' "$out" | tr '\n' ' '
}

report() { # CASE ORIG1 ORIG2 OX1 OX2
  local v o=$2 x=$4
  if [ "$2" != "$3" ] || [ "$4" != "$5" ]; then
    v=FLAKY
    [ "$2" = "$3" ] || o="$2 || $3"
    [ "$4" = "$5" ] || x="$4 || $5"
  elif [ "$2" = "$4" ]; then v=SAME
  else v=DIFF
  fi
  printf '%s\t%s\t%s\t%s\n' "$v" "$1" "$o" "$x" | tee -a "$tsv"
  # the original must get through every case: otherwise the case is wrong
  case "$2$3" in *exit=*) echo "the original did not finish the case $1"; broken=1 ;; esac
}

api() { # NAME BIN CASE
  report "$1" "$(go unlimited "$2" orig "$3")" "$(go unlimited "$2" orig "$3")" \
    "$(go unlimited "$2" ox "$3")" "$(go unlimited "$2" ox "$3")"
}

free -m || true
for c in version realloc_contents random_blocks malloc_limits \
  shrink_large_block_near_4gib control_shrink_large_block_with_room \
  freed_small_blocks_then_one_large freed_small_blocks_then_other_size \
  control_freed_small_blocks_then_same_size \
  full_memory_fts3_prefix_query full_memory_statements instances_in_turn; do
  api "$c" "$probe" "$c"
done
api asinh_acosh_current_rustc "$probe" asinh_acosh
if [ -n "$old_probe" ]; then
  api asinh_acosh_oldest_rustc "$old_probe" asinh_acosh
else
  echo "no probe built with rustc '$msrv': asinh_acosh_oldest_rustc did not run"
  broken=1
fi
rustc -V | sed 's/^/current compiler\t/' >>"$info"
printf 'oldest compiler\t%s\n' "$msrv" >>"$info"

# The callback adds the collation, with and without a limit of 1 GiB.
result() { printf '%s' "$1" | cut -f1; }
registers() { # NAME CASE LIMIT
  report "$1" "$(result "$(go "$3" "$collation_orig" "$2" 1)")" "$(result "$(go "$3" "$collation_orig" "$2" 1)")" \
    "$(result "$(go "$3" "$collation_ox" "$2" 1)")" "$(result "$(go "$3" "$collation_ox" "$2" 1)")"
}
registers control_collation_needed_300mb_no_limit collation_needed_registers_300mb unlimited
registers collation_needed_300mb_limit_1gib collation_needed_registers_300mb 1048576
registers collation_needed_420mb_limit_1gib collation_needed_registers_420mb 1048576

# Time per call. DIFF when ox-sqlite is over 3 times slower in both pairs;
# FLAKY when the pairs disagree or the original needed under 50 ms in all.
slow() { # ORIG_RUN OX_RUN -> yes, no or short
  awk -v a="$(printf '%s' "$1" | cut -f2)" -v n="$(printf '%s' "$1" | cut -f3)" -v b="$(printf '%s' "$2" | cut -f2)" \
    'BEGIN { if (a * n < 50000000) print "short"; else if (b > 3 * a) print "yes"; else print "no" }'
}
show_time() { printf '%s' "$1" | awk -F'\t' '{ if (NF < 3) printf "%s", $0; else printf "%s %.1f us each (%d calls)", $1, $2 / 1000, $3 }'; }
timed() { # CASE N judged|info
  local o1 o2 x1 x2 s1 s2 v
  o1=$(go unlimited "$collation_orig" "$1" "$2") x1=$(go unlimited "$collation_ox" "$1" "$2")
  o2=$(go unlimited "$collation_orig" "$1" "$2") x2=$(go unlimited "$collation_ox" "$1" "$2")
  if [ "$3" = info ]; then
    printf '%s\t%s, %s\t%s, %s\n' "$1" "$(show_time "$o1")" "$(show_time "$o2")" "$(show_time "$x1")" "$(show_time "$x2")" | tee -a "$info"
    return
  fi
  s1=$(slow "$o1" "$x1") s2=$(slow "$o2" "$x2")
  if [ "$(result "$o1")" != "$(result "$o2")" ] || [ "$(result "$x1")" != "$(result "$x2")" ]; then v=FLAKY
  elif [ "$(result "$o1")" != "$(result "$x1")" ]; then v=DIFF
  elif [ "$s1" = short ] || [ "$s1" != "$s2" ]; then v=FLAKY
  elif [ "$s1" = yes ]; then v=DIFF
  else v=SAME
  fi
  printf '%s\t%s\t%s, %s\t%s, %s\n' "$v" "$1" "$(show_time "$o1")" "$(show_time "$o2")" "$(show_time "$x1")" "$(show_time "$x2")" | tee -a "$tsv"
  case "$o1$o2" in *exit=*) echo "the original did not finish the case $1"; broken=1 ;; esac
}
timed collation_needed_empty_db_speed 100000 judged
timed collation_needed_100mb_db_speed 100000 judged
timed no_callback_100mb_db_speed 100000 info
echo "--- info (not judged)"
cat "$info"
exit $broken
