#!/usr/bin/env bash
export OX_SQLITE_REPO=${OX_SQLITE_REPO:-timur-shaikhulin/ox-sqlite}
d=$(mktemp -d)
(cd "$(dirname "$0")/../env" && RESULTS_DIR=$d bash ./part.sh) >"$d/log" 2>&1 || tail -n 20 "$d/log"
grep -E 'cycle_3000' "$d/env.tsv" | cut -c1-400
