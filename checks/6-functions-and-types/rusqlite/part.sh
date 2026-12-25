#!/usr/bin/env bash
# ox-rusqlite against rusqlite 0.44.0 over the original SQLite: user functions,
# aggregates, window functions, collations, optional type conversions, statement
# & column metadata, cache, limits, extra_check, transactions, and speed probes.
# Writes $RESULTS_DIR/rusqlite.tsv:
#   SAME|DIFF|FLAKY <TAB> case <TAB> original <TAB> ox-sqlite
#
# Each behavioral case runs in its own process and directory, twice on each
# engine; a timed case runs 5 times in turns and takes the least of 5.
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

main_features='"blob", "functions", "window", "collation", "column_decltype", "column_metadata", "limits", "hooks", "chrono", "time", "jiff", "uuid", "url", "serde_json", "i128_blob", "fallible_uint"'
extra_features='"extra_check"'

declare -A dep_main dep_jiff dep_extra flags
dep_main[orig]="rusqlite = { version = \"=0.44.0\", features = [$main_features] }"
dep_main[ox]="rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\", features = [$main_features] }"
dep_jiff[orig]='jiff = { version = "1", default-features = false, features = ["std"] }'
dep_jiff[ox]='jiff = { version = "0.2", default-features = false, features = ["std"] }'
dep_extra[orig]="rusqlite = { version = \"=0.44.0\", features = [$extra_features] }"
dep_extra[ox]="rusqlite = { package = \"ox-rusqlite\", path = \"$ox_rusqlite\", features = [$extra_features] }"
flags[orig]="-C link-arg=-lm -C link-arg=-lpthread -C link-arg=-ldl"
flags[ox]=""

for e in orig ox; do
  cp -r "$here/probe" "$work/probe-$e"
  echo "${dep_main[$e]}" >>"$work/probe-$e/Cargo.toml"
  echo "${dep_jiff[$e]}" >>"$work/probe-$e/Cargo.toml"

  mkdir -p "$work/extra-$e/src/bin"
  cat >"$work/extra-$e/Cargo.toml" <<EOF
[package]
name = "extra-probe"
version = "0.1.0"
edition = "2021"

[workspace]

[dependencies]
${dep_extra[$e]}
EOF
  cp "$here/probe/src/util.rs" "$work/extra-$e/src/util.rs"
  cp "$here/extra.rs" "$work/extra-$e/src/bin/extra.rs"
done

build() { # DIR-PREFIX ENGINE BIN
  RUSTFLAGS="${flags[$2]}" CARGO_TARGET_DIR="$work/target-$2" \
    timeout -k 10 900 cargo build --release --bin "$3" --manifest-path "$work/$1-$2/Cargo.toml"
}

build probe orig functions-types-probe &
b1=$!
build extra orig extra &
b2=$!
build probe ox functions-types-probe
build extra ox extra
wait "$b1" "$b2"

