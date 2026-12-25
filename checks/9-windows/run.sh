#!/usr/bin/env bash
# Check 9: ox-rusqlite on a real Windows, compared with rusqlite over SQLite's C. README.md says what
# is compared and how it is judged. Env: SHARD, RESULTS_DIR. Runs in Git Bash (ci/run_shard.sh).
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
: "${SHARD:?}" "${RESULTS_DIR:?}"
export MSYS_NO_PATHCONV=1 # Git Bash would turn tzutil's /g into a path
unset TZ
work="$root/build/9-windows"
dir='C:\qawin' # (short: the paths of #182 are made in it)

# CASE.WRITER-READER: the engines of the processes a case starts, ox-ox if not said
#   c       rusqlite 0.43.0, SQLite's C with its VFS win32
#   ox      ox-rusqlite as it is by default
#   unix    ox-rusqlite, the file opened with ?vfs=unix: its documented way to share a file
#   locks   ox-rusqlite with the feature byte_range_locks
#   shared  both
case $SHARD in
  files) cases="basics wal vacuum backup threads
    cross_delete cross_delete.ox-c cross_delete.c-ox cross_wal cross_wal.ox-c cross_wal.c-ox
    path_ascii path_letters path_japanese_480 path_japanese_537
    name_backslash name_forward name_relative name_lower_drive
    others_delete others_truncate others_persist others_wal journal_deleted" ;;
  memory) cases="memory_value memory_value_file memory_rows memory_cache memory_index memory_vacuum
    memory_value_beside_7 memory_value_file_beside_7 memory_rows_beside_7
    memory_cache_beside_7 memory_index_beside_7 memory_vacuum_beside_7" ;;
  crash) cases="attached_during.ox-c attached_during.c-ox attached_during.ox-ox
    attached_after.ox-c attached_after.c-ox attached_after.ox-ox
    kill_delete.ox-ox kill_delete.ox-c kill_delete.c-ox kill_wal.ox-ox kill_wal.ox-c kill_wal.c-ox" ;;
  processes) cases="turns turns.ox-c turns.c-ox wait_for_close wait_for_close.ox-c wait_for_close.c-ox
    read_and_write read_and_write.ox-c read_and_write.c-ox busy busy.ox-c busy.c-ox copy
    busy.unix-unix busy.shared-shared busy.shared-c busy.c-shared copy.unix-unix copy.shared-shared
    busy.locks-locks busy.locks-c copy.locks-locks
    read_and_write.unix-unix read_and_write.shared-shared read_and_write.shared-c read_and_write.c-shared" ;;
  zone) cases="zone_europe zone_eastern zone_eastern_off zone_lord_howe zone_india
    zone_own_europe zone_own_eastern zone_own_lord_howe zone_own_nepal" ;;
  *) echo "HARNESS: unknown shard $SHARD"; exit 2 ;;
esac

stop() { echo "HARNESS: $*" | tee -a "$RESULTS_DIR/summary.md"; exit 2; }

# --- the engines ---------------------------------------------------------------------------------

# rusqlite's own SQLite is another version, so the crate that brings it gets the source of the version
# ox-sqlite translates.
sys=libsqlite3-sys-0.40.0
sys_sha=b06e69070b7e12262b0cd90832f0a7396f142a2b330181255562decf9f0c6215
get_c() {
  . "$root/ci/versions.env" || return 1
  curl -fsSL --retry 3 -o sys.crate "https://static.crates.io/crates/libsqlite3-sys/$sys.crate" &&
    echo "$sys_sha *sys.crate" | sha256sum -c - && tar xzf sys.crate &&
    curl -fsSL --retry 3 -o sqlite.zip "https://sqlite.org/$SQLITE_YEAR/sqlite-amalgamation-$SQLITE_VERNUM.zip" &&
    /c/Windows/System32/tar.exe -xf sqlite.zip --strip-components=1 -C "$sys/sqlite3" '*/sqlite3.c' '*/sqlite3.h' '*/sqlite3ext.h'
}

