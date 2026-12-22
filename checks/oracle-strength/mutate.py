#!/usr/bin/env python3
"""Plant switchable bugs (mutants) in a scratch copy of ox-sqlite.

All mutants are compiled into one build; the environment variable QA_MUTANT=ID
turns exactly one on (0 or unset: none). The source is never committed.

  mutate.py check CATALOG.json OX_SRC              validate every anchor
  mutate.py apply CATALOG.json OX_SRC [--drop 3,7]  rewrite OX_SRC in place

CATALOG.json is a list of objects:
  id        unique positive integer
  module    area of the engine (for the report)
  file      path from the crate's name, e.g. "ox-sqlite/src/engine/ir/fns/f5.rs"
            (the crate is found at OX_SRC/crates/ox-sqlite or OX_SRC/ox-sqlite)
  function  name of the Rust function that holds the line
  line      the whole source line, without leading and trailing blanks
  nth       which occurrence of that line inside the function (1 = first)
  orig      the part of the line that changes; must occur exactly once in it
  mutated   what replaces it (empty only with form "stmt": the statement goes)
  form      "expr" (orig and mutated are expressions of one type) or
            "stmt" (orig is one or more whole statements)
  kind      short class of the change, e.g. "relop", "off-by-one"
  why       one line: the SQL-visible behavior that should change
"""
import json
import os
import re
import sys

HELPER = '''
/// QA only (scratch copy): is mutant `id` the one switched on by QA_MUTANT?
/// The first time it is, the file named by QA_REACH is created, so that a
/// mutant no test ever executes can be told from one that goes unnoticed.
/// With QA_REACH_ALL=PATH every mutated line that runs leaves an empty file
/// PATH.ID, so that a test which never runs a line need not be repeated. (Not an
/// append to one file: under a test's file size limit that fails silently.)
#[allow(dead_code)]
pub(crate) fn qa_on(id: u32) -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ON: std::sync::LazyLock<u32> = std::sync::LazyLock::new(|| {
        std::env::var("QA_MUTANT").ok().and_then(|s| s.parse().ok()).unwrap_or(0)
    });
    static SEEN: AtomicBool = AtomicBool::new(false);
    static ALL: std::sync::LazyLock<Option<std::ffi::OsString>> =
        std::sync::LazyLock::new(|| std::env::var_os("QA_REACH_ALL"));
    static HIT: [AtomicBool; 8192] = [const { AtomicBool::new(false) }; 8192];
    if let Some(path) = &*ALL {
        if !HIT[id as usize % 8192].swap(true, Ordering::Relaxed) {
            let mut mark = path.clone();
            mark.push(format!(".{id}"));
            let _ = std::fs::File::create(mark);
        }
    }
    if *ON != id {
        return false;
    }
    if !SEEN.swap(true, Ordering::Relaxed) {
        if let Some(path) = std::env::var_os("QA_REACH") {
            let _ = std::fs::File::create(path);
        }
    }
    true
}
'''

REQUIRED = ("id", "module", "file", "function", "line", "nth", "orig", "mutated", "form", "kind", "why")


def function_range(lines, name):
    """(first, last) line indexes of `fn name`, or a string saying why not."""
    pat = re.compile(r"^(\s*)(?:pub(?:\([^)]*\))?\s+)?(?:const\s+)?fn\s+%s\s*[(<]" % re.escape(name))
    hits = [(i, m.group(1)) for i, m in ((i, pat.match(l)) for i, l in enumerate(lines)) if m]
    if len(hits) != 1:
        return "function %s found %d times" % (name, len(hits))
    start, indent = hits[0]
    for j in range(start + 1, len(lines)):
        if lines[j].rstrip() == indent + "}":
            return (start, j)
    return "end of function %s not found" % name


def locate(mutant, lines):
    """Line index of the mutant's anchor, or a string saying why not."""
    missing = [k for k in REQUIRED if k not in mutant]
    if missing:
        return "missing fields %s" % missing
    if mutant["form"] not in ("expr", "stmt"):
        return "form must be expr or stmt"
    if mutant["form"] == "expr" and not mutant["mutated"].strip():
        return "an expr mutant needs a replacement"
    if mutant["mutated"] == mutant["orig"]:
        return "mutated equals orig"
    if any("\n" in mutant[k] for k in ("line", "orig", "mutated")) or "//" in mutant["mutated"]:
        return "line, orig and mutated are single lines without comments"
    span = function_range(lines, mutant["function"])
    if isinstance(span, str):
        return span
    hits = [i for i in range(span[0], span[1] + 1) if lines[i].strip() == mutant["line"]]
    if not 1 <= mutant["nth"] <= len(hits):
        return "line occurs %d times in %s, nth=%s" % (len(hits), mutant["function"], mutant["nth"])
    i = hits[mutant["nth"] - 1]
    if lines[i].count(mutant["orig"]) != 1:
        return "orig occurs %d times in the line" % lines[i].count(mutant["orig"])
    return i


def wrap(mutant, line):
    on = "crate::qa_on(%d)" % mutant["id"]
    if mutant["form"] == "expr":
        new = "(if %s { %s } else { %s })" % (on, mutant["mutated"], mutant["orig"])
    else:
        new = "if %s { %s } else { %s }" % (on, mutant["mutated"], mutant["orig"])
    return line.replace(mutant["orig"], new, 1)


def main(argv):
    if len(argv) < 3 or argv[0] not in ("check", "apply"):
        sys.stderr.write(__doc__)
        return 2
    cmd, catalog, src = argv[0], argv[1], argv[2]
    drop = set()
    if "--drop" in argv:
        drop = {int(x) for x in argv[argv.index("--drop") + 1].split(",") if x}
    with open(catalog) as f:
        mutants = json.load(f)
    crates = os.path.join(src, "crates")  # ox-sqlite's layout since 7270d78
    if not os.path.isdir(os.path.join(crates, "ox-sqlite")):
        crates = src
    files, used, ids, bad = {}, {}, set(), 0
    where = []
    for m in mutants:
        mid = m.get("id")
        err = None
        if not isinstance(mid, int) or mid <= 0 or mid in ids:
            err = "id must be a unique positive integer"
        ids.add(mid)
        if err is None:
            path = os.path.join(crates, m.get("file", ""))
            if path not in files:
                try:
                    with open(path) as f:
                        files[path] = f.read().split("\n")
                except OSError as e:
                    err = str(e)
        if err is None:
            i = locate(m, files[path])
            if isinstance(i, str):
                err = i
            elif (path, i) in used:
                err = "same line as mutant %d" % used[(path, i)]
            else:
                used[(path, i)] = mid
                where.append((m, path, i))
        if err:
            bad += 1
            print("BAD\t%s\t%s\t%s" % (mid, m.get("function"), err))
    print("anchors: %d ok, %d bad" % (len(where), bad))
    if cmd == "check":
        return 1 if bad else 0
    for m, path, i in where:
        if m["id"] not in drop:
            files[path][i] = wrap(m, files[path][i])
            # (for the build script: which line holds which mutant)
            print("AT\t%d\t%s\t%d" % (m["id"], os.path.relpath(path, src), i + 1))
    for path, lines in files.items():
        with open(path, "w") as f:
            f.write("\n".join(lines))
    with open(os.path.join(crates, "ox-sqlite/src/lib.rs"), "a") as f:
        f.write(HELPER)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
