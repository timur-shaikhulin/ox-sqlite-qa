#!/usr/bin/env bash
# Each engine writes a database with the scenario, then the OTHER engine opens it,
# runs PRAGMA integrity_check and dumps it. A file made by one must be healthy and
# identical in content for the other.
#
# Usage: cross_check.sh SCENARIO.sql [SEED.db]
# Env:   ORIG_SQLITE3, OX_SQLITE3 (required), TIMEOUT (default 120), KEEP=1
# Exit:  0 same, 1 different, 2 harness error

set -u
for v in ORIG_SQLITE3 OX_SQLITE3; do
  if [ -z "${!v:-}" ] || [ ! -x "${!v}" ]; then echo "set $v to an executable sqlite3 shell" >&2; exit 2; fi
done
TIMEOUT=${TIMEOUT:-120}
[ $# -ge 1 ] && [ -f "$1" ] || { echo "usage: $0 SCENARIO.sql [SEED.db]" >&2; exit 2; }
script=$(realpath "$1"); seed=""
if [ $# -ge 2 ]; then [ -f "$2" ] || { echo "seed not found: $2" >&2; exit 2; }; seed=$(realpath "$2"); fi

work=$(mktemp -d)
[ "${KEEP:-0}" = 1 ] || trap 'rm -rf "$work"' EXIT

write() { # NAME BINARY
  mkdir -p "$work/$1"
  [ -n "$seed" ] && cp "$seed" "$work/$1/test.db"
  ( cd "$work/$1" && timeout "$TIMEOUT" "$2" -batch test.db <"$script" >/dev/null 2>"$work/$1.write.err" ) || true
  [ -f "$work/$1/test.db" ] || : >"$work/$1/test.db"
}
read_with() { # WRITER READER_NAME READER_BINARY
  local copy="$work/$1-read-by-$2"
  mkdir -p "$copy"; cp "$work/$1"/test.db* "$copy/" 2>/dev/null
  ( cd "$copy" && timeout "$TIMEOUT" "$3" -batch test.db "PRAGMA integrity_check;" >"$copy.check" 2>&1
    echo "rc=$?" >>"$copy.check"
    timeout "$TIMEOUT" "$3" -batch test.db ".dump" 2>&1 | sha256sum | cut -d' ' -f1 >"$copy.dump" )
}

write orig "$ORIG_SQLITE3"
write ox "$OX_SQLITE3"
read_with orig orig "$ORIG_SQLITE3"   # baseline
read_with orig ox   "$OX_SQLITE3"     # ox reads the original's file
read_with ox   orig "$ORIG_SQLITE3"   # the original reads ox's file
read_with ox   ox   "$OX_SQLITE3"

status=0
report() { # LABEL FILE_A FILE_B
  if ! cmp -s "$2" "$3"; then
    status=1; echo "=== $1"
    diff -u --label expected --label actual "$2" "$3" | head -n 30
  fi
}
base="$work/orig-read-by-orig"
report "integrity_check: ox-sqlite reading the original's file"   "$base.check" "$work/orig-read-by-ox.check"
report "dump: ox-sqlite reading the original's file"              "$base.dump"  "$work/orig-read-by-ox.dump"
report "integrity_check: the original reading ox-sqlite's file"   "$base.check" "$work/ox-read-by-orig.check"
report "dump: the original reading ox-sqlite's file"              "$base.dump"  "$work/ox-read-by-orig.dump"
report "integrity_check: ox-sqlite reading its own file"          "$base.check" "$work/ox-read-by-ox.check"
report "dump: ox-sqlite reading its own file"                     "$base.dump"  "$work/ox-read-by-ox.dump"

if [ $status -eq 0 ]; then echo "SAME"; else echo "DIFF"; fi
[ "${KEEP:-0}" = 1 ] && echo "work folder: $work"
exit $status
