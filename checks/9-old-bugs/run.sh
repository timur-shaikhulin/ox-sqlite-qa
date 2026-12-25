#!/usr/bin/env bash
# Runs the kept reproductions of closed and open bugs on the ox-sqlite under test, and fails when
# a repaired bug is back. Every script checks/*/repro/*.sh exits 1 while its bug is there. Most
# of them only name cases of a test program (checks/FOLDER/PART/part.sh). Here each program runs
# once, and all its bugs are judged from the table that it writes.
# list.tsv: SHARD, SCRIPT, ISSUES, STATE and, for "accepted", which differences are accepted.
# The shard "new" runs the scripts that are not on the list yet; they do not decide anything.
set -u
here=$(cd "$(dirname "$0")" && pwd); root=$(cd "$here/../.." && pwd)
shard=${SHARD:?}; unset SHARD; mkdir -p "${RESULTS_DIR:?}"; out=$(cd "$RESULTS_DIR" && pwd)
export OX_SQLITE_REPO=${OX_SQLITE_REPO:-timur-shaikhulin/ox-sqlite}
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
list=$here/list.tsv; failed=0

scripts() { (cd "$root" && ls checks/*/repro/*.sh) | grep -vE '/(cases|probe)\.sh$'; } # (those two are helpers)

# What a script asks its helper for, one argument per line: its folder's repro.sh (or, in the
# first hunt, repro/cases.sh) is replaced by one that prints them. No line: a program of its own.
asks() { # SCRIPT
  local d=$work/stub
  rm -rf "$d"; mkdir -p "$d/repro"; cp "$root/$1" "$d/repro/it.sh"
  echo 'printf "%s\n" "$@"' | tee "$d/repro.sh" >"$d/repro/cases.sh"
  grep -qE '^exec bash .*/(\.\./repro|cases)\.sh" ' "$d/repro/it.sh" && bash "$d/repro/it.sh"
}

# Runs one program. Leaves $work/UNIT/{table.tsv,log}; without a table it did not get through.
program() { # FOLDER PART CASES...
  local d="$work/${1//\//_}@$2" folder=$1 part=$2 rc; shift 2
  rm -rf "$d"; mkdir -p "$d/r"
  if [ "$part" = - ]; then # (one program that is told its cases)
    (cd "$root/$folder" && timeout -k 10 2400 bash ./cases.sh "$d/r/-.tsv" "$@") >"$d/log" 2>&1 </dev/null
  else
    (cd "$root/$folder/$part" && RESULTS_DIR="$d/r" timeout -k 10 2400 bash ./part.sh) >"$d/log" 2>&1 </dev/null
  fi; rc=$?
  if [ $rc = 0 ] && [ -s "$d/r/$part.tsv" ]; then mv "$d/r/$part.tsv" "$d/table.tsv"
  else echo "::warning::$folder, $part: exit $rc, no table"; tail -n 30 "$d/log" | cut -c1-300; return 1; fi
}

# Runs a script that is a program of its own. The scripts exit 0 with a message when they could
# not test.
alone() { # SCRIPT -> writes a table of one line
  local d="$work/${1//\//_}@alone" rc
  rm -rf "$d"; mkdir -p "$d"
  (cd "$root" && timeout -k 10 2400 bash "$1") >"$d/log" 2>&1 </dev/null; rc=$?
  if [ $rc -gt 1 ] || grep -qE '^(harness failed|broken:|not steady)' "$d/log"; then tail -n 30 "$d/log" | cut -c1-300; return 1; fi
  printf '%s\t%s\n' "$([ $rc = 1 ] && echo DIFF || echo SAME)" "$(basename "$1")" >"$d/table.tsv"
}

# How many times slower ox-sqlite was, in the slowest of the cases that differ; nothing when one of
# them has another difference than its time, or no measured time.
slowdown() { # LOG
  local c o x r max=0
  while IFS=$'\t' read -r _ c o x; do
    if [[ $x =~ \;\ ratio\ ([0-9.]+)x,\ ([0-9.]+)x$ ]]; then # (checks/6-variant-hunt-2)
      r=$(printf '%s\n' "${BASH_REMATCH[@]:1}" | sort -g | tail -n 1)
      # (the result comes first, then "; n=" in the part speed or "; rows=" in the part tz)
      [[ $o =~ ^(.*)\;\ (n|rows)=[0-9]+\;\ [^\;]*$ ]] && o=${BASH_REMATCH[1]} || return
      [[ $x =~ ^(.*)\;\ (n|rows)=[0-9]+\;\ [^\;]*\;\ ratio\ [^\;]*$ ]] && x=${BASH_REMATCH[1]} || return
      [ "$o" = "$x" ] || return
    else # (checks/6-variant-hunt-5/api)
      [ "$o" = "the original's time" ] || return
      r=$(sed -nE "s/^$c: original ([0-9]+) us, ox-sqlite ([0-9]+) us$/\1 \2/p" "$1" | awk '$1 > 0 {printf "%.2f", $2 / $1; exit}')
    fi
    [ -n "$r" ] || return
    max=$(printf '%s\n' "$max" "$r" | sort -g | tail -n 1)
  done < <(grep '^DIFF' "$work/lines")
  echo "$max"
}

# The result for one script: what the table says about its cases, against its state on the list.
judge() { # TABLE STATE ACCEPTED -> prints the result; the lines of the cases are in $work/lines
  : >"$work/lines"
  [ -f "$1" ] || { echo BROKEN; return; }
  local re text times
  if [ "${#ask[@]}" = 0 ]; then cat "$1" >"$work/lines"
  else
    if [ "$part" = - ]; then re=$(IFS='|'; echo "${ask[*]}") text=""; else re=${ask[1]} text=${ask[2]:-}; fi
    grep -E "^[A-Z_]+"$'\t'"($re)"$'\t' "$1" >"$work/lines" || { echo "BROKEN: no such case"; return; }
    # (a third argument: only a difference with this text counts)
    if [ -n "$text" ]; then
      awk -F'\t' -v t="$text" -v OFS='\t' '$1 == "DIFF" && !index($0, t) {$1 = "SAME"} {print}' "$work/lines" >"$work/l"
      mv "$work/l" "$work/lines"
    fi
  fi
  local other=""
  grep -qvE '^(SAME|DIFF)'$'\t' "$work/lines" && other=" (and unsteady)"
  if grep -q '^DIFF' "$work/lines"; then
    case "$2" in
      fixed-slow) # (a limit of its own: see list.tsv)
        times=$(slowdown "$(dirname "$1")/log")
        if [ -n "$3" ] && [ -n "$times" ] && [ -z "$other" ] && awk -v t="$times" -v l="$3" 'BEGIN {exit !(t < l)}'
        then echo "SLOW: $times times"; else echo "IS BACK$other"; fi ;;
      fixed) echo "IS BACK$other" ;;
      open) echo "known$other" ;;
      new) echo "not on the list: differs$other" ;;
      accepted) if grep '^DIFF' "$work/lines" | cut -f2- | grep -qvP "^($3)"; then echo "IS BACK$other"; else echo "accepted$other"; fi ;;
      *) echo BROKEN ;;
    esac
  elif [ -n "$other" ]; then
    case "$2" in open|accepted) echo "known (unsteady)" ;; new) echo "not on the list: unsteady" ;; *) echo UNSTEADY ;; esac
  else
    case "$2" in fixed*) echo ok ;; open|accepted) echo "MAY BE FIXED" ;; new) echo "not on the list: same" ;; *) echo BROKEN ;; esac
  fi
}

