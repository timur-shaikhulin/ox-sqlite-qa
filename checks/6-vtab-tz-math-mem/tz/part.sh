#!/usr/bin/env bash
# Real installed IANA time zones (1900-2100) via TZ=Region/City on both engines'
# sqlite3 shells. Only standard zones from /usr/share/zoneinfo/ are used.
# Writes $RESULTS_DIR/tz.tsv:
#   SAME|DIFF|FLAKY <TAB> case <TAB> original <TAB> ox-sqlite
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
: "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}" "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR"
RESULTS_DIR=$(cd "$RESULTS_DIR" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tsv="$RESULTS_DIR/tz.tsv"
: >"$tsv"
mkdir -p "$work/out"

if [ ! -d /usr/share/zoneinfo ]; then
  echo "HARNESS FAILURE: /usr/share/zoneinfo is missing" >&2
  exit 1
fi

run_sql() { # ENGINE TZ SQL
  local eng=$1 tz=$2 sql=$3 out rc=0
  local bin=$ORIG_SQLITE3
  [ "$eng" = ox ] && bin=$OX_SQLITE3
  out=$(
    unset TZDIR
    export LC_ALL=C TZ="$tz"
    timeout -k 5 30 "$bin" :memory: "$sql" 2>&1
  ) || rc=$?
  [ "$rc" -eq 0 ] || out="exit=$rc $out"
  printf '%s' "$out" | tr '\t\n' '  '
}

one_case() { # NAME TZ SQL
  local name=$1 tz=$2 sql=$3 o1 o2 x1 x2 o x v
  o1=$(run_sql orig "$tz" "$sql")
  x1=$(run_sql ox "$tz" "$sql")
  o2=$(run_sql orig "$tz" "$sql")
  x2=$(run_sql ox "$tz" "$sql")
  o=$o1 x=$x1
  if [ "$o1" != "$o2" ] || [ "$x1" != "$x2" ]; then
    v=FLAKY
    [ "$o1" = "$o2" ] || o="$o1 || $o2"
    [ "$x1" = "$x2" ] || x="$x1 || $x2"
  elif [ "$o1" = "$x1" ]; then
    v=SAME
  else
    v=DIFF
  fi
  printf '%s\t%s\t%s\t%s\n' "$v" "$name" "$o" "$x" >"$work/out/$name"
}

STD_SQL="SELECT
  datetime('1901-12-14 12:00:00','localtime'),
  datetime('1918-06-15 12:00:00','localtime'),
  datetime('1935-01-15 12:00:00','localtime'),
  datetime('1945-07-01 12:00:00','localtime'),
  datetime('1950-06-01 12:00:00','localtime'),
  datetime('1969-12-31 23:59:59','localtime'),
  datetime('1970-01-01 00:00:00','localtime'),
  datetime('1985-07-15 12:00:00','localtime'),
  datetime('2000-02-29 12:00:00','localtime'),
  datetime('2024-01-15 12:00:00','localtime'),
  datetime('2024-07-15 12:00:00','localtime'),
  datetime('2037-11-15 12:00:00','localtime'),
  datetime('2038-01-19 03:14:07','localtime'),
  datetime('2038-01-19 03:14:08','localtime'),
  datetime('2045-01-15 12:00:00','localtime'),
  datetime('2045-07-15 12:00:00','localtime'),
  datetime('2060-06-15 12:00:00','localtime'),
  datetime('2099-08-01 12:00:00','localtime'),
  datetime('2100-02-28 12:00:00','localtime'),
  datetime('2100-03-01 12:00:00','localtime'),
  datetime('1950-06-01 12:00:00','utc'),
  datetime('2024-01-15 12:00:00','utc'),
  datetime('2024-07-15 12:00:00','utc'),
  datetime('2037-11-15 12:00:00','utc'),
  datetime('2045-01-15 12:00:00','utc'),
  datetime('2045-07-15 12:00:00','utc'),
  datetime('2099-08-01 12:00:00','utc'),
  strftime('%s %Y-%m-%d %H:%M:%S','2037-12-25 12:00:00','localtime'),
  strftime('%s %Y-%m-%d %H:%M:%S','2045-07-15 12:00:00','utc');"

cases=()
add_zone() {
  local name=$1 tz=$2 sql=${3:-$STD_SQL}
  [ -f "/usr/share/zoneinfo/$tz" ] || return 0
  cases+=("$name")
  while [ "$(jobs -rp | wc -l)" -ge 4 ]; do wait -n || true; done
  one_case "$name" "$tz" "$sql" &
}

add_zone control_utc UTC
add_zone tz_berlin Europe/Berlin
add_zone tz_london Europe/London
add_zone tz_dublin Europe/Dublin
add_zone tz_lisbon Europe/Lisbon
add_zone tz_azores Atlantic/Azores
add_zone tz_nuuk America/Nuuk
add_zone tz_new_york America/New_York
add_zone tz_chicago America/Chicago
add_zone tz_denver America/Denver
add_zone tz_los_angeles America/Los_Angeles
add_zone tz_st_johns America/St_Johns
add_zone tz_havana America/Havana
add_zone tz_santiago America/Santiago
add_zone tz_sao_paulo America/Sao_Paulo
add_zone tz_sydney Australia/Sydney
add_zone tz_adelaide Australia/Adelaide
add_zone tz_lord_howe Australia/Lord_Howe
add_zone tz_darwin Australia/Darwin
add_zone tz_eucla Australia/Eucla
add_zone tz_auckland Pacific/Auckland
add_zone tz_chatham Pacific/Chatham
add_zone tz_norfolk Pacific/Norfolk
add_zone tz_easter Pacific/Easter
add_zone tz_apia Pacific/Apia
add_zone tz_kiritimati Pacific/Kiritimati
add_zone tz_honolulu Pacific/Honolulu
add_zone tz_tokyo Asia/Tokyo
add_zone tz_shanghai Asia/Shanghai
add_zone tz_kolkata Asia/Kolkata
add_zone tz_kathmandu Asia/Kathmandu
add_zone tz_tehran Asia/Tehran
add_zone tz_jerusalem Asia/Jerusalem
add_zone tz_gaza Asia/Gaza
add_zone tz_beirut Asia/Beirut
add_zone tz_cairo Africa/Cairo
add_zone tz_casablanca Africa/Casablanca
add_zone tz_johannesburg Africa/Johannesburg
add_zone tz_troll Antarctica/Troll

# Transition boundary sweeps (UTC -> localtime is unique at every second)
add_zone tz_berlin_spring_boundaries Europe/Berlin "SELECT
  datetime('2024-03-31 00:59:59','localtime'), datetime('2024-03-31 01:00:00','localtime'), datetime('2024-03-31 01:00:01','localtime'),
  datetime('2037-03-29 00:59:59','localtime'), datetime('2037-03-29 01:00:00','localtime'), datetime('2037-03-29 01:00:01','localtime'),
  datetime('2045-03-26 00:59:59','localtime'), datetime('2045-03-26 01:00:00','localtime'), datetime('2045-03-26 01:00:01','localtime');"

add_zone tz_berlin_fall_boundaries Europe/Berlin "SELECT
  datetime('2024-10-27 00:59:59','localtime'), datetime('2024-10-27 01:00:00','localtime'), datetime('2024-10-27 01:30:00','localtime'), datetime('2024-10-27 02:00:00','localtime'),
  datetime('2037-10-25 00:59:59','localtime'), datetime('2037-10-25 01:00:00','localtime'), datetime('2037-10-25 01:30:00','localtime'), datetime('2037-10-25 02:00:00','localtime'),
  datetime('2045-10-29 00:59:59','localtime'), datetime('2045-10-29 01:00:00','localtime'), datetime('2045-10-29 01:30:00','localtime'), datetime('2045-10-29 02:00:00','localtime');"

add_zone tz_new_york_boundaries America/New_York "SELECT
  datetime('2024-03-10 06:59:59','localtime'), datetime('2024-03-10 07:00:00','localtime'),
  datetime('2024-11-03 05:59:59','localtime'), datetime('2024-11-03 06:00:00','localtime'),
  datetime('2037-11-01 05:59:59','localtime'), datetime('2037-11-01 06:00:00','localtime'),
  datetime('2040-03-11 06:59:59','localtime'), datetime('2040-03-11 07:00:00','localtime'),
  datetime('2040-11-04 05:59:59','localtime'), datetime('2040-11-04 06:00:00','localtime');"

add_zone tz_sydney_boundaries Australia/Sydney "SELECT
  datetime('2024-04-06 15:59:59','localtime'), datetime('2024-04-06 16:00:00','localtime'),
  datetime('2024-10-05 15:59:59','localtime'), datetime('2024-10-05 16:00:00','localtime'),
  datetime('2037-10-03 15:59:59','localtime'), datetime('2037-10-03 16:00:00','localtime'),
  datetime('2037-12-31 12:00:00','localtime'), datetime('2038-01-15 12:00:00','localtime'),
  datetime('2045-04-01 15:59:59','localtime'), datetime('2045-04-01 16:00:00','localtime'),
  datetime('2045-09-30 15:59:59','localtime'), datetime('2045-09-30 16:00:00','localtime');"

add_zone tz_dublin_boundaries Europe/Dublin "SELECT
  datetime('2024-03-31 00:59:59','localtime'), datetime('2024-03-31 01:00:00','localtime'),
  datetime('2024-10-27 00:59:59','localtime'), datetime('2024-10-27 01:00:00','localtime'),
  datetime('2037-10-25 00:59:59','localtime'), datetime('2037-10-25 01:00:00','localtime'),
  datetime('2037-12-15 12:00:00','localtime'), datetime('2038-01-15 12:00:00','localtime'),
  datetime('2045-03-26 00:59:59','localtime'), datetime('2045-03-26 01:00:00','localtime'),
  datetime('2045-10-29 00:59:59','localtime'), datetime('2045-10-29 01:00:00','localtime');"

add_zone tz_lord_howe_boundaries Australia/Lord_Howe "SELECT
  datetime('2024-04-06 14:59:59','localtime'), datetime('2024-04-06 15:00:00','localtime'),
  datetime('2024-10-05 15:29:59','localtime'), datetime('2024-10-05 15:30:00','localtime'),
  datetime('2037-10-03 15:29:59','localtime'), datetime('2037-10-03 15:30:00','localtime'),
  datetime('2045-04-01 14:59:59','localtime'), datetime('2045-04-01 15:00:00','localtime'),
  datetime('2045-09-30 15:29:59','localtime'), datetime('2045-09-30 15:30:00','localtime');"

add_zone tz_chatham_boundaries Pacific/Chatham "SELECT
  datetime('2024-04-06 13:59:59','localtime'), datetime('2024-04-06 14:00:00','localtime'),
  datetime('2024-09-28 13:59:59','localtime'), datetime('2024-09-28 14:00:00','localtime'),
  datetime('2037-09-26 13:59:59','localtime'), datetime('2037-09-26 14:00:00','localtime'),
  datetime('2045-04-01 13:59:59','localtime'), datetime('2045-04-01 14:00:00','localtime');"

add_zone tz_apia_dateline Pacific/Apia "SELECT
  datetime('2011-12-29 12:00:00','localtime'),
  datetime('2011-12-30 09:59:59','localtime'),
  datetime('2011-12-30 10:00:00','localtime'),
  datetime('2011-12-31 12:00:00','localtime'),
  datetime('2011-12-29 12:00:00','utc'),
  datetime('2011-12-31 12:00:00','utc');"

add_zone tz_berlin_4vs5_sundays Europe/Berlin "SELECT
  datetime('2023-03-26 00:59:59','localtime'), datetime('2023-03-26 01:00:00','localtime'),
  datetime('2023-10-29 00:59:59','localtime'), datetime('2023-10-29 01:00:00','localtime'),
  datetime('2026-03-29 00:59:59','localtime'), datetime('2026-03-29 01:00:00','localtime'),
  datetime('2027-03-28 00:59:59','localtime'), datetime('2027-03-28 01:00:00','localtime'),
  datetime('2034-10-29 00:59:59','localtime'), datetime('2034-10-29 01:00:00','localtime'),
  datetime('2037-03-29 00:59:59','localtime'), datetime('2037-03-29 01:00:00','localtime'),
  datetime('2037-10-25 00:59:59','localtime'), datetime('2037-10-25 01:00:00','localtime');"

add_zone tz_utc_roundtrip Europe/Berlin "WITH t(x) AS (VALUES
  ('1950-06-01 12:00:00'),('1970-01-01 12:00:00'),('2000-02-29 12:00:00'),
  ('2024-01-15 12:00:00'),('2024-07-15 12:00:00'),('2037-11-15 12:00:00'),
  ('2038-01-18 12:00:00'),('2045-01-15 12:00:00'),('2045-07-15 12:00:00'),('2099-08-01 12:00:00'))
  SELECT group_concat(x || '->' || datetime(datetime(x,'localtime'),'utc'), ';') FROM t;"

