#!/usr/bin/env bash
# mimalloc as the program's allocator: 21 databases open in one process stay below 1.5 GB of real
# memory. mimalloc 0.1.48 fills zeroed blocks itself (each connection was 4 GiB of real memory),
# 0.1.52 leaves that to the kernel, so there only the results are compared. Both with mimalloc's
# versions 2 and 3. Exit 0: the same as with SQLite's C. 1: different.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
bad=0
one() { # NAME LIMIT_MB(or empty) CRATE SYS FEATURE
  echo "=== $1"
  local deps="mimalloc = { version = \"=$3\", features = [$5] }"$'\n'"libmimalloc-sys = \"=$4\""
  if [ -n "$2" ]; then LIMIT_MB=$2 bash "$here/probe.sh" mimalloc_memory.rs modern_sqlite "$deps"
  else bash "$here/probe.sh" mimalloc_memory.rs modern_sqlite "$deps"; fi || bad=1
}
one "mimalloc 0.1.48, version 2" 1500 0.1.48 0.1.44 ''
one "mimalloc 0.1.48, version 3" 1500 0.1.48 0.1.44 '"v3"'
one "mimalloc 0.1.52, version 3" "" 0.1.52 0.1.49 ''
one "mimalloc 0.1.52, version 2" "" 0.1.52 0.1.49 '"v2"'
exit $bad
