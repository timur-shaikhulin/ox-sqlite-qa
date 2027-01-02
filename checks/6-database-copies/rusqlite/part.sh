#!/usr/bin/env bash
# ox-rusqlite against rusqlite 0.44.0 over the original SQLite: a database is
# copied by Backup (in steps), Connection::backup, Connection::restore, VACUUM
# INTO and serialize: what the copy holds, the memory the process needs and
# the time.
# Writes $RESULTS_DIR/rusqlite.tsv:
#   SAME|DIFF|FLAKY <TAB> case <TAB> original <TAB> ox-sqlite
#
# probe/ is one program over both. Each case runs in its own process and
# directory, twice on each engine; a time is the least of five processes. The
# random_ case is a hash for each of 400 generated backups: part.log has the
# text of the first three that differ.
#
# Exit 1 when the original does not get through a case: the case is wrong then,
# whatever its verdict.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
: "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR"
RESULTS_DIR=$(cd "$RESULTS_DIR" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tsv="$RESULTS_DIR/rusqlite.tsv"
: >"$tsv"

oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_rusqlite=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"
mkdir -p "$work/lib" "$work/run" "$work/out"
cp "$root/build/orig/libsqlite3_orig.a" "$work/lib/libsqlite3.a"
export SQLITE3_LIB_DIR="$work/lib" SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1

declare -A dep flags
dep[orig]='rusqlite = { version = "=0.44.0", features = ["backup", "serialize"] }'
dep[ox]="rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\", features = [\"backup\", \"serialize\"] }"
flags[orig]="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl"
flags[ox]=""
for e in orig ox; do
  cp -r "$here/probe" "$work/probe-$e"
  echo "${dep[$e]}" >>"$work/probe-$e/Cargo.toml"
done
build() { # PROGRAM ENGINE
  RUSTFLAGS="${flags[$2]}" CARGO_TARGET_DIR="$work/target-$2" \
    timeout -k 10 900 cargo build --release --manifest-path "$work/$1-$2/Cargo.toml"
}
build probe orig &
one_build=$!
build probe ox
wait "$one_build"

run() { # ENGINE CASE TAG [SEED]
  local dir="$work/run/$2-$3" out rc=0
  mkdir -p "$dir"
  # (output to a file: a process that hangs after the case would keep a pipe open)
  (
    unset SQLITE_TMPDIR TMPDIR TZ
    umask 022
    exec timeout -k 5 280 "$work/target-$1/release/copies-probe" "$2" "$dir" ${4:-} >"$dir.out" 2>"$dir.err"
  ) || rc=$?
  out=$(cat "$dir.out")
  [ "$rc" = 0 ] || out="exit=$rc $out"
  if [ -s "$dir.err" ]; then
    head -c 1500 "$dir.err" | sed "s/^/$2 $3: /" >&2
  fi
  out=${out//"$dir"/DIR}
  rm -rf "$dir"
  printf '%s' "$out" | tr '\t\n' '  '
}

one() { # CASE: its line of the table, in a file of its own
  local v o x o1 o2 x1 x2
  o1=$(run orig "$1" o1)
  x1=$(run ox "$1" x1)
  o2=$(run orig "$1" o2)
  x2=$(run ox "$1" x2)
  o=$o1 x=$x1
  if [ "$o1" != "$o2" ] || [ "$x1" != "$x2" ]; then
    v=FLAKY
    [ "$o1" = "$o2" ] || o="$o1 || $o2"
    [ "$x1" = "$x2" ] || x="$x1 || $x2"
  elif [ "$o1" = "$x1" ]; then v=SAME
  else v=DIFF
  fi
  printf '%s\t%s\t%s\t%s\n' "$v" "$1" "$o" "$x" >"$work/out/$1"
}

cases="control_version write_between_steps step_in_begin_journal step_in_begin_wal rollback_between_steps_journal rollback_between_steps_wal constraint_between_steps_journal constraint_between_steps_wal random_backup empty_to_memory empty_to_wal empty_to_same copy_backup_64 copy_restore_64 copy_into_64
  copy_backup_2100 copy_restore_2100 copy_into_2100"
memory="memory_backup_500 memory_restore_500 memory_into_500"
times="time_file_to_file time_file_to_memory time_memory_to_file time_memory_to_memory
  time_into time_serialize time_deserialize"
# (one after the other: the large ones take 4 GB of the disk)
for c in $cases; do
  one "$c"
done
read -ra o < <(cut -f3 "$work/out/random_backup")
read -ra x < <(cut -f4 "$work/out/random_backup")
shown=0
for i in "${!o[@]}"; do
  if [ "${o[$i]}" != "${x[$i]:-}" ] && [ $((shown += 1)) -le 3 ]; then
    echo "random_backup, program $((i + 1)): original: $(run orig random_backup d1 $((i + 1)))"
    echo "random_backup, program $((i + 1)): ox-sqlite: $(run ox random_backup d2 $((i + 1)))"
  fi
done
echo "random_backup: $shown of ${#o[@]} programs differ"

# The most memory the process has had resident, in MB. A difference is more
# than three times, and at least 200 MB more.
for c in $memory; do
  a=$(run orig "$c" o1)
  b=$(run ox "$c" x1)
  v=SAME
  if ! [[ $a =~ ^[0-9]+$ ]]; then a="exit=1 $a"
  elif ! [[ $b =~ ^[0-9]+$ ]]; then v=DIFF
  elif [ "$b" -gt $((a * 3)) ] && [ "$b" -ge $((a + 200)) ]; then v=DIFF
  fi
  printf '%s\t%s\t%s MB\t%s MB\n' "$v" "$c" "$a" "$b" >"$work/out/$c"
done

# Milliseconds, the least of five runs in turns, when nothing else runs. A
# difference is more than three times of at least 50 ms.
for c in $times; do
  o=() x=()
  for i in 1 2 3 4 5; do
    o+=("$(run orig "$c" "o$i")")
    x+=("$(run ox "$c" "x$i")")
  done
  echo "TIME $c: original ${o[*]} ms, ox-sqlite ${x[*]} ms"
  a=$(printf '%s\n' "${o[@]}" | sort -n | head -n 1)
  b=$(printf '%s\n' "${x[@]}" | sort -n | head -n 1)
  v=SAME
  if ! [[ $a =~ ^[0-9]+$ ]]; then a="exit=1 $a"
  elif ! [[ $b =~ ^[0-9]+$ ]]; then v=DIFF
  elif [ "$a" -ge 50 ] && [ "$b" -gt $((a * 3)) ]; then v=DIFF
  fi
  printf '%s\t%s\t%s ms\t%s ms\n' "$v" "$c" "$a" "$b" >"$work/out/$c"
done

broken=0
for c in $cases $memory $times; do
  if [ ! -s "$work/out/$c" ]; then
    echo "no result of the case $c"
    broken=1
    continue
  fi
  tee -a "$tsv" <"$work/out/$c"
  case $(cut -f3 "$work/out/$c") in
    *exit=* | *"no answer"* | *"setup "* | *"setup:"* | *panic*)
      echo "the original did not finish the case $c"
      broken=1
      ;;
  esac
done
exit $broken
