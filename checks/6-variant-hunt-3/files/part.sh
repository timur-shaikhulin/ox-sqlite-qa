#!/usr/bin/env bash
# Third variant hunt, files: files, locks, journals and time zones.
# Writes $RESULTS_DIR/files.tsv:
#   SAME|DIFF|FLAKY <TAB> case <TAB> original <TAB> ox-sqlite
# Names that begin with control_ are expected to be SAME.
#
# 1. tz_*: the two shells with a value of TZ or a zone file (no cargo build).
# 2. The rest: probe/, one program over rusqlite 0.44.0 with the original
#    SQLite 3.55.0 and over ox-rusqlite. Each case runs in its own process and
#    directory, twice on each engine. The original opens files with the VFS
#    "unix" by name (QA_VFS), as rusqlite's own build does, ox-rusqlite with its
#    default, "unix-excl"; the cases vfs_* name one VFS on both. Where another
#    process takes part with the default VFS, SQLite refuses it as well, so the
#    documented "one process per file" is not what is compared.
#
# Exit 1 when the original does not get through a case (or, for a time zone,
# gives no result): the case is wrong then, whatever its verdict.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
: "${RESULTS_DIR:?}" "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}"
mkdir -p "$RESULTS_DIR"
RESULTS_DIR=$(cd "$RESULTS_DIR" && pwd)
orig_sh=$(realpath "$ORIG_SQLITE3")
ox_sh=$(realpath "$OX_SQLITE3")
work=$(mktemp -d)
trap 'chmod -R u+rwX "$work" 2>/dev/null || true; rm -rf "$work"' EXIT
tsv="$RESULTS_DIR/files.tsv"
: >"$tsv"
broken=0
note() { printf 'SKIPPED %s: %s\n' "$1" "$2" | tee -a "$RESULTS_DIR/skipped.txt"; }

report() { # CASE ORIG1 ORIG2 OX1 OX2
  local v o=$2 x=$4
  if [ "$2" != "$3" ] || [ "$4" != "$5" ]; then
    v=FLAKY
    [ "$2" = "$3" ] || o="$2 || $3"
    [ "$4" = "$5" ] || x="$4 || $5"
  elif [ "$2" = "$4" ]; then v=SAME
  else v=DIFF
  fi
  printf '%s\t%s\t%s\t%s\n' "$v" "$1" "$o" "$x" | tee -a "$tsv"
}

# ---- time zones, with the shells
zones=/usr/share/zoneinfo
# winter, summer, between the dates of Europe and those of the United States
# (spring, autumn); the hour before and after Europe's changes; the last hour
# of a leap year and of another; years SQLite moves into another one; to UTC
moments="'2024-01-15 12:00:00' '2024-07-03 09:46:40' '2024-03-20 12:00:00' '2024-10-29 12:00:00' '2024-03-31 00:59:59' '2024-03-31 01:00:00' '2024-10-27 00:59:59' '2024-10-27 01:00:00' '2024-12-31 23:30:00' '2023-12-31 23:30:00' '1950-07-01 12:00:00' '2100-07-01 12:00:00'"
tz_sql="SELECT "
while read -r -d "'" _ && IFS= read -r -d "'" m; do
  tz_sql+="strftime('%m-%d %H:%M:%S','$m','localtime'), "
done <<<"$moments"
tz_sql+="strftime('%m-%d %H:%M:%S','2024-01-15 12:00:00','utc'), strftime('%m-%d %H:%M:%S','2024-07-03 09:46:40','utc');"

ask() { # BIN TZ SQL
  local out rc=0
  out=$(TZ=$2 timeout -k 5 30 "$1" -batch :memory: "$3" 2>&1) || rc=$?
  out=${out//"$work"/DIR}
  printf 'rc=%s %s' "$rc" "$out" | tr '\t\n' '  '
}
zone_case() { # CASE TZ
  local o1 o2
  o1=$(ask "$orig_sh" "$2" "$tz_sql")
  o2=$(ask "$orig_sh" "$2" "$tz_sql")
  report "$1" "$o1" "$o2" "$(ask "$ox_sh" "$2" "$tz_sql")" "$(ask "$ox_sh" "$2" "$tz_sql")"
  case $o1 in 'rc=0 '?*) ;; *) echo "the original failed in the case $1"; broken=1 ;; esac
}

