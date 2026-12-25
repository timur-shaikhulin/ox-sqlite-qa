#!/usr/bin/env python3
"""Classify differential + cross-check results against known.json."""
import argparse
import json
import os
import re
import sys


def matches_known(entry, name, sql_text, log_text):
    if "cases" in entry and name not in entry["cases"]:
        return False
    if "pattern" in entry and not re.search(entry["pattern"], log_text, re.MULTILINE):
        return False
    if "sql_pattern" in entry and not re.search(entry["sql_pattern"], sql_text, re.MULTILINE):
        return False
    return True


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--shard", required=True)
    ap.add_argument("--cases", required=True)
    ap.add_argument("--diff-tsv", required=True)
    ap.add_argument("--xcheck-tsv", required=True)
    ap.add_argument("--known", required=True)
    ap.add_argument("--meta", required=True)
    ap.add_argument("--out-tsv", required=True)
    ap.add_argument("--out-summary", required=True)
    ap.add_argument("--elapsed", type=int, required=True)
    args = ap.parse_args()

    with open(args.known, "r", encoding="utf-8") as f:
        known = json.load(f)
    with open(args.meta, "r", encoding="utf-8") as f:
        meta = json.load(f)

    xcheck = {}
    with open(args.xcheck_tsv, "r", encoding="utf-8") as f:
        for line in f:
            line = line.rstrip("\n")
            if not line:
                continue
            st, name, log = line.split("\t", 2)
            xcheck[name] = (st, log)

    counts = {"SAME": 0, "KNOWN": 0, "DIFF": 0, "XDIFF": 0, "FLAKY": 0, "ERROR": 0}
    unexpected = []

    with open(args.diff_tsv, "r", encoding="utf-8") as fin, \
         open(args.out_tsv, "w", encoding="utf-8") as fout:
        for line in fin:
            line = line.rstrip("\n")
            if not line:
                continue
            st, name, oms, xms, dlog = line.split("\t", 4)
            xst, xlog = xcheck.get(name, ("ERROR", ""))
            final_st = st
            detail_logs = []
            if st != "SAME":
                detail_logs.append(dlog)
            if xst != "SAME":
                if final_st == "SAME":
                    final_st = xst
                detail_logs.append(xlog)

            note = ""
            if final_st in ("DIFF", "XDIFF"):
                sql_path = os.path.join(args.cases, f"{name}.sql")
                sql_text = open(sql_path, "r", encoding="utf-8", errors="replace").read()
                combined_log = ""
                for lp in detail_logs:
                    if lp and os.path.isfile(lp):
                        combined_log += open(lp, "r", encoding="utf-8", errors="replace").read() + "\n"
                for entry in known:
                    if matches_known(entry, name, sql_text, combined_log):
                        final_st = "KNOWN"
                        note = f"issue:#{entry['issue']}"
                        break

            counts[final_st] = counts.get(final_st, 0) + 1
            fout.write(f"{final_st}\t{name}\t{oms}\t{xms}\t{note}\n")
            if final_st not in ("SAME", "KNOWN"):
                unexpected.append((final_st, name, detail_logs))

    with open(args.out_summary, "w", encoding="utf-8") as f:
        f.write(
            f"shard={args.shard} cases={meta['cases']} stmts={meta['statements']} "
            f"elapsed_s={args.elapsed} "
            f"SAME={counts['SAME']} KNOWN={counts['KNOWN']} DIFF={counts['DIFF']} "
            f"XDIFF={counts['XDIFF']} FLAKY={counts['FLAKY']} ERROR={counts['ERROR']}\n"
        )
        for st, name, logs in unexpected[:50]:
            f.write(f"\n--- {st}: {name} ---\n")
            for lp in logs:
                if lp and os.path.isfile(lp):
                    lines = open(lp, "r", encoding="utf-8", errors="replace").read().splitlines()
                    f.write(f"[{os.path.basename(lp)}]\n")
                    f.write("\n".join(lines[:60]) + "\n")

    if counts["DIFF"] or counts["XDIFF"] or counts["FLAKY"] or counts["ERROR"]:
        sys.exit(1)
    sys.exit(0)


if __name__ == "__main__":
    main()
