#!/usr/bin/env bash
# Scratch: one case that differed without "out of memory", three times, in full.
set -u
cd "$(dirname "$0")/.."; root=$PWD; export QA_ROOT=$root
SQLITE_SRC=$(bash ci/fetch_sqlite_src.sh | tail -n 1); export SQLITE_SRC
mkdir -p work; python3 checks/3-diff-fuzz/sources/mutate.py --seed 5002 --count 1000 --out gen >/dev/null || exit 1
c=$root/gen/mutate-5002-00229.sql; [ -s "$c" ] || { echo "NO CASE"; exit 1; }
echo "######## SCRIPT"; cut -c1-400 "$c"
for i in 1 2 3; do
  for e in orig ox; do
    [ $e = orig ] && b=$ORIG_SQLITE3 || b=$OX_SQLITE3
    d=$(mktemp -d); s=$(date +%s%N)
    ( cd "$d" && timeout 300 "$b" -batch test.db <"$c" >"$root/work/$e.out" 2>"$root/work/$e.err" ); r=$?
    echo "######## round $i $e rc $r ms $(( ($(date +%s%N)-s)/1000000 )) out $(wc -c <work/$e.out) err $(wc -c <work/$e.err)"
    (cd "$d" && sha256sum * 2>/dev/null); rm -rf "$d"
  done
  diff <(cut -c1-300 work/orig.out) <(cut -c1-300 work/ox.out) | head -30; diff <(cut -c1-300 work/orig.err) <(cut -c1-300 work/ox.err) | head -30
done
