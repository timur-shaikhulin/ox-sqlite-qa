#!/usr/bin/env bash
# TEMPORARY probe; the real run.sh comes back with the next commit.
set -u
here=$(cd "$(dirname "$0")" && pwd); W=$(mktemp -d); trap 'rm -rf "$W"' EXIT; cd "$W"
export QA_ROOT="${QA_ROOT:-$(cd "$here/../.." && pwd)}"
python3 -B "$here/sources/damaged.py" --seed 2010 --count 500 --out gen >/dev/null 2>&1
echo "## the damaged case through drive.py, 256 MiB then 2 GiB"
python3 -B - "$here" gen/damaged-2010-00349.sql <<'P'
import sys, resource; sys.path.insert(0, sys.argv[1]); import drive
for cap in (drive.FILE_CAP, drive.ROOMY_CAP):
    resource.setrlimit(resource.RLIMIT_FSIZE, (cap, resource.getrlimit(resource.RLIMIT_FSIZE)[1]))
    for _ in range(3): r = drive.run_case(sys.argv[2]); print(cap, r.status, r.log)
P
echo "## leftover -wal"
wal() { # NAME WRITER-URI READER-URI [rows]
  { echo "ATTACH '$2' AS a;"; echo "PRAGMA a.journal_mode=WAL;"
    [ -n "${4:-}" ] && printf '%s\n' "CREATE TABLE a.t(x);" "INSERT INTO a.t VALUES(1),(2);"
    echo "ATTACH '$3' AS r;"; echo "SELECT count(*) FROM r.sqlite_schema;"; } >s.sql
  for s in ORIG OX; do v=${s}_SQLITE3; rm -rf d; mkdir d
    (cd d; "${!v}" -batch test.db <../s.sql >../o 2>&1; echo "$1 $s rc $?: $(tr '\n' ' ' <../o | cut -c1-160) | files: $(ls -s --block-size=1 | tail -n +2 | tr -s ' ' | tr '\n' ',')"); done; }
wal default aux1.db 'file:aux1.db?mode=ro'
wal excl 'file:aux1.db?vfs=unix-excl' 'file:aux1.db?mode=ro&vfs=unix-excl'
wal excl-rows 'file:aux1.db?vfs=unix-excl' 'file:aux1.db?mode=ro&vfs=unix-excl' rows
wal default-rows aux1.db 'file:aux1.db?mode=ro' rows
wal excl-both-rw 'file:aux1.db?vfs=unix-excl' 'file:aux1.db?vfs=unix-excl'
wal default-both-rw aux1.db aux1.db
exit 0