add_zone tz_berlin_gap_and_fold_utc Europe/Berlin "SELECT
  datetime('2024-03-31 02:30:00','utc'),
  datetime('2024-10-27 02:30:00','utc'),
  datetime('2037-03-29 02:30:00','utc'),
  datetime('2037-10-25 02:30:00','utc');"

add_zone tz_special_transition_hours Asia/Jerusalem "SELECT
  datetime('2024-03-28 23:59:59','localtime'), datetime('2024-03-29 00:00:00','localtime'),
  datetime('2024-10-26 22:59:59','localtime'), datetime('2024-10-26 23:00:00','localtime'),
  datetime('2037-10-24 22:59:59','localtime'), datetime('2037-10-24 23:00:00','localtime');"

add_zone tz_santiago_hour24 America/Santiago "SELECT
  datetime('2024-04-07 02:59:59','localtime'), datetime('2024-04-07 03:00:00','localtime'),
  datetime('2024-09-08 03:59:59','localtime'), datetime('2024-09-08 04:00:00','localtime');"

add_zone tz_nuuk_neg_hour America/Nuuk "SELECT
  datetime('2024-03-30 23:59:59','localtime'), datetime('2024-03-31 00:00:00','localtime'),
  datetime('2024-10-26 23:59:59','localtime'), datetime('2024-10-27 00:00:00','localtime');"

