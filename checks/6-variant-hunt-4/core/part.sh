#!/usr/bin/env bash
# Fourth variant hunt, the runtime under the engine: memory, mathematics, time
# zones, and how long callbacks live. probe/ is one binary with both engines:
# the original is this repository's libsqlite3_orig.a (same version and
# options), reached through its C API.
# All databases are in memory, so no VFS and no file lock is involved.
# Each case runs in its own process and directory, twice on each engine.
# Writes $RESULTS_DIR/core.tsv:
#   SAME|DIFF|FLAKY <TAB> case <TAB> original <TAB> ox-sqlite
# Names that begin with control_ are expected to be SAME.
# Exit 1 when the original did not get through a case, a case could not be
# prepared or there was no time left for it, or the build failed.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
: "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR"
RESULTS_DIR=$(cd "$RESULTS_DIR" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tsv="$RESULTS_DIR/core.tsv"
: >"$tsv"
ulimit -c 0
export LC_ALL=C
unset TZ TZDIR
broken=0
last=2000 # seconds: no case is started later than this

oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_crate=$(realpath "$oxsrc/$OX_CRATE_DIR")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"
cp -r "$here/probe" "$work/probe"
printf '\n[dependencies]\nox-sqlite = { path = "%s" }\n' "$ox_crate" >>"$work/probe/Cargo.toml"
QA_ORIG_LIB_DIR="$root/build/orig" CARGO_TARGET_DIR="$work/target" \
  timeout -k 10 900 cargo build --release --manifest-path "$work/probe/Cargo.toml"
probe="$work/target/release/core-probe"
echo "built after $SECONDS s"

missing() { # CASE WHY
  echo "NOT RUN: $1: $2"
  broken=1
}

# go SECONDS COMMAND...: its output in one line (tabs stay)
go() {
  local limit=$1 dir out why rc=0
  shift
  dir=$(mktemp -d "$work/run.XXXXXX")
  out=$(cd "$dir" && exec timeout -k 5 "$limit" "$@" 2>"$dir/err") || rc=$?
  if [ "$rc" -eq 124 ] || [ "$rc" -eq 137 ]; then
    # (137 is also what a process gets that is killed for its memory)
    out="TIMEOUT or killed, exit=$rc, limit $limit s"
  elif [ "$rc" -ne 0 ]; then
    # (the panic's message is the line after "panicked at FILE")
    why=$(grep -m1 -A1 'panicked at' "$dir/err" | tail -n 1 || true)
    [ -n "$why" ] || why=$(tail -n 1 "$dir/err")
    out="exit=$rc $out $(printf '%s' "$why" | tr '\t' ' ' | cut -c1-300)"
  fi
  rm -rf "$dir"
  printf '%s' "$out" | tr '\n' ' '
}

# The second run; one that hangs is not run again.
again() { # FIRST SECONDS COMMAND...
  local first=$1
  shift
  case $first in TIMEOUT*) printf '%s' "$first" ;; *) go "$@" ;; esac
}

write() { # VERDICT CASE ORIGINAL OX
  printf '%s\t%s\t%s\t%s\n' "$1" "$2" "$3" "$4" | tee -a "$tsv"
}
original_ok() { # CASE RESULTS
  case "$2" in *exit=*) echo "the original did not finish the case $1"; broken=1 ;; esac
}

# engines SECONDS NAME CASE [VARIABLE=VALUE...]
engines() {
  local limit=$1 name=$2 c=$3 o1 o2 x1 x2 v o x
  shift 3
  if [ $SECONDS -gt $last ]; then missing "$name" "no time left"; return; fi
  o1=$(go "$limit" env "$@" "$probe" orig "$c")
  o2=$(again "$o1" "$limit" env "$@" "$probe" orig "$c")
  x1=$(go "$limit" env "$@" "$probe" ox "$c")
  x2=$(again "$x1" "$limit" env "$@" "$probe" ox "$c")
  o=$o1 x=$x1
  if [ "$o1" != "$o2" ] || [ "$x1" != "$x2" ]; then
    v=FLAKY
    [ "$o1" = "$o2" ] || o="$o1 || $o2"
    [ "$x1" = "$x2" ] || x="$x1 || $x2"
  elif [ "$o1" = "$x1" ]; then v=SAME
  else v=DIFF
  fi
  write "$v" "$name" "$o" "$x"
  original_ok "$name" "$o1$o2"
}

