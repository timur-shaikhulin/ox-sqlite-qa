#!/usr/bin/env bash
# Variant hunt 2, time zones: localtime/utc with different values of TZ, and
# without /etc/localtime. Uses the two shells only.
# Writes $RESULTS_DIR/tz.tsv: SAME|DIFF|FLAKY, case, original, ox-sqlite.
# Timed cases (over 3x slower in both pairs of runs is DIFF) print both times.
# Exit 1 when the original fails in a case, or answers UTC where the case needs
# a zone that is not UTC: the case then proves nothing, whatever its verdict.
# The machine's /etc is never changed: the cases about /etc/localtime cover
# /etc with an empty folder in a private mount namespace, and are skipped with
# a note (log and skipped.txt) where that is not possible.
set -euo pipefail
: "${RESULTS_DIR:?}" "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}"
mkdir -p "$RESULTS_DIR"
RESULTS_DIR=$(cd "$RESULTS_DIR" && pwd)
orig=$(realpath "$ORIG_SQLITE3")
ox=$(realpath "$OX_SQLITE3")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tsv=$RESULTS_DIR/tz.tsv
: >"$tsv"
zones=/usr/share/zoneinfo

line() { printf '%s\t%s\t%s\t%s\n' "$@" | tee -a "$tsv"; }
broken=0
bad() { echo "the case $1 proves nothing: $2"; broken=1; }
must_work() { # CASE RESULT...: the original's
  local c=$1 r
  shift
  for r in "$@"; do
    case $r in 'rc=0 '?*) ;; *) bad "$c" "the original answered: $r" ;; esac
  done
}
note() { printf 'SKIPPED %s: %s\n' "$1" "$2" | tee -a "$RESULTS_DIR/skipped.txt"; }

