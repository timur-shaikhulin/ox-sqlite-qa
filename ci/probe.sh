#!/usr/bin/env bash
# Scratch: a damaged-database case cut after line 14 and after line 15, whole process, ms.
set -u
cd "$(dirname "$0")/.."; mkdir -p work; cd work
"$ORIG_SQLITE3" -batch base.db < ../ci/case/c.base.sql >/dev/null 2>&1
cp base.db plain.db
while read -r o h; do printf "$(sed 's/../\\x&/g' <<<"$h")" | dd of=base.db bs=1 seek="$o" conv=notrunc status=none; done < ../ci/case/c.patch
for v in base plain; do for n in 7 8 14 15 16 29; do for e in orig ox; do
  b=$OX_SQLITE3; [ $e = orig ] && b=$ORIG_SQLITE3; head -$n ../ci/case/c.sql > in.sql; t=
  for r in 1 2 3 4 5 6 7 8 9 10 11 12; do rm -f test.db* copy.db*; cp $v.db test.db; a=$(date +%s%N); "$b" -batch test.db < in.sql >out.$e 2>&1; z=$(date +%s%N); t="$t $(( (z-a)/100000 ))"; done
  echo "TIME $v lines=$n $e (0.1 ms):$(tr ' ' '\n' <<<"$t" | sort -n | tr '\n' ' ') out=$(sha256sum < out.$e | cut -c1-8)"
done; done; done
