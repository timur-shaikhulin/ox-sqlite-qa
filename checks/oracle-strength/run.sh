#!/usr/bin/env bash
# Check 1 (oracle strength): plant bugs in a scratch copy of ox-sqlite, one active
# at a time (see mutate.py), and record which oracle notices each of them.
# What runs in this push is in stage.json; the work is done by driver.py.
# Exit 0 when the measurement ran (survivors are its result, not a failure).
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
: "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}" "${RESULTS_DIR:?}"
exec python3 -u "$here/driver.py" "$root" "$here" "$RESULTS_DIR"
