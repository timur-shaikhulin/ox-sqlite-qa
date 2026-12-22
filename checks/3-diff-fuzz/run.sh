#!/usr/bin/env bash
# Check 3 (differential fuzzing). drive.py fuzzes (plan.json says what runs, known.json which
# differences are open issues), then strength.py measures what the sources catch of the
# mutants of check 1 (strength.json). About 3 hours together. See README.md.
# Exit 0 when both ran, differences or not; non-zero if part of the harness failed.
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
: "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}" "${RESULTS_DIR:?}"
export QA_ROOT="${QA_ROOT:-$root}"
mkdir -p "$RESULTS_DIR"
if [ -z "${SQLITE_SRC:-}" ]; then
  SQLITE_SRC=$(bash "$root/ci/fetch_sqlite_src.sh" | tail -n 1)
  [ -d "$SQLITE_SRC/test" ] || { echo "HARNESS FAILURE: the SQLite source tree was not fetched" >&2; exit 1; }
fi
export SQLITE_SRC
# downloads of a source (sqlancer's jars), kept for both parts
cache=$(mktemp -d); trap 'rm -rf "$cache"' EXIT
export SQLANCER_CACHE="${SQLANCER_CACHE:-$cache}"

# The limits of the two parts are guards only: each keeps to its own budget.
timeout -k 60 "${FUZZ_GUARD_S:-10800}" python3 -u -B "$here/drive.py" --results "$RESULTS_DIR"; rc=$?
case $rc in 124|137) echo "HARNESS FAILURE: drive.py was stopped after its time limit; summary.md is partial" ;; esac
[ $rc -eq 2 ] && exit 2   # the shells cannot be compared: nothing to measure

# strength.py's progress goes to a file; its end is printed after drive.py's clusters,
# which have to stay within the last lines of this log that run_suite.sh shows.
timeout -k 60 "${STRENGTH_GUARD_S:-4500}" python3 -u -B "$here/strength.py" "$RESULTS_DIR" \
  >"$RESULTS_DIR/strength-log.txt" 2>&1; strength_rc=$?
echo
echo "## strength (exit $strength_rc; table in strength.tsv, all output in strength-log.txt)"
tail -n 30 "$RESULTS_DIR/strength-log.txt" | cut -c1-300
if [ $strength_rc -ne 0 ]; then
  echo "HARNESS FAILURE: strength.py exit $strength_rc"
  [ $rc -eq 0 ] && rc=1
fi
exit $rc
