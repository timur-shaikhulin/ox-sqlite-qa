#!/usr/bin/env bash
# Runs one shard of a check on its own runner: checks/CHECK/run.sh with SHARD=NAME.
# Env: CHECK, SHARD, ORIG_SQLITE3, OX_SQLITE3. Writes results/checks/CHECK/SHARD/ and the exit
# code into results/shards/CHECK@SHARD. Exit 0: ci/collect_shards.sh and the merge gate judge it.
set -u
cd "$(dirname "$0")/.."
: "${CHECK:?}" "${SHARD:?}" "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}"
export SHARD
export RESULTS_DIR="$PWD/results/checks/$CHECK/$SHARD"
rm -rf results; mkdir -p "$RESULTS_DIR" results/shards
( while sleep 15; do echo "beat $(date +%T) $(awk '/MemAvail|SwapFree/{printf "%s %d MB ",$1,$2/1024}' /proc/meminfo) load $(cut -d' ' -f1 /proc/loadavg) disk $(df -m --output=avail / | tail -1) top: $(ps -eo rss,comm --sort=-rss | sed -n '2,5p' | tr -s ' ' | tr '\n' ';')"; done ) & beat=$!
( cd "checks/$CHECK" && timeout "${CHECK_TIMEOUT:-18000}" bash ./run.sh ) 2>&1 | tee "$RESULTS_DIR/log.txt"; rc=${PIPESTATUS[0]}
kill $beat
echo "$rc" >"results/shards/$CHECK@$SHARD"
echo "check $CHECK, shard $SHARD: exit $rc"
. ci/show.sh
show_check "results/checks/$CHECK/$SHARD"
