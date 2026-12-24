#!/usr/bin/env bash
# Fifth variant hunt, the whole API of ox-rusqlite against rusqlite 0.44.0.
# Writes $RESULTS_DIR/api.tsv: SAME|DIFF|FLAKY <TAB> case <TAB> original
# <TAB> ox-sqlite. Names that begin with control_ are expected to be SAME.
#
# probe/src/bin/    one program per area, built over rusqlite and over
#                   ox-rusqlite. Each case runs in its own process and
#                   directory, twice on each engine.
# compile/src/bin/  small programs that compile with rusqlite: whether they
#                   compile is the result, and then what they print.
# feature_ cases    a dependency with features of rusqlite's: is it accepted?
#
# The original is linked with this repository's library, built from the same
# 3.55.0 with the options ox-sqlite was translated with, and opens files with
# the VFS "unix" by name (QA_VFS), which is what ox-sqlite's default stands
# for. The session area needs SQLite's header and libclang (rusqlite's
# session feature runs bindgen).
#
# time_ cases run alone, in turns, and print us=N, the best of three runs in
# the process; the least of three processes counts. DIFF: ox-sqlite takes
# more than three times as long as the original and at least 20 ms more. The
# times go to stderr.
#
# Exit 1: the original did not get through a case, or something did not
# build that should: the part is broken.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
: "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR"
RESULTS_DIR=$(cd "$RESULTS_DIR" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tsv="$RESULTS_DIR/api.tsv"
: >"$tsv"
mkdir -p "$work/run" "$work/out" "$work/bin/orig" "$work/bin/ox" "$work/lib" "$work/include"

oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_rusqlite=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"
cp "$root/build/orig/libsqlite3_orig.a" "$work/lib/libsqlite3.a"
broken=0

dependency() { # ENGINE FEATURES
  case $1 in
    orig) echo "rusqlite = { version = \"=0.44.0\", features = [$2] }" ;;
    ox) echo "rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\", features = [$2] }" ;;
  esac
}
copy() { # FOLDER SET FEATURES [MORE DEPENDENCIES]: a copy for each engine
  local e
  for e in orig ox; do
    cp -r "$here/$1" "$work/$1-$2-$e"
    { dependency "$e" "$3"; printf '%s\n' "${4:-}"; } >>"$work/$1-$2-$e/Cargo.toml"
  done
}
build() { # ENGINE FOLDER SET PROGRAM
  local manifest="$work/$2-$3-$1/Cargo.toml" ox=()
  if [ "$1" = orig ]; then
    SQLITE3_LIB_DIR="$work/lib" SQLITE3_INCLUDE_DIR="$work/include" \
      SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1 \
      RUSTFLAGS="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl" \
      CARGO_TARGET_DIR="$work/target-orig" \
      timeout -k 10 600 cargo build --release --manifest-path "$manifest" --bin "$4" || return 1
  else
    if [ "$2" = probe ]; then ox=(--features ox); fi
    CARGO_TARGET_DIR="$work/target-ox" \
      timeout -k 10 900 cargo build --release --manifest-path "$manifest" --bin "$4" \
      ${ox[@]+"${ox[@]}"} || return 1
  fi
  cp "$work/target-$1/release/$4" "$work/bin/$1/$4"
}

main='"modern_sqlite", "blob", "backup", "limits", "serialize", "hooks", "trace", "functions",
  "collation", "column_metadata", "column_decltype", "vtab", "array", "series", "time", "chrono",
  "uuid", "url", "serde_json", "i128_blob", "fallible_uint"'
main=$(tr -d '\n' <<<"$main")
crates='time = { version = "0.3.52", features = ["formatting", "parsing", "macros"] }
chrono = { version = "0.4.42", default-features = false, features = ["clock"] }
uuid = "1.28"
url = "2.1"
serde_json = "1.0.45"'
copy probe main "$main" "$crates"
copy probe extra '"extra_check"'
copy probe session '"modern_sqlite", "session", "hooks", "preupdate_hook"'
copy compile main "$main" "$crates"
copy compile jiff '"jiff"' 'jiff = "1"'

