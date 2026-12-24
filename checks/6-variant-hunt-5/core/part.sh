#!/usr/bin/env bash
# Fifth variant hunt, the runtime under the engine: callbacks and what belongs
# to them, the C API's edges, giving memory up, and time zones. probe/ is one
# binary with both engines: the original is this repository's
# libsqlite3_orig.a (same version and options), reached through its C API.
# Databases are in memory or a file of the process' own directory, there with
# the VFS "unix" on both sides: the original's default, and ox-sqlite's.
# Each case runs in its own process and directory, twice on each engine, four
# cases at a time; the timed ones run last, one at a time.
# Writes $RESULTS_DIR/core.tsv:
#   SAME|DIFF|FLAKY <TAB> case <TAB> original <TAB> ox-sqlite
# Of a long answer only the part about the first difference is there; the whole
# of it is in $RESULTS_DIR/whole/CASE.orig and .ox.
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
mkdir -p "$RESULTS_DIR/whole" "$work/lines"
ulimit -c 0
export LC_ALL=C
unset TZ TZDIR
broken=0
last=1000 # seconds: no case is started later than this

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
  touch "$work/broken"
}

# go SECONDS COMMAND...: its output in one line (tabs stay)
go() {
  local limit=$1 dir out why rc=0
  shift
  dir=$(mktemp -d "$work/run.XXXXXX")
  mkdir "$dir/in"
  out=$(cd "$dir/in" && exec timeout -k 5 "$limit" "$@" 2>"$dir/err") || rc=$?
  if [ "$rc" -eq 124 ] || [ "$rc" -eq 137 ]; then
    # (137 is also what a process gets that is killed for its memory)
    out="TIMEOUT or killed, exit=$rc, limit $limit s"
  elif [ "$rc" -ne 0 ]; then
    # (the panic's message is the line after "panicked at FILE")
    why=$(grep -a -m1 -A1 'panicked at' "$dir/err" | tail -n 1 || true)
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

# The two answers with a tab between them, each cut to 400 bytes about the
# first byte that differs.
cat >"$work/cut.py" <<'P'
import sys
a, b = (open(p, "rb").read() for p in sys.argv[1:3])
n = next((i for i, (x, y) in enumerate(zip(a, b)) if x != y), min(len(a), len(b)))
at = 0 if a == b or n < 500 else n - 150
size = 300 if a == b else 400
out = [(b"..." if at else b"") + s[at:at + size] + (b"..." if len(s) > at + size else b"") for s in (a, b)]
sys.stdout.buffer.write(b"\t".join(s.replace(b"\t", b" ") for s in out))
P
write() { # VERDICT CASE ORIGINAL OX: the case's line, in a file of its own
  printf '%s' "$3" >"$RESULTS_DIR/whole/$2.orig"
  printf '%s' "$4" >"$RESULTS_DIR/whole/$2.ox"
  printf '%s\t%s\t%s\n' "$1" "$2" \
    "$(python3 -I "$work/cut.py" "$RESULTS_DIR/whole/$2.orig" "$RESULTS_DIR/whole/$2.ox")" >"$work/lines/$2"
}
original_ok() { # CASE RESULTS
  case "$2" in *exit=*) echo "the original did not finish the case $1"; touch "$work/broken" ;; esac
}