zone_case control_tz_rule 'CET-1CEST,M3.5.0,M10.5.0/3'
# bytes after what a rule needs
zone_case tz_blank_after_rule 'CET-1CEST,M3.5.0,M10.5.0/3 '
zone_case tz_blank_after_rule_without_time 'CET-1CEST,M3.5.0,M10.5.0 '
zone_case tz_carriage_return_after_rule $'CET-1CEST,M3.5.0,M10.5.0/3\r'
zone_case tz_comma_after_rule 'EST5EDT,M3.2.0,M11.1.0,'
zone_case tz_blank_after_offset 'CET-1 '
zone_case tz_carriage_return_after_offset $'MSK-3\r'
zone_case tz_blank_after_offset_west 'EST5 '
zone_case tz_blank_after_summer_name 'CET-1CEST '
zone_case tz_blank_before_rule ' CET-1'
zone_case tz_half_hour_as_a_fraction 'IST-5.5'
zone_case tz_short_summer_name 'CET-1CE'
# dates that are missing, or not as POSIX has them
zone_case tz_one_date 'CET-1CEST,M3.5.0'
zone_case tz_one_date_and_comma 'CET-1CEST,M3.5.0/2,'
zone_case tz_no_date_and_comma 'CET-1CEST,'
zone_case tz_no_date_summer_offset 'CET-1CEST-2'
zone_case tz_semicolons 'CET-1CEST;M3.5.0;M10.5.0/3'
zone_case tz_small_letters 'cet-1cest,m3.5.0,m10.5.0/3'
zone_case tz_month_13 'CET-1CEST,M13.1.0,M10.5.0/3'
zone_case tz_week_6 'CET-1CEST,M3.6.0,M10.5.0/3'
zone_case tz_day_j366 'CET-1CEST,J60,J366'
zone_case tz_day_366 'CET-1CEST,J60,366'
zone_case tz_one_digit_minutes_in_time 'CET-1CEST,M3.5.0,M10.5.0/3:5'
# offsets
zone_case tz_offset_005 'XXX-005'
zone_case tz_offset_one_digit_minutes 'XXX-5:3'
zone_case tz_offset_0530 'IST-0530'
zone_case tz_offset_plus_0300 'BRT+0300'
zone_case tz_offset_25 'XXX-25'
zone_case tz_offset_99_minutes 'XXX-5:99'
zone_case tz_offset_blank 'CET- 1'
zone_case tz_offset_seconds 'XXX-5:30:15'
zone_case tz_offset_24 'XXX-24'
zone_case tz_summer_offset_0200 'CET-1CEST-0200,M3.5.0,M10.5.0/3'
# rules POSIX or its extensions allow
zone_case tz_two_digit_month 'CET-1CEST,M03.5.0/02:00:00,M10.5.0/03:00:00'
zone_case tz_days_j 'CET-1CEST,J89,J300/3'
zone_case tz_days_n 'CET-1CEST,89,300/3'
zone_case tz_day_365_in_other_years 'CET-1CEST,365/-10,60'
zone_case tz_negative_times '<-03>3<-02>,M3.5.0/-2,M10.5.0/-1'
zone_case tz_time_over_24h 'EST5EDT,M3.2.0/170,M11.1.0/50'
zone_case tz_negative_summer_time 'IST-1GMT0,M10.5.0,M3.5.0/1'
zone_case tz_south 'AEST-10AEDT,M10.1.0,M4.1.0/3'
zone_case tz_summer_all_year_east 'CET-1CEST,0/0,J365/25'
zone_case tz_summer_all_year_west 'EST5EDT,0/0,J365/25'
zone_case tz_summer_all_year_negative 'XXX-2<+01>-1,0/0,J365/23'
zone_case tz_long_name 'ABCDEFGHIJKLMNOPQRSTUVWXYZABCDEFGHIJKLMNOPQRSTUVWXYZ-3'
zone_case tz_colon_rule ':CET-1'
zone_case tz_missing_file ':/no/such/file'
zone_case tz_directory "$work"

