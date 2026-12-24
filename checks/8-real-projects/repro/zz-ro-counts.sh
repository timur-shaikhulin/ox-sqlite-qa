#!/usr/bin/env bash
export COUNTS=/tmp/counts.txt
bash "$(dirname "$0")/probe.sh" read_only_processes.rs modern_sqlite || true
echo "== counts (original twice, ox-sqlite twice)"; cat $COUNTS
