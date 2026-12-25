#!/usr/bin/env bash
# repro.sh CASE...: exit 1 while one of the cases differs. A failure of the
# harness exits 0, so that it is never taken for a confirmed bug.
here=$(cd "$(dirname "$0")" && pwd); tsv=$(mktemp)
bash "$here/cases.sh" "$tsv" "$@" || { echo "harness failed, nothing is confirmed"; exit 0; }
! grep -qE '^DIFF' "$tsv"