report() { # RESULT SCRIPT ISSUES STATE UNIT_DIR
  printf '| %s | %s | %s | %s |\n' "$1" "#${3//,/, #}" "${2#checks/}" "$4" >>"$out/summary.md"
  case "$1" in "IS BACK"*|BROKEN*|UNSTEADY) failed=1; echo "::error::$1: ox-sqlite#$3, $2" ;; esac
  echo "RESULT: $1 (issue $3, $4): $2"
  [ "$1" = ok ] && [ "$4" != fixed-slow ] && return
  # (for a time, also what is within the limit)
  { if [ "$4" = fixed-slow ]; then cat "$work/lines"; else grep -v '^SAME' "$work/lines"; fi; } | cut -c1-600 | head -n 20
  # the times that the program measured for these cases
  local c; while IFS= read -r c; do grep -hE "^(TIME )?$c: .*original" "$5/log" | cut -c1-300; done < <(cut -f2 "$work/lines" | grep '^time_' | sort -u)
  # what the program of a script of its own printed
  [ "${#ask[@]}" -gt 0 ] || { echo "::group::$2"; tail -n 40 "$5/log" | cut -c1-500; echo "::endgroup::"; }
}

printf '| result | issue | script | state on the list |\n|---|---|---|---|\n' >"$out/summary.md"
rows=$work/rows
if [ "$shard" = new ]; then
  bash "$here/selftest.sh" || { echo "::error::the self-test of the judging failed"; failed=1; }
  # The list itself: every script on it exists, and every shard has work.
  while IFS=$'\t' read -r _ script _; do
    [ -f "$root/$script" ] || { echo "::error::$script is on the list and does not exist"; failed=1; }
  done < <(grep -v '^#' "$list")
  if ! cmp -s <(grep -v '^#' "$list" | cut -f1 | sort -u) <(grep -vx new "$here/SHARDS" | sort -u); then
    echo "::error::list.tsv and SHARDS do not name the same shards"; failed=1
  fi
  comm -23 <(scripts | sort) <(grep -v '^#' "$list" | cut -f2 | sort) | sed 's/$/\t?\tnew\t/' >"$rows"
