"""compare.py NAME WORK ROUNDS RESULTS_DIR: the tests' results on both engines."""
import pathlib, sys, xml.etree.ElementTree as ET

name, work, rounds, results = sys.argv[1], pathlib.Path(sys.argv[2]), int(sys.argv[3]), pathlib.Path(sys.argv[4])


def read(path):
    tests = {}
    for suite in ET.parse(path).getroot().iter("testsuite"):
        for case in suite.iter("testcase"):
            bad = [x for x in case if x.tag in ("failure", "error")]
            kind = "pass"
            text = ""
            if bad:
                kind = (bad[0].get("type") or "fail")
                kind = "timeout" if "timeout" in kind or "timed out" in (bad[0].get("message") or "") else "fail"
                text = "\n".join(x.text or "" for x in case if x.tag in ("failure", "error", "system-out", "system-err"))
                text = (bad[0].get("message") or "") + "\n" + text
            tests[f'{suite.get("name")} {case.get("name")}'] = (kind, float(case.get("time") or 0), text)
    return tests


def why(text):
    """The first line that says something: the panic's message."""
    lines = [l.strip() for l in text.splitlines()]
    for i, l in enumerate(lines):
        if "panicked at" in l:
            return " ".join(x for x in lines[i + 1:i + 6] if x)[:500]
    return " ".join(x for x in lines if x)[:500]


runs = {e: [read(work / f"{e}-{r}.xml") for r in range(1, rounds + 1)] for e in ("orig", "ox")}
names = sorted(set().union(*(t for e in runs for t in runs[e])))
counts, rows, everything, shown = {}, [], [], []
for t in names:
    kinds, times, texts = {}, {}, {}
    for e in runs:
        found = [r.get(t) for r in runs[e]]
        kinds[e] = [f[0] if f else "missing" for f in found]
        times[e] = min((f[1] for f in found if f), default=0)
        texts[e] = next((f[2] for f in found if f and f[2]), "")
    steady = {e: len(set(kinds[e])) == 1 for e in kinds}
    if not (steady["orig"] and steady["ox"]):
        v = "FLAKY"
    elif "missing" in (kinds["orig"][0], kinds["ox"][0]):
        v = "ONLY"
    elif kinds["orig"][0] != kinds["ox"][0]:
        v = "DIFF"
    elif kinds["orig"][0] != "pass":
        v = "BOTH"
    else:
        v = "SAME"
    counts[v] = counts.get(v, 0) + 1
    o, x = ("/".join(sorted(set(kinds[e]))) for e in ("orig", "ox"))
    everything.append(f"{v}\t{t}\t{o}\t{x}\t{times['orig']:.3f}\t{times['ox']:.3f}")
    if v != "SAME":
        rows.append(f"{v}\t{t}\t{o} {why(texts['orig']) if texts['orig'] else ''}\t{x} {why(texts['ox']) if texts['ox'] else ''}".replace("\r", " "))
        if v in ("DIFF", "FLAKY") and len(shown) < 40:
            shown.append((t, texts))
    elif max(times.values()) >= 0.03 or (times["orig"] >= 0.05 and times["ox"] > 3 * times["orig"]):
        rows.append(f"SLOW\t{t}\t{times['orig']:.3f} s\t{times['ox']:.3f} s")
rows.sort()
(results / f"{name}.tsv").write_text("".join(r + "\n" for r in rows))
(results / "all" / f"{name}.tsv").write_text("".join(r + "\n" for r in everything))
total = {e: sum(t[1] for t in runs[e][0].values()) for e in runs}
line = ", ".join(f"{counts[v]} {v}" for v in ("SAME", "DIFF", "ONLY", "BOTH", "FLAKY") if v in counts)
(results / "summary.md").write_text(
    f"# {name}\n\n{len(names)} tests: {line}\n\nTime of all tests, added up: original {total['orig']:.1f} s, ox-sqlite {total['ox']:.1f} s\n")
print(f"{name}: {len(names)} tests: {line}")
for t, texts in shown:
    for e in ("orig", "ox"):
        if texts[e]:
            print(f"---- {t} ({e})")
            print("\n".join(l[:600] for l in texts[e].splitlines()[:60]))
if not counts.get("SAME") and not counts.get("DIFF"):
    raise SystemExit("no test passed on the original: nothing was compared")
