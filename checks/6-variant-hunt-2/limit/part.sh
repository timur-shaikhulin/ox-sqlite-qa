#!/usr/bin/env bash
# One fuzz case (core-1000-00054 of check 3) looked 27 times slower, but every
# run of it was stopped by the fuzzer's file size limit. Time it with that
# limit, with the limit and no core dump, and without any limit.
set -u
cap_kb=262144
echo "core_pattern: $(cat /proc/sys/kernel/core_pattern), ulimit -c: $(ulimit -c)"
here=$(pwd)
printf 'mode\tcase\tengine\trc\tms\tstdout_bytes\tstdout_hash\tstderr\n'
for case in to_window full; do
  for mode in limit limit_no_core none; do
    for engine in orig ox; do
      [ $engine = orig ] && bin=$ORIG_SQLITE3 || bin=$OX_SQLITE3
      d=$(mktemp -d)
      t0=$(date +%s%N)
      ( cd "$d" || exit 99
        [ $mode = none ] || ulimit -S -f "$cap_kb"
        [ $mode = limit_no_core ] && ulimit -c 0
        exec timeout 60 "$bin" -batch test.db <"$here/$case.sql" >out 2>err )
      rc=$?
      ms=$(( ($(date +%s%N) - t0) / 1000000 ))
      printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' $mode $case $engine $rc $ms "$(stat -c %s "$d/out")" "$(sha256sum <"$d/out" | cut -c1-12)" "$(head -c 200 "$d/err" | tr '\n\t' '  ')"
      rm -rf "$d"
    done
  done
done
