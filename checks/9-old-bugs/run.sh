#!/usr/bin/env bash
# Runs the kept reproductions of closed and open bugs on the ox-sqlite under test, and fails when
# a fixed bug is back. Every script checks/*/repro/*.sh exits 1 while its bug is there.
# list.tsv: SHARD, SCRIPT, ISSUES, STATE and, for "accepted", which differences are accepted.
# The shard "new" runs the scripts that are not on the list yet; they do not decide anything.
set -u
here=$(cd "$(dirname "$0")" && pwd); root=$(cd "$here/../.." && pwd)
: "${SHARD:?}"; out=${RESULTS_DIR:?}; mkdir -p "$out"
list=$here/list.tsv; failed=0

scripts() { (cd "$root" && ls checks/*/repro/*.sh) | grep -vE '/(cases|probe)\.sh$'; } # (those two are helpers)

# Prints same, differs or broken. The scripts exit 0 with a message when they could not test.
try() { # SCRIPT
  local rc
  (cd "$root" && timeout -k 10 2400 bash "$1") >"$out/one.log" 2>&1 </dev/null; rc=$?
  if [ $rc -gt 1 ] || grep -qE '^(harness failed|broken:|not steady)|: FLAKY$' "$out/one.log"; then echo broken
  elif [ $rc = 1 ]; then echo differs
  else echo same; fi
}

# The cases that differ, one per line. The scripts write "DIFF<TAB>CASE<TAB>..." or "== CASE: DIFF".
cases() { sed -nE 's/^DIFF\t//p; s/^== (.*): DIFF$/\1/p; s/^DIFF$/DIFF/p' "$out/one.log"; }

report() { # RESULT SCRIPT ISSUES STATE SECONDS
  printf '| %s | %s | %s | %s | %s s |\n' "$1" "#${3//,/, #}" "${2#checks/}" "$4" "$5" >>"$out/summary.md"
  echo "RESULT: $1 (issue $3, $4, $5 s): $2"
  # (a passed one needs no log)
  case "$1" in ok) return ;; esac
  echo "::group::$2"; tail -n 60 "$out/one.log" | cut -c1-700; echo "::endgroup::"
}

judge() { # SCRIPT ISSUES STATE ACCEPTED
  local t=$SECONDS got r
  got=$(try "$1")
  # Once more: what the runner may have broken, and a time, which another program can disturb.
  if [ "$got" = broken ] || { [ "$got" = differs ] && [ "$3" = fixed-slow ]; }; then
    echo "$got at the first try, once more: $1"; tail -n 5 "$out/one.log" | cut -c1-300; got=$(try "$1")
  fi
  case "$3:$got" in
    new:*) r="not on the list: $got" ;;
    *:broken) r="BROKEN" ;;
    fixed*:same) r="ok" ;;
    fixed*:differs) r="IS BACK" ;;
    open:differs) r="known" ;;
    open:same) r="MAY BE FIXED" ;;
    accepted:same) r="MAY BE FIXED" ;;
    accepted:differs) r="accepted"; if cases | grep -qvP "^($4)"; then r="IS BACK"; fi; [ -n "$(cases)" ] || r=BROKEN ;;
    *) r="BROKEN" ;;
  esac
  case "$r" in "IS BACK"|BROKEN) failed=1; echo "::error::$r: ox-sqlite#$2, $1" ;; esac
  report "$r" "$1" "$2" "$3" $((SECONDS - t))
}

printf '| result | issue | script | state on the list | time |\n|---|---|---|---|---|\n' >"$out/summary.md"
if [ "$SHARD" = new ]; then
  [ ! -f "$here/selftest.sh" ] || bash "$here/selftest.sh" || { echo "::error::the self-test of the judging failed"; failed=1; }
  # The list itself: every script on it exists, and every shard has work.
  while IFS=$'\t' read -r _ script _; do
    [ -f "$root/$script" ] || { echo "::error::$script is on the list and does not exist"; failed=1; }
  done < <(grep -v '^#' "$list")
  if ! cmp -s <(grep -v '^#' "$list" | cut -f1 | sort -u) <(grep -vx new "$here/SHARDS" | sort -u); then
    echo "::error::list.tsv and SHARDS do not name the same shards"; failed=1
  fi
  while read -r script <&3; do judge "$script" "?" new ""; done \
    3< <(comm -23 <(scripts | sort) <(grep -v '^#' "$list" | cut -f2 | sort))
else
  while IFS=$'\t' read -r shard script issues state accepted <&3; do
    [ "$shard" = "$SHARD" ] && judge "$script" "$issues" "$state" "$accepted"
  done 3< <(grep -v '^#' "$list")
fi
rm -f "$out/one.log"
{ echo "### Old bugs, shard $SHARD"; cat "$out/summary.md"; } >>"${GITHUB_STEP_SUMMARY:-/dev/null}"
exit $failed
