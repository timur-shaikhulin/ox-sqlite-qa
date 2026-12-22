#!/usr/bin/env bash
# TEMPORARY probe of two differences of the last full run; the real run.sh comes back with the next commit.
set -u
here=$(cd "$(dirname "$0")" && pwd)
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT; cd "$W"
which strace >/dev/null || sudo apt-get install -y -qq strace >/dev/null 2>&1
echo "core_pattern: $(cat /proc/sys/kernel/core_pattern); core limit $(ulimit -c); $(df -h --output=avail . | tail -1) free"
echo "## damaged case: DROP TABLE ov"
python3 -B "$here/sources/damaged.py" --seed 2010 --count 500 --out gen >/dev/null 2>&1
c=gen/damaged-2010-00349
( mkdir b; cd b; "$ORIG_SQLITE3" -batch test.db <../$c.base.sql >/dev/null 2>&1 )
python3 -B - "$here" b/test.db $c.patch <<'P'
import sys; sys.path.insert(0, sys.argv[1]); import drive; drive.apply_patch(sys.argv[2], sys.argv[3])
P
sed '/^DROP TABLE ov/q' $c.sql >upto.sql
one() { # LABEL SHELL CORE FSIZE_KB SCRIPT [strace]
  rm -rf d; mkdir d; cp b/test.db d/test.db
  ( cd d; ulimit -c "$3"; ulimit -f "$4"; t0=$(date +%s%N)
    if [ -n "${6:-}" ]; then timeout 120 strace -f -o ../tr -e trace=pwrite64,write,ftruncate,fallocate,mremap,mmap,munmap,brk "$2" -batch test.db <"$5" >../o 2>../e
    else /usr/bin/time -f 'user %U sys %S maxrss %M KB' -o ../t timeout 120 "$2" -batch test.db <"$5" >../o 2>../e; fi
    rc=$?; echo "$1 core=$3 fsize=$4: rc $rc, $(( ($(date +%s%N)-t0)/1000000 )) ms; $(tail -1 ../t 2>/dev/null)"
    ls -ls . | tail -n +2 | awk '{print "   ",$1" KB used",$6" bytes",$NF}' )
  tail -n 2 e | cut -c1-200 | sed 's/^/    err: /'
}
for r in 1 2; do for core in 0 unlimited; do for lim in 262144 2097152 unlimited; do
  one orig "$ORIG_SQLITE3" $core $lim "$W/upto.sql"; one ox "$OX_SQLITE3" $core $lim "$W/upto.sql"
done; done; done
for s in orig ox; do v=ORIG_SQLITE3; [ $s = ox ] && v=OX_SQLITE3
  one "$s strace" "${!v}" 0 262144 "$W/upto.sql" strace
  echo "  calls:"; awk '{sub(/\(.*/,"",$2); n[$2]++} END{for(k in n) print "   ",k,n[k]}' tr; tail -n 12 tr | cut -c1-160
done
echo; echo "## leftover -wal: writer, then a read-only attachment of the same file"
printf "%s\n" "ATTACH 'aux1.db' AS a;" "PRAGMA a.journal_mode=WAL;" "ATTACH 'file:aux1.db?mode=ro' AS r;" >wal.sql
{ cat wal.sql; echo "DETACH r;"; echo "DETACH a;"; } >wal_ra.sql
{ cat wal.sql; echo "DETACH a;"; echo "DETACH r;"; } >wal_ar.sql
printf "%s\n" "ATTACH 'aux1.db' AS a;" "PRAGMA a.journal_mode=WAL;" "CREATE TABLE a.t(x);" "INSERT INTO a.t VALUES(1),(2);" "ATTACH 'file:aux1.db?mode=ro' AS r;" "SELECT count(*) FROM r.t;" >wal_rows.sql
for f in wal wal_ra wal_ar wal_rows; do for m in "orig default" "orig unix-excl" "ox default" "ox unix"; do
  set -- $m; v=ORIG_SQLITE3; [ $1 = ox ] && v=OX_SQLITE3
  rm -rf d; mkdir d; opt=(); [ $2 = default ] || opt=(-vfs "$2")
  ( cd d; "${!v}" "${opt[@]}" -batch test.db <../$f.sql >../o 2>&1; echo "$f, $1 $2: rc $?; output $(tr '\n' ' ' <../o | cut -c1-200); files $(ls -s --block-size=1 -1 | tail -n +2 | awk '{print $2}' | tr '\n' ' ')" )
done; done
exit 0
