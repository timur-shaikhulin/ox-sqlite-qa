#!/usr/bin/env bash
# Run one SQL scenario on the original sqlite3 shell and on the ox-sqlite shell,
# each in a fresh folder, and compare everything observable.
#
# Usage: diff_run.sh SCENARIO.sql [SEED.db]
# Env:   ORIG_SQLITE3, OX_SQLITE3   paths to the two shells (required)
#        TIMEOUT      seconds per run (default 60)
#        PERF_RATIO   slowdown that counts as a finding (default 3)
#        PERF_MIN_MS  ignore slowdowns when the original is faster than this (default 50)
#        KEEP=1       keep the work folder for inspection
#
# Exit: 0 same, 1 different, 2 harness error, 3 flaky (original disagrees with itself)

set -u
for v in ORIG_SQLITE3 OX_SQLITE3; do
  if [ -z "${!v:-}" ] || [ ! -x "${!v}" ]; then
    echo "set $v to an executable sqlite3 shell" >&2
    exit 2
  fi
done
TIMEOUT=${TIMEOUT:-60}
PERF_RATIO=${PERF_RATIO:-3}
PERF_MIN_MS=${PERF_MIN_MS:-50}

[ $# -ge 1 ] && [ -f "$1" ] || { echo "usage: $0 SCENARIO.sql [SEED.db]" >&2; exit 2; }
script=$(realpath "$1")
seed=""
if [ $# -ge 2 ]; then
  [ -f "$2" ] || { echo "seed not found: $2" >&2; exit 2; }
  seed=$(realpath "$2")
fi

work=$(mktemp -d)
[ "${KEEP:-0}" = 1 ] || trap 'rm -rf "$work"' EXIT

# run NAME BINARY: runs the scenario, leaves out, err, rc, files, ms in $work/NAME
run() {
  local dir="$work/$1/db" meta="$work/$1"
  mkdir -p "$dir"
  [ -n "$seed" ] && cp "$seed" "$dir/test.db"
  local t0 t1
  t0=$(date +%s%N)
  ( cd "$dir" && timeout "$TIMEOUT" "$2" -batch test.db <"$script" >"$meta/out" 2>"$meta/err" )
  echo $? >"$meta/rc"
  t1=$(date +%s%N)
  echo $(( (t1 - t0) / 1000000 )) >"$meta/ms"
  ( cd "$dir" && find . -type f -print0 | sort -z | xargs -0 -r sha256sum ) >"$meta/files"
}

compare() { # A B -> prints differences, returns 0 if same
  local same=0 f
  for f in rc out err files; do
    if ! cmp -s "$work/$1/$f" "$work/$2/$f"; then
      same=1
      echo "=== $f differs ($1 vs $2)"
      diff -u --label "$1/$f" --label "$2/$f" "$work/$1/$f" "$work/$2/$f" | head -n 40
    fi
  done
  return $same
}

run orig "$ORIG_SQLITE3"
run orig2 "$ORIG_SQLITE3"
if ! compare orig orig2 >"$work/flaky.txt"; then
  echo "FLAKY: the original SQLite gives different results on two runs"
  cat "$work/flaky.txt"
  exit 3
fi

run ox "$OX_SQLITE3"

orig_ms=$(cat "$work/orig/ms")
ox_ms=$(cat "$work/ox/ms")
echo "time: original ${orig_ms} ms, ox-sqlite ${ox_ms} ms"

status=0
if ! compare orig ox; then
  status=1
fi
if [ "$orig_ms" -ge "$PERF_MIN_MS" ] && [ "$ox_ms" -gt $(( orig_ms * PERF_RATIO )) ]; then
  echo "=== performance: ox-sqlite is more than ${PERF_RATIO}x slower"
  status=1
fi

if [ $status -eq 0 ]; then echo "SAME"; else echo "DIFF"; fi
[ "${KEEP:-0}" = 1 ] && echo "work folder: $work"
exit $status
