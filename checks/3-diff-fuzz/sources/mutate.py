#!/usr/bin/env python3
"""Mutation of SQL that already exists.

    python3 sources/mutate.py --seed N --count K --out DIR

Seeds: regressions/ and corpus/ of QA_ROOT, the braced SQL of SQLITE_SRC/test/*.test,
and the xsql table of SQLITE_SRC/test/fuzzdata*.db (read with ORIG_SQLITE3).
Each case is one or two seeds with a few small changes, one statement per line.
The same seed and the same seed files give the same bytes. SQL is handled as
latin-1, so the bytes of the seeds are kept: every byte above 127 is opaque, and
case and white space mean ASCII only (never str.upper() or a bare str.strip()).
A seed that breaks the generator is reported and another one is taken.
"""

import argparse
import glob
import os
import random
import re
import string
import subprocess
import sys
import traceback

NOW = "'2001-02-03 04:05:06.789'"
RECURSION_CAP = 100000
SPACE = " \t\n\f\r\v"      # \x85 and \xa0 are parts of UTF-8 characters, not space
UPPER = str.maketrans(string.ascii_lowercase, string.ascii_uppercase)
LOWER = str.maketrans(string.ascii_uppercase, string.ascii_lowercase)

# ---------------------------------------------------------------- tokens

TOKEN = re.compile(r"""
 (?P<ws>[ \t\n\f\r\v]+)
|(?P<com>--[^\n]*|/\*.*?\*/)
|(?P<blob>[xX]'[^']*')
|(?P<str>'[^']*'(?:'[^']*')*)
|(?P<qid>"[^"]*"(?:"[^"]*")*|`[^`]*`(?:`[^`]*`)*|\[[^\]]*\])
|(?P<bad>['"`\[].*|/\*.*)
|(?P<num>0[xX][0-9a-fA-F_]+|(?:[0-9][0-9_]*(?:\.[0-9_]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?)
|(?P<var>\?[0-9]*|[:@$\#][A-Za-z0-9_\x80-\xff:]+)
|(?P<id>[A-Za-z_\x80-\xff][A-Za-z0-9_$\x80-\xff]*)
|(?P<op>\|\||<<|>>|<=|>=|==|!=|<>|->>|->|.)
""", re.X | re.S)

# The state machine of sqlite3_complete(): the shell uses it to find statement ends.
TRANS = (
    (1, 0, 2, 3, 4, 2, 2, 2), (1, 1, 2, 3, 4, 2, 2, 2), (1, 2, 2, 2, 2, 2, 2, 2),
    (1, 3, 3, 2, 4, 2, 2, 2), (1, 4, 2, 2, 2, 4, 5, 2), (6, 5, 5, 5, 5, 5, 5, 5),
    (6, 6, 5, 5, 5, 5, 5, 7), (1, 7, 5, 5, 5, 5, 5, 5))
KEYWORD_CLASS = {"explain": 3, "create": 4, "temp": 5, "temporary": 5, "trigger": 6, "end": 7}


class Stmt:
    """One statement: a list of (kind, text). A dot command is one ('dot', line)."""

    __slots__ = ("toks", "curated")

    def __init__(self, toks, curated):
        self.toks = toks
        self.curated = curated      # a file of this repository, unchanged: no guards

    def text(self):
        return "".join(t for _, t in self.toks)

    def copy(self):
        return Stmt(list(self.toks), self.curated)

    def is_dot(self):
        return bool(self.toks) and self.toks[0][0] == "dot"

    def sig(self):
        """Indexes of the tokens that are not white space."""
        return [i for i, (k, _) in enumerate(self.toks) if k != "ws"]

    def words(self):
        return [t.lower() for k, t in self.toks if k == "id"]

    def first(self):
        for k, t in self.toks:
            if k != "ws":
                return t.lower()
        return ""


def lex(sql):
    return [(m.lastgroup, m.group()) for m in TOKEN.finditer(sql)]


def split_sql(text, curated=False, dots=False):
    """Split a script into statements as the shell would, each on one line.
    Statements that the shell could not end (open quote, trigger without END) or
    that hold a NUL are left out: they would swallow the rest of the file."""
    out, toks, state, ok = [], [], 1, True
    pos, size = 0, len(text)
    while pos < size:
        if not toks and text[pos] == "." and text[text.rfind("\n", 0, pos) + 1:pos].strip(SPACE) == "":
            end = text.find("\n", pos)
            end = size if end < 0 else end
            if dots:
                line = text[pos:end].rstrip(SPACE)
                out.append(Stmt([("dot", line)], curated))
            pos = end + 1
            continue
        m = TOKEN.match(text, pos)
        kind, tok = m.lastgroup, m.group()
        pos = m.end()
        if kind in ("ws", "com"):
            if toks and toks[-1][0] != "ws":
                toks.append(("ws", " "))
            continue
        if kind == "bad" or "\x00" in tok:
            ok = False
        if "\n" in tok or "\r" in tok:
            tok = tok.replace("\r\n", " ").replace("\n", " ").replace("\r", " ")
        toks.append((kind, tok))
        if tok == ";":
            state = TRANS[state][0]
            if state == 1:
                if ok and len([1 for k, _ in toks if k != "ws"]) > 1:
                    out.append(Stmt(toks, curated))
                toks, ok = [], True
        else:
            state = TRANS[state][KEYWORD_CLASS.get(tok.lower(), 2) if kind == "id" else 2]
    if toks and ok:
        while toks and toks[-1][0] == "ws":
            toks.pop()
        if toks and TRANS[state][0] == 1:
            out.append(Stmt(toks + [("op", ";")], curated))
    return out


# ---------------------------------------------------------------- determinism and size

def unquote(tok):
    kind, text = tok
    if kind == "str":
        return text[1:-1].replace("''", "'")
    if kind == "qid":
        return text[1:-1]
    return text


def close_paren(toks, i):
    """Index of the ')' that closes the '(' at i, or None."""
    depth = 0
    for j in range(i, len(toks)):
        t = toks[j][1]
        if t == "(":
            depth += 1
        elif t == ")":
            depth -= 1
            if depth == 0:
                return j
    return None


def calls(st):
    """(name, name index, '(' index, ')' index) of every `name(...)`."""
    sig = st.sig()
    for a, b in zip(sig, sig[1:]):
        if st.toks[a][0] in ("id", "qid") and st.toks[b][1] == "(":
            c = close_paren(st.toks, b)
            if c is not None:
                yield unquote(st.toks[a]).lower(), a, b, c


def arg_count(toks, a, b):
    depth, commas, any_tok = 0, 0, False
    for k, t in toks[a + 1:b]:
        if k != "ws":
            any_tok = True
        if t == "(":
            depth += 1
        elif t == ")":
            depth -= 1
        elif t == "," and depth == 0:
            commas += 1
    return commas + 1 if any_tok else 0


