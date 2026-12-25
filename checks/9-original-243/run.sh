#!/usr/bin/env bash
# Scratch, never merged: does the ORIGINAL give one answer for regressions/243.db?
# Only what is allocated before the check changes, never the file.
set -u
root=$(cd "$(dirname "$0")/../.." && pwd); w=$(mktemp -d); cp "$root/regressions/243.db" $w/s.db
sha256sum $w/s.db
n=0
for eng in orig ox; do
  bin=$ORIG_SQLITE3; [ $eng = ox ] && bin=$OX_SQLITE3
  : >$w/$eng
  for cache in 0 5 20 100 2000 -2000; do for reps in 0 1 2 3 5 8 13 21 34; do for soft in 0 1; do
    { echo "PRAGMA mmap_size=0;"; [ $cache != 0 ] && echo "PRAGMA cache_size=$cache;"
      [ $soft = 1 ] && echo "SELECT count(*) FROM t; SELECT count(*) FROM t INDEXED BY tk WHERE k>50;"
      for ((i=0;i<reps;i++)); do echo "ATTACH ':memory:' AS m; CREATE TABLE m.a$i(x); INSERT INTO m.a$i VALUES(zeroblob($((i*700+10)))); DETACH m;"; done
      echo ".print ===="; echo "PRAGMA integrity_check;"
      for k in 37 64 1 99; do echo "SELECT 'k$k', count(*) FROM t INDEXED BY tk WHERE k=$k;"; done; } >$w/in.sql
    cp $w/s.db $w/t.db
    timeout 30 "$bin" -batch $w/t.db <$w/in.sql >$w/out 2>$w/err; rc=$?
    a=$(sed '1,/^====$/d' $w/out | grep -v '^k' | wc -l); k=$(grep -E '^k[0-9]+\|' $w/out | tr '\n' ' '); e=$(grep -c malformed $w/err)
    printf 'rc=%s integrity_lines=%s errors=%s %s\n' $rc $a $e "$k" >>$w/$eng
    n=$((n+1)); done; done; done
  echo "DISTINCT $eng: $(sort -u $w/$eng | wc -l) answers in $(wc -l <$w/$eng) runs"
  sort $w/$eng | uniq -c | sort -rn | sed "s/^/ANSWER $eng /"
done
head -5 $w/err
