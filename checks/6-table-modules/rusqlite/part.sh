#!/usr/bin/env bash
# ox-rusqlite against rusqlite 0.44.0 over the original SQLite: the table
# modules (csv, generate_series, rarray) and a writable table that the program
# writes itself, and what a row of each costs.
# Writes $RESULTS_DIR/rusqlite.tsv:
#   SAME|DIFF|FLAKY <TAB> case <TAB> original <TAB> ox-sqlite
#
# probe/ is one program over both. Each case runs in its own process and
# directory, twice on each engine; a time is the least of five processes. A
# random_ case is a hash for each of 300 generated programs: part.log has the
# text of the first that differs.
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

declare -A dep flags features
dep[orig]='rusqlite = { version = "=0.44.0", features = ["array", "csvtab", "hooks", "series", "vtab"] }'
dep[ox]="rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\", features = [\"array\", \"csvtab\", \"hooks\", \"series\", \"vtab\"] }"
flags[orig]="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl"
flags[ox]=""
features[orig]="--features original"
features[ox]=""
for e in orig ox; do
  cp -r "$here/probe" "$work/probe-$e"
  echo "${dep[$e]}" >>"$work/probe-$e/Cargo.toml"
done
build() { # PROGRAM ENGINE
  RUSTFLAGS="${flags[$2]}" CARGO_TARGET_DIR="$work/target-$2" \
    timeout -k 10 900 cargo build --release ${features[$2]} --manifest-path "$work/$1-$2/Cargo.toml"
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
    exec timeout -k 5 90 "$work/target-$1/release/tables-probe" "$2" "$dir" ${4:-} >"$dir.out" 2>"$dir.err"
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

cases="control_version random_own random_csv random_series random_array"
times="time_series_count time_series_sum time_series_where
  time_array_sum time_array_lengths time_csv_count time_csv_lengths
  time_own_count time_own_sum time_own_columns"
for c in $cases; do
  while [ "$(jobs -rp | wc -l)" -ge 4 ]; do wait -n || true; done
  one "$c" &
done
wait
for c in $cases; do
  [[ $c == random_* ]] || continue
  read -ra o < <(cut -f3 "$work/out/$c")
  read -ra x < <(cut -f4 "$work/out/$c")
  for i in "${!o[@]}"; do
    if [ "${o[$i]}" != "${x[$i]:-}" ]; then
      echo "$c, program $((i + 1)): original: $(run orig "$c" d1 $((i + 1)))"
      echo "$c, program $((i + 1)): ox-sqlite: $(run ox "$c" d2 $((i + 1)))"
      break
    fi
  done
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
for c in $cases $times; do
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