else
  grep "^$shard"$'\t' "$list" | cut -f2- >"$rows"
fi

# Which program each script needs
: >"$work/units"
while IFS=$'\t' read -r script _ <&3; do
  mapfile -t ask < <(asks "$script")
  folder=$(dirname "$(dirname "$script")")
  if [ "${#ask[@]}" = 0 ]; then unit=$script; part=alone
  elif [ -d "$root/$folder/${ask[0]}" ]; then unit=$folder; part=${ask[0]}
  else unit=$folder; part=-; fi
  printf '%s\t%s\t%s\n' "$unit" "$part" "$script" >>"$work/units"
done 3<"$rows"

while IFS=$'\t' read -r unit part <&4; do
  told=()
  if [ "$part" = - ]; then # every case that one of the scripts names
    while IFS=$'\t' read -r _ _ script; do mapfile -t -O "${#told[@]}" told < <(asks "$script"); done \
      < <(grep -F "$unit"$'\t'-$'\t' "$work/units")
    mapfile -t told < <(printf '%s\n' "${told[@]}" | sort -u)
  fi
  dir="$work/${unit//\//_}@$part"
  for try in 1 2; do
    t=$SECONDS
    if [ "$part" = alone ]; then alone "$unit"; else program "$unit" "$part" ${told[@]+"${told[@]}"}; fi
    echo "=== $unit, $part: try $try, $((SECONDS - t)) s"
    again=0
    while IFS=$'\t' read -r script issues state accepted <&3; do
      grep -qxF "$unit"$'\t'"$part"$'\t'"$script" "$work/units" || continue
      mapfile -t ask < <(asks "$script")
      done_with=$work/done/${script//\//_}; mkdir -p "$work/done"
      [ -e "$done_with" ] && continue
      r=$(judge "$dir/table.tsv" "$state" "$accepted")
      # Once more: what the runner may have broken, and a time, which something else can disturb.
      if [ $try = 1 ]; then case "$state:$r" in
        *:BROKEN|fixed-slow:"IS BACK"*|fixed*:UNSTEADY) again=1; echo "$r at the first try, once more: $script"; continue ;;
      esac; fi
      touch "$done_with"; report "$r" "$script" "$issues" "$state" "$dir"
    done 3<"$rows"
    [ $again = 1 ] || break
  done
done 4< <(cut -f1,2 "$work/units" | sort -u)

# Nothing may be left out silently.
n=$(ls "$work/done" 2>/dev/null | wc -l)
[ "$n" = "$(wc -l <"$rows")" ] || { echo "::error::$n of $(wc -l <"$rows") scripts were judged"; failed=1; }
{ echo "### Old bugs, shard $shard"; cat "$out/summary.md"; } >>"${GITHUB_STEP_SUMMARY:-/dev/null}"
exit $failed
