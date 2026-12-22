#!/usr/bin/env bash
# Variant hunt 2, speed of everyday rusqlite calls: the same release-built
# probe over rusqlite (original SQLite) and over ox-rusqlite.
# The probe times only the measured section: best of 5 rounds per process,
# two processes per engine, taking turns.
# Writes $RESULTS_DIR/speed.tsv: verdict, case, original, ox-sqlite.
#   DIFF   the result or the error differs, or ox-sqlite is over 3x slower in
#          both pairs of processes
#   FLAKY  the two processes of an engine, or the two time verdicts, disagree,
#          or the original needed less than 50 ms (too short to judge)
# Exit 1 when the original did not get through a case: the case proves nothing,
# whatever its verdict (two equal failures would read SAME).
# info.txt: times that are only shown, not judged.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
: "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR"
RESULTS_DIR=$(cd "$RESULTS_DIR" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tsv=$RESULTS_DIR/speed.tsv
info=$RESULTS_DIR/info.txt
: >"$tsv"
: >"$info"

oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_rusqlite=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"
mkdir -p "$work/lib"
cp "$root/build/orig/libsqlite3_orig.a" "$work/lib/libsqlite3.a"

cp -r "$here/probe" "$work/probe-orig"
cp -r "$here/probe" "$work/probe-ox"
echo 'rusqlite = "=0.37.0"' >>"$work/probe-orig/Cargo.toml"
echo "rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\" }" >>"$work/probe-ox/Cargo.toml"

SQLITE3_LIB_DIR="$work/lib" SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1 \
  RUSTFLAGS="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl" \
  CARGO_TARGET_DIR="$work/target-orig" \
  timeout -k 10 600 cargo build --release --features original --manifest-path "$work/probe-orig/Cargo.toml"
CARGO_TARGET_DIR="$work/target-ox" \
  timeout -k 10 900 cargo build --release --manifest-path "$work/probe-ox/Cargo.toml"
orig="$work/target-orig/release/speed-probe"
ox="$work/target-ox/release/speed-probe"

rounds=5
budget=20 # seconds after which a process starts no new round
limit=120 # seconds after which a process is stopped

run() { # BIN CASE N ROUNDS -> RESULT <TAB> MICROSECONDS <TAB> ROUNDS DONE
  local out rc=0
  out=$(ulimit -c 0; timeout -k 5 "$limit" "$1" "$2" "$3" "$4" "$budget" 2>"$work/err") || rc=$?
  if [ "$rc" -eq 124 ] || [ "$rc" -eq 137 ]; then
    out=$(printf 'exit=%s, stopped after %s s or killed\t-\t0' "$rc" "$limit")
  elif [ "$rc" -ne 0 ]; then
    out=$(printf 'exit=%s %s\t-\t0' "$rc" "$(grep -m1 -A1 'panicked at' "$work/err" | tr '\t\n' '  ' || true)")
  fi
  printf '%s' "$out"
}
field() { printf '%s' "$1" | cut -f"$2"; }
ms() { # RUN -> "12.3 ms", or "no time"
  local us done_
  us=$(field "$1" 2) done_=$(field "$1" 3)
  if [ "$us" = - ]; then printf 'no time'; return; fi
  awk -v u="$us" -v d="$done_" 'BEGIN { printf "%.1f ms (best of %d)", u / 1000, d }'
}
ratio() { # ORIG_RUN OX_RUN -> "2.10x"
  awk -v a="$(field "$1" 2)" -v b="$(field "$2" 2)" \
    'BEGIN { if (a == "-" || b == "-" || a + 0 == 0) printf "no ratio"; else printf "%.2fx", b / a }'
}
slow() { # ORIG_RUN OX_RUN -> yes, no or short
  awk -v a="$(field "$1" 2)" -v b="$(field "$2" 2)" \
    'BEGIN { if (a == "-" || b == "-" || a < 50000) print "short"; else if (b > 3 * a) print "yes"; else print "no" }'
}
results() { # RUN1 RUN2 -> RESULT, or both when they differ
  local a b
  a=$(field "$1" 1) b=$(field "$2" 1)
  if [ "$a" = "$b" ]; then printf '%s' "$a"; else printf '%s || %s' "$a" "$b"; fi
}
broken=0
must_work() { # CASE RUN...: the original's runs
  local c=$1 r
  shift
  for r in "$@"; do
    case "$(field "$r" 1)" in
      '' | *exit=* | *'err('* | *'rounds differ'*) echo "the original did not finish the case $c"; broken=1 ;;
    esac
  done
}
line() { printf '%s\t%s\t%s\t%s\n' "$@" | tee -a "$tsv"; }

