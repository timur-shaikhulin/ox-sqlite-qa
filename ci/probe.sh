#!/usr/bin/env bash
# Scratch: every large case of the given seeds. Where the engines differ: does the original fail too with a heap of 4 GiB?
set -u
cd "$(dirname "$0")/.."; root=$PWD
export QA_ROOT=$root
SQLITE_SRC=$(bash ci/fetch_sqlite_src.sh | tail -n 1); export SQLITE_SRC
one() { # NAME SHELL SCRIPT -> work/NAME.out .err .rc
  local d; d=$(mktemp -d)
  ( cd "$d" && ulimit -f 4000000 && timeout 90 "$2" -batch test.db <"$3" >"$root/work/$1.out" 2>"$root/work/$1.err" ); echo $? >"$root/work/$1.rc"; rm -rf "$d"
}
mkdir -p work; n=0
printf 'SELECT 41+1;\n' >work/self.sql
for e in "$ORIG_SQLITE3" "$OX_SQLITE3"; do one self "$e" "$root/work/self.sql"; [ "$(cat work/self.out)" = 42 ] || { echo "SELF CHECK FAILED $e"; exit 1; }; done
n=0 same=0 limit=0 other=0
for seed in $1; do
  rm -rf gen; python3 checks/3-diff-fuzz/sources/mutate.py --seed "$seed" --count 1000 --out gen >/dev/null 2>gen.err || { echo "GENERATOR FAILED $seed"; tail -3 gen.err; exit 1; }
  for c in $(grep -lE 'zeroblob\([0-9]{8,}' "$root"/gen/*.sql | grep -v base.sql); do
    [ -e "${c%.sql}.base.sql" ] && continue
    n=$((n+1)); rm -f work/orig.* work/ox.* work/lim.*
    ( ulimit -v 14000000; one orig "$ORIG_SQLITE3" "$c" ); one ox "$OX_SQLITE3" "$c"
    if cmp -s work/orig.out work/ox.out && cmp -s work/orig.err work/ox.err && cmp -s work/orig.rc work/ox.rc; then same=$((same+1)); continue; fi
    grep -q 'out of memory' work/ox.err || { echo "-- $(basename $c): differs, but not by memory"; continue; }
    { echo 'PRAGMA hard_heap_limit=4294967296;'; cat "$c"; } >work/lim.sql   # (its lines are one further down)
    ( ulimit -v 14000000; one lim "$ORIG_SQLITE3" "$PWD/work/lim.sql" )
    if grep -q 'out of memory' work/lim.err; then v="LIMIT: the original fails too with 4 GiB"; limit=$((limit+1)); else v="OTHER: the original does not fail with 4 GiB"; other=$((other+1)); fi
    echo "######## $(basename "$c") $v"
    echo "ox: $(grep -a 'out of memory' work/ox.err | tr '\n' ';')  orig: $(grep -a 'out of memory' work/orig.err | tr '\n' ';') rc $(cat work/orig.rc)  orig 4 GiB (line+1): $(grep -a 'out of memory' work/lim.err | tr '\n' ';') rc $(cat work/lim.rc)"
    cut -c1-260 "$c" | head -40
    echo "-- out:"; diff <(cut -c1-200 work/orig.out) <(cut -c1-200 work/ox.out) | head -12
  done
done
[ "$n" -gt 0 ] || { echo "NO CASES"; exit 1; }
echo "TOTAL large cases $n, same $same, limit $limit, other $other"
