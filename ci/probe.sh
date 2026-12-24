#!/usr/bin/env bash
# Scratch: time of integrity_check from a warm cache, by kind of database. ms for ten checks.
set -u
cd "$(dirname "$0")/.."; mkdir -p work; cd work
mk() { # NAME PAGE AUTOVAC ENC SQL
  rm -f $1.db; "$ORIG_SQLITE3" -batch $1.db <<<"PRAGMA page_size=$2; PRAGMA auto_vacuum=$3; PRAGMA encoding='$4'; $5" >/dev/null 2>&1; }
C="WITH RECURSIVE c(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM c WHERE i<20000)"
T="CREATE TABLE t(id INTEGER PRIMARY KEY,k,v); $C INSERT INTO t SELECT i,'key'||i,printf('%0100d',i) FROM c;"
I="$T CREATE INDEX ti ON t(k);"
W="CREATE TABLE w(k TEXT PRIMARY KEY, n) WITHOUT ROWID; $C INSERT INTO w SELECT 'k'||i,i FROM c;"
O="CREATE TABLE o(x); $C INSERT INTO o SELECT zeroblob(100000) FROM c LIMIT 100;"
E="CREATE TABLE a(x); CREATE TABLE b(x); CREATE TABLE c(x); CREATE TABLE d(x);"
N="CREATE TABLE n(a NOT NULL, b TEXT, c CHECK(c>0)) ; $C INSERT INTO n SELECT i,'x'||i,i FROM c;"
F="$T DELETE FROM t WHERE id>200;"
for p in 1024 4096 65536; do
  mk table_$p $p 0 UTF-8 "$T"; mk index_$p $p 0 UTF-8 "$I"; mk norowid_$p $p 0 UTF-8 "$W"; mk overflow_$p $p 0 UTF-8 "$O"
  mk small_$p $p 0 UTF-8 "$E"; mk checks_$p $p 0 UTF-8 "$N"; mk freelist_$p $p 0 UTF-8 "$F"; mk index_av_$p $p 2 UTF-8 "$I"; mk index_utf16_$p $p 0 UTF-16le "$I"
done
cp ../ci/case/c.base.sql b.sql; "$ORIG_SQLITE3" -batch found.db < b.sql >/dev/null 2>&1
t() { local b=$OX_SQLITE3 best=999999999 a z; [ $1 = orig ] && b=$ORIG_SQLITE3
  for r in 1 2 3 4 5; do a=$(date +%s%N); "$b" -batch $2.db < $3 >/dev/null 2>&1; z=$(date +%s%N); a=$(( (z-a)/1000 )); [ $a -lt $best ] && best=$a; done; echo $best; }
echo "PRAGMA cache_size=-200000; PRAGMA integrity_check;" | sed 's/; /;\n/' > one.sql
{ echo "PRAGMA cache_size=-200000;"; for i in 1 2 3 4 5 6 7 8 9 10 11; do echo "PRAGMA integrity_check;"; done; } > eleven.sql
{ echo "PRAGMA cache_size=-200000;"; for i in 1 2 3 4 5 6 7 8 9 10 11; do echo "PRAGMA quick_check;"; done; } > quick.sql
sed 's/quick_check;/quick_check;/;3,$d' quick.sql > quick1.sql
for d in *.db; do d=${d%.db}
  o1=$(t orig $d one.sql); o2=$(t orig $d eleven.sql); x1=$(t ox $d one.sql); x2=$(t ox $d eleven.sql); q1=$(t orig $d quick1.sql); q2=$(t orig $d quick.sql); y1=$(t ox $d quick1.sql); y2=$(t ox $d quick.sql)
  awk -v d=$d -v a=$((o2-o1)) -v b=$((x2-x1)) -v c=$((q2-q1)) -v e=$((y2-y1)) 'BEGIN{printf "TIME %-18s integrity orig %8.1f ox %8.1f ratio %.1f   quick orig %8.1f ox %8.1f ratio %.1f\n",d,a/1000,b/1000,b/(a+1),c/1000,e/1000,e/(c+1)}'
done