# Result only, no time.
plain() { # CASE N
  local o1 o2 x1 x2 ro rx v
  o1=$(run "$orig" "$1" "$2" 1) x1=$(run "$ox" "$1" "$2" 1)
  o2=$(run "$orig" "$1" "$2" 1) x2=$(run "$ox" "$1" "$2" 1)
  ro=$(results "$o1" "$o2") rx=$(results "$x1" "$x2")
  if [ "$(field "$o1" 1)" != "$(field "$o2" 1)" ] || [ "$(field "$x1" 1)" != "$(field "$x2" 1)" ]; then v=FLAKY
  elif [ "$ro" = "$rx" ]; then v=SAME
  else v=DIFF
  fi
  line "$v" "$1" "$ro" "$rx"
  must_work "$1" "$o1" "$o2"
}

# The size starts at N and doubles, on the original alone, until the original
# needs at least 80 ms, so that it stays above 50 ms in the judged runs.
timed() { # CASE N
  local c=$1 n=$2 k o1 o2 x1 x2 ro rx s1 s2 v us
  for k in 1 2 3 4 5; do
    us=$(field "$(run "$orig" "$c" "$n" 2)" 2)
    if [ "$us" = - ] || [ "$us" -ge 80000 ]; then break; fi
    n=$((n * 2))
  done
  o1=$(run "$orig" "$c" "$n" "$rounds") x1=$(run "$ox" "$c" "$n" "$rounds")
  o2=$(run "$orig" "$c" "$n" "$rounds") x2=$(run "$ox" "$c" "$n" "$rounds")
  ro=$(results "$o1" "$o2") rx=$(results "$x1" "$x2")
  s1=$(slow "$o1" "$x1") s2=$(slow "$o2" "$x2")
  if [ "$(field "$o1" 1)" != "$(field "$o2" 1)" ] || [ "$(field "$x1" 1)" != "$(field "$x2" 1)" ]; then v=FLAKY
  elif [ "$ro" != "$rx" ]; then v=DIFF
  elif [ "$s1" = short ] || [ "$s1" != "$s2" ]; then v=FLAKY
  elif [ "$s1" = yes ]; then v=DIFF
  else v=SAME
  fi
  line "$v" "$c" "$ro; n=$n; $(ms "$o1"), $(ms "$o2")" \
    "$rx; n=$n; $(ms "$x1"), $(ms "$x2"); ratio $(ratio "$o1" "$x1"), $(ratio "$o2" "$x2")"
  must_work "$c" "$o1" "$o2"
  size=$n
}

plain version 1
plain batch_script_20mb 500
timed batch_tail 30000
# The same script in a C loop that never copies the text: how much of the
# original's time above is rusqlite's own calling style. Not judged.
c=$(run "$orig" batch_c_loop "$size" "$rounds")
printf 'batch_c_loop\t%s; n=%s; %s\t(original only)\n' "$(field "$c" 1)" "$size" "$(ms "$c")" | tee -a "$info"
timed named_bind 50000
timed named_bind_control_positional 50000
timed interrupt_handle 200000
timed interrupt_handle_control_none 200000
timed prepare_cached_wide 200000
timed prepare_cached_control_one_column 200000
exit $broken