build() { # NAME TARGET-FOLDER CARGO-ARGUMENTS..., with the lines for Cargo.toml on stdin
  local name=$1 target=$2 rc; shift 2
  cp -r "$here/probe" "$name" && cat >>"$name/Cargo.toml" || return 1
  ( cd "$name" && CARGO_TARGET_DIR="../$target" cargo build --release "$@" 2>&1 ) >"$name.log"; rc=$?
  [ $rc -eq 0 ] || { tail -n 100 "$name.log"; return 1; }
  echo "$name:$(grep Finished "$name.log")"
  cp "$target/release/probe.exe" "$name.exe"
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
  engines="c ox unix locks shared"
  build unix target-ox --features unix <<EOF || stop "ox-rusqlite does not build"
rusqlite = { package = "ox-rusqlite", path = "$ox", features = ["backup"] }
EOF
  build locks target-shared <<EOF || stop "ox-rusqlite with byte_range_locks does not build"
rusqlite = { package = "ox-rusqlite", path = "$ox", features = ["backup", "byte_range_locks"] }
EOF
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

# --- the time zone -------------------------------------------------------------------------------

named() { tzutil /s "$1" && [ "$(tzutil /g)" = "$1" ]; }
own() { # the arguments of own-zone.ps1
  [ "$(pwsh -NoProfile -Command "& '$(cygpath -m "$here")/own-zone.ps1' $*" | tr -d '\r')" = set ] &&
    [[ $(tzutil /g 2>&1) == *Failed* ]] # (it has no name)
}
set_zone() {
  case $1 in
    zone_europe) named "W. Europe Standard Time" ;;
    zone_eastern) named "Eastern Standard Time" ;;
    zone_eastern_off) named "Eastern Standard Time_dstoff" ;;
    zone_lord_howe) named "Lord Howe Standard Time" ;;
    zone_india) named "India Standard Time" ;;
    zone_own_europe) own -Bias -60 -Summer -60 -Start 3,0,5,2 -End 10,0,5,3 ;;
    zone_own_eastern) own -Bias 300 -Summer -60 -Start 3,0,2,2 -End 11,0,1,2 ;;
    zone_own_lord_howe) own -Bias -630 -Summer -30 -Start 10,0,1,2 -End 4,0,1,2 ;;
    zone_own_nepal) own -Bias -345 -Summer 0 ;;
  esac
}
if [ "$SHARD" = zone ]; then
  zone_before=$(tzutil /g)
  trap 'tzutil /s "$zone_before"; echo "the zone is $(tzutil /g) again"' EXIT
fi

# --- running and judging -------------------------------------------------------------------------

run() { # OUT CASE WRITER READER: what the case prints, and how it ended if not well
  local rc
  timeout -k 5 400 "./$3.exe" "$2" "$dir" "$(cygpath -w "$work/$3.exe")" "$(cygpath -w "$work/$4.exe")" >"$1.raw" 2>"$1.err"; rc=$?
  tr -d '\r' <"$1.raw" >"$1"
  [ $rc -eq 0 ] || echo "ended with $rc: $(tr -d '\r' <"$1.err" | grep -A1 'panicked at' | tail -n 1)" >>"$1"
  return $rc
}

# Words of the probe and of `run` that are never right
never='WRONG|ended with|malformed'

