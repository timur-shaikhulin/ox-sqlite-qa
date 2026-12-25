#!/usr/bin/env bash
# ox-rusqlite against rusqlite 0.44.0 over the original SQLite: waits, counts,
# files that are replaced, forked processes.
# Writes $RESULTS_DIR/rusqlite.tsv:
#   SAME|DIFF|FLAKY <TAB> case <TAB> original <TAB> ox-sqlite
#
# probe/ is one program over both. Each case runs in its own process and
# directory, twice on each engine. The original opens files with the VFS "unix"
# by name (QA_VFS), as rusqlite's own build does, ox-rusqlite with its default,
# which stands for the same inside a process.
# generic/ is only compiled.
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
dep[orig]='rusqlite = { version = "=0.44.0", features = ["functions"] }'
dep[ox]="rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\", features = [\"functions\"] }"
flags[orig]="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl"
flags[ox]=""
for e in orig ox; do
  for p in probe generic; do
    cp -r "$here/$p" "$work/$p-$e"
    echo "${dep[$e]}" >>"$work/$p-$e/Cargo.toml"
  done
  cp "$here/../../6-variant-hunt-5/files/probe/src/tools.rs" "$work/probe-$e/src/tools.rs"
done
build() { # PROGRAM ENGINE
  RUSTFLAGS="${flags[$2]}" CARGO_TARGET_DIR="$work/target-$2" \
    timeout -k 10 900 cargo build --release --manifest-path "$work/$1-$2/Cargo.toml"
}
build probe orig &
one_build=$!
build probe ox
wait "$one_build"

run() { # ENGINE CASE TAG
  local dir="$work/run/$2-$3" out rc=0
  mkdir -p "$dir"
  # (output to a file: a process that hangs after the case would keep a pipe open)
  (
    unset QA_VFS SQLITE_TMPDIR TMPDIR
    if [ "$1" = orig ]; then export QA_VFS=unix; fi
    umask 022
    ulimit -n 20000 2>/dev/null || ulimit -n "$(ulimit -Hn)"
    exec timeout -k 5 90 "$work/target-$1/release/finds-probe" "$2" "$dir" >"$dir.out" 2>"$dir.err"
  ) || rc=$?
  # (what the case forked and left, which has the directory in its arguments)
  pkill -9 -f -- "$dir" || true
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

cases="control_version
  fts_count_alone fts_count_beside_reader fts_count_with_busy_handler
  raise_abort_alone raise_abort_beside_reader
  refused_drop_count refused_drop_count_with_busy_handler
  new_table_while_locked new_column_while_locked new_index_while_locked
  deleted_and_made_again drop_of_dropped_beside_reader
  child_closes_after_parents_end child_closes_after_others_commits
  child_closes_after_parents_many_commits child_writes_after_parents_many_commits
  child_reads_in_parents_transaction"
for c in $cases; do
  while [ "$(jobs -rp | wc -l)" -ge 4 ]; do wait -n || true; done
  one "$c" &
done
wait

# Milliseconds, the least of five runs in turns, when nothing else runs. A
# difference is more than three times of at least 50 ms.
c=time_inserts_beside_connections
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

# (the first error of the compiler, without the file's place)
compiled() { # ENGINE
  local log="$work/generic-$1.log"
  if build generic "$1" >"$log" 2>&1; then echo "compiles"
  else
    cat "$log" >&2
    if grep -qE '^error\[E0310\]' "$log"; then grep -m1 -E '^error\[E0310\]' "$log"
    else echo "exit=1 $(grep -m1 -E '^error' "$log")"; fi
  fi
}
o=$(compiled orig) x=$(compiled ox) v=DIFF
[ "$o" != "$x" ] || v=SAME
printf '%s\t%s\t%s\t%s\n' "$v" compile_generic_aggregate "$o" "$x" >"$work/out/compile_generic_aggregate"

broken=0
for c in $cases time_inserts_beside_connections compile_generic_aggregate; do
  if [ ! -s "$work/out/$c" ]; then
    echo "no result of the case $c"
    broken=1
    continue
  fi
  tee -a "$tsv" <"$work/out/$c"
  case $(cut -f3 "$work/out/$c") in
    *exit=* | *"no answer"* | *"setup "* | *panic* | error*)
      echo "the original did not finish the case $c"
      broken=1
      ;;
  esac
done
exit $broken
