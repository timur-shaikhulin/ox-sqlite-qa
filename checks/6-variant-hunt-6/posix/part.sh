#!/usr/bin/env bash
# Builds three binaries from probe/:
#   orig     - rusqlite 0.44.0 linked against libsqlite3_orig.a
#   ox       - ox-rusqlite (default features: 0.2.28/0.2.29 folder locking)
#   ox_locks - ox-rusqlite with features = ["byte_range_locks"]
#
# Runs Group 1 (brl_*) comparing orig vs ox_locks, and Group 2 (fld_*)
# comparing orig vs ox, each case twice in its own fresh directory.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
: "${ORIG_SQLITE3:?}" "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR"
RESULTS_DIR=$(cd "$RESULTS_DIR" && pwd)
work=$(mktemp -d)
trap 'chmod -R u+rwX "$work" 2>/dev/null || true; rm -rf "$work"' EXIT
tsv="$RESULTS_DIR/posix.tsv"
: >"$tsv"

export OX_SQLITE_REPO=${OX_SQLITE_REPO:-timur-shaikhulin/ox-sqlite}
oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_rusqlite=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"
mkdir -p "$work/lib" "$work/run" "$work/out"
cp "$root/build/orig/libsqlite3_orig.a" "$work/lib/libsqlite3.a"
export SQLITE3_LIB_DIR="$work/lib" SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1

declare -A dep flags
dep[orig]='rusqlite = { version = "=0.44.0" }'
dep[ox]="rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\" }"
dep[ox_locks]="rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\", features = [\"byte_range_locks\"] }"
flags[orig]="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl"
flags[ox]=""
flags[ox_locks]=""

for e in orig ox ox_locks; do
  cp -r "$here/probe" "$work/probe-$e"
  echo "${dep[$e]}" >>"$work/probe-$e/Cargo.toml"
done

build() { # ENGINE
  RUSTFLAGS="${flags[$1]}" CARGO_TARGET_DIR="$work/target-$1" \
    timeout -k 10 900 cargo build --release --bin vh6-posix-probe --manifest-path "$work/probe-$1/Cargo.toml"
}

build orig &
b1=$!
build ox &
b2=$!
build ox_locks
wait "$b1" "$b2"

orig_bin="$work/target-orig/release/vh6-posix-probe"
ox_bin="$work/target-ox/release/vh6-posix-probe"
ox_locks_bin="$work/target-ox_locks/release/vh6-posix-probe"

run() { # ENGINE CASE TAG
  local dir="$work/run/$2-$3" out rc=0
  local other_ox="$ox_bin" other_locks="$ox_locks_bin"
  [ "$1" != orig ] || { other_ox="$orig_bin"; other_locks="$orig_bin"; }
  mkdir -p "$dir"
  (
    unset SQLITE_TMPDIR TMPDIR TZ
    umask 022
    ORIG_BIN="$orig_bin" OX_BIN="$other_ox" OX_LOCKS_BIN="$other_locks" \
      ENGINE_MODE="$1" \
      timeout -k 5 120 "$work/target-$1/release/vh6-posix-probe" "$2" "$dir" >"$dir.out" 2>"$dir.err"
  ) || rc=$?
  out=$(cat "$dir.out")
  [ "$rc" = 0 ] || out="exit=$rc $out $(grep -m1 -A1 'panicked at' "$dir.err" | tail -n 1 || true)"
  if [ -s "$dir.err" ]; then
    head -c 1500 "$dir.err" | sed "s/^/$2 $3: /" >&2
  fi
  out=${out//"$dir"/DIR}
  chmod -R u+rwX "$dir" 2>/dev/null || true
  rm -rf "$dir"
  printf '%s' "$out" | tr '\t\n' '  '
}

one() { # TARGET_OX_ENGINE CASE
  local eng=$1 c=$2 v o x o1 o2 x1 x2
  o1=$(run orig "$c" o1)
  x1=$(run "$eng" "$c" x1)
  o2=$(run orig "$c" o2)
  x2=$(run "$eng" "$c" x2)
  o=$o1 x=$x1
  if [ "$o1" != "$o2" ] || [ "$x1" != "$x2" ]; then
    v=FLAKY
    [ "$o1" = "$o2" ] || o="$o1 || $o2"
    [ "$x1" = "$x2" ] || x="$x1 || $x2"
  elif [ "$o1" = "$x1" ]; then v=SAME
  else v=DIFF
  fi
  printf '%s\t%s\t%s\t%s\n' "$v" "$c" "$o" "$x" >"$work/out/$c"
}

all_cases=$("$orig_bin" --list)
ox_cases=$("$ox_bin" --list)
if [ "$all_cases" != "$ox_cases" ]; then
  echo "case list mismatch between orig and ox" >&2
  exit 1
fi

ran=()
for c in $all_cases; do
  if [ -n "${ONLY_RE:-}" ] && ! [[ "$c" =~ $ONLY_RE ]]; then continue; fi
  ran+=("$c")
  while [ "$(jobs -rp | wc -l)" -ge 4 ]; do wait -n || true; done
  if [[ "$c" == brl_* ]]; then
    one ox_locks "$c" &
  else
    one ox "$c" &
  fi
done
wait

broken=0
for c in "${ran[@]}"; do
  if [ ! -s "$work/out/$c" ]; then
    echo "no result of the case $c"
    broken=1
    continue
  fi
  tee -a "$tsv" <"$work/out/$c"
  case $(cut -f3 "$work/out/$c") in
    *exit=* | *"no answer"* | *"setup "* | *"setup:"* | *panicked*)
      echo "the original did not finish the case $c"
      broken=1
      ;;
  esac
done
exit $broken