# ---- results for one value of TZ, no time
sql="SELECT datetime('2024-01-15 12:00:00','localtime'), datetime('2024-07-03 09:46:40','localtime'), datetime('2024-01-15 12:00:00','utc'), datetime('2024-07-03 09:46:40','utc'), datetime('2024-03-20 12:00:00','localtime'), datetime('2024-10-29 12:00:00','localtime');"
ask() { # BIN TZ
  local out rc=0
  out=$(TZ=$2 timeout -k 5 30 "$1" -batch :memory: "$sql" 2>&1) || rc=$?
  out=${out//"$work"/DIR}
  printf 'rc=%s %s' "$rc" "$out" | tr '\t\n' '  '
}
utc=$(ask "$orig" UTC0)
must_work utc "$utc"
zone_case() { # CASE TZ
  local o1 o2 x1 x2 v
  o1=$(ask "$orig" "$2") x1=$(ask "$ox" "$2")
  o2=$(ask "$orig" "$2") x2=$(ask "$ox" "$2")
  must_work "$1" "$o1" "$o2"
  if [ "$o1" = "$utc" ]; then bad "$1" "the original took the zone for UTC"; fi
  if [ "$o1" != "$o2" ]; then v=FLAKY; o1="$o1 || $o2"
  elif [ "$x1" != "$x2" ]; then v=FLAKY; x1="$x1 || $x2"
  elif [ "$o1" = "$x1" ]; then v=SAME
  else v=DIFF
  fi
  line "$v" "$1" "$o1" "$x1"
}

if [ -f "$zones/Europe/Berlin" ]; then
  cp -L "$zones/Europe/Berlin" "$work/localtime"
  zone_case tz_control_name Europe/Berlin
  zone_case tz_control_colon_name :Europe/Berlin
  zone_case tz_path "$zones/Europe/Berlin"
  zone_case tz_colon_path ":$zones/Europe/Berlin"
  zone_case tz_colon_path_outside_zoneinfo ":$work/localtime"
else
  note "tz_control_name, tz_path and the like" "no $zones/Europe/Berlin on this machine"
fi
zone_case tz_control_posix_with_rule CET-1CEST,M3.5.0,M10.5.0/3
zone_case tz_control_posix_no_summer CET-1
# (what C does without a rule comes from the C library: its default rule, or
# a file "posixrules" where the system has one)
if [ -e "$zones/posixrules" ]; then echo "posixrules: present"; else echo "posixrules: absent"; fi
zone_case tz_posix_no_rule_cet CET-1CEST
zone_case tz_posix_no_rule_nz NZST-12NZDT
zone_case tz_posix_no_rule_gb GMT0BST
zone_case tz_posix_no_rule_au AEST-10AEDT

# ---- /etc/localtime missing or present, in a private mount namespace
# Prints RESULT <TAB> best time in microseconds <TAB> rounds done. The whole
# process is timed; starting the shell is a few ms on both engines.
cat >"$work/inside.sh" <<'EOF'
set -u
bin=$1 layout=$2 zone=$3 sql=$4 rounds=$5 budget=$6
# Never touch the machine's own /etc: go on only in a mount namespace of our own.
[ "$(readlink /proc/self/ns/mnt)" != "$OUTER_MNT_NS" ] || exit 90
mount -t tmpfs none /etc || exit 91
[ ! -e /etc/localtime ] || exit 92
if [ "$layout" = present ]; then ln -s /usr/share/zoneinfo/Europe/Berlin /etc/localtime || exit 93; fi
if [ "$zone" = unset ]; then unset TZ; else export TZ=${zone#=}; fi
best=0 done=0 result= start=$(date +%s)
while [ "$done" -lt "$rounds" ] && { [ "$done" = 0 ] || [ $(( $(date +%s) - start )) -lt "$budget" ]; }; do
  rc=0
  t0=$(date +%s%N)
  out=$(timeout -k 5 60 "$bin" -batch :memory: "$sql" 2>&1) || rc=$?
  t1=$(date +%s%N)
  out="rc=$rc ${out//[$'\t\n']/ }"
  us=$(( (t1 - t0) / 1000 ))
  if [ "$done" = 0 ] || [ "$us" -lt "$best" ]; then best=$us; fi
  if [ "$done" = 0 ]; then result=$out; elif [ "$out" != "$result" ]; then result="rounds differ: $result || $out"; done=$((done + 1)); break; fi
  done=$((done + 1))
done
printf '%s\t%s\t%s\n' "$result" "$best" "$done"
EOF
outer=$(readlink /proc/self/ns/mnt)
via=()
inside() { "${via[@]}" env OUTER_MNT_NS="$outer" unshare "${ns[@]}" bash "$work/inside.sh" "$@"; }
usable=
for how in root sudo user; do
  case $how in
    root) [ "$(id -u)" = 0 ] || continue; via=() ns=(--mount --propagation private) ;;
    sudo) command -v sudo >/dev/null || continue; via=(sudo -n) ns=(--mount --propagation private) ;;
    user) via=() ns=(--user --map-root-user --mount --propagation private) ;;
  esac
  # (only the original decides: a failure of ox-sqlite is a result)
  if inside "$orig" missing unset "SELECT 1;" 1 1 >"$work/try" 2>"$work/try.err" && [ "$(cut -f1 "$work/try")" = "rc=0 1" ]; then
    usable=$how
    break
  fi
  tail -n 2 "$work/try.err" || true
done

field() { printf '%s' "$1" | cut -f"$2"; }
ns_run() { # BIN LAYOUT ZONE SQL ROUNDS
  local out rc=0
  out=$(inside "$1" "$2" "$3" "$4" "$5" 20 2>"$work/ns.err") || rc=$?
  if [ "$rc" -ne 0 ]; then
    # the namespace itself failed: nothing is known about the engines
    echo "no private mount namespace for a run (exit $rc)" >&2
    tail -n 3 "$work/ns.err" >&2
    return 1
  fi
  printf '%s' "$out"
}
both() { # RUN1 RUN2 -> RESULT, or both when they differ
  if [ "$(field "$1" 1)" = "$(field "$2" 1)" ]; then field "$1" 1; else printf '%s || %s' "$(field "$1" 1)" "$(field "$2" 1)"; fi
}
ms() { awk -v u="$(field "$1" 2)" -v d="$(field "$1" 3)" 'BEGIN { printf "%.1f ms (best of %d)", u / 1000, d }'; }
ratio() { awk -v a="$(field "$1" 2)" -v b="$(field "$2" 2)" 'BEGIN { printf "%.2fx", b / a }'; }
slow() { awk -v a="$(field "$1" 2)" -v b="$(field "$2" 2)" 'BEGIN { if (a < 50000) print "short"; else if (b > 3 * a) print "yes"; else print "no" }'; }

