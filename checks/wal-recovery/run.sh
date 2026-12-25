#!/usr/bin/env bash
# Crash recovery across the two engines: see crash_run.py. Every scenario in
# scenarios/ is written by one engine, killed, and read back by the other.
# Exit 0 when all are the same; 1 when one differs or is flaky (RESULTS_DIR/crash.tsv and the logs).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
: "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}" "${RESULTS_DIR:?}"
exec python3 -u "$here/crash_run.py" "$here/scenarios" "$RESULTS_DIR"
