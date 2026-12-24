#!/usr/bin/env bash
# Scratch: an in-memory case of the fuzzer on the original with heap limits near 4 GiB, and
# the time of each statement of a damaged-database case, ten runs per engine.
set -u
cd "$(dirname "$0")/.."; root=$PWD
G="WITH RECURSIVE c(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM c WHERE i<20) INSERT INTO n.t SELECT zeroblob(100000000) FROM c;"
one="ATTACH ':memory:' AS m; ATTACH ':memory:' AS n; CREATE TABLE n.t(x); $G $G SELECT 'done',count(*) FROM n.t;"
for l in 4000000000 4100000000 4200000000 4250000000 4294967296 4350000000 4400000000 4500000000 0; do
  echo "BIG orig limit=$l: $(printf 'PRAGMA hard_heap_limit=%s;\n%s\n.stats on\nSELECT 1;\n' $l "$one" | /usr/bin/time -f 'rss %M KB' "$ORIG_SQLITE3" -batch :memory: 2>&1 | grep -E 'done|rror|Memory Used|rss' | tr '\n' ';')"
done
echo "BIG ox: $(printf '%s\n.stats on\nSELECT 1;\n' "$one" | "$OX_SQLITE3" -batch :memory: 2>&1 | grep -E 'done|rror|Memory Used' | tr '\n' ';')"
mkdir -p work; cd work; rm -f base.db; "$ORIG_SQLITE3" -batch base.db < ../ci/case/c.base.sql >/dev/null 2>&1; ls -la base.db
while read -r o h; do printf "$(sed 's/../\\x&/g' <<<"$h")" | dd of=base.db bs=1 seek="$o" conv=notrunc status=none; done < ../ci/case/c.patch
for v in damaged undamaged; do
  [ $v = undamaged ] && { rm -f base.db; "$ORIG_SQLITE3" -batch base.db < ../ci/case/c.base.sql >/dev/null 2>&1; }
  { echo '.timer on'; cat ../ci/case/c.sql; } > in.sql
  for r in 1 2 3 4 5 6 7 8 9 10; do for e in orig ox; do
    b=$OX_SQLITE3; [ $e = orig ] && b=$ORIG_SQLITE3; rm -f test.db* copy.db*; cp base.db test.db
    "$b" -batch test.db < in.sql 2>&1 | grep -a '^Run Time' | awk -v h="TIME $v $e $r" '{printf "%s%s", (NR==1?h" ":" "), int($4*1000+.5)} END{print ""}'
  done; done
done
