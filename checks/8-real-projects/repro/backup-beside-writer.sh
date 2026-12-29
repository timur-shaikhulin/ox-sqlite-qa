#!/usr/bin/env bash
# Whether a backup ends while another connection writes every 5 ms, and how long it takes.
export QA_TIMES=$(mktemp); trap 'echo "== times"; cat "$QA_TIMES"; rm -f "$QA_TIMES"' EXIT
bash "$(dirname "$0")/probe.sh" backup_beside_writer.rs bundled,backup
