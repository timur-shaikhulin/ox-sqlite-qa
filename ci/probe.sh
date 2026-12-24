#!/usr/bin/env bash
# Scratch: the smallest hard_heap_limit with which each engine does the same work, and two large
# in-memory cases of the fuzzer on the original with a heap limit near 4 GiB.
set -u
cd "$(dirname "$0")/.."; root=$PWD; mkdir -p work
work() { case $1 in
  rollback) echo "CREATE TABLE t(x); INSERT INTO t VALUES(5); SELECT 'done',x FROM t;";;
  wal) echo "PRAGMA journal_mode=WAL; CREATE TABLE t(x); INSERT INTO t VALUES(5); SELECT 'done',x FROM t;";;
  attach) echo "ATTACH 'file:e.db' AS a; CREATE TABLE a.t(x); INSERT INTO a.t VALUES(5); SELECT 'done',x FROM a.t;";;
  attach_wal) echo "ATTACH 'file:e.db' AS a; PRAGMA a.journal_mode=WAL; CREATE TABLE a.t(x); INSERT INTO a.t VALUES(5); SELECT 'done',x FROM a.t;";;
  attach_wal_excl) echo "ATTACH 'file:e.db?vfs=unix-excl' AS a; PRAGMA a.journal_mode=WAL; CREATE TABLE a.t(x); INSERT INTO a.t VALUES(5); SELECT 'done',x FROM a.t;";;
esac; }
run() { # ENGINE LIMIT SCENARIO
  local b=$OX_SQLITE3; [ "$1" = orig ] && b=$ORIG_SQLITE3
  local d; d=$(mktemp -d); { echo "PRAGMA hard_heap_limit=$2;"; work "$3"; } >"$d/in"
  (cd "$d" && timeout 60 "$b" -batch test.db <in 2>&1) | tr '\n' ';'; rm -rf "$d"; }
for s in rollback wal attach attach_wal attach_wal_excl; do
  for e in orig ox; do
    # every limit is tried, not a bisection: the boundary need not be sharp
    first=; last_bad=; n=0
    for ((l=100000; l<=500000; l+=1000)); do
      if run $e $l $s | grep -q 'done|5'; then n=$((n+1)); [ -n "$first" ] || first=$l; else last_bad=$l; fi
    done
    echo "LIMIT $s $e first_ok=$first last_bad=$last_bad ok=$n"
    d=$(mktemp -d); b=$OX_SQLITE3; [ $e = orig ] && b=$ORIG_SQLITE3
    { work $s; echo ".stats on"; echo "SELECT 1;"; } >"$d/in"; (cd "$d" && "$b" -batch test.db <in 2>&1 | grep -iE 'memory used|largest alloc|lookaside slots|heap' | sed "s/^/  $s $e /"); rm -rf "$d"
  done
done
for e in orig ox; do echo "CASE $e: $(d=$(mktemp -d); cd "$d"; b=$OX_SQLITE3; [ $e = orig ] && b=$ORIG_SQLITE3
  printf '%s\n' "PRAGMA hard_heap_limit=228202;" "ATTACH 'file:v.db?vfs=unix-excl' AS a;" "PRAGMA a.journal_mode=WAL;" "INSERT INTO a.t VALUES(5);" | "$b" -batch test.db 2>&1 | tr '\n' ';')"; done
one="ATTACH ':memory:' AS n; CREATE TABLE n.t(x); CREATE INDEX n.i ON t(x COLLATE RTRIM DESC); WITH RECURSIVE c(i) AS (VALUES(1) UNION SELECT i+1 FROM c WHERE i<20) INSERT INTO n.t SELECT zeroblob(100000000) FROM c; SELECT 'done',count(*) FROM n.t;"
two="ATTACH ':memory:' AS m; CREATE TABLE m.t(x); CREATE INDEX m.i ON t(x) WHERE x<>'m'; WITH RECURSIVE c(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM c WHERE i<25) INSERT INTO m.t SELECT zeroblob(100000000) FROM c; SELECT 'done',count(*) FROM m.t;"
for c in one two; do
  for l in 3900000000 4000000000 4100000000 4200000000 4294967296 4400000000 5000000000 5200000000 5400000000 0; do
    echo "BIG $c orig limit=$l: $(printf 'PRAGMA hard_heap_limit=%s;\n%s\n' $l "${!c}" | "$ORIG_SQLITE3" -batch :memory: 2>&1 | tr '\n' ';' | cut -c1-200)"
  done
  echo "BIG $c ox: $(printf '%s\n' "${!c}" | "$OX_SQLITE3" -batch :memory: 2>&1 | tr '\n' ';' | cut -c1-200)"
done
