#!/usr/bin/env bash
here=$(cd "$(dirname "$0")" && pwd); root=$(cd "$here/../../.." && pwd); export COUNTS=/tmp/counts.txt
go() { rm -f $COUNTS; echo "#### $1"; bash "$here/${2:-probe.sh}" small_reads.rs modern_sqlite || true; cat $COUNTS; }
go "main"
sed 's/ox) crate=/ox) features="$features,\\"byte_range_locks\\""; crate=/' "$here/probe.sh" > "$here/probe-locks.sh"
diff "$here/probe.sh" "$here/probe-locks.sh"
go "main with byte_range_locks" probe-locks.sh
cd "$root/build/ox-src" && git fetch -q --depth 1 https://github.com/timur-shaikhulin/ox-sqlite 91e53cd63e171252e3e6eca67a18c431f4cf43b2 && git checkout -q -f FETCH_HEAD && git log --oneline -1; cd - >/dev/null
go "0.2.22"
