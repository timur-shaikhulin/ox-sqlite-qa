#!/usr/bin/env bash
# TEMPORARY probe; the real run.sh comes back with the next commit.
set -u
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT; cd "$W"
t() { # SQL...: every argument is a statement; one process per engine
  printf '%s\n' "$@" >q.sql
  for s in ORIG OX; do
    v=${s}_SQLITE3; rm -rf d; mkdir d; t0=$(date +%s%N)
    ( cd d; timeout "${LIMIT:-100}" "${!v}" -batch test.db <../q.sql >../o 2>../e ); rc=$?
    printf '%-4s rc=%s %5s ms | %s | %s || %s\n' $s $rc $(( ($(date +%s%N)-t0)/1000000 )) "$(tr '\n' ' ' <o | cut -c1-120)" "$(tr '\n' ' ' <e | cut -c1-200)" "$(printf '%s; ' "$@" | cut -c1-150)"
  done
}
P="printf('%-999999999.999000000c','x')"; N="printf('%-999999999c','x')"
case "$SHARD" in
printf) # the growing string (precision) and the one made in a single piece (width), in the same queries
  for f in "$P" "$N"; do
    t "SELECT length($f);"
    t "SELECT DISTINCT length($f);"
    t "SELECT length($f) ORDER BY 1 DESC;"
    t "SELECT DISTINCT length($f) ORDER BY 1 DESC;"
    t "SELECT length($f);" "SELECT length($f);"
    t "SELECT length($f), length($f);"
  done ;;
controls) # smaller sizes: where does it start?
  for n in 300000000 500000000 600000000 700000000 800000000 900000000; do
    t "SELECT DISTINCT length(printf('%.${n}c','x')) ORDER BY 1 DESC;"
    t "SELECT DISTINCT length(printf('%-${n}c','x')) ORDER BY 1 DESC;"
    t "SELECT length(printf('%.${n}c','x'));"
  done
  t "SELECT DISTINCT length(zeroblob(999999999)||'') ORDER BY 1 DESC;"
  t "SELECT DISTINCT length(replace(hex(zeroblob(200000000)),'0','xy')) ORDER BY 1 DESC;" ;;
views)
  sql=("CREATE TABLE t1(x);" "INSERT INTO t1 VALUES(63);" "CREATE VIEW v1 AS SELECT x*2 FROM t1;"); a=1
  for i in $(seq 15); do b=$((a*2)); sql+=("CREATE VIEW v$b AS SELECT * FROM v$a UNION SELECT * FROM v$a;"); a=$b
    [ $i -ge 9 ] && [ $i -le 13 ] && t "${sql[@]}" "SELECT * FROM v$b;"; done
  LIMIT=300 t "${sql[@]}" "SELECT * FROM v32768 UNION SELECT * FROM v32768;" "SELECT * FROM v32768;"
  LIMIT=300 t "${sql[@]}" "SELECT * FROM v32768;"
  LIMIT=300 t "${sql[@]}" "SELECT * FROM v32768 UNION SELECT * FROM v32768;" ;;
esac
