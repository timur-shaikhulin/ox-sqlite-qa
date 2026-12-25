#!/usr/bin/env bash
# Real projects: the project's own tests, with SQLite's C and with ox-sqlite.
#
# One shard is one project (projects/NAME.sh, a pinned commit). Its rusqlite is
# replaced by a stand-in crate of the same name and version line
# (standin.py), which only passes on another crate's items:
#   orig  rusqlite 0.43.0 (the version ox-rusqlite follows) over the original
#         SQLite of this repository, or another version (ORIG_RUSQLITE)
#   ox    ox-rusqlite
# The project's code is the same on both sides, and so is the stand-in: what
# differs is the engine and its Rust API. A project's code is changed only by
# projects/NAME.*.patch, for both sides alike, and the patch says why.
#
# Each test runs in its own process (cargo-nextest), twice on each engine.
# $RESULTS_DIR/NAME.tsv has a line for every test that is not the same:
#   DIFF   steady on both engines, with different results
#   FLAKY  not steady on an engine
#   BOTH   fails on both engines: nothing can be compared
#   ONLY   exists on one side only
# $RESULTS_DIR/all/NAME.tsv has all tests with their times, summary.md the counts.
#
# Exit 1: the project did not build with the original or its tests did not run:
# the check says nothing about ox-sqlite then. If only ox-sqlite's side does
# not build, that is a result (DIFF, the case "build").
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
: "${RESULTS_DIR:?}" "${SHARD:?}"
mkdir -p "$RESULTS_DIR/all"
RESULTS_DIR=$(cd "$RESULTS_DIR" && pwd)

# What a project's file may set
REPO="" COMMIT="" TOOLCHAIN=1.101.0 APT="" SUBMODULES=0
DIR=.                    # the workspace to test, inside the repository
ARGS=()                  # which packages, features and tests (cargo nextest run)
FILTER=""                # a nextest filter expression
ORIG_RUSQLITE=0.43.0     # rusqlite's version on the original's side
BASE=""                  # the project this one is a variant of, whose patches it needs too
OX_FEATURES=""           # features of ox-rusqlite that rusqlite does not have (byte_range_locks)
THREADS=""               # tests at a time (default: one for each core)
TIMEOUT=60               # a test is slow after so many seconds and stopped after three times that
ROUNDS=2
ENVIRONMENT=()           # NAME=VALUE for building and testing
[ ! -f "$here/projects/$SHARD.sh" ] && [ -f "$here/repro/$SHARD.sh" ] && {
  # A repro's name as the shard: for trying one out in CI.
  bash "$here/repro/$SHARD.sh" 2>&1 | tee "$RESULTS_DIR/summary.md" || true
  exit 0
}
if [[ $SHARD == zz-ops* ]]; then
  root=$(cd "$here/../.." && pwd); w=$(mktemp -d); oxsrc=$(cd "$root" && ci/fetch_ox_src.sh); . "$root/ci/versions.env"
  [ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh" >&2
  oxr=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")/ox-rusqlite"); mkdir "$w/lib"; cp "$root/build/orig/libsqlite3_orig.a" "$w/lib/libsqlite3.a"
  for e in orig ox oxb; do
    mkdir -p "$w/$e/src"; cp "$here/repro/zz_ops.rs" "$w/$e/src/main.rs"
    case $e in orig) c='version = "=0.43.0"' ;; ox) c="package = \"ox-rusqlite\", path = \"$oxr\"" ;; oxb) c="package = \"ox-rusqlite\", path = \"$oxr\", features = [\"byte_range_locks\"]" ;; esac
    printf '[package]\nname = "probe"\nversion = "0.1.0"\nedition = "2021"\n[workspace]\n[dependencies]\nrusqlite = { %s }\n' "$c" >"$w/$e/Cargo.toml"
    SQLITE3_LIB_DIR="$w/lib" SQLITE3_INCLUDE_DIR="$w/lib" SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1 RUSTFLAGS="-C link-arg=-lm" CARGO_TARGET_DIR="$w/t-$e" cargo build -q --release --manifest-path "$w/$e/Cargo.toml" 2>&1 | grep -E '^error' -A6 || true
  done
  for n in 1 2 3; do for e in orig ox oxb; do mkdir "$w/r-$e-$n"; ( cd "$w/r-$e-$n"; timeout 400 "$w/t-$e/release/probe" >"$w/$e.$n" 2>&1 || echo "exit $?" ); done; done
  for n in 1 2 3; do echo "OPS round $n: what, then ms and cpu ms of orig, ox, ox+byte_range_locks"; paste "$w/orig.$n" "$w/ox.$n" "$w/oxb.$n" | awk -F'\t' '{if(NF>=9) printf "%-52s %9s %6s %9s %6s %9s %6s\n",$1,$2,$3,$5,$6,$8,$9; else print}'; done
  exit 0
