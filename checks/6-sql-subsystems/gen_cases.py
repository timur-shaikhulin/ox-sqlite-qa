#!/usr/bin/env python3
"""Deterministic SQL test case generator for Check 6 (SQL subsystems)."""
import argparse
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

from generators import jsonb as gen_jsonb
from generators import fts as gen_fts
from generators import rtree_stat4 as gen_rtree_stat4
from generators import modern_sql as gen_modern_sql

GENERATORS = {
    "jsonb": gen_jsonb.generate,
    "fts": gen_fts.generate,
    "rtree_stat4": gen_rtree_stat4.generate,
    "modern_sql": gen_modern_sql.generate,
}


def count_statements(sql: str) -> int:
    # Approximate deterministic statement count (non-comment lines ending with ';')
    n = 0
    for line in sql.splitlines():
        s = line.strip()
        if not s or s.startswith("--") or s.startswith("."):
            continue
        if ";" in s:
            n += s.count(";")
    return max(n, 1)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--shard", required=True, choices=sorted(GENERATORS))
    ap.add_argument("--out", required=True)
    ap.add_argument("--meta", required=False)
    args = ap.parse_args()

    os.makedirs(args.out, exist_ok=True)
    cases = GENERATORS[args.shard]()
    total_stmts = 0
    names = set()
    for name, sql in cases:
        assert name not in names, f"Duplicate case name: {name}"
        names.add(name)
        if not sql.endswith("\n"):
            sql += "\n"
        path = os.path.join(args.out, f"{name}.sql")
        with open(path, "w", encoding="utf-8") as f:
            f.write(sql)
        total_stmts += count_statements(sql)

    meta = {
        "shard": args.shard,
        "cases": len(cases),
        "statements": total_stmts,
    }
    if args.meta:
        with open(args.meta, "w", encoding="utf-8") as f:
            json.dump(meta, f)
    print(f"Generated {len(cases)} cases ({total_stmts} statements) for shard {args.shard}")


if __name__ == "__main__":
    main()
