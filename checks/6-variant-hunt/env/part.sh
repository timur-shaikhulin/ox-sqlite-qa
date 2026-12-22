#!/usr/bin/env bash
# env: what one instance of up to 4 GiB of address space per connection does
# in deployments, against C under the same limits and settings.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
: "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}" "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR"
RESULTS_DIR=$(cd "$RESULTS_DIR" && pwd)
work=$(mktemp -d)

thp=/sys/kernel/mm/transparent_hugepage/enabled
old_thp=$(sed -n 's/.*\[\(.*\)\].*/\1/p' "$thp" 2>/dev/null || true)
old_om=$(cat /proc/sys/vm/overcommit_memory)
old_or=$(cat /proc/sys/vm/overcommit_ratio)
old_okb=$(cat /proc/sys/vm/overcommit_kbytes)
restore() {
  sudo -n sysctl -q -w "vm.overcommit_memory=$old_om" || true
  if [ "$old_okb" != 0 ]; then
    sudo -n sysctl -q -w "vm.overcommit_kbytes=$old_okb" || true
  else
    sudo -n sysctl -q -w "vm.overcommit_ratio=$old_or" || true
  fi
  if [ -n "$old_thp" ]; then echo "$old_thp" | sudo -n tee "$thp" >/dev/null || true; fi
}
trap 'restore; rm -rf "$work"' EXIT

oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_rusqlite=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"

cp -r "$here/probe" "$work/probe"
printf 'ox-rusqlite = { path = "%s" }\n' "$ox_rusqlite" >>"$work/probe/Cargo.toml"
mkdir -p "$work/bin"
build() { # name, cargo arguments
  local name=$1
  shift
  # (&&: under `build ... ||` set -e is off, and a failed build must not leave
  # the variant before as this one)
  rm -f "$work/target/release/env-probe"
  QA_ORIG_LIB_DIR="$root/build/orig" CARGO_TARGET_DIR="$work/target" \
    cargo build --release --manifest-path "$work/probe/Cargo.toml" "$@" &&
    cp "$work/target/release/env-probe" "$work/bin/$name"
}
build sys
build counting --features counting
build jemalloc --features jemalloc || echo "jemalloc variant did not build"
build mimalloc --features mimalloc || echo "mimalloc variant did not build"

{
  uname -r
  ldd --version | head -n 1
  grep -E 'MemTotal|SwapTotal|CommitLimit|Committed_AS' /proc/meminfo
  echo "overcommit_memory=$old_om ratio=$old_or kbytes=$old_okb thp=$old_thp"
  ulimit -a
} >"$RESULTS_DIR/env_info.txt"

# (backstop for a hang; run.py stops starting cases at 40 minutes)
timeout -k 30 3600 python3 -I "$here/run.py" "$work" "$RESULTS_DIR"