fi
prepare() { :; }         # runs once in the repository, before it is copied for each engine
. "$here/projects/$SHARD.sh"
[ -n "$REPO" ] && [[ "$COMMIT" =~ ^[0-9a-f]{40}$ ]] || { echo "projects/$SHARD.sh names no repository or no full commit"; exit 1; }
if [ -n "${ONLY_TESTS:-}" ]; then FILTER="$ONLY_TESTS"; fi # (for a repro script)

work=${QA_WORK:-$(mktemp -d)}
mkdir -p "$work"/{lib,include,bin,tools}
chmod 755 "$work"
oxsrc=$(cd "$root" && ci/fetch_ox_src.sh)
. "$root/ci/versions.env"
crates=$(realpath "$oxsrc/$(dirname "$OX_CRATE_DIR")")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"
cp "$root/build/orig/libsqlite3_orig.a" "$work/lib/libsqlite3.a"
cp -r "$crates" "$work/ox-crates"
cp "$here/standin.py" "$work/tools/"

if [ -n "$APT" ]; then sudo -n apt-get update -qq || true; sudo -n apt-get install -y -qq $APT >/dev/null; fi
curl -sSfL --retry 5 https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-0.9.154/cargo-nextest-0.9.154-x86_64-unknown-linux-gnu.tar.gz | tar xz -C "$work/bin"
cp "$(realpath "$(command -v rustup)")" "$work/bin/rustup"
# The header is only read for rusqlite's session feature; it is the one of
# the libsqlite3-sys whose SQLite has the original's version.
curl -sSfL --retry 5 -A generic-client https://static.crates.io/crates/libsqlite3-sys/libsqlite3-sys-0.41.0.crate \
  | tar xz -C "$work" libsqlite3-sys-0.41.0/sqlite3
cp "$work"/libsqlite3-sys-0.41.0/sqlite3/sqlite3*.h "$work/include/"

# The project's build scripts and tests are other people's code. They run as
# a user of their own, who cannot read this job's variables and files.
id tests >/dev/null 2>&1 || sudo -n useradd -m tests
sudo -n chown -R tests "$work"
as() { # COMMAND...: as that user, with nothing of this job's environment
  # (the seed: tests that make random data get the same data in each run and with both engines)
  sudo -n -u tests env -i HOME=/home/tests USER=tests LANG=C.UTF-8 TERM=dumb CI=true \
    RUSTUP_HOME="$work/rustup" CARGO_HOME="$work/cargo" RUSTUP_TOOLCHAIN="$TOOLCHAIN" \
    PATH="$work/bin:$work/rustup/toolchains/$TOOLCHAIN-x86_64-unknown-linux-gnu/bin:/usr/local/bin:/usr/bin:/bin" \
    CARGO_NET_RETRY=10 CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 \
    RUST_BACKTRACE=0 PROPTEST_RNG_SEED=20261224 SQLITE3_STATIC=1 SQLITE3_NO_PKG_CONFIG=1 SQLITE3_LIB_DIR="$work/lib" SQLITE3_INCLUDE_DIR="$work/include" \
    ${ENVIRONMENT[@]+"${ENVIRONMENT[@]}"} sh -c 'umask 022; exec env "$@"' sh "$@"
}
cd "$work"
as rustup toolchain install "$TOOLCHAIN" --profile minimal --component rustfmt --no-self-update >/dev/null 2>&1

