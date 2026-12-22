#!/usr/bin/env bash
# Parameters that do not fit an instance's memory (the wrappers' "short" paths).
# The same binary runs one engine and one case per process under the same
# ulimit -v; the original runs twice.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
: "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR/logs"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

oxsrc=$("$root/ci/fetch_ox_src.sh") || exit 1
. "$root/ci/versions.env"
ox_crate=$(realpath "$oxsrc/$OX_CRATE_DIR") || exit 1
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh" || exit 1

cp -r "$here/Cargo.toml" "$here/build.rs" "$here/src" "$work/"
cat >>"$work/Cargo.toml" <<EOT

[dependencies]
ox-sqlite = { path = "$ox_crate" }
EOT
QA_ORIG_LIB_DIR="$root/build/orig" CARGO_TARGET_DIR="$work/target" \
  cargo build --release --manifest-path "$work/Cargo.toml" || exit 1
bin="$work/target/release/oom-diff"

ulimit -c 0 # the abort of "many" must not dump GiBs of core
timeout -k 10 120 "$bin" orig setup "$work/seed.db" >"$RESULTS_DIR/logs/setup.log" 2>&1 || exit 1

tsv="$RESULTS_DIR/oom.tsv"
: >"$tsv"

# run ENGINE CASE LIMIT_KIB|unlimited TAG: one line with all the output
run() {
  local log="$RESULTS_DIR/logs/$2.$3.$1.$4" st
  cp "$work/seed.db" "$work/case.db"
  (
    if [ "$3" != unlimited ]; then ulimit -v "$3" || exit 99; fi
    cd "$work" && exec timeout -k 10 120 "$bin" "$1" "$2" "$work/case.db"
  ) >"$log.out" 2>"$log.err"
  st=$?
  rm -f "$work/case.db" "$work/case.db-journal"
  if [ "$2" = many ]; then
    printf '%s; exit=%s' "$(tail -n 1 "$log.out")" "$st"
  else
    printf '%s; exit=%s' "$(tr '\t' ' ' <"$log.out" | paste -sd ';' -)" "$st"
  fi
  if [ "$st" != 0 ]; then
    printf ' stderr: %s' "$(grep -E 'memory allocation|panicked|abort|assert' "$log.err" | head -n 2 | tr '\t\n' '  ' | cut -c1-200)"
  fi
}

compare() { # CASE LIMIT
  local a b x v
  a=$(run orig "$1" "$2" 1)
  b=$(run orig "$1" "$2" 2)
  x=$(run ox "$1" "$2" 1)
  # the original must run to its end (else the limit or the harness is at fault)
  if [ "$a" != "$b" ] || [[ "$a" != *"; exit=0" ]]; then v=FLAKY; x="$a || $b || $x"; elif [ "$a" = "$x" ]; then v=SAME; else v=DIFF; fi
  printf '%s\t%s\t%s\t%s\n' "$v" "$1@$2" "$a" "$x" | tee -a "$tsv"
}

# an address space of 450 MB: ox takes its least instance (64 MiB)
for c in bind_text bind_blob udf_text udf_blob blob_read blob_write deserialize prepare exec snprintf stricmp; do
  compare "$c" 450000
done
# control: the same without the limit
for c in bind_text bind_blob udf_text udf_blob blob_read blob_write deserialize prepare exec snprintf stricmp; do
  compare "$c" unlimited
done
# past 2^31-1 bytes, no limit: C's TOOBIG, RANGE and MISUSE against the short paths
for c in huge_bind_blob64 huge_bind_text64 huge_bind_range huge_bind_busy huge_udf_blob64 huge_udf_text64; do
  compare "$c" unlimited
done
# 40 in-memory connections under an address space of 4 GiB, and without a limit
compare many 4194304
compare many unlimited
exit 0