DROP_WORDS = {"database_list", "pragma_database_list", "compile_options",
              "pragma_compile_options", "sqlite_compileoption_get",
              "sqlite_compileoption_used", "sqlite_stmt", "fts3_tokenizer",
              "data_store_directory", "temp_store_directory"}
TIME_FUNCS = {"date", "time", "datetime", "julianday", "unixepoch"}
VTAB_WORDS = {"virtual", "json_each", "json_tree", "jsonb_each", "jsonb_tree", "dbstat",
              "bytecode", "tables_used", "sqlite_dbpage", "carray"}


def determinize(st, rng):
    """Rewrite what differs between two runs of the original. None: drop it."""
    if st.is_dot():
        parts = st.toks[0][1].split()
        if parts[0] in (".open", ".read") and any("/" in p or ".." in p for p in parts[1:]):
            return None
        return st
    toks = st.toks
    words = [unquote(t).lower() for t in toks if t[0] in ("id", "qid")]
    if DROP_WORDS.intersection(words):
        return None
    if words and (words[0] == "attach" or (words[0] == "vacuum" and "into" in words)):
        # relative file names only: every run has its own folder
        if any(k in ("str", "qid") and ("/" in t or ".." in t) for k, t in toks):
            return None
    edits = {}      # token index -> new token
    for i, (k, t) in enumerate(toks):
        low = t.lower()
        if k in ("str", "qid") and unquote((k, t)).lower() == "now":
            edits[i] = ("str", NOW)
        elif k == "id" and low in ("current_timestamp", "current_date", "current_time"):
            value = {"current_timestamp": "'2001-02-03 04:05:06'",
                     "current_date": "'2001-02-03'", "current_time": "'04:05:06'"}[low]
            edits[i] = ("str", value)
    for name, a, b, c in calls(st):
        n = arg_count(toks, b, c)
        if name == "random" and n == 0:
            edits[a] = ("num", str(rng.randrange(1, 1000000007)))
            for j in range(a + 1, c + 1):
                edits[j] = ("ws", "")
        elif name == "randomblob":
            edits[a] = ("id", "zeroblob")
        elif name == "randstr":
            edits[a] = ("id", "max")
        elif name in TIME_FUNCS:
            first = next((toks[j] for j in range(b + 1, c) if toks[j][0] != "ws"), None)
            if n == 0:
                edits[b] = ("op", "(" + NOW)
            elif first[0] == "str" and unquote(first).lower() in ("subsec", "subsecond"):
                edits[b] = ("op", "(" + NOW + ",")
        elif name == "strftime" and n == 1:
            edits[c] = ("op", "," + NOW + ")")
    if edits:
        st = Stmt([edits.get(i, t) for i, t in enumerate(toks)], st.curated)
    return st


def steady_journals(stmts):
    """A journal file that stays after a commit (journal_mode=persist, or
    locking_mode=exclusive) holds randomly salted checksums, so the original would
    disagree with itself. With such a mode, cut every journal to its zeroed header."""
    def words(s):
        return [unquote(t).lower() for t in s.toks if t[0] in ("id", "qid", "str")]

    if not any(("journal_mode" in w and "persist" in w) or
               ("locking_mode" in w and "exclusive" in w) for w in map(words, stmts)):
        return stmts
    limit = "PRAGMA %sjournal_size_limit=28;"
    out = [stmt(limit % "")]
    for s in stmts:
        if s.is_dot():
            out.append(s)
            if s.toks[0][1].split()[0] == ".open":
                out.append(stmt(limit % ""))
            continue
        sig = s.sig()
        low = [s.toks[i][1].lower() for i in sig]
        if low[0] == "pragma" and "journal_size_limit" in words(s):
            at = words(s).index("journal_size_limit")
            if "=" in low or "(" in low:
                schema = s.toks[sig[1]][1] + "." if at == 2 else ""
                s = stmt(limit % schema)
        out.append(s)
        if low[0] == "attach" and "as" in low:
            p = len(low) - 1 - low[::-1].index("as")
            if p + 1 < len(sig):
                out.append(stmt(limit % (s.toks[sig[p + 1]][1] + ".")))
    return out


def bound_recursion(st):
    """Give every recursive CTE a LIMIT of at most RECURSION_CAP. None: drop it."""
    toks = list(st.toks)
    done = 0
    while True:
        sig = [i for i, (k, _) in enumerate(toks) if k != "ws"]
        found = None
        for p, i in enumerate(sig):
            if i < done or toks[i][1].lower() != "as":
                continue
            q = p + 1
            while q < len(sig) and toks[sig[q]][1].lower() in ("not", "materialized"):
                q += 1
            if q >= len(sig) or toks[sig[q]][1] != "(" or p == 0:
                continue
            open_at, close_at = sig[q], close_paren(toks, sig[q])
            if close_at is None:
                continue
            r = p - 1
            if toks[sig[r]][1] == ")":          # name(col, col) AS (...)
                while r > 0 and toks[sig[r]][1] != "(":
                    r -= 1
                r -= 1
            name = unquote(toks[sig[r]]).lower()
            inner = [j for j in sig if open_at < j < close_at]
            if any(toks[x][1].lower() in ("from", "join", ",")
                   and unquote(toks[y]).lower() == name for x, y in zip(inner, inner[1:])):
                found = (open_at, close_at, inner)
                break
        if not found:
            return Stmt(toks, st.curated)
        open_at, close_at, inner = found
        done = open_at + 1
        depth, limit_at = 0, None
        for n, j in enumerate(inner):
            t = toks[j][1].lower()
            if t == "(":
                depth += 1
            elif t == ")":
                depth -= 1
            elif t == "limit" and depth == 0:
                limit_at = n
        if limit_at is None:
            toks.insert(close_at, ("id", " LIMIT %d" % RECURSION_CAP))
            continue
        for j in inner[limit_at + 1:]:
            k, t = toks[j]
            if k == "num":
                try:
                    big = float(t.replace("_", "")) > RECURSION_CAP
                except ValueError:
                    big = True
                if big:
                    toks[j] = ("num", str(RECURSION_CAP))
            elif not (t == "," or t.lower() == "offset"):
                return None     # negative or computed limit: may never end


def int_value(text):
    try:
        return int(text.replace("_", ""), 0)
    except ValueError:
        return None


def bound_sizes(st):
    """Seeds from outside must stay well under a second: shrink very large values."""
    edits = {}
    for name, _, b, c in calls(st):
        if name not in ("zeroblob", "randomblob", "printf", "format"):
            continue
        for j in range(b + 1, c):
            k, t = st.toks[j]
            if k == "num":
                v = int_value(t)
                if v is not None and 2000000 < v <= 1000000000:
                    edits[j] = ("num", "70000")
            elif k == "str" and name in ("printf", "format"):
                short = re.sub(r"(%[-+ #!0,]*\.?)[0-9]{7,}", r"\g<1>70000", t)
                if short != t:
                    edits[j] = ("str", short)
    if edits:
        st = Stmt([edits.get(i, t) for i, t in enumerate(st.toks)], st.curated)
    return st