# zone files
if command -v zic >/dev/null && [ -f "$zones/tzdata.zi" ] && zic -b fat -d "$work/fat" "$zones/tzdata.zi" 2>/dev/null; then
  mkdir -p "$work/made"
  if python3 -I "$here/craft.py" "$work/fat/Europe/Berlin" "$work/made"; then
    zone_case control_tz_file_fat ":$work/fat/Europe/Berlin"
    for f in v1_only footer_empty footer_of_another_zone footer_one_date \
      footer_without_newline bytes_after_footer cut_in_the_middle no_bytes; do
      zone_case "tz_file_$f" ":$work/made/$f"
    done
  else
    note "tz_file_*" "craft.py failed"
  fi
  if [ -f "$zones/leapseconds" ] && zic -L "$zones/leapseconds" -d "$work/right" "$zones/tzdata.zi" 2>/dev/null; then
    zone_case tz_file_leap_seconds ":$work/right/Europe/Berlin"
    zone_case tz_file_leap_seconds_utc ":$work/right/UTC"
  else
    note "tz_file_leap_seconds*" "no leapseconds file, or zic failed"
  fi
  if zic -b slim -r @1700000000 -d "$work/cut" "$zones/tzdata.zi" 2>/dev/null; then
    zone_case tz_file_range_from_2023 ":$work/cut/Europe/Berlin"
  else
    note tz_file_range_from_2023 "zic -r failed"
  fi
  cat >"$work/own.zi" <<'EOF'
Zone Test/SummerFirst 1:00 1:00 CEST 2005 Jan 1
 1:00 - CET
Zone Test/OddOffsets 5:53:28 - LMT 1980
 5:30:20 - ODD 2010 Jun 1
 -0:44:30 - NEG
EOF
  if zic -d "$work/own" "$work/own.zi" 2>/dev/null; then
    zone_case tz_file_first_type_is_summer ":$work/own/Test/SummerFirst"
    zone_case tz_file_offsets_with_seconds ":$work/own/Test/OddOffsets"
    export TZDIR="$work/own"
    zone_case tz_file_in_tzdir Test/OddOffsets
    unset TZDIR
  else
    note "tz_file_first_type_is_summer and the like" "zic failed"
  fi
else
  note "tz_file_*" "no zic or no $zones/tzdata.zi here"
fi

# every zone of the machine: sums over times 7 h 17 min apart, 1970 to 2037.
# The value lists the zones whose sums differ between two runs.
all_sql="WITH RECURSIVE c(i,t) AS (SELECT 0, 1000000 UNION ALL SELECT i+1, t+26220 FROM c WHERE t<2145000000) SELECT sum((unixepoch(t,'unixepoch','localtime')-t)*(i%9973+1)), sum(iif(i%8=0,(unixepoch(t,'unixepoch','utc')-t)*(i%9973+1),0)) FROM c;"
bad_orig='' bad_ox='' differ='' n=0
began=$SECONDS
while IFS= read -r z; do
  if [ $((SECONDS - began)) -gt 420 ]; then
    note "tz_every_zone, from $z on" "out of time"
    break
  fi
  [ "$(head -c 4 "$zones/$z")" = TZif ] || continue
  n=$((n + 1))
  o1=$(ask "$orig_sh" "$z" "$all_sql")
  o2=$(ask "$orig_sh" "$z" "$all_sql")
  x1=$(ask "$ox_sh" "$z" "$all_sql")
  x2=$(ask "$ox_sh" "$z" "$all_sql")
  case $o1 in 'rc=0 '?*) ;; *) echo "the original failed for the zone $z: $o1"; broken=1 ;; esac
  [ "$o1" = "$o2" ] || bad_orig+=" $z"
  [ "$x1" = "$x2" ] || bad_ox+=" $z"
  if [ "$o1" != "$x1" ]; then
    differ+=" $z"
    printf 'zone %s: original %s, ox-sqlite %s\n' "$z" "$o1" "$x1"
  fi
done < <(cd "$zones" 2>/dev/null && find . -type f -printf '%P\n' | grep -Ev '^(posix|right)/' | LC_ALL=C sort)
if [ "$n" -gt 0 ]; then
  if [ -n "$bad_orig$bad_ox" ]; then
    printf 'FLAKY\ttz_every_zone\t%s zones, not the same twice:%s\tnot the same twice:%s\n' "$n" "$bad_orig" "$bad_ox"
  elif [ -n "$differ" ]; then
    printf 'DIFF\ttz_every_zone\t%s zones\t%s of them differ:%s\n' "$n" "$(wc -w <<<"$differ")" "${differ:0:600}"
  else
    printf 'SAME\ttz_every_zone\t%s zones\tall the same\n' "$n"
  fi | tee -a "$tsv"
else
  note tz_every_zone "no $zones here"
fi