add_zone tz_direct_posix_cet "CET-1CEST,M3.5.0,M10.5.0/3" "SELECT
  datetime('2024-03-31 00:59:59','localtime'), datetime('2024-03-31 01:00:00','localtime'),
  datetime('2024-10-27 00:59:59','localtime'), datetime('2024-10-27 01:00:00','localtime'),
  datetime('2045-03-26 00:59:59','localtime'), datetime('2045-03-26 01:00:00','localtime'),
  datetime('2045-07-15 12:00:00','utc'), datetime('2045-01-15 12:00:00','utc');"

add_zone tz_direct_posix_rules "<+0530>-5:30" "SELECT
  datetime('2024-01-15 12:00:00','localtime'), datetime('2024-07-15 12:00:00','localtime'),
  datetime('2045-01-15 12:00:00','utc'), datetime('2045-07-15 12:00:00','utc');"

add_zone tz_julian_and_day_zero_rules "AAA3BBB,J60/2,300/25:00" "SELECT
  datetime('2024-02-28 12:00:00','localtime'), datetime('2024-02-29 12:00:00','localtime'),
  datetime('2024-03-01 04:59:59','localtime'), datetime('2024-03-01 05:00:00','localtime'),
  datetime('2025-03-01 04:59:59','localtime'), datetime('2025-03-01 05:00:00','localtime'),
  datetime('2024-10-27 02:59:59','localtime'), datetime('2024-10-27 03:00:00','localtime');"