# The header of the session area: the one that libsqlite3-sys carries is of
# the same version as the library.
cargo fetch --manifest-path "$work/probe-session-orig/Cargo.toml"
header=$(find "${CARGO_HOME:-$HOME/.cargo}/registry/src" \
  -path '*/libsqlite3-sys-0.41.0/sqlite3/sqlite3.h' | head -n 1)
cp "$header" "$work/include/"
if ! ldconfig -p | grep -q libclang && ! ls /usr/lib/llvm-*/lib/libclang*.so* >/dev/null 2>&1; then
  sudo=""
  [ "$(id -u)" = 0 ] || sudo="sudo -n"
  $sudo apt-get update -qq || true
  $sudo apt-get install -y -qq libclang-dev || echo "libclang was not installed"
fi

lacking=" " # the areas that did not build
for area in "main conn" "main convert" "main vtabs" "main times" "extra extra" "session sessions"; do
  read -r set program <<<"$area"
  for e in orig ox; do
    if ! build "$e" probe "$set" "$program"; then
      echo "the program $program did not build ($e)"
      lacking="$lacking$program "
      broken=1
    fi
  done
done

run() { # ENGINE PROGRAM CASE TAG
  local dir="$work/run/$3-$4" out rc=0 limit=20
  [[ $3 != time_* ]] || limit=60
  mkdir -p "$dir"
  case $1 in
    orig) out=$(QA_VFS=unix timeout -k 5 $limit "$work/bin/orig/$2" "$3" "$dir" 2>"$dir.err") || rc=$? ;;
    ox) out=$(env -u QA_VFS timeout -k 5 $limit "$work/bin/ox/$2" "$3" "$dir" 2>"$dir.err") || rc=$? ;;
  esac
  if [ "$rc" = 124 ] || [ "$rc" = 137 ]; then
    out="exit=$rc (no end within $limit s) $out"
  elif [ "$rc" -ne 0 ]; then
    # (the panic's message: the line after "panicked at FILE")
    out="exit=$rc $out $(grep -m1 -A1 'panicked at' "$dir.err" | tail -n 1 || true)"
  fi
  # (a message may name the case's directory, which differs between runs)
  out=${out//"$dir"/DIR}
  rm -rf "$dir"
  printf '%s' "$out" | tr '\t\n' '  '
}
line() { # VERDICT CASE ORIGINAL OX: the case's line, in a file of its own
  printf '%s\t%s\t%s\t%s\n' "$1" "$2" "$3" "$4" >"$work/out/$2"
}
one() { # PROGRAM CASE
  local o1 o2 x1 x2 o x v
  o1=$(run orig "$1" "$2" o1)
  x1=$(run ox "$1" "$2" x1)
  o2=$(run orig "$1" "$2" o2)
  x2=$(run ox "$1" "$2" x2)
  o=$o1 x=$x1
  if [ "$o1" != "$o2" ] || [ "$x1" != "$x2" ]; then
    v=FLAKY
    [ "$o1" = "$o2" ] || o="$o1 || $o2"
    [ "$x1" = "$x2" ] || x="$x1 || $x2"
  elif [ "$o1" = "$x1" ]; then v=SAME
  else v=DIFF
  fi
  line "$v" "$2" "$o" "$x"
}
least() { # us=N ...: the least N, or the first that is no time
  local s m=""
  for s in "$@"; do
    if ! [[ $s =~ ^us=[0-9]+$ ]]; then echo "$s"; return; fi
    s=${s#us=}
    if [ -z "$m" ] || [ "$s" -lt "$m" ]; then m=$s; fi
  done
  echo "$m"
}
timed() { # PROGRAM CASE
  local o1 o2 o3 x1 x2 x3 o x v=SAME r="within 3 times the original's time"
  # (in turns, so that a slow moment of the machine meets both)
  o1=$(run orig "$1" "$2" o1); x1=$(run ox "$1" "$2" x1)
  o2=$(run orig "$1" "$2" o2); x2=$(run ox "$1" "$2" x2)
  o3=$(run orig "$1" "$2" o3); x3=$(run ox "$1" "$2" x3)
  o=$(least "$o1" "$o2" "$o3")
  x=$(least "$x1" "$x2" "$x3")
  if [[ $o =~ ^[0-9]+$ && $x =~ ^[0-9]+$ ]]; then
    echo "$2: original $o us, ox-sqlite $x us" >&2
    if [ "$x" -gt $((o * 3)) ] && [ "$x" -gt $((o + 20000)) ]; then
      v=DIFF
      r="more than 3 times the original's time"
    fi
    line "$v" "$2" "the original's time" "$r"
  else
    line DIFF "$2" "$o" "$x"
  fi
}

conn="control_version
  parameter_name_with_nul index_over_32_bits busy_timeout_over_24_days names_not_found
  names_not_found_not_ascii names_with_nul limits_out_of_range pragma_values
  pragma_values_not_supported pragma_names pragma_with_nul column_errors error_texts
  error_of_code_zero
  blob_seek_overflow blob_at_the_end zeroblob_too_big deserialize_empty_reader
  deserialize_size_not_allocatable deserialize_reader_too_short serialize_unknown_schema
  aux_index_negative function_error_variants function_returns_busy function_returns_schema_error
  function_not_created collation_errors collation_of_invalid_text
  progress_handler_of_zero_steps drop_order_of_functions_at_close drop_order_of_replaced_callbacks
  all_callbacks_dropped_at_close cached_statement_swapped drop_behavior_panic_commit_fails
  drop_behavior_commit_commit_fails
  restore_missing_source restore_source_not_a_database restore_source_locked restore_unknown_schema
  backup_both_names_unknown backup_steps open_errors"
convert="read_time_offset_date_time read_time_offset_texts read_time_offset_not_utf8
  read_time_offset_types read_time_primitive_date_time read_time_utc_date_time
  read_time_date read_time_time read_chrono_utc read_chrono_fixed read_chrono_naive
  read_chrono_date read_chrono_time write_time write_chrono read_uuid read_url read_json
  write_others wide_integers floats_and_wrappers"
vtabs="text_helpers array_values series_edges"
for m in describe in_all_at_once no_change costs no_plan bad_schema result_not_set \
  argument_gap argument_twice rhs_out_of_range collation_out_of_range in_out_of_range \
  usage_out_of_range index_text_with_nul index_text_empty index_text_not_utf8 index_text_twice \
  index_number connect_empty connect_nul connect_text connect_code connect_code_text \
  connect_unwinds plan_empty plan_nul plan_text plan_code_text open_empty open_nul open_text \
  open_code filter_empty filter_nul filter_text filter_code filter_code_text filter_other \
  filter_unwinds next_empty next_nul next_text next_code next_unwinds rowid_empty rowid_text \
  rowid_code column_empty column_nul column_text column_code column_code_text column_toobig \
  column_nomem column_other column_unwinds write_empty write_nul write_text write_code \
  write_code_text write_unwinds destroy_empty destroy_text destroy_code; do
  vtabs="$vtabs module_$m"
done
sessions="iterate_changeset iterate_stream stream_in_two_reads stream_reader_interrupted_once
  stream_reader_fails_late stream_writer_fails_second_time stream_writer_of_nothing
  stream_cut_anywhere changeset_column_out_of_range changeset_column_over_32_bits
  apply_hooks_done apply_hooks_nothing apply_hooks_filtered_out apply_hooks_aborted
  apply_hooks_conflict_callback_unwinds apply_hooks_replaced apply_hooks_in_transaction_aborted
  apply_commit_hook_refuses apply_foreign_key_left preupdate_columns"
extra="extra_check_pragma_upper_case extra_check_pragma_names extra_check_execute"
# (one after the other, when nothing else runs)
times="times:time_prepare_cached_of_20000 times:time_function_ignores_large_argument
  times:time_function_reads_first_byte times:time_get_ref_of_large_text
  times:time_array_scanned_many_times times:time_array_bound_many_times
  times:time_serialize_memory_database times:time_insert_small_rows
  times:time_long_prepare_cached times:time_long_function_ignores_argument
  times:time_long_array_scanned times:time_long_array_bound
  sessions:time_preupdate_hook_reads_rowid sessions:time_changeset_items_named
  sessions:time_long_changeset_items"

todo=()
for program in conn convert vtabs sessions extra; do
  for c in ${!program}; do
    todo+=("$c")
    if [[ $lacking == *" $program "* ]]; then continue; fi
    while [ "$(jobs -rp | wc -l)" -ge 4 ]; do wait -n || true; done
    one "$program" "$c" &
  done
done
wait
for t in $times; do
  todo+=("${t#*:}")
  if [[ $lacking == *" ${t%%:*} "* ]]; then continue; fi
  timed "${t%%:*}" "${t#*:}"
done

compiled() { # ENGINE SET PROGRAM: what the program prints, or why it does not build
  if build "$1" compile "$2" "$3" >"$work/$3-$1.log" 2>&1; then
    timeout -k 5 20 "$work/bin/$1/$3" 2>&1 | tr '\t\n' '  ' || echo "exit=1"
  else
    cat "$work/$3-$1.log" >&2
    echo "does not compile: $(grep -E '^error(\[E[0-9]+\])?:' "$work/$3-$1.log" |
      grep -v 'could not compile' | sort -u | head -n 3 | tr '\t\n' '  ')"
  fi
}
for f in "$here"/compile/src/bin/*.rs; do
  c=$(basename "$f" .rs)
  set=main
  [ "$c" != compile_jiff ] || set=jiff
  o=$(compiled orig $set "$c")
  x=$(compiled ox $set "$c")
  case $o in "does not compile"*) o="setup $o" ;; esac
  todo+=("$c")
  if [ "$o" = "$x" ]; then line SAME "$c" "$o" "$x"; else line DIFF "$c" "$o" "$x"; fi
done

accepted() { # ENGINE FEATURE...: which of them Cargo does not know
  local e=$1 f out=""
  shift
  for f in "$@"; do
    rm -rf "$work/feature"
    mkdir -p "$work/feature/src"
    echo "fn main() {}" >"$work/feature/src/main.rs"
    {
      printf '[package]\nname = "feature"\nversion = "0.1.0"\nedition = "2021"\n[workspace]\n'
      printf '[dependencies]\n'
      dependency "$e" "\"$f\""
    } >"$work/feature/Cargo.toml"
    if ! cargo metadata --format-version 1 --manifest-path "$work/feature/Cargo.toml" \
      >/dev/null 2>"$work/feature.err"; then
      cat "$work/feature.err" >&2
      out="$out $f"
    fi
  done
  echo "refused:${out:- none}"
}
features() { # CASE FEATURE...
  local c=$1 o x
  shift
  o=$(accepted orig "$@")
  x=$(accepted ox "$@")
  [ "$o" = "refused: none" ] || o="setup $o"
  todo+=("$c")
  if [ "$o" = "$x" ]; then line SAME "$c" "$o" "$x"; else line DIFF "$c" "$o" "$x"; fi
}
features control_feature_names bundled bundled-full modern-full session preupdate_hook window \
  unlock_notify csvtab cache
features feature_buildtime_bindgen buildtime_bindgen
features feature_names_of_other_builds sqlcipher bundled-sqlcipher bundled-windows \
  loadable_extension with-asan

for c in "${todo[@]}"; do
  if [ ! -s "$work/out/$c" ]; then
    echo "no result of the case $c"
    broken=1
    continue
  fi
  tee -a "$tsv" <"$work/out/$c"
  # (here the original crashes, and that is its answer)
  [ "$c" != apply_hooks_in_transaction_aborted ] || continue
  case $(cut -f3 "$work/out/$c") in
    *exit=* | "setup "* | "unknown case"*)
      echo "the original did not finish the case $c"
      broken=1
      ;;
  esac
done
exit $broken