ns_case() { # CASE LAYOUT ZONE: the results only
  local o1 o2 x1 x2 ro rx v
  o1=$(ns_run "$orig" "$2" "$3" "$sql" 1); x1=$(ns_run "$ox" "$2" "$3" "$sql" 1)
  o2=$(ns_run "$orig" "$2" "$3" "$sql" 1); x2=$(ns_run "$ox" "$2" "$3" "$sql" 1)
  ro=$(both "$o1" "$o2") rx=$(both "$x1" "$x2")
  if [ "$(field "$o1" 1)" != "$(field "$o2" 1)" ] || [ "$(field "$x1" 1)" != "$(field "$x2" 1)" ]; then v=FLAKY
  elif [ "$ro" = "$rx" ]; then v=SAME
  else v=DIFF
  fi
  line "$v" "$1" "$ro" "$rx"
  must_work "$1" "$(field "$o1" 1)" "$(field "$o2" 1)"
}
speed_sql() { # ROWS
  echo "WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM c WHERE i<$1) SELECT count(*), sum(unixepoch(1600000000+(i%400000)*600,'unixepoch','localtime')) FROM c;"
}
ns_timed() { # CASE LAYOUT ZONE: many rows of localtime, timed
  local n=400000 k probe o1 o2 x1 x2 ro rx s1 s2 v q
  for k in 1 2 3 4; do # double the rows until the original needs 80 ms
    probe=$(ns_run "$orig" "$2" "$3" "$(speed_sql "$n")" 2)
    if [ "$(field "$probe" 2)" -ge 80000 ]; then break; fi
    n=$((n * 2))
  done
  q=$(speed_sql "$n")
  o1=$(ns_run "$orig" "$2" "$3" "$q" 5); x1=$(ns_run "$ox" "$2" "$3" "$q" 5)
  o2=$(ns_run "$orig" "$2" "$3" "$q" 5); x2=$(ns_run "$ox" "$2" "$3" "$q" 5)
  ro=$(both "$o1" "$o2") rx=$(both "$x1" "$x2")
  s1=$(slow "$o1" "$x1") s2=$(slow "$o2" "$x2")
  if [ "$(field "$o1" 1)" != "$(field "$o2" 1)" ] || [ "$(field "$x1" 1)" != "$(field "$x2" 1)" ]; then v=FLAKY
  elif [ "$ro" != "$rx" ]; then v=DIFF
  elif [ "$s1" = short ] || [ "$s1" != "$s2" ]; then v=FLAKY
  elif [ "$s1" = yes ]; then v=DIFF
  else v=SAME
  fi
  line "$v" "$1" "$ro; rows=$n; $(ms "$o1"), $(ms "$o2")" \
    "$rx; rows=$n; $(ms "$x1"), $(ms "$x2"); ratio $(ratio "$o1" "$x1"), $(ratio "$o2" "$x2")"
  must_work "$1" "$(field "$o1" 1)" "$(field "$o2" 1)"
}

if [ -n "$usable" ]; then
  echo "private mount namespace: $usable"
  ns_case no_etc_localtime_result missing unset
  ns_timed no_etc_localtime_speed missing unset
  if [ -f "$zones/Europe/Berlin" ]; then
    ns_case control_etc_localtime_result present unset
    if [ "$(field "$(ns_run "$orig" present unset "$sql" 1)" 1)" = "$utc" ]; then
      bad control_etc_localtime_result "the original took /etc/localtime for UTC"
    fi
    ns_timed control_etc_localtime_speed present unset
    ns_case tz_empty_etc_localtime_berlin present =
  else
    note "control_etc_localtime_*, tz_empty_etc_localtime_berlin" "no $zones/Europe/Berlin on this machine"
  fi
else
  note "no_etc_localtime_*, control_etc_localtime_*, tz_empty_etc_localtime_berlin" "no private mount namespace here"
fi
exit $broken