add_zone tz_leading_colon ":Europe/Berlin" "SELECT
  datetime('2024-01-15 12:00:00','localtime'), datetime('2024-07-15 12:00:00','localtime'),
  datetime('2045-07-15 12:00:00','localtime'), datetime('2045-07-15 12:00:00','utc');"

add_zone tz_historical_transitions_sweep Europe/Moscow "SELECT
  datetime('1985-06-15 12:00:00','localtime'), datetime('2011-01-15 12:00:00','localtime'),
  datetime('2012-01-15 12:00:00','localtime'), datetime('2015-01-15 12:00:00','localtime'),
  datetime('2037-06-15 12:00:00','localtime'), datetime('2045-06-15 12:00:00','localtime');"

add_zone tz_leap_days_and_y2k_2100 Pacific/Chatham "SELECT
  datetime('2000-02-28 12:00:00','localtime'), datetime('2000-02-29 12:00:00','localtime'),
  datetime('2024-02-28 12:00:00','localtime'), datetime('2024-02-29 12:00:00','localtime'),
  datetime('2100-02-28 12:00:00','localtime'), datetime('2100-03-01 12:00:00','localtime');"

wait

# Regional sweeps over ALL real TZif zones in /usr/share/zoneinfo (excluding posix/ and right/)
SWEEP_SQL="SELECT
  datetime('1950-06-15 12:00:00','localtime'),
  datetime('1970-01-01 00:00:00','localtime'),
  datetime('2000-02-29 12:00:00','localtime'),
  datetime('2024-01-15 12:00:00','localtime'),
  datetime('2024-07-15 12:00:00','localtime'),
  datetime('2037-11-15 12:00:00','localtime'),
  datetime('2038-01-18 12:00:00','localtime'),
  datetime('2045-01-15 12:00:00','localtime'),
  datetime('2045-07-15 12:00:00','localtime'),
  datetime('2099-08-01 12:00:00','localtime'),
  datetime('2024-01-15 12:00:00','utc'),
  datetime('2024-07-15 12:00:00','utc'),
  datetime('2037-11-15 12:00:00','utc');"

