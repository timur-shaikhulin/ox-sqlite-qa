#!/usr/bin/env bash
# The two shells must read a script as the sqlite3 shell does. A comparison of the
# engines cannot notice a mistake here, because both shells make it, so the output
# is checked against what is expected: a dot command after comment lines is a dot
# command, not the start of a statement that then fails and loses what follows.
set -u
: "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}" "${RESULTS_DIR:?}"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' '-- a comment' '.mode quote' '/* a comment' 'on two lines */' '' '.headers off' \
  '-- another' 'CREATE TABLE t(x);' "INSERT INTO t VALUES ('a'); -- after a statement" '.tables' \
  'SELECT x FROM t;' '-- before the last one' "SELECT '-- not a comment';" '-- at the end' >"$work/in.sql"
printf '%s\n' 't' "'a'" "'-- not a comment'" >"$work/expected"
fail=0
for shell in "$ORIG_SQLITE3" "$OX_SQLITE3"; do
  "$shell" -batch <"$work/in.sql" >"$work/out" 2>"$work/err"
  rc=$?
  echo "$shell: exit $rc"
  if [ $rc -ne 0 ] || [ -s "$work/err" ] || ! diff -u "$work/expected" "$work/out"; then
    cat "$work/err"
    fail=1
  fi
done
exit $fail