# ---- the probe
oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_rusqlite=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"
mkdir -p "$work/lib"
cp "$root/build/orig/libsqlite3_orig.a" "$work/lib/libsqlite3.a"

cp -r "$here/probe" "$work/probe-orig"
cp -r "$here/probe" "$work/probe-ox"
echo 'rusqlite = "=0.44.0"' >>"$work/probe-orig/Cargo.toml"
echo "rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\" }" >>"$work/probe-ox/Cargo.toml"

SQLITE3_LIB_DIR="$work/lib" SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1 \
  RUSTFLAGS="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl" \
  CARGO_TARGET_DIR="$work/target-orig" \
  timeout -k 10 400 cargo build --release --manifest-path "$work/probe-orig/Cargo.toml"
CARGO_TARGET_DIR="$work/target-ox" \
  timeout -k 10 700 cargo build --release --manifest-path "$work/probe-ox/Cargo.toml"
orig="$work/target-orig/release/files-probe"
ox="$work/target-ox/release/files-probe"

run() { # ENGINE CASE TAG
  local dir="$work/run/$2-$3" out rc=0
  mkdir -p "$dir"
  case $1 in
    orig) out=$(QA_VFS=unix timeout -k 5 20 "$orig" "$2" "$dir" 2>"$dir.err") || rc=$? ;;
    ox) out=$(env -u QA_VFS timeout -k 5 20 "$ox" "$2" "$dir" 2>"$dir.err") || rc=$? ;;
  esac
  if [ "$rc" -ne 0 ]; then
    # (the panic's message: the line after "panicked at FILE")
    out="exit=$rc $out $(grep -m1 -A1 'panicked at' "$dir.err" | tail -n 1 || true)"
  fi
  # (a message may name the case's directory, which differs between runs)
  out=${out//"$dir"/DIR}
  printf '%s' "$out" | tr '\t\n' '  '
}

cases="control_version control_read_write_reopen writable_after_first_open
  writable_after_first_open_attach writable_after_first_open_wal
  control_writable_after_first_closed read_only_after_first_open hard_link_second_name
  control_hard_link_first_closed renamed_open_new_name renamed_write_through_old
  deleted_write_through_old replaced_by_rename symlink_and_real_name symlink_to_missing_file
  symlink_nofollow_flag symlink_loop lock_kept_after_closing_read_write
  lock_kept_after_closing_flag_read_only lock_kept_after_closing_uri_read_only
  lock_kept_after_closing_unread lock_kept_after_closing_through_symlink
  lock_kept_after_closing_two_read_only lock_exclusive_after_read_only_refused
  lock_free_when_read_only_closed_last read_only_reader_blocks_commit vfs_unix_two_processes
  vfs_unix_dotfile_two_processes vfs_unix_excl_two_processes vfs_unix_none_two_processes
  vfs_unix_lock_kept_after_closing_read_only vfs_unix_free_after_blocked_commit
  wal_read_only_follows_writer wal_read_only_first_then_writer wal_read_only_closed_last
  wal_vfs_unix_one_process wal_crashed_read_write wal_crashed_mode_ro wal_crashed_immutable
  wal_crashed_readonly_shm wal_crashed_directory_not_writable wal_directory_not_writable
  directory_not_writable hot_journal_read_write hot_journal_uri_mode_ro
  hot_journal_file_not_writable hot_journal_immutable hot_journal_read_only_then_read_write
  hot_journal_through_symlink hot_journal_directory_not_writable hot_journal_cut_short
  journal_that_is_none open_odd_paths open_long_paths tz_changed_same_connection
  tz_changed_new_connection control_tz_set_before_first_use"
# (file modes do not bind root)
as_root=" writable_after_first_open writable_after_first_open_attach writable_after_first_open_wal
 control_writable_after_first_closed read_only_after_first_open hot_journal_file_not_writable
 hot_journal_directory_not_writable wal_crashed_directory_not_writable wal_directory_not_writable
 directory_not_writable open_odd_paths "
for c in $cases; do
  if [ "$(id -u)" = 0 ] && grep -qw -- "$c" <<<"$as_root"; then
    note "$c" "needs a user that is not root"
    continue
  fi
  o1=$(run orig "$c" o1)
  o2=$(run orig "$c" o2)
  report "$c" "$o1" "$o2" "$(run ox "$c" x1)" "$(run ox "$c" x2)"
  case "$o1$o2" in *exit=*) echo "the original did not finish the case $c"; broken=1 ;; esac
done
exit $broken
