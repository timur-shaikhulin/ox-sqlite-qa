#!/usr/bin/env bash
# Check 6 (twentieth hunt / seventh code-diff variant hunt): real Windows (windows-2022)
# differential probes for oxlift 0.2.30 (00852431f0):
#   - handles_paths: #184 sharing/handle leaks (close, DETACH, VACUUM, VACUUM INTO,
#     Backup complete & dropped, failed open, journal_mode cycle, locking_mode=EXCLUSIVE,
#     -wal/-journal literal DB names), two-connection & two-process concurrency,
#     #183 path canonicalization & ATTACH & cwd!=db_dir & file_key, readonly & temp_store=FILE
#   - zone_crash: #185 Windows localtime/DST (named, _dstoff, nameless, non-Sunday,
#     non-zero minute, pre-1970, gap/fold) and #180 multi-file crash recovery
#     (5-file, diff dirs, relative ATTACH, Unicode).
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
: "${SHARD:?}" "${RESULTS_DIR:?}"
export MSYS_NO_PATHCONV=1
unset TZ
mkdir -p "$RESULTS_DIR"
RESULTS_DIR=$(cd "$RESULTS_DIR" && pwd)
work="$root/build/vh7-win-$SHARD"
dir='C:\qawin7'

case $SHARD in
  handles_paths)
    cases="leak_close_all_modes leak_detach_all_modes leak_vacuum_and_vacuum_into
      leak_backup_done_and_aborted leak_failed_opens leak_journal_mode_cycle
      leak_locking_mode_exclusive open_literal_suffix_names
      two_conn_same_proc_modes two_conn_wal_to_delete
      two_proc_delete_turns two_proc_wal_concurrent
      two_proc_shared_delete.shared-shared two_proc_shared_delete.shared-c two_proc_shared_delete.c-shared
      two_proc_shared_wal_to_delete.shared-shared
      paths_main_variants paths_uri_and_extended paths_attach_variants
      paths_drive_and_root_relative paths_unicode_and_long
      paths_cwd_differs_from_db paths_same_file_different_spellings
      readonly_attr_and_temp_store_file
      two_conn_wal_threads same_proc_wal_backup_concurrent
      many_conns_36_and_large_sort large_utf16_and_query_win"
    ;;
  zone_crash)
    cases="zone_europe zone_eastern zone_eastern_off zone_lord_howe zone_india zone_nepal zone_chatham
      zone_own_europe zone_own_eastern zone_own_lord_howe zone_own_nepal
      zone_own_tuesday_thursday zone_own_half_hour_transition
      attached_during.ox-c attached_during.c-ox attached_during.ox-ox
      attached_after.ox-c attached_after.c-ox attached_after.ox-ox
      attached_diff_dirs.ox-c attached_diff_dirs.c-ox attached_diff_dirs.ox-ox
      attached_relative.ox-c attached_relative.c-ox attached_relative.ox-ox
      attached_unicode.ox-c attached_unicode.c-ox attached_unicode.ox-ox"
    ;;
  *) echo "HARNESS: unknown shard $SHARD"; exit 2 ;;
esac

stop() { echo "HARNESS: $*" | tee -a "$RESULTS_DIR/summary.md"; exit 2; }

sys=libsqlite3-sys-0.40.0
sys_sha=b06e69070b7e12262b0cd90832f0a7396f142a2b330181255562decf9f0c6215
get_c() {
  . "$root/ci/versions.env" || return 1
  curl -fsSL --retry 3 -o sys.crate "https://static.crates.io/crates/libsqlite3-sys/$sys.crate" &&
    echo "$sys_sha *sys.crate" | sha256sum -c - && tar xzf sys.crate &&
    curl -fsSL --retry 3 -o sqlite.zip "https://sqlite.org/$SQLITE_YEAR/sqlite-amalgamation-$SQLITE_VERNUM.zip" &&
    /c/Windows/System32/tar.exe -xf sqlite.zip --strip-components=1 -C "$sys/sqlite3" '*/sqlite3.c' '*/sqlite3.h' '*/sqlite3ext.h'
}