# ---------------------------------------------------------------- seeds from .test files

def brace_end(s, i):
    depth, n = 0, len(s)
    while i < n:
        c = s[i]
        if c == "\\":
            i += 2
            continue
        if c == "{":
            depth += 1
        elif c == "}":
            depth -= 1
            if depth == 0:
                return i
        i += 1
    return None


def tcl_word(s, i):
    """The Tcl word at i: (kind, content, end), or None."""
    n = len(s)
    while i < n and (s[i] in " \t" or s.startswith("\\\n", i)):
        i += 2 if s[i] == "\\" else 1
    if i >= n or s[i] in "\n;]}":
        return None
    if s[i] == "{":
        j = brace_end(s, i)
        return None if j is None else ("brace", s[i + 1:j], j + 1)
    if s[i] == '"':
        j = i + 1
        while j < n and s[j] != '"':
            j += 2 if s[j] == "\\" else 1
        return None if j >= n else ("quote", s[i + 1:j], j + 1)
    j, depth = i, 0
    while j < n and (depth or s[j] not in " \t\n;"):
        if s[j] == "\\":
            j += 1
        elif s[j] == "[":
            depth += 1
        elif s[j] == "]":
            if not depth:
                break
            depth -= 1
        j += 1
    return ("bare", s[i:j], j)


def sql_of_word(word):
    """The SQL of a Tcl word, or None when it needs Tcl to know what it is."""
    kind, body, _ = word
    if kind == "quote":
        if re.search(r"[$\[]", body):
            return None
        body = body.replace("\\\n", " ")
        body = re.sub(r"\\(.)", lambda m: {"n": "\n", "t": "\t", "r": " "}.get(m[1], m[1]), body)
    elif kind == "brace":
        body = re.sub(r"\\\n[ \t]*", " ", body)
    else:
        return None
    # $x, :x and @x outside literals are Tcl variables bound as parameters
    if any(k == "var" and t[0] in "$:@" for k, t in lex(body)):
        return None
    return body


TCL_CMD = re.compile(r"(?<![\w.$-])(do_execsql_test|do_catchsql_test|do_eqp_test|execsql2?|"
                     r"catchsql|db[0-9]?[ \t]+eval|reset_db|forcedelete[ \t]+test\.db)(?![\w.])")


def test_segments(path):
    """The SQL of a .test file in order, one list of statements per fresh database."""
    with open(path, "rb") as f:
        s = f.read().decode("latin-1").replace("\r\n", "\n")
    segments, cur, pos = [], [], 0
    while True:
        m = TCL_CMD.search(s, pos)
        if not m:
            break
        pos = m.end()
        if s[s.rfind("\n", 0, m.start()) + 1:m.start()].lstrip().startswith("#"):
            continue
        cmd = m.group(1)
        if cmd.startswith(("reset_db", "forcedelete")):
            if cur:
                segments.append(cur)
                cur = []
            continue
        word = tcl_word(s, pos)
        if cmd.startswith("do_"):
            if word and word[1] == "-db":
                word = tcl_word(s, word[2])
                word = word and tcl_word(s, word[2])
            word = word and tcl_word(s, word[2])       # past the test name
        if not word:
            continue
        sql = sql_of_word(word)
        if sql is None:
            continue
        pos = word[2]
        stmts = split_sql(sql)
        if cmd == "do_eqp_test" and stmts and stmts[0].first() not in ("explain", ""):
            stmts[0].toks = [("id", "EXPLAIN QUERY PLAN"), ("ws", " ")] + stmts[0].toks
        cur.extend(x for x in stmts if len(x.text()) <= 4000)
    if cur:
        segments.append(cur)
    return segments


STATE_WORDS = {"create", "insert", "replace", "update", "delete", "alter", "drop", "pragma",
               "begin", "commit", "end", "rollback", "savepoint", "release", "analyze",
               "attach", "detach", "reindex"}


