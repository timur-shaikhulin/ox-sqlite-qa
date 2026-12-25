#!/usr/bin/env bash
export OX_SQLITE_REPO=${OX_SQLITE_REPO:-timur-shaikhulin/ox-sqlite}
cd "$(dirname "$0")/../rusqlite" && RESULTS_DIR=$(mktemp -d) bash ./part.sh 2>&1 | grep -E '^POOL|error|time_inserts'