build() { # NAME TARGET-FOLDER CARGO-ARGUMENTS...
  local name=$1 target=$2 rc; shift 2
  cp -r "$here/probe" "$name" && cat >>"$name/Cargo.toml" || return 1
  ( cd "$name" && CARGO_TARGET_DIR="../$target" cargo build --release "$@" 2>&1 ) >"$name.log"; rc=$?
  [ $rc -eq 0 ] || { tail -n 100 "$name.log"; return 1; }
  echo "$name:$(grep Finished "$name.log")"
  cp "$target/release/vh7-win-probe.exe" "$name.exe"
}

rm -rf "$work"; mkdir -p "$work"; cd "$work" || exit 2
ox=$(cygpath -m "$("$root/ci/fetch_ox_src.sh")")/crates/ox-rusqlite
engines="c ox"
get_c || stop "cannot get SQLite's C"
build c target-c <<EOF || stop "rusqlite does not build"
rusqlite = { version = "=0.43.0", features = ["bundled", "backup"] }
[patch.crates-io]
libsqlite3-sys = { path = "../$sys" }
EOF
build ox target-ox <<EOF || stop "ox-rusqlite does not build"
rusqlite = { package = "ox-rusqlite", path = "$ox", features = ["backup"] }
EOF
if [[ $cases == *shared* ]]; then
  engines="c ox shared"
  build shared target-shared --features unix <<EOF || stop "ox-rusqlite with byte_range_locks does not build"
rusqlite = { package = "ox-rusqlite", path = "$ox", features = ["backup", "byte_range_locks"] }
EOF
fi
echo "Windows: $(cmd /c ver | tr -d '\r\n'), $(rustc -V), ox-sqlite $(cd "$root/build/ox-src" && git rev-parse HEAD)"
version=
for e in $engines; do
  v=$("./$e.exe" version 2>version.id | tr -d '\r')
  echo "SQLite in $e: $v, $(tr -d '\r' <version.id)"
  [ -n "$v" ] && [ "$v" = "${version:-$v}" ] || stop "the engines are not the same version of SQLite"
  version=$v
done

named() { tzutil /s "$1" && [ "$(tzutil /g)" = "$1" ]; }
own() {
  [ "$(pwsh -NoProfile -Command "& '$(cygpath -m "$here")/own-zone.ps1' $*" | tr -d '\r')" = set ] &&
    [[ $(tzutil /g 2>&1) == *Failed* ]]
}
set_zone() {
  case $1 in
    zone_europe) named "W. Europe Standard Time" ;;
    zone_eastern) named "Eastern Standard Time" ;;
    zone_eastern_off) named "Eastern Standard Time_dstoff" ;;
    zone_lord_howe) named "Lord Howe Standard Time" ;;
    zone_india) named "India Standard Time" ;;
    zone_nepal) named "Nepal Standard Time" ;;
    zone_chatham) named "Chatham Islands Standard Time" ;;
    zone_own_europe) own -Bias -60 -Summer -60 -Start 3,0,5,2 -End 10,0,5,3 ;;
    zone_own_eastern) own -Bias 300 -Summer -60 -Start 3,0,2,2 -End 11,0,1,2 ;;
    zone_own_lord_howe) own -Bias -630 -Summer -30 -Start 10,0,1,2 -End 4,0,1,2 ;;
    zone_own_nepal) own -Bias -345 -Summer 0 ;;
    zone_own_tuesday_thursday) own -Bias 300 -Summer -60 -Start 3,2,2,2 -End 11,4,1,2 ;;
    zone_own_half_hour_transition) own -Bias 300 -Summer -60 -Start 3,0,2,2,30 -End 11,0,1,2,30 ;;
  esac
}
if [ "$SHARD" = zone_crash ]; then
  zone_before=$(tzutil /g)
  trap 'tzutil /s "$zone_before"; echo "the zone is $(tzutil /g) again"' EXIT
fi

