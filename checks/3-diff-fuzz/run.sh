#!/usr/bin/env bash
# TEMPORARY probe on every shard's runner; the real run.sh comes back with the next commit.
set -u
here=$(cd "$(dirname "$0")" && pwd); root=$(cd "$here/../.." && pwd); W=$(mktemp -d); trap 'rm -rf "$W"' EXIT; cd "$W"
echo "cpu: $(lscpu | sed -nE 's/^Model name: *//p'), $(nproc) cores, L2 $(lscpu | sed -nE 's/^L2 cache: *//p'), L3 $(lscpu | sed -nE 's/^L3 cache: *//p')"
python3 -B - "$root" <<'P'
import os, shutil, statistics, subprocess, sys, tempfile, time
root = sys.argv[1]
def once(shell, sql):
    d = tempfile.mkdtemp()
    t = time.perf_counter(); subprocess.run([shell, "-batch", "test.db"], cwd=d, stdin=open(sql), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    ms = 1000 * (time.perf_counter() - t); shutil.rmtree(d); return ms
for f in ("corpus/kept/pragma_readback", "corpus/kept/sql_complex_features", "corpus/mutants/m1003", "corpus/mutants/m3004", "regressions/50"):
    a, b = [], []
    for _ in range(9):
        a.append(once(os.environ["ORIG_SQLITE3"], root + "/" + f + ".sql")); b.append(once(os.environ["OX_SQLITE3"], root + "/" + f + ".sql"))
    r = sorted(y / x for x, y in zip(a, b))
    print("%-34s orig min %.0f med %.0f | ox min %.0f med %.0f max %.0f | ratio min/min %.2f, single %.2f..%.2f, first %.2f" % (
        f, min(a), statistics.median(a), min(b), statistics.median(b), max(b), min(b) / min(a), r[0], r[-1], b[0] / a[0]))
P
case "$SHARD" in damaged|weak)
  python3 -B "$here/sources/damaged.py" --seed 3007 --count 500 --out gen >/dev/null 2>&1; c=gen/damaged-3007-00225
  mkdir b; ( cd b; "$ORIG_SQLITE3" -batch test.db <../$c.base.sql >/dev/null 2>&1 )
  python3 -B -c 'import sys; sys.path.insert(0, sys.argv[1]); import drive; drive.apply_patch(sys.argv[2], sys.argv[3])' "$here" b/test.db $c.patch
  for s in ORIG OX ORIG OX; do v=${s}_SQLITE3; for i in $(seq 40); do rm -rf d; mkdir d; cp b/test.db d/; ( cd d; "${!v}" -batch test.db <../$c.sql >../o 2>../e ); echo "$s out $(sha256sum <o | cut -c1-8) err $(sha256sum <e | cut -c1-8) db $(sha256sum <d/test.db | cut -c1-8)"; cp o "o.$s.$(sha256sum <o | cut -c1-8)"; cp e "e.$s.$(sha256sum <e | cut -c1-8)"; done; done | sort | uniq -c
  tail -n 4 e.*; ls -l o.*; first=$(ls o.ORIG.* | head -1); for x in o.*; do echo "== $first $x"; cmp "$first" "$x"; diff -a "$first" "$x" | head -c 700 | cat -v; done
  if [ -n "${ORIG_SQLITE3_SAN:-}" ]; then cp b/test.db s.db; "$ORIG_SQLITE3_SAN" -batch s.db <$c.sql 2>&1 >/dev/null | tail -n 8 | cut -c1-300; fi ;;
esac
case "$SHARD" in core|sqlancer)
  for enc in UTF-8 UTF-16le UTF-16be; do for n in 400000000 499999999 500000001 700000000 999999999; do for f in "octet_length(printf('%-${n}c','x'))" "length(printf('%-${n}c','x'))" "octet_length(hex(zeroblob($((n/2)))))"; do
    printf "PRAGMA encoding='%s';\nSELECT %s;\n" $enc "$f" >q.sql
    for s in ORIG OX; do v=${s}_SQLITE3; echo "$enc $f $s: $(timeout 30 "${!v}" -batch :memory: <q.sql 2>&1 | tail -1)"; done
  done; done; done ;;
esac
exit 0