echo "== $SHARD: $REPO at $COMMIT, $(as rustc --version)"
case $REPO in *://*) url=$REPO ;; *) url=https://github.com/$REPO ;; esac
as git init -q src
for try in 1 2 3; do
  as git -C src fetch -q --depth 1 "$url" "$COMMIT" && break
  [ "$try" != 3 ] || { echo "cannot fetch $url"; exit 1; }
  sleep 10
done
as git -C src checkout -q FETCH_HEAD
[ "$SUBMODULES" = 0 ] || as git -C src submodule update -q --init --recursive --depth 1
for p in ${BASE:+"$here/projects/$BASE".*.patch} "$here/projects/$SHARD".*.patch; do
  [ -f "$p" ] || continue
  echo "== patch $(basename "$p") (both sides)"; sed '/^diff /,$d' "$p"
  as git -C src apply - <"$p"
done
( cd src && as bash -euc "$(declare -f prepare); prepare" )

engine_setup() { # ENGINE: a copy of the project whose rusqlite is the stand-in
  local inner
  case $1 in
    orig) inner="version:$ORIG_RUSQLITE" ;;
    ox) inner="path:$work/ox-crates/ox-rusqlite" ;;
  esac
  # (the settings are in a folder above the project: cargo gives no --config to nextest)
  as mkdir "$1" && as cp -r src "$1/project" && cd "$work/$1/project/$DIR" \
    && { [ -f Cargo.lock ] || as cargo generate-lockfile; } \
    && as python3 -I "$work/tools/standin.py" "$1" "$inner" "$work/standin-$1" "$work/$1/.cargo/config.toml" $OX_FEATURES
}
cargo_in() { # ENGINE SECONDS COMMAND...: cargo with the stand-in in place
  local e=$1 limit=$2; shift 2
  ( cd "$work/$e/project/$DIR" && as CARGO_TARGET_DIR="$work/target-$e" timeout -k 30 "$limit" \
      cargo "$@" )
}
for e in orig ox; do
  echo "== build with $e"
  if ! ( engine_setup $e ) >"$RESULTS_DIR/setup-$e.log" 2>&1; then
    tail -60 "$RESULTS_DIR/setup-$e.log"; echo "the stand-in for $e was not made"; exit 1
  fi
  cat "$RESULTS_DIR/setup-$e.log"
  begin=$SECONDS log="$RESULTS_DIR/build-$e.log"
  if cargo_in $e 7200 nextest run ${ARGS[@]+"${ARGS[@]}"} --no-run >"$log" 2>&1; then
    tail -3 "$log"; echo "built in $((SECONDS - begin)) s"
  else
    echo "== the project does not build with $e:"
    grep -E '^error|^ +--> ' "$log" | sort | uniq -c | sort -rn | head -60 || true
    grep -A 14 -E '^error' "$log" | head -400 || true
    tail -30 "$log"
    if [ $e = orig ]; then exit 1; fi
    grep -E '^error(\[E[0-9]+\])?:' "$log" | grep -v 'could not compile' | tr '\t' ' ' | sort | uniq -c | sed -E 's/^ *([0-9]+) (.*)$/DIFF\tbuild\tbuilds\t\1x \2/' >"$RESULTS_DIR/$SHARD.tsv"
    printf '# %s\n\nDoes not build with ox-sqlite; builds with the original.\n' "$SHARD" >"$RESULTS_DIR/summary.md"
    exit 0
  fi
  # Is it really the engine that is meant?
  cargo_in $e 600 metadata --format-version 1 2>/dev/null | python3 -I -c '
import json,sys
print(sys.argv[1]+", the crates of an engine: "+", ".join(sorted(p["name"]+" "+p["version"] for p in json.load(sys.stdin)["packages"] if p["name"] in ("rusqlite","libsqlite3-sys","ox-sqlite","ox-rusqlite","sqlx-sqlite"))))' $e
done

