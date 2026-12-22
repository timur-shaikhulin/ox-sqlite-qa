#!/usr/bin/env bash
# Names the check scripts this CI run has to run, one per line: checks/NAME that the pull
# request touches; on a nightly, manual or push run every check that has a file named NIGHTLY.
#   pick_checks.sh whole    those that run inside the suite job (no file SHARDS)
#   pick_checks.sh shards   "NAME<TAB>SHARD" for each line of checks/NAME/SHARDS; each runs on its own runner
# Exit: 2 if a SHARDS file is empty or has a bad or double name (nothing may be left out silently).
set -u
cd "$(dirname "$0")/.."
mode=${1:?whole or shards}
names=()
if [ "${GITHUB_EVENT_NAME:-}" = pull_request ] && [ -n "${GITHUB_BASE_REF:-}" ]; then
  git fetch -q --depth 200 origin "$GITHUB_BASE_REF" 2>/dev/null || true
  while IFS= read -r name; do [ -n "$name" ] && [ -f "checks/$name/run.sh" ] && names+=("$name"); done \
    < <(git diff --name-only "origin/$GITHUB_BASE_REF...HEAD" -- checks 2>/dev/null | cut -d/ -f2 | sort -u)
else
  for f in checks/*/NIGHTLY; do [ -f "$f" ] && names+=("$(basename "$(dirname "$f")")"); done
fi
for name in "${names[@]}"; do
  list="checks/$name/SHARDS"
  if [ ! -f "$list" ]; then [ "$mode" = whole ] && echo "$name"; continue; fi
  [ "$mode" = shards ] || continue
  shards=$(sed -E 's/#.*//; s/^[[:space:]]+//; s/[[:space:]]+$//; /^$/d' "$list")
  if [ -z "$shards" ] || [ -n "$(sort <<<"$shards" | uniq -d)" ] || grep -qvE '^[A-Za-z0-9][A-Za-z0-9._-]*$' <<<"$shards" \
     || ! grep -qE '^[A-Za-z0-9][A-Za-z0-9._-]*$' <<<"$name"; then
    echo "::error::$list: one shard per line, each once, letters, digits, '.', '_' and '-' only" >&2; exit 2
  fi
  sed "s/^/$name"$'\t'"/" <<<"$shards"
done
exit 0