# Time of one statement. DIFF when ox-sqlite is over 3 times slower in both
# pairs, or answers otherwise; FLAKY when the pairs disagree or the original
# needed under 50 ms.
slow() { # ORIG_RUN OX_RUN -> yes, no or short
  awk -v a="${1##*$'\t'}" -v b="${2##*$'\t'}" \
    'BEGIN { if (a < 50000000) print "short"; else if (b > 3 * a) print "yes"; else print "no" }'
}
show_time() {
  case "$1" in
    *$'\t'*) printf '%s in %d ms' "${1%%$'\t'*}" $((${1##*$'\t'} / 1000000)) ;;
    *) printf '%s' "$1" ;;
  esac
}
timed() { # NAME CASE [VARIABLE=VALUE...]
  local name=$1 c=$2 o1 o2 x1 x2 s1 s2 v
  shift 2
  if [ $SECONDS -gt $last ]; then missing "$name" "no time left"; return; fi
  o1=$(go 60 env "$@" "$probe" orig "$c")
  x1=$(go 60 env "$@" "$probe" ox "$c")
  o2=$(again "$o1" 60 env "$@" "$probe" orig "$c")
  x2=$(again "$x1" 60 env "$@" "$probe" ox "$c")
  if [ "${o1%%$'\t'*}" != "${o2%%$'\t'*}" ] || [ "${x1%%$'\t'*}" != "${x2%%$'\t'*}" ]; then v=FLAKY
  elif [ "${o1%%$'\t'*}" != "${x1%%$'\t'*}" ]; then v=DIFF
  else
    s1=$(slow "$o1" "$x1") s2=$(slow "$o2" "$x2")
    if [ "$s1" = short ] || [ "$s1" != "$s2" ]; then v=FLAKY
    elif [ "$s1" = yes ]; then v=DIFF
    else v=SAME
    fi
  fi
  write "$v" "$name" "$(show_time "$o1"), $(show_time "$o2")" "$(show_time "$x1"), $(show_time "$x2")"
  original_ok "$name" "$o1$o2"
}

# ---- mathematics
engines 60 control_version control_version
for c in asinh_just_above_2 asinh_just_above_2pow28; do engines 60 "$c" "$c"; done
for f in acos acosh asin asinh atan atanh ceil cos cosh degrees exp floor ln log \
  log2 radians sin sinh sqrt tan tanh trunc; do
  engines 60 "math_1_$f" "math_1_$f"
done
for f in pow atan2 mod log round; do engines 60 "math_2_$f" "math_2_$f"; done

# ---- memory: speed, then holes. One case at a time: up to about 3.6 GB each.
for c in strings_of_many_sizes strings_of_many_sizes_after_gaps groups_of_growing_strings; do
  timed "time_$c" "time_$c"
done
free -m || true
for c in control_holes_with_room holes_then_large_block holes_then_block_of_300_mib \
  sql_holes_then_large_value every_size_in_turn; do
  engines 150 "$c" "$c"
done

# ---- registrations without memory, and what they own
for c in function_any function16_any function_v2_any function_utf8 \
  function_any_over_utf8 window_function_any rtree_geometry rtree_query module \
  module_replaced fts5_tokenizer fts5_tokenizer_v2 fts5_function clientdata; do
  engines 90 "nomem_$c" "nomem_$c"
done
for c in function_v2 window_function module drop_modules_after_other_bytes \
  clientdata auxdata pointers autovacuum_pages rtree_query \
  preupdate_hook_replaced_in_itself auto_extensions_that_change_the_list; do
  engines 60 "life_$c" "life_$c"
done

# ---- time zones: rules
# tz NAME TZ [VARIABLE=VALUE...]: every quarter of an hour, and every year
tz() {
  local name=$1 zone=$2
  shift 2
  engines 60 "tz_dense_$name" tz_dense "TZ=$zone" "$@"
  engines 60 "tz_years_$name" tz_years "TZ=$zone" "$@"
}
tz utc UTC0
tz rule_southern 'AEST-10AEDT,M10.1.0,M4.1.0/3'
tz rule_changes_before_midnight '<-02>2<-01>,M3.5.0/-1,M10.5.0/0'
tz rule_half_an_hour 'LHST-10:30LHDT-11,M10.1.0,M4.1.0'
tz rule_negative_summer 'IST-1GMT0,M10.5.0,M3.5.0/1'
tz rule_summer_all_year 'XXX3YYY,J1/0,J365/23'
tz rule_three_hours_on_one_day 'AAA0BBB-3,M6.1.0,M6.1.0/1'
tz rule_both_at_two 'CET-1CEST,M3.5.0,M3.5.0'
tz rule_days_later 'XXX-2YYY,M3.4.4/50,M10.4.4/50'

# ---- time zones: files as zic writes them
zones=/usr/share/zoneinfo
leap=""
if command -v zic >/dev/null && [ -f "$zones/tzdata.zi" ] &&
  zic -b fat -d "$work/fat" "$zones/tzdata.zi" && zic -b slim -d "$work/slim" "$zones/tzdata.zi"; then
  for z in Australia/Lord_Howe Europe/Dublin Africa/Casablanca America/Sao_Paulo Pacific/Apia \
    America/St_Johns Pacific/Chatham Africa/Monrovia Antarctica/Troll America/Nuuk Asia/Gaza Asia/Kolkata; do
    n=$(printf '%s' "$z" | tr / _)
    tz "slim_$n" "$z" "TZDIR=$work/slim"
    engines 60 "tz_dense_fat_$n" tz_dense "TZ=$z" "TZDIR=$work/fat"
  done
  if [ -f "$zones/leapseconds" ] && zic -b slim -L "$zones/leapseconds" -d "$work/right" "$zones/tzdata.zi"; then
    leap=$work/right
    tz leap_seconds_slim_Berlin Europe/Berlin "TZDIR=$leap"
    tz leap_seconds_slim_UTC UTC "TZDIR=$leap"
  else
    missing tz_leap_seconds "no leapseconds file, or zic failed"
  fi

  # where the C library looks for a file
  m() { # NAME TZ TZDIR
    engines 60 "tz_moments_$1" tz_moments "TZ=$2" "TZDIR=$3"
  }
  mkdir -p "$work/india" "$work/named"
  cp "$work/fat/Asia/Kolkata" "$work/india/Universal"
  cp "$work/fat/Asia/Kolkata" "$work/named/CET-1CEST"
  m empty_tz_file_Universal_is_india "" "$work/india"
  m colon_alone_file_Universal_is_india ":" "$work/india"
  [ -z "$leap" ] || m empty_tz_file_Universal_has_leap_seconds "" "$leap"
  m file_named_like_a_rule CET-1CEST "$work/named"
  m tzdir_empty Europe/Berlin ""
  m tzdir_not_there Europe/Berlin "$work/nowhere"
  m tzdir_not_there_rule CET-1CEST,M3.5.0,M10.5.0/3 "$work/nowhere"
  m path_dots Europe/../Europe/Berlin "$work/fat"
  m path_two_slashes Europe//Berlin "$work/fat"
  m path_slash_at_the_end Europe/Berlin/ "$work/fat"
  m path_is_a_directory Europe "$work/fat"

  # a rule without dates takes them from the file "posixrules"
  for from in fat/America/New_York slim/America/New_York fat/Europe/Berlin slim/Europe/Berlin fat/Asia/Kolkata fat/UTC; do
    n=$(printf '%s' "$from" | tr / _)
    mkdir -p "$work/rules_$n"
    cp "$work/$from" "$work/rules_$n/posixrules"
    m "posixrules_$n" CET-1CEST "$work/rules_$n"
  done
  mkdir -p "$work/rules_none"
  m posixrules_none CET-1CEST "$work/rules_none"
  engines 60 tz_years_posixrules_fat_New_York tz_years TZ=CET-1CEST "TZDIR=$work/rules_fat_America_New_York"

  timed time_localtime_slim_Berlin time_localtime TZ=Europe/Berlin "TZDIR=$work/slim"
  timed time_utc_slim_Berlin time_utc TZ=Europe/Berlin "TZDIR=$work/slim"
  [ -z "$leap" ] || timed time_localtime_leap_seconds_Berlin time_localtime TZ=Europe/Berlin "TZDIR=$leap"
else
  missing "tz files" "no zic or no $zones/tzdata.zi here, or zic failed"
fi

# ---- time zones: files zic does not write (craft.py says what is in them)
mkdir -p "$work/crafted"
if python3 -I "$here/craft.py" "$work/crafted" >"$work/crafted.txt"; then
  while read -r n; do
    case $n in control_*) name=control_tz_file_${n#control_} ;; *) name=tz_file_$n ;; esac
    engines 60 "$name" tz_moments "TZ=:$work/crafted/$n" </dev/null
  done <"$work/crafted.txt"
else
  missing "tz_file_*" "craft.py failed"
fi

timed time_localtime_rule time_localtime TZ=CET-1CEST,M3.5.0,M10.5.0/3
timed time_utc_rule time_utc TZ=CET-1CEST,M3.5.0,M10.5.0/3
timed time_localtime_tz_not_set time_localtime

echo "finished after $SECONDS s"
exit $broken
