#!/usr/bin/env bash
# Two threads open a new database at once and write in a savepoint after a read.
rm -f /tmp/first-open.log
bash "$(dirname "$0")/probe.sh" first_open.rs modern_sqlite; rc=$?
echo "== counts"; cat /tmp/first-open.log
exit $rc
