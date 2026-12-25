#!/usr/bin/env bash
# Check 6, variant hunt over the file locking that oxlift 0.2.23 brought: on
# Linux a link in the place of the journal keeps SQLite's own library away from
# a file. What happens to the data and to other programs after a kill, beside
# another program, in several processes, and where files are renamed.
# Not a difference to look for: another program is refused while this one has
# the file, and after a kill (docs/ox-rusqlite.md, "Other SQLite programs on Linux").
# A shard is a group of cases (cases.sh); RESULTS_DIR/SHARD.tsv has the results.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
: "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR"; out=$(cd "$RESULTS_DIR" && pwd)
for shard in ${SHARD:-$(grep -v '^#' "$here/SHARDS")}; do
  case $shard in
    states) cases="backup-restored-after-kill killed-while-new moved-with-journal-after-kill new-file-two-programs
      empty-file-read-first exit-without-close folder-renamed file-rotated long-name read-only-after-migration
      readers-of-two-users fat-volume other-build-after-exit writer-beside-readers" ;;
    after-kill) cases="killed-then-readers" ;;
    wal) cases="other-closes-wal other-closes-wal-while-waiting daemon-beside-other-program" ;;
    races) cases="readers-beside-other-writer readers-refuse-each-other" ;;
    *) echo "no shard $shard"; exit 1 ;;
  esac
  : >"$out/$shard.tsv"
  bash "$here/cases.sh" "$out/$shard.tsv" $cases 2>&1 | tee "$out/$shard.log"
  cut -f1 "$out/$shard.tsv" | sort | uniq -c
  sed 's/^/  /' "$out/$shard.log" >"$out/summary.md"
done
