#!/usr/bin/env bash
# Scratch: mutate-1 in the background, its state copied to probe/ so that it outlives the runner.
set -u
cd "$(dirname "$0")/.."
case $1 in
start)
  mkdir -p probe; export CHECK=3-diff-fuzz SHARD=mutate-1 RUNNER_TRACKING_ID=
  export RESULTS_DIR="$PWD/res"; mkdir -p res
  run=(env "PATH=$PATH" "HOME=$HOME")
  [ "$2" = capped ] && run=(sudo -E systemd-run --scope -q -p MemoryMax=11G -p MemorySwapMax=0 --uid="$(id -u)" --gid="$(id -g)" env "PATH=$PATH" "HOME=$HOME")
  ( cd checks/3-diff-fuzz && setsid "${run[@]}" bash ./run.sh; echo "exit $?" ) >probe/log.txt 2>&1 </dev/null &
  ( setsid sudo dmesg -wT ) >probe/kernel.txt 2>&1 </dev/null &
  ( while sleep 1; do
      echo "$(date +%T) $(awk '/MemAvail|SwapFree|Dirty:/{printf "%s%d ",$1,$2/1024}' /proc/meminfo) $(for r in memory io cpu; do awk -v r=$r '/some/{printf "%s-%s ",r,$2}' /proc/pressure/$r; done) procs $(ls -d /proc/[0-9]* | wc -l) fds $(cut -f1 /proc/sys/fs/file-nr) disk $(df -m --output=avail . | tail -1) top $(ps -eo rss,etimes,comm --sort=-rss | sed -n '2,6p' | awk '{printf "%dMB/%ss/%s; ",$1/1024,$2,$3}')"
    done ) >probe/beat.txt 2>&1 </dev/null &
  sleep 2; cat probe/log.txt ;;
wait) for _ in $(seq 40); do grep -q '^exit ' probe/log.txt && break; sleep 1; done; tail -n 1 probe/beat.txt ;;
show)
  echo "--- log"; tail -n 60 "$2/log.txt" | cut -c1-400
  echo "--- low memory"; grep -a 'low memory' "$2/log.txt" | head -n 60 | cut -c1-700
  echo "--- kernel"; grep -aiE 'oom|killed|memory|hung|error|blocked|segf' "$2/kernel.txt" | tail -n 60 | cut -c1-300
  echo "--- last beats"; tail -n 60 "$2/beat.txt" | cut -c1-420
  echo "--- least memory"; sed -E 's/.*MemAvailable:([0-9]+).*/\1 &/' "$2/beat.txt" | sort -n | head -n 12 | cut -c1-420 ;;
esac
exit 0