run_one() { # OUT CASE WRITER READER
  local rc
  timeout -k 5 300 "./$3.exe" "$2" "$dir" "$(cygpath -w "$work/$3.exe")" "$(cygpath -w "$work/$4.exe")" >"$1.raw" 2>"$1.err"; rc=$?
  tr -d '\r' <"$1.raw" >"$1"
  [ $rc -eq 0 ] || echo "ended with $rc: $(tr -d '\r' <"$1.err" | grep -A1 'panicked at' | tail -n 1)" >>"$1"
  return $rc
}

tsv="$RESULTS_DIR/$SHARD.tsv"
: >"$tsv"
table="$RESULTS_DIR/summary.md"
{
  echo "### Windows ($SHARD): SQLite $version, C vs ox-sqlite"
  echo "| case | verdict | C | ox-sqlite |"
  echo "|---|---|---|---|"
} >"$table"

broken=0
for case in $cases; do
  base=${case%%.*}
  pair=ox-ox
  [[ $case == *.* ]] && pair=${case#*.}
  writer=${pair%-*}
  reader=${pair#*-}
  if [[ $base == zone_* ]]; then
    if ! set_zone "$base"; then
      echo "HARNESS: cannot set zone $base"
      broken=1
      continue
    fi
    if [[ $base == zone_own_* ]]; then
      echo "--- reg query for $base ---"
      reg query 'HKLM\SYSTEM\CurrentControlSet\Control\TimeZoneInformation' | tr -d '\r' || true
    fi
  fi

  o1_f="c.$base.1"
  o2_f="c.$base.2"
  x1_f="ox.$case.1"
  x2_f="ox.$case.2"

  run_one "$o1_f" "$base" c c || true
  run_one "$x1_f" "$base" "$writer" "$reader" || true
  if [[ $base == attached_* ]]; then
    cp "$o1_f" "$o2_f"
    cp "$x1_f" "$x2_f"
  else
    run_one "$o2_f" "$base" c c || true
    run_one "$x2_f" "$base" "$writer" "$reader" || true
  fi

  o1=$(tr '\n' ' ' <"$o1_f" | sed 's/  */ /g; s/ *$//')
  o2=$(tr '\n' ' ' <"$o2_f" | sed 's/  */ /g; s/ *$//')
  x1=$(tr '\n' ' ' <"$x1_f" | sed 's/  */ /g; s/ *$//')
  x2=$(tr '\n' ' ' <"$x2_f" | sed 's/  */ /g; s/ *$//')

  if [ -z "$o1" ] || [[ "$o1" == *"ended with"* ]] || [[ "$o1" == *"WRONG"* ]]; then
    echo "HARNESS: C control failed on $case: $o1"
    broken=1
  fi

  if [ "$o1" != "$o2" ] || [ "$x1" != "$x2" ]; then
    v=FLAKY
    [ "$o1" = "$o2" ] || o1="$o1 || $o2"
    [ "$x1" = "$x2" ] || x1="$x1 || $x2"
  elif [ "$o1" = "$x1" ]; then
    v=SAME
  else
    v=DIFF
  fi

  printf '%s\t%s\t%s\t%s\n' "$v" "$case" "$o1" "$x1" >>"$tsv"
  echo "=== $case: $v"
  if [ "$v" != SAME ]; then
    echo "--- C ---"
    cat "$o1_f"
    echo "--- ox ---"
    cat "$x1_f"
  fi
  for ef in "$o1_f.err" "$x1_f.err"; do
    if [ -s "$ef" ]; then
      echo "--- stderr $ef ---"
      tail -n 20 "$ef" | tr -d '\r'
    fi
  done
  c_short=$(printf '%s' "$o1" | sed 's/|/\\|/g' | cut -c1-120)
  x_short=$(printf '%s' "$x1" | sed 's/|/\\|/g' | cut -c1-120)
  echo "| $case | $v | $c_short | $x_short |" >>"$table"
done

cut -f1 "$tsv" | sort | uniq -c
[ -z "${GITHUB_STEP_SUMMARY:-}" ] || cat "$table" >>"$GITHUB_STEP_SUMMARY"
exit $broken