as tee "$work/nextest.toml" >/dev/null <<T
[profile.qa]
retries = 0
fail-fast = false
slow-timeout = { period = "${TIMEOUT}s", terminate-after = 3 }
failure-output = "never"
success-output = "never"
status-level = "none"
final-status-level = "none"
[profile.qa.junit]
path = "$work/junit.xml"
store-success-output = false
store-failure-output = true
T
run=(--profile qa --tool-config-file "qa:$work/nextest.toml" --no-tests fail)
[ -z "$THREADS" ] || run+=(--test-threads "$THREADS")
[ -z "$FILTER" ] || run+=(-E "$FILTER")
for round in $(seq "$ROUNDS"); do
  for e in orig ox; do
    as rm -f "$work/junit.xml"
    begin=$SECONDS rc=0
    cargo_in $e 5400 nextest run ${ARGS[@]+"${ARGS[@]}"} "${run[@]}" >"$RESULTS_DIR/run-$e-$round.log" 2>&1 || rc=$?
    grep -E '^ +Summary|^error' "$RESULTS_DIR/run-$e-$round.log" | head -5 || true
    echo "$e, round $round: exit $rc after $((SECONDS - begin)) s"
    if ! cp "$work/junit.xml" "$RESULTS_DIR/$e-$round.xml" 2>/dev/null; then
      tail -40 "$RESULTS_DIR/run-$e-$round.log"; echo "$e, round $round: no result of the tests"; exit 1
    fi
  done
done
python3 -I "$here/compare.py" "$SHARD" "$RESULTS_DIR" "$ROUNDS" "$RESULTS_DIR"
if [ -n "${PERF:-}" ]; then
  sudo -n apt-get install -y -qq linux-tools-common "linux-tools-$(uname -r)" time strace >/dev/null 2>&1 || sudo -n apt-get install -y -qq linux-tools-azure time strace >/dev/null 2>&1 || echo "no tools"
  sudo -n sysctl -q kernel.perf_event_paranoid=-1 kernel.kptr_restrict=0 || true
  t=$PERF
  for e in orig ox; do
    for bin in $(find "$work/target-$e/release/deps" -maxdepth 1 -name 'iii-*' -type f -perm -u+x -size +5M); do
      full=$(sudo -n -u tests "$bin" --list 2>/dev/null | grep "::$t: test" | head -1 | sed 's/: test$//') || true
      [ -z "$full" ] || break
    done
    echo "== PERF $e $full"
    cd "$work/$e/project/engine"
    sudo -n -u tests timeout 200 /usr/bin/time -f "%e s wall, %U s user, %S s system, %w waits, %c switches, %M KB" "$bin" --exact "$full" 2>&1 | grep -E " wall|test result|EVIDENCE" || true
    sudo -n timeout 200 perf record -q -F 199 --call-graph fp -o /tmp/p.data -- sudo -n -u tests "$bin" --exact "$full" >/dev/null 2>&1 || true
    sudo -n timeout 120 perf report -i /tmp/p.data --no-inline --no-children -g none --percent-limit 0.8 --stdio 2>/dev/null | grep -v '^#' | grep . | cut -c1-170 | head -35 || true
    echo "-- with callees"
    sudo -n timeout 120 perf report -i /tmp/p.data --no-inline --children -g none --percent-limit 5 --stdio 2>/dev/null | grep -v '^#' | grep . | cut -c1-190 | head -60 || true
    sudo -n chmod a+rx /tmp; sudo -n timeout -s INT 170 strace -f -c -o /tmp/st.txt sudo -n -u tests "$bin" --exact "$full" >/dev/null 2>&1 || true
    head -22 /tmp/st.txt || true
    sudo -n timeout -s INT 60 strace -f -ttt -y -e 'trace=!futex,sched_yield' -o /tmp/st2.txt sudo -n -u tests "$bin" --exact "$full" >/dev/null 2>&1 || true
    echo "-- gaps over 0.2 s between system calls"
    sudo -n awk '{t=$2; if(p && t-p>0.2 && n++<8) {printf "GAP %.3f after: %s\n   before: %s\n", t-p, substr(l,1,170), substr($0,1,170)} p=t; l=$0}' /tmp/st2.txt || true
    sudo -n rm -f /tmp/st.txt /tmp/st2.txt /tmp/p.data
    cd "$here"
  done
fi
