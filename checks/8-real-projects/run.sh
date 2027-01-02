#!/usr/bin/env bash
# Real projects: the project's own tests, with SQLite's C and with ox-sqlite.
#
# One shard is one project (projects/NAME.sh, a pinned commit). Its rusqlite is
# replaced by a stand-in crate of the same name and version line
# (standin.py), which only passes on another crate's items:
#   orig  rusqlite 0.44.0 (the version ox-rusqlite follows) over the original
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
ORIG_RUSQLITE=0.44.0     # rusqlite's version on the original's side
BASE=""                  # the project this one is a variant of, whose patches it needs too
OX_FEATURES=""           # features of ox-rusqlite that rusqlite does not have (byte_range_locks)
OLD_API=0                # 1: written for rusqlite 0.43 or older; old_api.py rewrites it, for both sides
OLD_API_DEPS=()          # the same for these dependencies: folders in cargo's home, as patterns
ARRAY=""                 # by-reference: the original takes a list for rarray() that way too (standin.py)
SYS=""                   # a number for the original's libsqlite3-sys (standin.py)
THREADS=""               # tests at a time (default: one for each core)
TIMEOUT=60               # a test is slow after so many seconds and stopped after three times that
ROUNDS=2
ENVIRONMENT=()           # NAME=VALUE for building and testing
[ ! -f "$here/projects/$SHARD.sh" ] && [ -f "$here/repro/$SHARD.sh" ] && {
  # A repro's name as the shard: for trying one out in CI.
  bash "$here/repro/$SHARD.sh" 2>&1 | tee "$RESULTS_DIR/summary.md" || true
  exit 0
}
prepare_deps() { :; }    # runs once in cargo's home, after OLD_API_DEPS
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
# "orig" is ox-sqlite 0.2.3 here, or SQLite in C if the shard says AGAINST=C; "ox" is the version to come
AGAINST=${AGAINST:-0.2.3}
OLD=f75db9ba7414bae36b1e16e22b81ec732896dfdb
git init -q "$work/old-src"; git -C "$work/old-src" fetch -q --depth 1 https://github.com/timur-shaikhulin/ox-sqlite "$OLD"
git -C "$work/old-src" checkout -q FETCH_HEAD
cp -r "$work/old-src/$(dirname "$OX_CRATE_DIR")" "$work/ox-crates-old"
echo "VERSIONS against $AGAINST; 0.2.3=$(git -C "$work/old-src" rev-parse HEAD) ox=$(git -C "$oxsrc" rev-parse HEAD); is_nameless in posix.rs: $(grep -c is_nameless "$work/ox-crates-old/ox-sqlite/src/crt/posix.rs" || true) $(grep -c is_nameless "$work/ox-crates/ox-sqlite/src/crt/posix.rs" || true)"
cp "$here/standin.py" "$work/tools/"
[ "$OLD_API" = 0 ] || cp "$here"/old_api.* "$work/tools/"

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
[ "$OLD_API" = 0 ] || as python3 -I "$work/tools/old_api.py" src