def window(stmts, rng):
    """A runnable part of a long script: the statements that build the state, then a run."""
    n = len(stmts)
    if n <= 40:
        return stmts[:rng.randint(min(n, max(3, n // 2)), n)]
    end = rng.randint(30, n)
    start = end - 25
    before = [i for i in range(start) if stmts[i].first() in STATE_WORDS]
    keep = [i for i in before if stmts[i].first() == "create"][-30:]
    keep += [i for i in before if stmts[i].first() != "create"][-40:]
    return [stmts[i] for i in sorted(keep)] + stmts[start:end]


# ---------------------------------------------------------------- seed pools

class Pools:
    def __init__(self):
        here = os.path.dirname(os.path.abspath(__file__))
        self.root = os.environ.get("QA_ROOT") or os.path.abspath(os.path.join(here, "..", "..", ".."))
        src = os.environ.get("SQLITE_SRC")
        self.local = []
        for d in ("regressions", "corpus"):
            for path in sorted(glob.glob(os.path.join(glob.escape(self.root), d, "**", "*.sql"), recursive=True)):
                # a scenario that needs a binary seed database cannot be rebuilt as a case
                if not os.path.exists(path[:-4] + ".db"):
                    self.local.append(path)
        self.tests = sorted(glob.glob(os.path.join(glob.escape(src), "test", "*.test"))) if src else []
        self.fuzz = self.read_fuzzdata(src)
        self.cache = {}

    @staticmethod
    def read_fuzzdata(src):
        orig = os.environ.get("ORIG_SQLITE3")
        if not src or not orig:
            return []
        entries = []
        for db in sorted(glob.glob(os.path.join(glob.escape(src), "test", "fuzzdata*.db"))):
            name = os.path.basename(db)
            try:
                r = subprocess.run([orig, "-batch", "-readonly", os.path.abspath(db),
                                    "SELECT hex(sqltext) FROM xsql ORDER BY rowid"],
                                   stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=600)
            except (OSError, subprocess.TimeoutExpired) as e:
                print("mutate: %s not read: %s" % (name, type(e).__name__), file=sys.stderr)
                continue
            if r.returncode:
                print("mutate: %s not read: exit %d" % (name, r.returncode), file=sys.stderr)
                continue
            for n, line in enumerate(r.stdout.split()):
                # "7C20" is "| ": a dbsqlfuzz entry, whose SQL needs its own database
                if 0 < len(line) <= 16000 and not line.startswith(b"7C20"):
                    entries.append(("%s#%d" % (name, n + 1), line))
        return entries

    def kinds(self):
        return [(k, w) for k, w, pool in (("local", 35, self.local), ("test", 40, self.tests),
                                          ("fuzz", 25, self.fuzz)) if pool]

    def unit(self, rng):
        """A seed: (kind, origin, statements)."""
        kinds = self.kinds()
        kind = rng.choices([k for k, _ in kinds], [w for _, w in kinds])[0]
        if kind == "local":
            path = rng.choice(self.local)
            if path not in self.cache:
                with open(path, "rb") as f:
                    self.cache[path] = split_sql(f.read().decode("latin-1"), curated=True, dots=True)
            origin = os.path.relpath(path, self.root)
            return kind, origin, [s.copy() for s in self.cache[path]]
        if kind == "test":
            path = rng.choice(self.tests)
            if path not in self.cache:
                self.cache[path] = test_segments(path)
            origin = "test/" + os.path.basename(path)
            segments = self.cache[path]
            if not segments:
                return kind, origin, []
            seg = rng.choices(segments, [len(x) for x in segments])[0]
            return kind, origin, [bound_sizes(s.copy()) for s in window(seg, rng)]
        for _ in range(4):      # prefer entries that make their own tables
            origin, hexed = rng.choice(self.fuzz)
            if b"435245415445" in hexed.upper() or b"637265617465" in hexed.lower():
                break
        sql = bytes.fromhex(hexed.decode("ascii")).decode("latin-1")
        return kind, origin, [bound_sizes(s) for s in split_sql(sql)[:60]]


# ---------------------------------------------------------------- mutations

def L(*texts):
    return [t.encode("utf-8").decode("latin-1") for t in texts]


INTS = L("0", "1", "-1", "2", "10", "63", "64", "127", "128", "-128", "-129", "255", "256",
         "32767", "32768", "-32769", "65535", "65536", "8388607", "8388608", "2147483647",
         "2147483648", "-2147483649", "4294967295", "4294967296", "140737488355327",
         "140737488355328", "9007199254740992", "9007199254740993", "9223372036854775806",
         "9223372036854775807", "-9223372036854775808", "9223372036854775808",
         "0x7fffffffffffffff", "0xffffffffffffffff", "NULL", "TRUE", "1_000")
REALS = L("0.0", "-0.0", "0.5", "-1.5", "0.1", "1.0", "1e15", "1e16", "9.2233720368547758e18",
          "1.7976931348623157e308", "4.9e-324", "2.2250738585072014e-308", "9e999", "-9e999",
          "3.14159265358979323846", "100000000000000000000.0", ".5", "5.", "NULL")
SIZES = L("0", "1", "-1", "2", "127", "128", "255", "256", "480", "512", "1000", "4060", "4061",
          "4062", "4096", "8192", "32768", "65535", "65536", "70000", "1000000001", "2147483648")
SMALL = L("0", "1", "2", "3", "7", "10", "31", "100")
STRINGS = L("''", "' '", "'a'", "'A'", "'abc '", "'ABC'", "'0'", "'1'", "'1.0'", "' 1 '", "'-0'",
            "'+1'", "'1e3'", "'0x10'", "'123abc'", "'9223372036854775807'",
            "'9223372036854775808'", "'1e999'", "''''", "'\"'", "'%'", "'_'", "'a%b_c'",
            "'é'", "'É'", "'日本語'", "'\U0001F600'", "'{\"a\":[1,2,null]}'", "'[1,2.5,\"x\",{}]'",
            "'$.a[#-1]'", "'2024-02-29'", "'+1 month'", "'start of year'", "NULL")
BLOBS = L("x''", "x'00'", "x'FF'", "x'00FF00'", "x'C3A9'", "x'C0AF'", "x'EDA080'",
          "x'3132'", "zeroblob(0)", "zeroblob(4100)", "NULL")
TYPES = L("INTEGER", "INT", "TEXT", "REAL", "BLOB", "NUMERIC", "ANY", "VARCHAR(10)", "DOUBLE",
          "DECIMAL(10,5)", "BOOLEAN", "DATETIME", "CLOB", "BIGINT", "FLOATING POINT", "")
TYPE_WORDS = {"int", "integer", "text", "real", "blob", "numeric", "any", "varchar", "char",
              "float", "double", "boolean", "datetime", "date", "clob", "bigint", "decimal"}
COLLATIONS = L("NOCASE", "RTRIM", "BINARY")
PRAGMAS = L(
    "page_size=512", "page_size=1024", "page_size=8192", "page_size=65536", "auto_vacuum=1",
    "auto_vacuum=2", "encoding='UTF-16le'", "encoding='UTF-16be'", "journal_mode=WAL",
    "journal_mode=DELETE", "journal_mode=TRUNCATE", "journal_mode=MEMORY", "journal_mode=OFF",
    "cache_size=1", "cache_size=10", "cache_spill=OFF", "mmap_size=1000000", "temp_store=1",
    "temp_store=2", "synchronous=0", "secure_delete=ON", "secure_delete=FAST", "foreign_keys=0",
    "foreign_keys=1", "recursive_triggers=1", "reverse_unordered_selects=1",
    "case_sensitive_like=1", "automatic_index=0", "legacy_alter_table=1", "locking_mode=EXCLUSIVE",
    "threads=4", "analysis_limit=10", "defer_foreign_keys=1", "ignore_check_constraints=1",
    "count_changes=1", "full_column_names=1", "short_column_names=0", "trusted_schema=0",
    "cell_size_check=1", "max_page_count=50", "legacy_file_format=1")
NOT_IN_SPAN = {"begin", "commit", "end", "rollback", "savepoint", "release", "vacuum", "attach",
               "detach", "pragma"}


def stmt(sql):
    return Stmt(lex(sql), False)


def glued(a, b):
    def word(c):
        return c.isalnum() or c in "_$'\""
    ops = "-+*/<>=!|&~."
    return bool(a and b) and ((word(a) and word(b)) or (a in ops and b in ops))


def change(st, edits):
    """Apply {index: text} to a statement; it is no longer a curated one."""
    toks = st.toks
    for i, text in edits.items():
        # never let a new text merge with its neighbour (two words, or a comment)
        if text and i and glued(toks[i - 1][1][-1:], text[0]):
            text = " " + text
        if text and i + 1 < len(toks) and glued(text[-1], toks[i + 1][1][:1]):
            text += " "
        toks[i] = ("new", text)
    st.toks = lex("".join(t for _, t in toks))
    st.curated = False
    return True


def pick(case, rng, pred):
    """A random statement (not a dot command) with a non-empty pred(stmt): (stmt, value)."""
    order = [s for s in case if not s.is_dot()]
    rng.shuffle(order)
    for s in order:
        v = pred(s)
        if v:
            return s, v
    return None, None


def is_recursive(st):
    bounded = bound_recursion(st)
    return "recursive" in st.words() or bounded is None or len(bounded.toks) != len(st.toks)


def m_literal(case, rng):
    s, idx = pick(case, rng, lambda s: [
        i for i, (k, t) in enumerate(s.toks)
        if k in ("num", "str", "blob") or (k == "id" and t.lower() == "null")])
    if not s or "busy_timeout" in s.words() or s.first() in ("attach", "detach"):
        return False
    edits = {}
    recursive = is_recursive(s)
    in_size = set()
    for name, _, b, c in calls(s):
        if name in ("zeroblob", "printf", "format", "char", "replace"):
            in_size.update(range(b + 1, c))
    # a rowid at the largest value makes the next automatic rowid random
    rowid = s.first() in ("insert", "replace", "update", "with") and any(
        re.search(r"(?i)integer\s+primary\s+key|\browid\b", x.text()) for x in case)
    for i in rng.sample(idx, min(len(idx), rng.choice((1, 1, 2, 3)))):
        k, t = s.toks[i]
        prev = next((s.toks[j][1].lower() for j in range(i - 1, -1, -1) if s.toks[j][0] != "ws"), "")
        if prev in ("is", "not"):
            continue
        if recursive:
            v = int_value(t) if k == "num" else None
            if k != "num":
                continue
            new = str(max(0, v + rng.choice((-1, 1)))) if v is not None and rng.random() < 0.6 else rng.choice(SMALL)
        elif i in in_size and k == "num":
            new = rng.choice(SIZES)
        elif k == "num":
            v = int_value(t)
            if v is None:
                new = rng.choice(REALS + INTS)
            elif rng.random() < 0.2:
                new = str(v + rng.choice((-1, 1)))
            else:
                new = rng.choice(REALS if rng.random() < 0.15 else INTS)
        elif k == "str":
            r = rng.random()
            if r < 0.1:
                new = t.translate(UPPER)
                if new == t:
                    new = t.translate(LOWER)
            elif r < 0.2 and i not in in_size and s.first() in ("select", "insert", "update", "with"):
                new = "printf('%%.*c',%s,'x')" % rng.choice(("100", "480", "1000", "4061", "4062", "8200", "70000"))
            elif r < 0.3:
                new = rng.choice(INTS + REALS + BLOBS)
            else:
                new = rng.choice(STRINGS)
        else:
            new = rng.choice(BLOBS + STRINGS + SMALL if k == "blob" else INTS + STRINGS + REALS)
        if rowid and ("92233720368547758" in new or "0x7fffffffffffffff" in new):
            new = "2147483647"
        edits[i] = new
    return bool(edits) and change(s, edits)


def m_type(case, rng):
    how = rng.choice(("column", "column", "cast", "newcast", "collate", "options"))
    if how == "column":
        def types(s):
            sig = s.sig()
            return [b for a, b in zip(sig, sig[1:])
                    if s.toks[b][0] == "id" and s.toks[b][1].lower() in TYPE_WORDS
                    and s.toks[a][0] in ("id", "qid")
                    and s.toks[a][1].lower() not in ("table", "exists", "key", "not", "null", "on")]
        s, idx = pick(case, rng, lambda s: s.first() in ("create", "alter") and types(s))
        if not s:
            return False
        i = rng.choice(idx)
        sig = s.sig()
        p = sig.index(i)
        edits = {i: rng.choice(TYPES)}
        if p + 1 < len(sig) and s.toks[sig[p + 1]][1] == "(":
            end = close_paren(s.toks, sig[p + 1])
            if end is None:
                return False
            edits.update((j, "") for j in range(i + 1, end + 1))
        return change(s, edits)
    if how == "cast":
        s, idx = pick(case, rng, lambda s: [
            i for name, _, b, c in calls(s) if name == "cast"
            for i in range(b, c) if s.toks[i][1].lower() == "as"])
        if not s:
            return False
        i = rng.choice(idx)
        sig = s.sig()
        j = sig[sig.index(i) + 1]
        return change(s, {j: rng.choice(TYPES[:6])})
    if how in ("newcast", "collate"):
        s, idx = pick(case, rng, lambda s: s.first() in ("select", "insert", "update", "delete", "with") and [
            i for i, (k, _) in enumerate(s.toks) if k in ("num", "str", "blob")])
        if not s or is_recursive(s):
            return False
        i = rng.choice(idx)
        t = s.toks[i][1]
        if how == "newcast":
            return change(s, {i: "CAST(%s AS %s)" % (t, rng.choice(TYPES[:6]))})
        return change(s, {i: "%s COLLATE %s" % (t, rng.choice(COLLATIONS))})
    s, _ = pick(case, rng, lambda s: s.first() == "create" and "table" in s.words()[:3]
                and "virtual" not in s.words()[:3] and "as" not in s.words()[:6])
    if not s:
        return False
    close = next((i for i in range(len(s.toks) - 1, -1, -1) if s.toks[i][1] == ")"), None)
    semi = next((i for i in range(len(s.toks) - 1, -1, -1) if s.toks[i][1] == ";"), None)
    if close is None or semi is None or close > semi:
        return False
    tail = "".join(t for _, t in s.toks[close + 1:semi]).strip()
    if tail:
        new = rng.choice(("", "STRICT", "WITHOUT ROWID"))
    elif "primary" in s.words():
        new = rng.choice(("STRICT", "WITHOUT ROWID", "WITHOUT ROWID, STRICT"))
    else:
        new = "STRICT"
    s.toks[close + 1:semi] = [("ws", " "), ("new", new)]
    return change(s, {})


# after one of these an operator is a sign or a star, not a binary operator
NOT_AN_OPERAND = {"select", "distinct", "all", "where", "and", "or", "not", "then", "else", "when",
                  "by", "limit", "offset", "default", "values", "return", "returning", "case",
                  "between", "in", "is", "like", "glob", "on", "having", "set"}
CONFLICT_WORDS = {"replace", "ignore", "rollback", "abort", "fail"}
OP_GROUPS = (L("=", "==", "!=", "<>", "<", "<=", ">", ">="), L("+", "-", "*", "/", "%", "||"),
             L("&", "|", "<<", ">>"), L("->", "->>"))
FUNC_GROUPS = (("min", "max"), ("sum", "total", "avg", "count"), ("group_concat", "string_agg"),
               ("length", "octet_length"), ("upper", "lower"), ("ltrim", "rtrim", "trim"),
               ("json", "jsonb"), ("ifnull", "nullif"), ("row_number", "rank", "dense_rank", "ntile"),
               ("lead", "lag"), ("first_value", "last_value"))


def m_operator(case, rng):
    def spots(s):
        sig = s.sig()
        found = []
        between = "between" in s.words()
        for p, i in enumerate(sig):
            k, t = s.toks[i]
            low = t.lower()
            prev = s.toks[sig[p - 1]][1].lower() if p else ""
            nxt = s.toks[sig[p + 1]][1].lower() if p + 1 < len(sig) else ""
            if k == "op":
                before = s.toks[sig[p - 2]][1].lower() if p > 1 else ""
                binary = p and (s.toks[sig[p - 1]][0] in ("num", "str", "blob", "qid", "var")
                                or prev == ")" or (s.toks[sig[p - 1]][0] == "id" and prev not in NOT_AN_OPERAND))
                if not binary:
                    continue
                # `=` of PRAGMA and of SET assigns: another operator is only a syntax error
                if t == "=" and (s.first() == "pragma" or before == "set"
                                 or ("set" in s.words() and (before == "," or prev == ")"))):
                    continue
                for g in OP_GROUPS:
                    if t in g:
                        found.append((i, [x for x in g if x != t]))
            elif k == "id":
                if low in ("and", "or") and not between and nxt not in CONFLICT_WORDS:
                    found.append((i, ["or" if low == "and" else "and"]))
                elif low == "union" and nxt != "all":
                    found.append((i, ["UNION ALL", "INTERSECT", "EXCEPT"]))
                elif low in ("intersect", "except"):
                    found.append((i, ["UNION", "UNION ALL", "INTERSECT", "EXCEPT"]))
                elif low == "all" and prev == "union":
                    found.append((i, [""]))
                elif low in ("like", "glob"):
                    found.append((i, ["GLOB" if low == "like" else "LIKE", "NOT " + low]
                                  if prev != "not" else ["GLOB" if low == "like" else "LIKE"]))
                elif low == "is" and nxt != "not":
                    found.append((i, ["IS NOT", "IS NOT DISTINCT FROM"]))
                elif low == "not" and prev == "is":
                    found.append((i, [""]))
                elif low in ("in", "exists", "between") and prev != "not" and nxt != "not":
                    found.append((i, ["NOT " + low]))
                elif nxt == "(" and (p + 2 >= len(sig) or s.toks[sig[p + 2]][1] != "*"):
                    for g in FUNC_GROUPS:
                        if low in g:
                            found.append((i, [x for x in g if x != low]))
        return found

    s, found = pick(case, rng, spots)
    if not s:
        return False
    i, choices = rng.choice(found)
    return change(s, {i: rng.choice(choices)})


def order_terms(st):
    """For every ORDER BY: the list of its terms as (start, end) token ranges."""
    sig = st.sig()
    out = []
    for p in range(len(sig) - 2):
        if st.toks[sig[p]][1].lower() != "order" or st.toks[sig[p + 1]][1].lower() != "by":
            continue
        terms, start, depth = [], None, 0
        q = p + 2
        while q < len(sig):
            t = st.toks[sig[q]][1].lower()
            if depth == 0 and t in (")", ";", "limit", "rows", "range", "groups"):
                break
            if t == "(":
                depth += 1
            elif t == ")":
                depth -= 1
            if t == "," and depth == 0:
                if start is not None:
                    terms.append((start, sig[q - 1] + 1))
                start = None
            elif start is None:
                start = sig[q]
            q += 1
        if start is not None:
            terms.append((start, sig[q - 1] + 1))
        if terms:
            out.append(terms)
    return out


def m_orderdir(case, rng):
    s, orders = pick(case, rng, order_terms)
    if not s:
        return False
    a, b = rng.choice(rng.choice(orders))
    toks = [t for t in s.toks[a:b]]
    words = [t.lower() for k, t in toks if k != "ws"]
    nulls = ""
    if len(words) > 2 and words[-2] == "nulls":
        nulls = " NULLS " + words[-1]
        words = words[:-2]
    direction = words[-1] if words and words[-1] in ("asc", "desc") else ""
    expr = "".join(t for _, t in toks).rstrip(SPACE)
    if nulls:
        expr = re.sub(r"(?ai)\s*\bnulls\s+(first|last)$", "", expr)
    if direction:
        expr = re.sub(r"(?ai)\s*\b(asc|desc)$", "", expr)
    if rng.random() < 0.7:
        direction = "asc" if direction == "desc" else "desc"
    else:
        nulls = rng.choice((" NULLS FIRST", " NULLS LAST"))
    new = expr + (" " + direction.upper() if direction else "") + nulls.translate(UPPER)
    s.toks[a:b] = [("new", new)]
    return change(s, {})


def m_clause(case, rng):
    how = rng.choice(("orderswap", "orderby", "join", "compare", "distinct", "limit", "conflict"))
    if how == "orderswap":
        s, orders = pick(case, rng, lambda s: [t for t in order_terms(s) if len(t) > 1])
        if not s:
            return False
        terms = rng.choice(orders)
        (a, b), (c, d) = sorted(rng.sample(terms, 2))
        s.toks[a:d] = s.toks[c:d] + s.toks[b:c] + s.toks[a:b]
        return change(s, {})
    if how == "orderby":
        s, _ = pick(case, rng, lambda s: s.first() in ("select", "with") and not order_terms(s))
        if not s:
            return False
        direction = rng.choice(("1", "1 DESC", "1 NULLS LAST", "1 COLLATE NOCASE DESC"))
        at = next((i for i, (k, t) in enumerate(s.toks) if t.lower() == "limit"), None)
        if at is None:
            at = next((i for i in range(len(s.toks) - 1, -1, -1) if s.toks[i][1] == ";"), None)
        if at is None:
            return False
        s.toks[at:at] = [("new", " ORDER BY %s " % direction)]
        return change(s, {})
    if how == "join":
        def joins(s):
            return [i for i in s.sig() if s.toks[i][1].lower() == "join"]
        s, idx = pick(case, rng, joins)
        if not s:
            return False
        i = rng.choice(idx)
        sig = s.sig()
        p = sig.index(i)
        edits = {}
        q = p - 1
        while q >= 0 and s.toks[sig[q]][1].lower() in ("natural", "left", "right", "full", "outer", "inner", "cross"):
            if s.toks[sig[q]][1].lower() != "natural" or rng.random() < 0.5:
                edits[sig[q]] = ""
            q -= 1
        edits[i] = rng.choice(("JOIN", "LEFT JOIN", "CROSS JOIN", "RIGHT JOIN", "FULL JOIN"))
        return change(s, edits)
    if how == "compare":
        def pairs(s):
            sig = s.sig()
            atoms = ("num", "str", "blob", "id", "qid")
            out = []
            for p in range(1, len(sig) - 1):
                a, o, b = sig[p - 1], sig[p], sig[p + 1]
                before = s.toks[sig[p - 2]][1].lower() if p > 1 else ""
                after = s.toks[sig[p + 2]][1] if p + 2 < len(sig) else ";"
                if (s.toks[o][1] in ("=", "==", "!=", "<>", "<", "<=", ">", ">=")
                        and s.toks[a][0] in atoms and s.toks[b][0] in atoms
                        and before in ("where", "and", "on", "(", "when", "having")
                        and after.lower() in (";", ")", "and", "or", "then", "order", "group")):
                    out.append((a, o, b))
            return out
        s, found = pick(case, rng, pairs)
        if not s:
            return False
        a, o, b = rng.choice(found)
        op = s.toks[o][1]
        op = {"<": ">", ">": "<", "<=": ">=", ">=": "<="}.get(op, op)
        return change(s, {a: s.toks[b][1], o: op, b: s.toks[a][1]})
    if how == "distinct":
        s, idx = pick(case, rng, lambda s: [i for i, (k, t) in enumerate(s.toks) if t.lower() == "select"])
        if not s:
            return False
        i = rng.choice(idx)
        sig = s.sig()
        p = sig.index(i)
        if p + 1 < len(sig) and s.toks[sig[p + 1]][1].lower() == "distinct":
            return change(s, {sig[p + 1]: ""})
        return change(s, {i: s.toks[i][1] + " DISTINCT"})
    if how == "limit":
        s, _ = pick(case, rng, lambda s: s.first() in ("select", "with") and "limit" not in s.words())
        if not s:
            return False
        at = next((i for i in range(len(s.toks) - 1, -1, -1) if s.toks[i][1] == ";"), None)
        if at is None:
            return False
        s.toks[at:at] = [("new", rng.choice((" LIMIT 1", " LIMIT 0", " LIMIT 3 OFFSET 1", " LIMIT -1 OFFSET 2",
                                             " LIMIT 2, 5", " LIMIT 9223372036854775807")))]
        return change(s, {})
    s, _ = pick(case, rng, lambda s: s.first() in ("insert", "update") and "or" not in s.words()[:2])
    if not s:
        return False
    i = s.sig()[0]
    return change(s, {i: s.toks[i][1] + " OR " + rng.choice(("REPLACE", "IGNORE", "ROLLBACK", "ABORT", "FAIL"))})


def tables_of(case):
    """(position, schema prefix, name, columns) of every ordinary CREATE TABLE."""
    out = []
    for n, s in enumerate(case):
        if s.is_dot() or s.first() != "create":
            continue
        sig = s.sig()
        low = [s.toks[i][1].lower() for i in sig]
        if "virtual" in low[:3] or "table" not in low[:3]:
            continue
        p = low.index("table") + 1
        if low[p:p + 3] == ["if", "not", "exists"]:
            p += 3
        if p + 2 >= len(sig):
            continue
        schema = ""
        if low[p + 1] == ".":
            schema = s.toks[sig[p]][1] + "."
            p += 2
        if p + 1 >= len(sig) or low[p + 1] != "(":
            continue
        name = s.toks[sig[p]][1]
        cols, depth, want = [], 0, False
        for i in sig[p + 1:]:
            t = s.toks[i][1]
            if want:
                if t.lower() not in ("primary", "unique", "check", "foreign", "constraint"):
                    cols.append(t)
                want = False
            if t == "(":
                depth += 1
                want = depth == 1
            elif t == ")":
                depth -= 1
                if depth == 0:
                    break
            elif t == "," and depth == 1:
                want = True
        if cols:
            out.append((n, schema, name, cols))
    return out


def m_add_index(case, rng):
    tables = tables_of(case)
    if not tables:
        return False
    n, schema, table, cols = rng.choice(tables)
    terms = []
    for col in rng.sample(cols, rng.randint(1, min(3, len(cols)))):
        col = rng.choice((col, col, col, col + "+0", "length(%s)" % col, "lower(%s)" % col,
                          "typeof(%s)" % col))
        col += rng.choice(("", "", " DESC", " ASC", " COLLATE NOCASE", " COLLATE RTRIM DESC"))
        terms.append(col)
    where = ""
    if rng.random() < 0.25:
        col = rng.choice(cols)
        where = " WHERE " + rng.choice(("%s IS NOT NULL", "%s>0", "%s<'m'", "%s IS NULL")) % col
    unique = "UNIQUE " if rng.random() < 0.15 else ""
    sql = "CREATE %sINDEX %smut_i%d ON %s(%s)%s;" % (
        unique, schema, rng.randrange(1000), table, ", ".join(terms), where)
    at = rng.choice((n + 1, rng.randint(n + 1, len(case))))
    case.insert(at, stmt(sql))
    if rng.random() < 0.3:
        case.insert(rng.randint(at + 1, len(case)), stmt("ANALYZE;"))
    return True


def m_drop_index(case, rng):
    found = [n for n, s in enumerate(case)
             if not s.is_dot() and s.first() == "create" and "index" in s.words()[:3]]
    if not found:
        return False
    del case[rng.choice(found)]
    return True


def m_wrap(case, rng):
    runs, start = [], None
    for n, s in enumerate(case + [None]):
        ok = s is not None and not s.is_dot() and s.first() not in NOT_IN_SPAN
        if ok and start is None:
            start = n
        elif not ok and start is not None:
            runs.append((start, n))
            start = None
    if not runs:
        return False
    a, b = rng.choice(runs)
    i = rng.randint(a, b - 1)
    j = rng.randint(i + 1, b)
    head, tail = rng.choice((
        (["BEGIN;"], ["COMMIT;"]), (["BEGIN;"], ["ROLLBACK;"]),
        (["BEGIN IMMEDIATE;"], ["COMMIT;"]), (["BEGIN EXCLUSIVE;"], ["ROLLBACK;"]),
        (["SAVEPOINT mut_s;"], ["RELEASE mut_s;"]),
        (["SAVEPOINT mut_s;"], ["ROLLBACK TO mut_s;", "RELEASE mut_s;"]),
        (["BEGIN;", "SAVEPOINT mut_s;"], ["ROLLBACK TO mut_s;", "COMMIT;"])))
    case[j:j] = [stmt(x) for x in tail]
    case[i:i] = [stmt(x) for x in head]
    return True


def m_pragma(case, rng):
    at = 0 if rng.random() < 0.7 else rng.randint(0, len(case))
    case.insert(at, stmt("PRAGMA %s;" % rng.choice(PRAGMAS)))
    return True


def m_statement(case, rng):
    if len(case) < 2:
        return False
    how = rng.choice(("dup", "del", "swap", "move", "dup"))
    i = rng.randrange(len(case))
    if how == "dup":
        case.insert(rng.randint(i + 1, len(case)), case[i].copy())
    elif how == "del":
        del case[i]
    elif how == "swap":
        i = rng.randrange(len(case) - 1)
        case[i], case[i + 1] = case[i + 1], case[i]
    else:
        s = case.pop(i)
        case.insert(rng.randint(0, len(case)), s)
    return True


def m_schema(case, rng):
    tables = tables_of(case)
    if tables and rng.random() < 0.7:
        n, schema, table, cols = rng.choice(tables)
        t, col = schema + table, rng.choice(cols)
        sql = rng.choice((
            "ALTER TABLE %s ADD COLUMN mut_c %s DEFAULT %s;" % (t, rng.choice(TYPES), rng.choice(("7", "'x'", "NULL", "1.5"))),
            "ALTER TABLE %s ADD COLUMN mut_g AS (%s) VIRTUAL;" % (t, col),
            "ALTER TABLE %s RENAME COLUMN %s TO mut_r;" % (t, col),
            "ALTER TABLE %s DROP COLUMN %s;" % (t, col),
            "ALTER TABLE %s RENAME TO mut_t;" % t,
            "CREATE VIEW mut_v AS SELECT * FROM %s ORDER BY %s DESC;" % (t, col),
            "CREATE TRIGGER mut_tr AFTER INSERT ON %s BEGIN UPDATE %s SET %s=%s WHERE 0; SELECT RAISE(IGNORE) WHERE new.%s IS NULL; END;"
            % (table, table, col, col, col),
            "DELETE FROM %s WHERE %s IS NOT NULL;" % (t, col),
            "UPDATE %s SET %s=%s;" % (t, col, rng.choice(("NULL", "%s||'u'" % col, "%s+1" % col, "zeroblob(5000)"))),
        ))
        at = rng.randint(n + 1, len(case))
    else:
        sql = rng.choice(("VACUUM;", "REINDEX;", "ANALYZE;", "VACUUM INTO 'mut_copy.db';", "PRAGMA optimize;",
                          "PRAGMA incremental_vacuum;", "PRAGMA wal_checkpoint(TRUNCATE);"))
        at = rng.randint(0, len(case))
    case.insert(at, stmt(sql))
    return True


MUTATIONS = ((m_literal, 34), (m_operator, 14), (m_type, 10), (m_clause, 10), (m_orderdir, 4),
             (m_add_index, 8), (m_drop_index, 2), (m_wrap, 7), (m_pragma, 5), (m_statement, 4),
             (m_schema, 5))

NAMED = ("table", "index", "view", "trigger")


def created_names(case):
    names = []
    for s in case:
        if s.is_dot() or s.first() != "create":
            continue
        sig = s.sig()
        low = [s.toks[i][1].lower() for i in sig]
        for p, w in enumerate(low[:4]):
            if w not in NAMED:
                continue
            p += 1
            if low[p:p + 3] == ["if", "not", "exists"]:
                p += 3
            if low[p + 1:p + 2] == ["."]:
                p += 2
            if p < len(sig):
                names.append(unquote(s.toks[sig[p]]).lower())
            break
    return names


def splice(a, b, rng):
    """Join two cases; most of the time give the second one's colliding names a suffix."""
    clash = set(created_names(a)).intersection(created_names(b))
    if clash and rng.random() < 0.8:
        for s in b:
            if not s.is_dot():
                edits = {i: unquote(t) + "_s" for i, t in enumerate(s.toks)
                         if t[0] in ("id", "qid") and unquote(t).lower() in clash
                         and re.fullmatch(r"\w+", unquote(t))}
                if edits:
                    curated = s.curated
                    change(s, edits)
                    s.curated = curated
    if rng.random() < 0.5:
        return a + b
    out, i, j = [], 0, 0
    while i < len(a) or j < len(b):     # interleave, each keeping its own order
        n = rng.randint(1, 6)
        if i < len(a) and (j >= len(b) or rng.random() < len(a) / (len(a) + len(b))):
            out += a[i:i + n]
            i += n
        else:
            out += b[j:j + n]
            j += n
    return out


def make_case(pools, rng):
    """(header, lines) of one case, or None when the seeds gave nothing."""
    kind, origin, case = pools.unit(rng)
    if not case:
        return None
    origins = [origin]
    if rng.random() < (0.45 if kind == "fuzz" else 0.15):
        _, other, more = pools.unit(rng)
        if more and len(case) + len(more) <= 160:
            case = splice(case, more, rng)
            origins.append(other)
    ops = []
    funcs, weights = [m for m, _ in MUTATIONS], [w for _, w in MUTATIONS]
    want = rng.choice((1, 1, 1, 2, 2, 3, 4))
    for _ in range(want * 6):
        if len(ops) >= want:
            break
        op = rng.choices(funcs, weights)[0]
        if op(case, rng):
            ops.append(op.__name__[2:])

    has_vtab = any(not s.is_dot() and (VTAB_WORDS.intersection(s.words()) or
                                       any(w.startswith("pragma_") for w in s.words())) for s in case)
    final = []
    for s in case:
        s = determinize(s, rng)
        if s and not s.is_dot():
            if not s.curated:
                s = bound_recursion(s)
            # EXPLAIN of a virtual table prints a memory address
            if s and has_vtab and s.first() == "explain" and s.words()[1:2] != ["query"]:
                i = s.sig()[0]
                s.toks[i] = ("id", "EXPLAIN QUERY PLAN")
        if s and (s.is_dot() or len(split_sql(s.text())) == 1):
            final.append(s)
    if not any(not s.is_dot() for s in final):
        return None
    lines = [s.text() for s in steady_journals(final)]
    if not any(x.startswith(".mode") for x in lines) and rng.random() < 0.6:
        lines.insert(0, ".mode quote")       # shows the type of every value
    if rng.random() < 0.1:
        lines.insert(0, ".headers on")
    if rng.random() < 0.4:
        lines.append("PRAGMA integrity_check;")
    if rng.random() < 0.05:
        lines.append(".dump")
    header = "-- mutate: %s; %s" % (" + ".join(origins), ",".join(ops) or "none")
    return header.replace("\n", " "), lines


def case_bytes(header, lines):
    """The file of a case: the header holds file names (UTF-8), the lines seed bytes."""
    return header.encode("utf-8") + "\n".join([""] + lines + [""]).encode("latin-1")


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--seed", type=int, required=True)
    ap.add_argument("--count", type=int, required=True)
    ap.add_argument("--out", required=True)
    args = ap.parse_args()
    pools = Pools()
    print("mutate: %d scenarios, %d test files, %d fuzzdata entries"
          % (len(pools.local), len(pools.tests), len(pools.fuzz)), file=sys.stderr)
    if not pools.kinds():
        sys.exit("mutate: no seeds found (check QA_ROOT, SQLITE_SRC, ORIG_SQLITE3)")
    os.makedirs(args.out, exist_ok=True)
    written = broken = 0
    for n in range(args.count):
        rng = random.Random("mutate:%d:%d" % (args.seed, n))
        data = None
        for _ in range(50):
            try:
                made = make_case(pools, rng)
                data = made and case_bytes(*made)
            except Exception as e:      # one odd seed must not cost the batch
                broken += 1
                if broken <= 5:
                    at = traceback.extract_tb(e.__traceback__)[-1]
                    print("mutate: case %d: seed skipped after %s in %s, line %d: %s"
                          % (n, type(e).__name__, at.name, at.lineno, ascii(str(e))[:200]), file=sys.stderr)
            if data:
                break
        if data:
            path = os.path.join(args.out, "mutate-%d-%05d.sql" % (args.seed, n))
            with open(path, "wb") as f:
                f.write(data)
            written += 1
    if not written and args.count:
        sys.exit("mutate: the seeds give no statements")
    # More than a few is a fault of this generator, not of one input.
    if broken > max(5, args.count // 50):
        sys.exit("mutate: %d seeds broke the generator" % broken)


if __name__ == "__main__":
    main()
