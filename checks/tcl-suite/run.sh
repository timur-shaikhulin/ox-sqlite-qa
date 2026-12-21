#!/usr/bin/env bash
# Check 2c (SQLite TCL test suite through public interface):
#   1. Ensure tclsh is installed.
#   2. Build dual-engine qa-tcl-worker linking both build/orig/libsqlite3_orig.a
#      and ox-sqlite safe Rust API.
#   3. Shadow SQLite 3.55.0's test/ directory with public_tester.tcl as tester.tcl.
#   4. Differentially run every non-meta *.test file on orig vs ox, cataloging
#      all testfixture/internal skips and saving full logs for every DIFF/PANIC/HANG.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
: "${ORIG_SQLITE3:?}" "${OX_SQLITE3:?}" "${RESULTS_DIR:?}"
mkdir -p "$RESULTS_DIR/findings"
work=$(mktemp -d)
cleanup() {
  chmod -R u+rwX "$work" 2>/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT

echo "=== Step 1: ensure tclsh is available ==="
if ! command -v tclsh >/dev/null 2>&1; then
  sudo apt-get update -qq
  sudo apt-get install -y -qq tcl >/dev/null
fi
echo "tclsh: $(echo 'puts [info patchlevel]' | tclsh)"

echo "=== Step 2: prepare ox-sqlite source, original static lib, and SQLite source ==="
oxsrc=$("$root/ci/fetch_ox_src.sh")
. "$root/ci/versions.env"
ox_crate=$(realpath "$oxsrc/$OX_CRATE_DIR")
[ -f "$root/build/orig/libsqlite3_orig.a" ] || "$root/ci/build_orig.sh"
sqlite_src=$("$root/ci/fetch_sqlite_src.sh")

echo "=== Step 3: build qa-tcl-worker ==="
cp -r "$here/worker" "$work/worker"
cat >>"$work/worker/Cargo.toml" <<EOF

[dependencies]
ox-sqlite = { path = "$ox_crate" }
EOF
QA_ORIG_LIB_DIR="$root/build/orig" \
  CARGO_TARGET_DIR="$work/target" \
  cargo build --release --manifest-path "$work/worker/Cargo.toml"
cp "$work/target/release/qa-tcl-worker" "$work/qa-tcl-worker"
chmod +x "$work/qa-tcl-worker"
rm -rf "$work/target"

echo "=== Step 4: build shadowed testdir with public_tester.tcl ==="
mkdir -p "$work/testdir"
for entry in "$sqlite_src/test/"*; do
  base=$(basename "$entry")
  if [ "$base" = "tester.tcl" ]; then
    continue
  fi
  ln -s "$entry" "$work/testdir/$base"
done
ln -s "$here/public_tester.tcl" "$work/testdir/tester.tcl"

echo "=== Step 5: verify ORIG_SQLITE3_SAN on PRAGMA mmap_size repro ==="
if [ -n "${ORIG_SQLITE3_SAN:-}" ] && [ -x "${ORIG_SQLITE3_SAN}" ]; then
  mkdir -p "$work/san_mmap"
  "${ORIG_SQLITE3_SAN}" -batch "$work/san_mmap/san.db" \
    "PRAGMA mmap_size = 67108864; CREATE TABLE t(a INT); INSERT INTO t VALUES (1); PRAGMA mmap_size;" \
    >"$RESULTS_DIR/orig_san_mmap.txt" 2>&1
  echo "orig_san_mmap_rc=$?" >>"$RESULTS_DIR/orig_san_mmap.txt"
fi

echo "=== Step 6: run differential TCL test suite ==="
python3 - "$work/testdir" "$here/run_one.tcl" "$work/qa-tcl-worker" "$work" "$RESULTS_DIR" <<'PY'
import collections
import concurrent.futures
import os
import pathlib
import re
import subprocess
import sys
import tempfile
import time

test_dir = pathlib.Path(sys.argv[1])
run_one_tcl = sys.argv[2]
worker_bin = sys.argv[3]
work_dir = pathlib.Path(sys.argv[4])
results_dir = pathlib.Path(sys.argv[5])
findings_dir = results_dir / "findings"

PER_FILE_TIMEOUT = 75
OVERALL_BUDGET = 3600
MAX_WORKERS = 4
MAX_SAVED_FINDINGS = 100

SKIP_NAMES = {
    "all.test",
    "veryquick.test",
    "quick.test",
    "full.test",
    "permutations.test",
    "releasetest.test",
    "soak.test",
    "extraquick.test",
    "extradebug.test",
    "memleak.test",
    "fuzz_common.test",
    "ossfuzz.test",
    "writecrash.test",
}
META_RE = re.compile(r"\brun_test_suite\b|glob\s+[^\n]*\*\.test")
INVALID_CMD_RE = re.compile(r'invalid command name "([^"]+)"')

def unhex(tok):
    h = tok[2:] if tok.startswith("H:") else tok
    if not h:
        return ""
    try:
        return bytes.fromhex(h).decode("utf-8", errors="replace")
    except ValueError:
        return "<badhex>"

def parse_log(log_path):
    cases = {}
    case_order = []
    toperr = ""
    panic_msg = None
    if not log_path.exists():
        return cases, case_order, toperr, panic_msg
    for raw in log_path.read_text(encoding="utf-8", errors="replace").splitlines():
        parts = raw.split("\t")
        if not parts:
            continue
        kind = parts[0]
        if kind == "CASE" and len(parts) >= 4:
            name = parts[1]
            status = parts[2]
            actual = unhex(parts[3])
            idx_name = name
            if idx_name in cases:
                n = 2
                while f"{name}#{n}" in cases:
                    n += 1
                idx_name = f"{name}#{n}"
            cases[idx_name] = (status, actual)
            case_order.append(idx_name)
        elif kind == "TOPERR" and len(parts) >= 2:
            toperr = unhex(parts[1])
        elif kind == "PANIC" and len(parts) >= 3:
            panic_msg = f"{parts[1]}: {unhex(parts[2])}"
    return cases, case_order, toperr, panic_msg

def run_engine(test_path, engine):
    with tempfile.TemporaryDirectory(dir=work_dir) as td:
        log_path = pathlib.Path(td) / "qa.log"
        env = os.environ.copy()
        env["QA_WORKER"] = worker_bin
        env["QA_ENGINE"] = engine
        env["QA_LOG_FILE"] = str(log_path)
        t0 = time.monotonic()
        try:
            p = subprocess.run(
                ["tclsh", run_one_tcl, str(test_path)],
                cwd=td,
                env=env,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                timeout=PER_FILE_TIMEOUT,
            )
            elapsed = time.monotonic() - t0
            cases, order, toperr, panic_msg = parse_log(log_path)
            return {
                "rc": p.returncode,
                "timed_out": False,
                "elapsed": elapsed,
                "cases": cases,
                "order": order,
                "toperr": toperr,
                "panic": panic_msg,
                "stderr": p.stderr.decode("utf-8", errors="replace"),
            }
        except subprocess.TimeoutExpired:
            elapsed = time.monotonic() - t0
            cases, order, toperr, panic_msg = parse_log(log_path)
            return {
                "rc": 124,
                "timed_out": True,
                "elapsed": elapsed,
                "cases": cases,
                "order": order,
                "toperr": toperr,
                "panic": panic_msg,
                "stderr": "<TIMEOUT>",
            }

def norm_reason(s):
    s = " ".join(s.split())
    return s[:120]

def is_meta(path):
    name = path.name
    if name in SKIP_NAMES or name.startswith("speed") or name.startswith("threadtest"):
        return True
    try:
        txt = path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return True
    return bool(META_RE.search(txt))

def process_one(test_path, deadline):
    name = test_path.name
    if time.monotonic() >= deadline:
        return (name, "SKIP_BUDGET", 0, 0, 0, 0, "overall time budget reached", None)
    if is_meta(test_path):
        return (name, "SKIP_META", 0, 0, 0, 0, "meta-runner", None)

    orig = run_engine(test_path, "orig")
    if not orig["cases"]:
        if orig["timed_out"]:
            return (name, "SKIP_ORIG_TIMEOUT", 0, 0, 0, 0, "orig timed out before first case", None)
        if orig["toperr"]:
            m = INVALID_CMD_RE.search(orig["toperr"])
            if m:
                return (name, "SKIP_TESTFIXTURE", 0, 0, 0, 0, f"missing_cmd:{m.group(1)}", None)
            return (name, "SKIP_ORIG_TOPERR", 0, 0, 0, 0, norm_reason(orig["toperr"]), None)
        return (name, "SKIP_ORIG_NO_CASES", 0, 0, 0, 0, "no CASE emitted", None)

    ox = run_engine(test_path, "ox")
    ocnt = len(orig["cases"])
    xcnt = len(ox["cases"])
    if ox["panic"] is not None or ox["rc"] == 99:
        detail = f"PANIC: {ox['panic'] or 'rc=99'}\nstderr={ox['stderr'][:500]}\n"
        return (name, "PANIC", ocnt, xcnt, 0, 0, norm_reason(ox["panic"] or "rc=99"), detail)
    if ox["timed_out"] and not orig["timed_out"]:
        detail = f"HANG: ox timed out after {PER_FILE_TIMEOUT}s (orig finished in {orig['elapsed']:.2f}s, {ocnt} cases; ox ran {xcnt} cases)\n"
        return (name, "HANG", ocnt, xcnt, 0, 0, "ox timed out", detail)

    all_keys = list(dict.fromkeys(orig["order"] + ox["order"]))
    diffs = []
    for k in all_keys:
        ov = orig["cases"].get(k)
        xv = ox["cases"].get(k)
        if ov != xv:
            diffs.append((k, ov, xv))
    toperr_diff = orig["toperr"] != ox["toperr"]

    if not diffs and not toperr_diff:
        return (name, "SAME", ocnt, xcnt, 0, 0, "", None)

    # Confirm determinism by rerunning orig once.
    orig2 = run_engine(test_path, "orig")
    det_diffs = []
    flaky = 0
    for k, ov, xv in diffs:
        o2v = orig2["cases"].get(k)
        if o2v != ov:
            flaky += 1
        else:
            det_diffs.append((k, ov, xv))
    det_toperr = toperr_diff and (orig2["toperr"] == orig["toperr"])
    if toperr_diff and not det_toperr:
        flaky += 1

    if not det_diffs and not det_toperr:
        return (name, "SAME", ocnt, xcnt, 0, flaky, f"filtered {flaky} flaky orig items", None)

    lines = [
        f"test={name}",
        f"orig_cases={ocnt} ox_cases={xcnt} det_diffs={len(det_diffs)} flaky_orig={flaky} toperr_diff={det_toperr}",
    ]
    if det_toperr:
        lines.append(f"ORIG_TOPERR: {orig['toperr']}")
        lines.append(f"OX_TOPERR:   {ox['toperr']}")
    for k, ov, xv in det_diffs[:40]:
        lines.append(f"CASE {k}:")
        lines.append(f"  ORIG: {ov}")
        lines.append(f"  OX:   {xv}")
    detail = "\n".join(lines) + "\n"
    first_note = f"toperr_diff" if (det_toperr and not det_diffs) else f"case={det_diffs[0][0]}"
    return (name, "DIFF", ocnt, xcnt, len(det_diffs), flaky, first_note, detail)

all_tests = sorted(test_dir.glob("*.test"))
t_start = time.monotonic()
deadline = t_start + OVERALL_BUDGET
results = []

with concurrent.futures.ThreadPoolExecutor(max_workers=MAX_WORKERS) as ex:
    futs = {ex.submit(process_one, tp, deadline): tp.name for tp in all_tests}
    for fut in concurrent.futures.as_completed(futs):
        tname = futs[fut]
        try:
            results.append(fut.result())
        except Exception as exc:
            results.append((tname, "HARNESS_ERR", 0, 0, 0, 0, norm_reason(str(exc)), f"{exc}\n"))

results.sort(key=lambda r: r[0])
budget_stopped = any(r[1] == "SKIP_BUDGET" for r in results)

counts = collections.Counter()
skip_reasons = collections.Counter()
total_orig_cases = 0
total_ox_cases = 0
total_det_diffs = 0
total_flaky = 0
saved = 0

with (results_dir / "tcl_files.tsv").open("w", encoding="utf-8") as fh:
    fh.write("file\tverdict\torig_cases\tox_cases\tdet_diffs\tflaky_orig\tnote\n")
    for name, verdict, ocnt, xcnt, dcnt, fcnt, note, detail in results:
        counts[verdict] += 1
        total_orig_cases += ocnt
        total_ox_cases += xcnt
        total_det_diffs += dcnt
        total_flaky += fcnt
        if verdict.startswith("SKIP_"):
            skip_reasons[(verdict, note)] += 1
        if detail and verdict in ("DIFF", "PANIC", "HANG") and saved < MAX_SAVED_FINDINGS:
            saved += 1
            stem = re.sub(r"[^A-Za-z0-9_.-]+", "_", name)
            (findings_dir / f"{saved:03d}_{verdict}_{stem}.log").write_text(detail, encoding="utf-8")
        fh.write(f"{name}\t{verdict}\t{ocnt}\t{xcnt}\t{dcnt}\t{fcnt}\t{note}\n")

with (results_dir / "skip_reasons.tsv").open("w", encoding="utf-8") as fh:
    fh.write("count\tcategory\treason\n")
    for (cat, reason), cnt in skip_reasons.most_common():
        fh.write(f"{cnt}\t{cat}\t{reason}\n")

elapsed_total = time.monotonic() - t_start
summary_lines = [
    f"discovered={len(all_tests)} processed={len(results)} budget_stopped={str(budget_stopped).lower()} elapsed_s={elapsed_total:.1f}",
    f"total_orig_cases={total_orig_cases} total_ox_cases={total_ox_cases} total_det_diffs={total_det_diffs} total_flaky_orig={total_flaky} saved_findings={saved}",
    "=== verdicts ===",
]
for k, v in sorted(counts.items()):
    summary_lines.append(f"{k}\t{v}")
summary_lines.append("=== top skip reasons ===")
for (cat, reason), cnt in skip_reasons.most_common(40):
    summary_lines.append(f"{cnt}\t{cat}\t{reason}")
summary_txt = "\n".join(summary_lines) + "\n"
(results_dir / "summary.txt").write_text(summary_txt, encoding="utf-8")
print(summary_txt, end="", flush=True)
PY
