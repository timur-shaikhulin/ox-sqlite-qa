#!/usr/bin/env bash
# Names the check scripts this CI run has to run, one per line: checks/NAME that the pull
# request touches; on a nightly, manual or push run every check that has a file named NIGHTLY.
# One whose NIGHTLY says "not on push" is left out of push runs: it asks about ox-sqlite, which a
# push here does not change, and is too heavy to repeat for that.
#   pick_checks.sh whole    those that run inside the suite job (no file SHARDS)
#   pick_checks.sh shards   "NAME<TAB>SHARD<TAB>RUNNER" for each line of checks/NAME/SHARDS; each
#                           runs on its own runner: Linux, or the one checks/NAME/RUNNER names
# Exit: 2 if a SHARDS file is empty or has a bad or double name, or RUNNER an unknown one
# (nothing may be left out silently).
set -u
cd "$(dirname "$0")/.."
mode=${1:?whole or shards}
names=()
if [ "${GITHUB_EVENT_NAME:-}" = pull_request ] && [ -n "${GITHUB_BASE_REF:-}" ]; then
  git fetch -q --depth 200 origin "$GITHUB_BASE_REF" 2>/dev/null || true
  while IFS= read -r name; do [ -n "$name" ] && [ -f "checks/$name/run.sh" ] && names+=("$name"); done \
    < <(git diff --name-only "origin/$GITHUB_BASE_REF...HEAD" -- checks 2>/dev/null | cut -d/ -f2 | sort -u)
else
  for f in checks/*/NIGHTLY; do
    [ -f "$f" ] || continue
    [ "${GITHUB_EVENT_NAME:-}" = push ] && grep -qx 'not on push' "$f" && continue
    names+=("$(basename "$(dirname "$f")")")
  done
fi
for name in "${names[@]}"; do
  list="checks/$name/SHARDS"
  runner=ubuntu-24.04
  if [ -f "checks/$name/RUNNER" ]; then
    runner=$(tr -d ' \r\n' <"checks/$name/RUNNER")
    case "$runner" in windows-2022|windows-2025|windows-latest) ;; *) runner= ;; esac
    if [ -z "$runner" ] || [ ! -f "$list" ]; then
      echo "::error::checks/$name/RUNNER: windows-2022, windows-2025 or windows-latest, with a file SHARDS beside it" >&2; exit 2
    fi
  fi
  if [ ! -f "$list" ]; then [ "$mode" = whole ] && echo "$name"; continue; fi
  [ "$mode" = shards ] || continue
  shards=$(sed -E 's/#.*//; s/^[[:space:]]+//; s/[[:space:]]+$//; /^$/d' "$list")
  if [ -z "$shards" ] || [ -n "$(sort <<<"$shards" | uniq -d)" ] || grep -qvE '^[A-Za-z0-9][A-Za-z0-9._-]*$' <<<"$shards" \
     || ! grep -qE '^[A-Za-z0-9][A-Za-z0-9._-]*$' <<<"$name"; then
    echo "::error::$list: one shard per line, each once, letters, digits, '.', '_' and '-' only" >&2; exit 2
  fi
  sed "s/^/$name"$'\t'"/; s/\$/"$'\t'"$runner/" <<<"$shards"
done
exit 0
