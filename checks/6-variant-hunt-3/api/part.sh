#!/usr/bin/env bash
# Third variant hunt, API lens: the safe API of ox-sqlite against the
# original's C API (the same 3.55.0 with the same options), in one probe.
# Each case runs in its own process and directory, twice on each engine.
# Writes $RESULTS_DIR/api.tsv: SAME|DIFF|FLAKY, case, original, ox-sqlite.
# Names that begin with control_ are expected to be SAME.
#
# `live` lines count what the callbacks hold and nobody freed. Where C has a
# destructor, SQLite calls it. Where it has none (create_function, the hooks,
# a create_collation_v2 that fails), the C program frees its data when the
# registration is gone, as C's documentation has it; with ox-sqlite the
# library owns the closure, so only the library can free it.
#
# The LIMITED cases run under a limit on the address space, where an instance
# is small and a parameter of 80 to 100 MiB does not fit it.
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

oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_crate=$(realpath "$oxsrc/$OX_CRATE_DIR")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"

cp -r "$here/probe" "$work/probe"
printf '\n[dependencies]\nox-sqlite = { path = "%s" }\n' "$ox_crate" >>"$work/probe/Cargo.toml"
QA_ORIG_LIB_DIR="$root/build/orig" CARGO_TARGET_DIR="$work/target" \
  timeout -k 10 900 cargo build --release --manifest-path "$work/probe/Cargo.toml"
bin="$work/target/release/api3-probe"
ulimit -c 0

LIMITED=" complete_big strglob_big exec_big_sql_limit get_table_big_sql_limit prepare16_big_sql_limit \
bind_text_big_length_limit result_big_length_limit function_name_big function_v2_name_big window_name_big \
blob_write_big_preupdate blob_big_out_of_range "

# the file of the big blob cases, made once by the original
mkdir -p "$work/seed"
"$bin" orig setup_blob "$work/seed"

run() { # ENGINE CASE TAG
  local dir="$work/run/$2-$3" out rc=0 limit=unlimited
  mkdir -p "$dir"
  case $2 in blob_write_big_preupdate|blob_big_out_of_range) cp "$work/seed/db" "$dir/db" ;; esac
  case $LIMITED in *" $2 "*) limit=450000 ;; esac
  out=$(ulimit -v "$limit" || exit 99; exec timeout -k 5 60 "$bin" "$1" "$2" "$dir" 2>"$dir.err") || rc=$?
  if [ "$rc" -ne 0 ]; then
    # (the panic's message: the line after "panicked at FILE")
    out="exit=$rc $out $(grep -m1 -A1 'panicked at' "$dir.err" | tail -n 1 || true)"
  fi
  rm -rf "$dir"
  out=${out//"$dir"/DIR}
  printf '%s' "$out" | tr '\t\n' '  '
}

broken=0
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
  # the original must get through every case: otherwise the case is wrong
  case "$2$3" in *exit=*) echo "the original did not finish the case $1"; broken=1 ;; esac
}

for c in control_finalize_then_close control_zombie_v2 control_autoext_error_text \
  control_complete_big_no_limit control_exec_big_sql_no_ulimit control_utf16_blob_as_text \
  zombie_function zombie_collation zombie_hooks zombie_by_blob_close zombie_by_backup_finish \
  zombie_finalize_error zombie_callbacks_at_the_end \
  collation_v2_bad_encoding collation_v2_busy function_v2_refused bind_pointer_refused \
  autoext_error_text_over_heap_limit module_error_text_over_heap_limit \
  complete_big strglob_big exec_big_sql_limit get_table_big_sql_limit prepare16_big_sql_limit \
  bind_text_big_length_limit result_big_length_limit result_int_around_huge_blob \
  function_name_big function_v2_name_big window_name_big \
  blob_write_big_preupdate blob_big_out_of_range blob_small_bounds snprintf_sizes \
  deserialize_results deserialize_memory changeset_memory changeset_truncated changeset_apply_conflicts \
  interrupt_sequence udf_calls_api commit_hook_replaces_itself; do
  report "$c" "$(run orig "$c" o1)" "$(run orig "$c" o2)" "$(run ox "$c" x1)" "$(run ox "$c" x2)"
done
exit $broken