engine_setup() { # ENGINE: a copy of the project whose rusqlite is the stand-in
  local inner kind=ox
  case $1 in
    orig) if [ "$AGAINST" = C ]; then inner="version:$ORIG_RUSQLITE" kind=orig; else inner="path:$work/ox-crates-old/ox-rusqlite"; fi ;;
    ox) inner="path:$work/ox-crates/ox-rusqlite" ;;
  esac
  # (the settings are in a folder above the project: cargo gives no --config to nextest)
  as mkdir "$1" && as cp -r src "$1/project" && cd "$work/$1/project/$DIR" \
    && { [ -f Cargo.lock ] || as cargo generate-lockfile; } \
    && as python3 -I "$work/tools/standin.py" $kind "$inner" "$work/standin-$1" "$work/$1/.cargo/config.toml" ${SYS:+"sys=$SYS"} ${ARRAY:+"array=$ARRAY"} $OX_FEATURES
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
  if [ $e = orig ] && [ ${#OLD_API_DEPS[@]} != 0 ]; then # (both sides use the same cargo home)
    cargo_in $e 1800 fetch
    for d in "${OLD_API_DEPS[@]}"; do as bash -c 'python3 -I "$1" $2' - "$work/tools/old_api.py" "$work/cargo/$d"; done
    ( cd cargo && as bash -euc "$(declare -f prepare_deps); prepare_deps" )
  fi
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
sudo -n apt-get install -y -qq gdb >/dev/null 2>&1 || true; command -v gdb || echo "no gdb"
( # the stacks of all threads of a test that runs for 45 s, and again after 150 s
  n=0
  while sleep 5; do
    for p in $(pgrep -u tests -f 'sustained_copy_[0-9]+ ' || true); do
      [ "$(cat "/proc/$p/comm" 2>/dev/null)" != cargo-nextest ] || continue
      s=$(ps -o etimes= -p "$p" 2>/dev/null | tr -d ' ') || continue
      for at in 45 150; do
        [ "${s:-0}" -ge $at ] && [ ! -e "$RESULTS_DIR/stack-$p-$at.txt" ] && [ $n -lt 16 ] || continue
        n=$((n+1))
        { echo "== STACK pid $p after $s s: $(tr '\0' ' ' <"/proc/$p/cmdline" | cut -c1-200)"
          for t in /proc/$p/task/*; do echo "wchan $(basename $t) $(cat $t/comm) $(sudo -n cat $t/wchan)"; done
          sudo -n ls -l /proc/$p/fd | grep -E 'tmp' | sed 's/.* //' | sort | uniq -c
          sudo -n timeout 60 gdb -batch -p "$p" -ex 'set pagination off' -ex 'thread apply all bt 45' 2>/dev/null | grep -E '^(Thread|#)' | cut -c1-230
        } >"$RESULTS_DIR/stack-$p-$at.txt" 2>&1 || true
      done
    done
  done
) &
watcher=$!
for round in $(seq "$ROUNDS"); do
  order="orig ox"; [ $((round % 2)) = 1 ] || order="ox orig"
  for e in $order; do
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
kill $watcher 2>/dev/null || true
python3 -I - "$RESULTS_DIR" "$AGAINST" <<'P'
import sys,glob,re
import xml.etree.ElementTree as E
for e in "orig","ox":
    t=[]
    for f in glob.glob(f"{sys.argv[1]}/{e}-*.xml"):
        t+=[(float(c.get("time")),f.split("/")[-1],c.get("name").split("::")[-1]) for c in E.parse(f).iter("testcase")]
    t.sort(reverse=True)
    print(f"TIMES {dict(orig=sys.argv[2],ox='new')[e]}: {len(t)} runs, over 9 s: {sum(x[0]>9 for x in t)}, over 60 s: {sum(x[0]>60 for x in t)}, over 180 s: {sum(x[0]>180 for x in t)}, median {t[len(t)//2][0]:.1f}; longest:"," ".join(f"{x[0]:.1f}" for x in t[:60] if x[0]>7), "| late in rounds:", " ".join(x[1][:-4].split("-")[1] for x in t if x[0]>9))
P
cat "$RESULTS_DIR"/stack-*.txt 2>/dev/null | head -150 || true
python3 -I - "$AGAINST" <<'P'
import sys
rows=[l.split() for l in open("/tmp/qa-backlog.txt") if l.startswith("RUN")]
for r in rows: print(*r)
for v in "orig","ox":
    x=[(int(r[2]),int(r[3]),int(r[4]),int(r[5]),int(r[6]),float(r[7])) for r in rows if r[1]==v]; v=dict(orig=sys.argv[1],ox="new")[v]
    if not x: print("SUM",v,"nothing"); continue
    q=lambda i: [sorted(r[i] for r in x)[k*(len(x)-1)//4] for k in range(5)]
    print(f"SUM {v}: {len(x)} runs, late (over 4.5 s to end) {sum(r[5]>4.5 for r in x)}, 5 s steps in all {sum(round(r[5]/5) for r in x)}; quartiles: operations {q(0)}, working at the loop's end {q(1)}, hooks added {q(2)}, refused {q(3)}, working at the test's end {q(4)}, s to end {q(5)}")
    for a,b in (0,0),(1,2),(3,5),(6,10),(11,20),(21,40),(41,80),(81,2000):
        y=[r for r in x if a<=r[4]<=b]
        if y: print(f"BIN {v} backlog {a}-{b}: {len(y)} runs, {sum(r[5]>4.5 for r in y)} late, 5 s steps {sum(round(r[5]/5) for r in y)}")
P
