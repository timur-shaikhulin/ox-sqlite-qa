#!/usr/bin/env bash
# Scratch: databases larger than the page cache, by page size and statement. Best of 5, ms; the statement ten times.
set -u
cd "$(dirname "$0")/.."; mkdir -p work; cd work
"$ORIG_SQLITE3" -batch found.db < ../ci/case/c.base.sql >/dev/null 2>&1
for p in 4096 16384 32768 65536; do "$ORIG_SQLITE3" -batch big_$p.db <<<"PRAGMA page_size=$p; CREATE TABLE t(id INTEGER PRIMARY KEY,k,v); WITH RECURSIVE c(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM c WHERE i<60000) INSERT INTO t SELECT i,(i*7919)%60000,printf('%0100d',i) FROM c; CREATE INDEX ti ON t(k);" >/dev/null 2>&1; done
t() { local b=$OX_SQLITE3 best=999999999 a z; [ $1 = orig ] && b=$ORIG_SQLITE3
  for r in 1 2 3 4 5; do cp $2.db c.db; a=$(date +%s%N); "$b" -batch c.db < $3 >out.$1 2>&1; z=$(date +%s%N); a=$(( (z-a)/1000 )); [ $a -lt $best ] && best=$a; done; echo $best; }
s() { # DB LABEL PRE STATEMENT
  echo "$3 $4" > one.sql; { echo "$3"; for i in 1 2 3 4 5 6 7 8 9 10 11; do echo "$4"; done; } > many.sql
  o1=$(t orig $1 one.sql); x1=$(t ox $1 one.sql); o2=$(t orig $1 many.sql); x2=$(t ox $1 many.sql); same=same; cmp -s out.orig out.ox || same=DIFFERENT
  awk -v d="$1 $2" -v a=$((o2-o1)) -v b=$((x2-x1)) -v s=$same 'BEGIN{printf "TIME %-34s orig %8.1f ox %8.1f ratio %.1f %s\n",d,a/1000,b/1000,b/(a+1),s}'; }
SP="SAVEPOINT p; DELETE FROM w WHERE k < 'k010';"
s found check_default "" "PRAGMA integrity_check;"
s found check_savepoint "$SP" "PRAGMA integrity_check;"
s found check_savepoint_bigcache "PRAGMA cache_size=-200000; $SP" "PRAGMA integrity_check;"
s found check3_savepoint "$SP" "PRAGMA integrity_check(3);"
s found quick_default "" "PRAGMA quick_check;"
s found scan_big "" "SELECT sum(length(v)) FROM big NOT INDEXED;"
for p in 4096 16384 32768 65536; do
  s big_$p check "" "PRAGMA quick_check;"
  s big_$p scan "" "SELECT sum(length(v)) FROM t NOT INDEXED;"
  s big_$p random_by_index "PRAGMA cache_size=20;" "SELECT sum(length(v)) FROM t INDEXED BY ti WHERE k BETWEEN 1000 AND 4000;"
  s big_$p random_mmap0_default "" "SELECT sum(length(v)) FROM t INDEXED BY ti WHERE k BETWEEN 1000 AND 4000;"
done
