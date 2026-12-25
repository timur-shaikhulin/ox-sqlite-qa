#!/usr/bin/env bash
# Builds the probe over SQLite and three versions of the crate, runs them in turns.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
w=${WORK:-$here/work}; mkdir -p "$w"; cd "$w"
exe=${EXE-.exe}; target=${TARGET:+--target $TARGET}
get() { # NAME COMMIT
  [ -d "ox-$1" ] || { git init -q "ox-$1"; git -C "ox-$1" fetch -q --depth 1 https://github.com/timur-shaikhulin/ox-sqlite "$2"; git -C "ox-$1" checkout -q FETCH_HEAD; }
}
get 0.2.25 "$V25"
get 0.2.27 "$V27"
get flat "$V27"
# 0.2.27 without its second search among all open files (to measure, not a fix)
f=ox-flat/crates/ox-sqlite/src/crt/posix.rs
sed -i 's/\.find(is)\.or_else(|| all()\.filter(|o| !likely(o) \&\& created(&o\.file()) == made)\.find(is))/.find(is)/' "$f"
cmp -s "$f" ox-0.2.27/crates/ox-sqlite/src/crt/posix.rs && { echo "::error::the change was not made"; exit 1; }
for v in sqlite 0.2.25 0.2.27 flat; do
  mkdir -p "p-$v"
  dep='rusqlite = { version = "=0.43.0", features = ["bundled"] }'
  [ $v = sqlite ] || dep="rusqlite = { package = \"ox-rusqlite\", path = \"../ox-$v/crates/ox-rusqlite\" }"
  printf '[package]\nname = "probe"\nversion = "0.1.0"\nedition = "2024"\n[workspace]\n[[bin]]\nname = "probe"\npath = "../../src/main.rs"\n[dependencies]\n%s\n' "$dep" > "p-$v/Cargo.toml"
  ${CARGO:-cargo} build --release $target --manifest-path "p-$v/Cargo.toml"
done
for n in ${SIZES:-1 100 400}; do for r in 1 2 3; do for v in sqlite 0.2.25 0.2.27 flat; do
  ${RUN-} "p-$v/target/${TARGET:+$TARGET/}release/probe$exe" "$v" "${DIR:-$w/db}" $n $r
done; done; done