run() { # ENGINE BIN CASE TAG
  local dir="$work/run/$3-$4" out rc=0
  mkdir -p "$dir"
  (
    unset SQLITE_TMPDIR TMPDIR TZ
    umask 022
    exec timeout -k 5 90 "$work/target-$1/release/$2" "$3" "$dir" >"$dir.out" 2>"$dir.err"
  ) || rc=$?
  out=$(cat "$dir.out")
  [ "$rc" = 0 ] || out="exit=$rc $out $(grep -m1 -A1 'panicked at' "$dir.err" | tail -n 1 || true)"
  if [ -s "$dir.err" ]; then
    head -c 1500 "$dir.err" | sed "s/^/$3 $4: /" >&2
  fi
  out=${out//"$dir"/DIR}
  rm -rf "$dir"
  printf '%s' "$out" | tr '\t\n' '  '
}

one() { # BIN CASE
  local v o x o1 o2 x1 x2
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
  printf '%s\t%s\t%s\t%s\n' "$v" "$2" "$o" "$x" >"$work/out/$2"
}

main_cases="control_version
  fn_flags_deterministic_generated fn_flags_deterministic_index
  fn_flags_innocuous_view fn_flags_innocuous_trigger
  fn_flags_innocuous_check_and_gen fn_arity_overload fn_context_accessors
  fn_raw_value_numeric_type fn_subtype_propagation fn_auxdata_constant_vs_column
  fn_auxdata_param_and_expr fn_auxdata_overwrite fn_auxdata_wrong_type_and_err
  fn_auxdata_multi_arg_drop fn_return_text_and_blob fn_return_floats_and_zeroblob
  fn_error_variants fn_panic_caught fn_replace_and_remove_mid_query
  agg_zero_rows_and_nulls agg_group_by_filter_distinct agg_variadic_and_aux
  agg_error_init agg_error_step agg_error_finalize agg_return_zeroblob_and_subtype
  agg_early_drop_and_reset agg_replace_and_remove
  win_running_and_sliding_rows win_empty_start_and_end_frames
  win_groups_frame win_range_frame
  win_exclude_current_and_group win_exclude_ties_and_no_others
  win_partitions_filter_empty win_empty_partition_and_filter
  win_variadic_zero win_variadic_one_two win_subtype_direct win_subtype_nested
  win_error_init_and_step win_error_value_and_inverse win_error_finalize
  win_early_drop_and_limit
  coll_basic_and_replace coll_utf8_and_nul
  coll_needed_prepare_and_multi coll_needed_query_err_wrong
  coll_needed_ddl_and_reindex coll_needed_replace_and_remove
  conv_jiff_date_roundtrip conv_jiff_time_roundtrip conv_jiff_datetime_roundtrip
  conv_jiff_timestamp_roundtrip conv_jiff_date_parse_edges conv_jiff_time_parse_edges
  conv_jiff_datetime_parse_edges conv_jiff_timestamp_parse_edges
  conv_chrono_local_roundtrip conv_chrono_fixed_edges conv_chrono_naive_edges
  conv_chrono_utc_and_time_edges conv_time_roundtrip_bce conv_time_parse_edges
  conv_i128_sort_and_roundtrip conv_i128_errors_and_nonzero
  conv_uuid_table_and_edges conv_url_table_and_edges
  conv_serde_json_roundtrip conv_serde_json_numbers_and_null conv_serde_json_text_and_blob
  conv_fallible_uint_tosql conv_fallible_uint_fromsql
  meta_columns_decltype_tables meta_columns_decltype_views_ctes
  meta_columns_with_metadata meta_stmt_column_metadata
  meta_conn_column_metadata_valid meta_conn_column_metadata_errors
  meta_reprepare_schema_change meta_params_and_names
  meta_expanded_sql_types meta_expanded_sql_lifecycle meta_readonly_and_is_explain
  cache_lru_eviction cache_capacity_zero_and_flush cache_whitespace_and_special_sql
  cache_early_drop_and_reprepare
  limit_read_and_set limit_negative_errors
  limit_enforce_lengths_and_sql limit_enforce_schema_and_triggers
  tx_drop_rollback_commit tx_drop_ignore_and_states tx_unchecked_and_commit_fail
  tx_savepoint_nested_commit tx_savepoint_drop_behaviors tx_savepoint_commit_fail
  tx_drop_behavior_panic"

extra_cases="extra_execute_returning_and_dml extra_pragma_names_and_errors"

times="time_scalar_fn time_window_sliding time_collation_sort time_prepare_cached"

for c in $main_cases; do
  while [ "$(jobs -rp | wc -l)" -ge 4 ]; do wait -n || true; done
  one functions-types-probe "$c" &
done
for c in $extra_cases; do
  while [ "$(jobs -rp | wc -l)" -ge 4 ]; do wait -n || true; done
  one extra "$c" &
done
wait

# Milliseconds, the least of five runs in turns, when nothing else runs.
# Flag DIFF only if orig >= 50 ms and ox / orig > 3.0.
for c in $times; do
  o=() x=()
  for i in 1 2 3 4 5; do
    o+=("$(run orig functions-types-probe "$c" "o$i")")
    x+=("$(run ox functions-types-probe "$c" "x$i")")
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
for c in $main_cases $extra_cases $times; do
  if [ ! -s "$work/out/$c" ]; then
    echo "no result of the case $c"
    broken=1
    continue
  fi
  tee -a "$tsv" <"$work/out/$c"
  case $(cut -f3 "$work/out/$c") in
    *exit=* | *"no answer"* | *"setup "* | *"setup:"* | *panicked*)
      echo "the original did not finish the case $c"
      broken=1
      ;;
  esac
done
exit $broken
