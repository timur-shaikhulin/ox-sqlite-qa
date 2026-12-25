#!/usr/bin/env bash
# Scratch, never merged: does the ORIGINAL give one answer for regressions/243.db?
# Only what is allocated before the check changes, never the file.
set -u
root=$(cd "$(dirname "$0")/../.." && pwd); w=$(mktemp -d); cp "$root/regressions/243.db" $w/s.db
sha=$(sha256sum <$w/s.db)
for eng in orig ox; do
  bin=$ORIG_SQLITE3; [ $eng = ox ] && bin=$OX_SQLITE3
  : >$w/$eng
  for cache in 0 5 10 20 100 2000 -2000; do for reps in $(seq 0 40); do for soft in 0 1 2; do
    { [ $cache != 0 ] && echo "PRAGMA cache_size=$cache;"
      [ $soft = 1 ] && echo "SELECT count(*) FROM t;"
      [ $soft = 2 ] && echo "SELECT count(*) FROM t INDEXED BY tk WHERE k>50;"
      for ((i=0;i<reps;i++)); do echo "ATTACH ':memory:' AS m; CREATE TABLE m.a$i(x); INSERT INTO m.a$i VALUES(zeroblob($((i*700+10)))); DETACH m;"; done
      echo "SELECT 'BEGIN-OF-CHECK';"; echo "PRAGMA integrity_check;"; } >$w/in.sql
    timeout 30 "$bin" -batch $w/s.db <$w/in.sql >$w/out 2>$w/err; rc=$?
    grep -q BEGIN-OF-CHECK $w/out || { echo "BROKEN $eng"; head -3 $w/err; exit 1; }
    sed '0,/BEGIN-OF-CHECK/d' $w/out >$w/check
    printf 'rc=%s lines=%s hash=%s err=%s\n' $rc "$(wc -l <$w/check)" "$(sha256sum <$w/check | cut -c1-8)" "$(tr '\n' ' ' <$w/err | cut -c1-90)" >>$w/$eng
  done; done; done
  echo "DISTINCT $eng: $(sort -u $w/$eng | wc -l) answers in $(wc -l <$w/$eng) runs"
  sort $w/$eng | uniq -c | sort -rn | head -20 | sed "s/^/ANSWER $eng /"
done
[ "$sha" = "$(sha256sum <$w/s.db)" ] && echo "DISTINCT: the file is unchanged"