sweep_region() { # NAME REGEX
  local name=$1 re=$2
  cases+=("$name")
  (
    set -euo pipefail
    zones=$(python3 -c '
import os, re, sys
base = "/usr/share/zoneinfo"
pat = re.compile(sys.argv[1])
out = []
for root, dirs, files in os.walk(base):
    rel_root = os.path.relpath(root, base)
    if rel_root.startswith(("posix", "right")) or rel_root == ".":
        if rel_root in ("posix", "right"):
            dirs[:] = []
            continue
    for fn in files:
        p = os.path.join(root, fn)
        rel = os.path.relpath(p, base)
        if not pat.match(rel):
            continue
        try:
            with open(p, "rb") as f:
                if f.read(4) == b"TZif":
                    out.append(rel)
        except OSError:
            pass
for z in sorted(out):
    print(z)
' "$re")
    run_group() {
      local eng=$1 z res
      for z in $zones; do
        res=$(run_sql "$eng" "$z" "$SWEEP_SQL")
        printf '%s=%s\n' "$z" "$res"
      done
    }
    o1=$(run_group orig)
    x1=$(run_group ox)
    if grep -q 'exit=' <<<"$o1"; then
      printf 'DIFF\t%s\texit=1 %s\t%s\n' "$name" "$(grep -m1 'exit=' <<<"$o1" | cut -c1-200)" "see orig" >"$work/out/$name"
    elif [ "$o1" = "$x1" ]; then
      local cnt
      cnt=$(printf '%s\n' "$o1" | wc -l)
      printf 'SAME\t%s\t%s zones\t%s zones\n' "$name" "$cnt" "$cnt" >"$work/out/$name"
    else
      o2=$(run_group orig)
      x2=$(run_group ox)
      if [ "$o1" != "$o2" ] || [ "$x1" != "$x2" ]; then
        printf 'FLAKY\t%s\tflaky\tflaky\n' "$name" >"$work/out/$name"
      else
        local diff_line
        diff_line=$(diff -u <(printf '%s\n' "$o1") <(printf '%s\n' "$x1") | grep -E '^[+-][^+-]' | head -n 6 | tr '\t\n' '  ')
        printf 'DIFF\t%s\t%s\tsee diff: %s\n' "$name" "mismatch" "$diff_line" >"$work/out/$name"
      fi
    fi
  ) &
}

sweep_region tz_sweep_europe '^Europe/'
sweep_region tz_sweep_america '^America/'
sweep_region tz_sweep_asia '^Asia/'
sweep_region tz_sweep_pacific_australia '^(Australia|Pacific)/'
sweep_region tz_sweep_africa_atlantic_indian '^(Africa|Atlantic|Indian|Antarctica|Arctic)/'
wait

broken=0
for c in "${cases[@]}"; do
  if [ ! -s "$work/out/$c" ]; then
    echo "no result of the case $c"
    broken=1
    continue
  fi
  tee -a "$tsv" <"$work/out/$c"
  case $(cut -f3 "$work/out/$c") in
    *exit=*)
      echo "the original did not finish the case $c"
      broken=1
      ;;
  esac
done
exit $broken
