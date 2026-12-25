#!/usr/bin/env bash
# Runs one shard of a check on its own runner: checks/CHECK/run.sh with SHARD=NAME.
# Env: CHECK, SHARD; on Linux ORIG_SQLITE3 and OX_SQLITE3. (On Windows there are no shells: such a
# check builds its own programs, with ox-sqlite from build/ox-src.) Writes
# results/checks/CHECK/SHARD/ and the exit
# code into results/shards/CHECK@SHARD. Exit 0: ci/collect_shards.sh and the merge gate judge it.
set -u
cd "$(dirname "$0")/.."
: "${CHECK:?}" "${SHARD:?}"
[ "${RUNNER_OS:-Linux}" = Windows ] || : "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}"
export SHARD
export RESULTS_DIR="$PWD/results/checks/$CHECK/$SHARD"
rm -rf results; mkdir -p "$RESULTS_DIR" results/shards
( cd "checks/$CHECK" && timeout "${CHECK_TIMEOUT:-18000}" bash ./run.sh ) >"$RESULTS_DIR/log.txt" 2>&1; rc=$?
echo "$rc" >"results/shards/$CHECK@$SHARD"
echo "check $CHECK, shard $SHARD: exit $rc"
. ci/show.sh
show_check "results/checks/$CHECK/$SHARD"