compare() { # SECONDS NAME CASE [VARIABLE=VALUE...]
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
names=()
engines() { # as compare, beside up to three others
  names+=("$2")
  while [ "$(jobs -rp | wc -l)" -ge 4 ]; do wait -n || true; done
  compare "$@" </dev/null &
}

# Time of one thing. DIFF when ox-sqlite is over 3 times slower in both pairs,
# or answers otherwise; FLAKY when the pairs disagree or the original needed
# under 10 ms. (Each run is the best of three; the times go to the log.)
slow() { # ORIG_RUN OX_RUN -> yes, no or short
  awk -v a="${1##*$'\t'}" -v b="${2##*$'\t'}" \
    'BEGIN { if (a < 10000000) print "short"; else if (b > 3 * a) print "yes"; else print "no" }'
}
timed() { # CASE
  local c=$1 o1 o2 x1 x2 s1 s2 v t
  names+=("$c")
  if [ $SECONDS -gt $last ]; then missing "$c" "no time left"; return; fi
  o1=$(go 60 "$probe" orig "$c")
  x1=$(go 60 "$probe" ox "$c")
  o2=$(again "$o1" 60 "$probe" orig "$c")
  x2=$(again "$x1" 60 "$probe" ox "$c")
  echo "$c: ns: original $o1, $o2; ox-sqlite $x1, $x2" >&2
  t="within 3 times the original's time"
  if [ "${o1%%$'\t'*}" != "${o2%%$'\t'*}" ] || [ "${x1%%$'\t'*}" != "${x2%%$'\t'*}" ]; then
    v=FLAKY t="not the same answer each time"
  elif [ "${o1%%$'\t'*}" != "${x1%%$'\t'*}" ]; then v=DIFF t="another answer"
  else
    s1=$(slow "$o1" "$x1") s2=$(slow "$o2" "$x2")
    if [ "$s1" = short ] || [ "$s2" = short ]; then v=FLAKY t="too short to tell"
    elif [ "$s1" != "$s2" ]; then v=FLAKY t="over 3 times in one of two runs"
    elif [ "$s1" = yes ]; then v=DIFF t="over 3 times the original's time"
    else v=SAME
    fi
  fi
  write "$v" "$c" "${o1%%$'\t'*}" "${x1%%$'\t'*}"
  # (the verdict's reason, after the answers)
  printf '%s %s\n' "$(cat "$work/lines/$c")" "[$t]" >"$work/lines/$c.new"
  mv "$work/lines/$c.new" "$work/lines/$c"
  original_ok "$c" "$o1$o2"
}

# ---- callbacks, and the API's edges
for c in control_version control_nested_exec \
  hooks_replaced hook_replaces_itself hook_removes_itself hook_parameters \
  hook_reads_counters hook_answers authorizer_after_prepare collation_needed \
  busy_handler wal_hook unlock_notify trace nested_function \
  function_changes_itself collation_with_api collation_bytes exec_callback \
  aggregates fts5_extension interrupts \
  bindings bind_encoding_0 bind_encoding_5 bind_encoding_8 bind_misuse columns \
  conversions_utf8 conversions_utf16 function_values function_results \
  function_arguments errors prepares statements connection tables texts \
  completes builders blocks filenames arrays; do
  engines 60 "$c" "$c"
done
engines 120 grow_and_shrink grow_and_shrink
# (no original to ask: its column is what ox-sqlite documents, see panic_expected)
for c in function step final nested compare update commit rollback wal preupdate \
  trace profile progress busy authorizer exec collation_needed; do
  engines 60 "panic_$c" "panic_$c"
done

# ---- time zones: what is not quite a rule
m() { # NAME TZ [TZDIR]
  if [ $# -gt 2 ]; then engines 60 "tz_$1" tz_moments "TZ=$2" "TZDIR=$3"
  else engines 60 "tz_$1" tz_moments "TZ=$2"; fi
}
m seconds_59 XXX-5:30:59
m seconds_60 XXX-5:30:60
m minutes_60 XXX-5:60
m hours_24_59_59 XXX24:59:59
m hours_minus_24_59_59 XXX-24:59:59
m hours_eleven_digits XXX99999999999
m hours_many_zeros XXX-000000000000000000005
m two_signs XXX--5
m quoted_empty '<>-1'
m quoted_one '<A>-1'
m quoted_two '<AB>-1'
m quoted_open '<ABC-1'
m quoted_blank '<A B>-1'
m quoted_digits '<+0530>-5:30<+0630>,M3.5.0,M10.5.0'
m quoted_summer_short 'ABC-1<D>,M3.5.0,M10.5.0'
m name_of_two AB-1
m name_alone ABC
m name_and_sign ABC-
m name_lower_case cet-1cest,m3.5.0,m10.5.0/3
m name_lower_case_rule cet-1cest,M3.5.0,M10.5.0/3
m name_invalid_utf8 $'\xc3\xa9\xff-1'
m name_quoted_invalid_utf8 $'<\xff\xfe\xfd>-1'
m name_with_digit AB1C-1
m blank_before ' CET-1'
m two_colons '::CET-1'
long=$(head -c 5000 /dev/zero | tr '\0' a)
m name_of_5000 "$long-1"
m name_of_70000_with_rule "$(head -c 70000 /dev/zero | tr '\0' b)-1$long,M3.5.0,M10.5.0"
m summer_and_comma 'ABC1DEF,'
m summer_one_date 'ABC1DEF,M3.2.0'
m summer_one_date_comma 'ABC1DEF,M3.2.0,'
m summer_offset_no_dates CET-1CEST-2
m summer_offset_seconds 'CET-1CEST-1:59:59,M3.5.0,M10.5.0'
m summer_offset_far 'CET-1CEST-24:59:59,M3.5.0,M10.5.0'
m summer_offset_same 'CET-1CEST-1,M3.5.0,M10.5.0'
m summer_plus 'EST5EDT+4,M3.2.0,M11.1.0'
m month_0 'ABC1DEF,M0.2.0,M11.1.0'
m month_13 'ABC1DEF,M3.2.0,M13.1.0'
m week_0 'ABC1DEF,M3.0.0,M11.1.0'
m week_6 'ABC1DEF,M3.6.0,M11.1.0'
m weekday_7 'ABC1DEF,M3.2.7,M11.1.0'
m month_leading_zeros 'ABC1DEF,M03.02.00,M011.01.0'
m month_two_dates_only 'ABC1DEF,M3.2,M11.1'
m february_week_5 'ABC1DEF,M2.5.4,M11.1.0'
m j_0 'ABC1DEF,J0,J300'
m j_366 'ABC1DEF,J60,J366'
m j_59_60 'ABC1DEF,J59/12,J60/12'
m day_59_60 'ABC1DEF,59/12,60/12'
m day_0_365 'ABC1DEF,0,365'
m day_0_366 'ABC1DEF,0,366'
m day_366_1 'ABC1DEF,366,1'
m same_day 'ABC1DEF,J1,J1'
m mixed_dates 'ABC1DEF,M3.2.0,J300'
m at_25_61_61 'ABC1DEF,M3.2.0/25:61:61,M11.1.0'
m at_167 'ABC1DEF,M3.2.0/167,M11.1.0/-167'
m at_168 'ABC1DEF,M3.2.0/168,M11.1.0/-168'
m at_no_number 'ABC1DEF,M3.2.0/,M11.1.0'
m at_plus 'ABC1DEF,M3.2.0/+2,M11.1.0/+2'
m at_colon 'ABC1DEF,M3.2.0/2:,M11.1.0'
m date_colon 'CET-1CEST,M3.5.0:2,M10.5.0:3'
m date_third 'CET-1CEST,M3.5.0,M10.5.0/3,M12.1.0'
m date_blank 'CET-1CEST, M3.5.0, M10.5.0/3'
m date_semicolon 'CET-1CEST;M3.5.0;M10.5.0/3'
m utc_plus UTC+3
m utc_word_lower utc

# ---- time zones: files of this system
m file_posixrules posixrules
m file_etc_gmt_plus Etc/GMT+5
m file_lower_case europe/berlin
m file_text tzdata.zi
m file_null /dev/null
m file_dot .
m file_dot_dot ..
m file_home ':~'
# (the last change listed in "posixrules" is long before 2050, and what rules
# after it is not what its text says)
m undated_system_rules CET-1CEST
m undated_system_rules_south AEST-10AEDT
m undated_system_rules_west EST5EDT4
m undated_system_rules_two_hours 'XXX-2YYY-4'
for z in Europe/Berlin America/New_York Australia/Lord_Howe; do
  engines 90 "tz_seconds_$(basename "$z")" tz_seconds "TZ=$z"
done
engines 90 tz_seconds_rule tz_seconds TZ=CET-1CEST,M3.5.0,M10.5.0/3
engines 90 tz_seconds_undated tz_seconds TZ=CET-1CEST
engines 90 tz_seconds_with_seconds tz_seconds 'TZ=XXX-1:00:30YYY-1:59:45,M3.5.0/2:00:15,M10.5.0/3:00:07'

# ---- time zones: files made here
zones=/usr/share/zoneinfo
if command -v zic >/dev/null && [ -f "$zones/tzdata.zi" ] &&
  zic -b fat -d "$work/fat" "$zones/tzdata.zi" && zic -b slim -d "$work/slim" "$zones/tzdata.zi"; then
  rules() { # NAME: a new directory for a "posixrules"
    mkdir -p "$work/rules_$1"
    printf '%s' "$work/rules_$1/posixrules"
  }
  for z in slim/Europe/London fat/Europe/London slim/Australia/Lord_Howe fat/Australia/Lord_Howe \
    slim/America/Sao_Paulo fat/Africa/Casablanca slim/Etc/GMT-3; do
    n=$(printf '%s' "$z" | tr / _)
    cp "$work/$z" "$(rules "$n")"
    m "posixrules_$n" CET-1CEST "$work/rules_$n"
    m "posixrules_${n}_west" EST5EDT "$work/rules_$n"
  done
  if [ -f "$zones/leapseconds" ] && zic -b fat -L "$zones/leapseconds" -d "$work/right" "$zones/tzdata.zi"; then
    cp "$work/right/America/New_York" "$(rules leap)"
    m posixrules_leap_seconds CET-1CEST "$work/rules_leap"
  else
    missing tz_posixrules_leap_seconds "no leapseconds file, or zic failed"
  fi
  : >"$(rules empty)"
  m posixrules_empty CET-1CEST "$work/rules_empty"
  head -c 1000 /dev/zero | tr '\0' x >"$(rules garbage)"
  m posixrules_garbage CET-1CEST "$work/rules_garbage"
  head -c 300 "$work/fat/Europe/Berlin" >"$(rules cut)"
  m posixrules_cut_short CET-1CEST "$work/rules_cut"
  mkdir -p "$(rules directory)"
  m posixrules_directory CET-1CEST "$work/rules_directory"

  # A file whose last line is a rule without dates: these come from the file
  # "posixrules" again, after the last change listed.
  if python3 -I - "$work/slim/Europe/Berlin" "$work/undated" <<'P'; then
import sys
b = open(sys.argv[1], "rb").read()
at = b.rindex(b"\n", 0, len(b) - 1)
assert b[at + 1:].startswith(b"CET-1CEST,")
open(sys.argv[2], "wb").write(b[:at + 1] + b"CET-1CEST\n")
P
    for from in slim/Europe/Berlin fat/Europe/Berlin fat/America/New_York none; do
      n=footer_$(printf '%s' "$from" | tr / _)
      to=$(rules "$n")
      [ "$from" = none ] || cp "$work/$from" "$to"
      cp "$work/undated" "$work/rules_$n/Undated"
      m "undated_last_line_posixrules_${n#footer_}" Undated "$work/rules_$n"
    done
  else
    missing "tz_undated_last_line_*" "Europe/Berlin does not end as expected"
  fi
else
  missing "tz files" "no zic or no $zones/tzdata.zi here, or zic failed"
fi
wait || true
echo "all but the timed cases finished after $SECONDS s"

# ---- time
for c in function aggregate collation update_hook trace_rows progress grow_and_shrink; do
  timed "time_$c"
done

for n in "${names[@]}"; do
  if [ -f "$work/lines/$n" ]; then cat "$work/lines/$n" | tee -a "$tsv"
  else echo "NO RESULT: $n"; broken=1; fi
done
[ ! -e "$work/broken" ] || broken=1
echo "finished after $SECONDS s"
exit $broken