# Runs a case with both engines and sets `result`, and `bad` if it has to fail
compare() { # CASE
  local case=$1 base=${1%%.*} pair=ox-ox
  [[ $1 == *.* ]] && pair=${1#*.}
  bad=
  if [[ $base == zone_* ]]; then
    set_zone "$base" || { bad=1 result="HARNESS: the zone cannot be set"; return; }
  fi
  # (the original is the same for every pair of a case)
  [ -s "c.$base" ] || run "c.$base" "$base" c c
  if [ ! -s "c.$base" ] || grep -qE "$never|(disk I/O|local time|out of memory|unable to open|readonly)" "c.$base" ||
    { [[ $base == zone_* ]] && grep -q 'UTC: 2026-01-15 00:00' "c.$base"; }; then
    bad=1 result="HARNESS: the control, SQLite's C, is wrong"; return
  fi
  run "ox.$case" "$base" "${pair%-*}" "${pair#*-}"
  [ -s "ox.$case" ] || { bad=1 result="HARNESS: no output"; return; }

  if cmp -s "c.$base" "ox.$case"; then
    case $state in
      open) result="SAME, MAY BE FIXED: #$issue $case" ;;
      accepted|undecided) result="SAME, no longer differs" ;;
      *) result=SAME ;;
    esac
    return
  fi
  case $state in
    open|accepted|undecided)
      # known is only what ox-sqlite is known to print, to the letter
      if cmp -s "$here/known/$case" "ox.$case"; then result="DIFF, known ($state)"
        [ "$state" = open ] || result="DIFF, $state: $reason"
      else bad=1 result="DIFF, but not the known one"; fi ;;
    fixed) bad=1 result="DIFF, IS BACK: #$issue $case" ;;
    *) bad=1 result="DIFF, NEW" ;;
  esac
}

short() { # FILE OTHER: the first lines of FILE that OTHER does not have
  diff "$1" "$2" | sed -n 's/^< *//p' | sed 's/|/\\|/g' | cut -c1-110 | head -n 2 | awk '{printf "%s%s", (NR > 1 ? " / " : ""), $0}'
}

failed=0
table="$RESULTS_DIR/summary.md"
{
  echo "### Windows, $SHARD: SQLite $version, C and ox-sqlite"
  echo "| case | issue | state | result | what only C printed | what only ox-sqlite printed |"
  echo "|---|---|---|---|---|---|"
} >"$table"
for case in $cases; do
  IFS=$'\t' read -r issue state reason < <(awk -F'\t' -v OFS='\t' -v c="$case" '$1 == c {print $2, $3, $4}' "$here/expected.tsv")
  start=$SECONDS
  compare "$case"
  # Only a fixed bug that seems to be back gets a second try. Never a crash case, which has many rounds
  # of its own, or one with damage: a single bad time is a bug there.
  if [[ $result == *"IS BACK"* ]] && [ "$SHARD" != crash ] && ! grep -qE "$never" "ox.$case"; then
    first=$result
    echo "$case: $first; once more"; cat "ox.$case"
    compare "$case"
    [ -n "$bad" ] || result="$result (at the second try; first: $first)"
  fi
  [ -z "$bad" ] || failed=1
  c="c.${case%%.*}" o="ox.$case"
  echo "=== $case, ${issue:--}: $result ($((SECONDS - start)) s)$([ "$state" = open ] && echo ". $reason")"
  if cmp -s "$c" "$o"; then
    echo "--- both"; cat "$c"
  else
    echo "--- SQLite's C"; cat "$c"
    echo "--- ox-sqlite"; cat "$o"
  fi
  for f in "$c" "$o"; do
    if [ -s "$f.err" ]; then echo "--- details of $f, not compared"; tail -n 25 "$f.err" | tr -d '\r'; fi
  done
  if cmp -s "$c" "$o"; then only_c= only_ox=; else only_c=$(short "$c" "$o") only_ox=$(short "$o" "$c"); fi
  echo "| $case | ${issue:--} | ${state:--} | $result | $only_c | $only_ox |" >>"$table"
done
echo; cat "$table"
[ -z "${GITHUB_STEP_SUMMARY:-}" ] || cat "$table" >>"$GITHUB_STEP_SUMMARY"
if [ $failed -eq 0 ]; then echo "PASS: no unexpected difference"; else echo "FAIL"; fi
exit $failed
