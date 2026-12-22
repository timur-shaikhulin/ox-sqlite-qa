#!/usr/bin/env python3
"""Source "weak": SQL aimed at the areas where the existing tests were shown to be weak.

    python3 sources/weak.py --seed N --count K --out DIR

Writes K cases DIR/weak-N-00000.sql, ... (one statement per line). Areas: FTS5, R-Tree,
printf/format, numeric parsing and casts, date and time functions. The same seed and index
give the same bytes. It only writes text; it never runs any SQL.
"""
import argparse
import math
import os
import random
import struct
from decimal import Context, Decimal


def q(s):
    """SQL string literal. The caller passes no newline and no NUL."""
    return "'" + s.replace("'", "''") + "'"


def chance(r, p):
    return r.random() < p


class Case:
    def __init__(self, r):
        self.r = r
        self.lines = []

    def add(self, line):
        self.lines.append(line)

    def prologue(self, utf16=0.08, small_page=0.3):
        r = self.r
        self.add(".mode quote" if chance(r, 0.85) else ".mode list")
        if chance(r, 0.15):
            self.add(".headers on")
        if chance(r, utf16):
            self.add("PRAGMA encoding=%s;" % q(r.choice(["UTF-16le", "UTF-16be"])))
        if chance(r, small_page):
            self.add("PRAGMA page_size=%d;" % r.choice([512, 1024]))

    def epilogue(self):
        r = self.r
        if chance(r, 0.6):
            self.add("PRAGMA integrity_check;")
        if chance(r, 0.15):
            self.add("VACUUM;")
            self.add("PRAGMA integrity_check;")


# --------------------------------------------------------------------------- FTS5

WORDS_PLAIN = ["a", "b", "c", "d", "ab", "abc", "abd", "abcd", "b1", "1", "12", "one", "two",
               "quick", "brown", "fox", "dog", "z"]
WORDS_UNI = ["caf\u00e9", "CAF\u00c9", "cafe", "na\u00efve", "naive", "\u00c5ngstr\u00f6m",
             "stra\u00dfe", "\u03b1\u03b2\u03b3", "\u0391\u0392\u0393", "\u65e5\u672c",
             "i\u0307", "\u0130", "e\u0301", "\U0001f600"]
WORDS_PUNCT = ["don't", "x_y", "a-b", "e.g.", "foo@bar", "c++", "#tag", "3.14", "a1b2"]
STEMS = ["run", "relat", "happ", "sky", "fli", "die", "agre", "feed", "plaster", "motor",
         "hop", "tan", "fall", "hiss", "fizz", "fail", "condit", "valenc", "digit", "gener",
         "oper", "commun", "sens", "form", "hope", "good", "electr", "adjust", "activ",
         "angular", "control", "roll", "probat", "rate", "cease"]
SUFFIXES = ["", "s", "es", "ies", "sses", "ss", "ed", "eed", "ing", "y", "i", "ational",
            "tional", "enci", "anci", "izer", "abli", "alli", "entli", "eli", "ousli",
            "ization", "ation", "ator", "alism", "iveness", "fulness", "ousness", "aliti",
            "iviti", "biliti", "logi", "icate", "ative", "alize", "iciti", "ical", "ful",
            "ness", "al", "ance", "ence", "er", "ic", "able", "ible", "ant", "ement",
            "ment", "ent", "ion", "tion", "sion", "ou", "ism", "ate", "iti", "ous", "ive",
            "ize", "e", "ll", "at", "bl", "iz"]
RESERVED = ("AND", "OR", "NOT", "NEAR")


def is_bare(w):
    return w not in RESERVED and all(c.isalnum() and c.isascii() or c == "_" for c in w)


def fts_string(words):
    return '"' + " ".join(words).replace('"', '""') + '"'


class Fts:
    """One FTS5 table with the documents it should hold."""

    def __init__(self, c, name, kind=None, tok=None):
        r = self.r = c.r
        self.c = c
        self.name = name
        self.kind = kind or r.choice(["normal", "normal", "normal", "contentless",
                                      "contentless_delete", "external"])
        self.ncol = r.choice([1, 1, 2, 2, 3])
        self.cols = ["x", "y", "z"][:self.ncol]
        self.unindexed = set()
        if self.ncol > 1 and chance(r, 0.15):
            self.unindexed.add(r.choice(self.cols))
        self.detail = r.choice(["full"] * 6 + ["column", "none"])
        self.tok = tok or r.choice(["unicode61", "unicode61", "ascii", "porter", "mixed"])
        if self.detail != "full" and self.tok == "mixed":
            self.tok = "unicode61"   # words that split into several tokens would be errors
        self.small_vocab = chance(r, 0.4)
        if self.small_vocab:
            self.vocab = r.sample(["a", "b", "c", "ab", "abc", "d"], r.choice([2, 3, 3, 4]))
        elif self.tok == "porter":
            stems = r.sample(STEMS, r.randint(3, 8))
            self.vocab = [s + r.choice(SUFFIXES) for s in stems for _ in range(5)]
        else:
            self.vocab = r.sample(WORDS_PLAIN, r.randint(4, 10))
            self.vocab += r.sample(WORDS_UNI, r.randint(0, 5))
            self.vocab += r.sample(WORDS_PUNCT, r.randint(0, 3))
        self.docs = {}
        self.next_id = 1
        self.has_content_cols = self.kind in ("normal", "external")

    def tokenize_clause(self):
        r = self.r
        if self.tok == "ascii":
            opts = ["ascii", "ascii tokenchars '-_.'"]
            if self.detail == "full":
                opts.append("ascii separators 'b'")
        elif self.tok == "porter":
            opts = ["porter", "porter ascii", "porter unicode61 remove_diacritics 2",
                    "porter unicode61"]
        elif self.tok == "unicode61":
            opts = ["unicode61", "unicode61 remove_diacritics 0",
                    "unicode61 remove_diacritics 2"]
        else:
            opts = ["unicode61 tokenchars '-_@'", "unicode61 separators '1a'",
                    "unicode61 categories 'L* N* Co S*'", "unicode61 categories 'L*'",
                    "unicode61 remove_diacritics 2 tokenchars '+#.'"]
        return 'tokenize="%s"' % r.choice(opts)

    def create(self):
        r = self.r
        args = [c + (" UNINDEXED" if c in self.unindexed else "") for c in self.cols]
        args.append(self.tokenize_clause())
        if chance(r, 0.35):
            args.append("prefix='%s'" % r.choice(["1", "2", "3", "1 2", "2 3", "1 2 3", "4"]))
        if self.detail != "full":
            args.append("detail=%s" % self.detail)
        if self.kind == "contentless":
            args.append("content=''")
        elif self.kind == "contentless_delete":
            args.append("content=''")
            args.append("contentless_delete=1")
            if self.unindexed and chance(r, 0.5):
                args.append("contentless_unindexed=1")
        elif self.kind == "external":
            self.src = self.name + "_src"
            self.c.add("CREATE TABLE %s(did INTEGER PRIMARY KEY, %s);"
                       % (self.src, ", ".join(self.cols)))
            args.append("content=%s" % q(self.src))
            args.append("content_rowid='did'")
        if self.kind != "contentless_delete" and chance(r, 0.12):
            args.append("columnsize=0")
        self.c.add("CREATE VIRTUAL TABLE %s USING fts5(%s);" % (self.name, ", ".join(args)))
        if self.kind == "external" and chance(r, 0.7):
            self.make_triggers()
        else:
            self.triggers = False
        if chance(r, 0.5):
            self.config("pgsz", r.choice([32, 40, 64, 100, 128, 256, 1000]))
        for opt, vals, p in (("automerge", [0, 2, 4, 8, 16], 0.2),
                             ("crisismerge", [2, 3, 4, 16], 0.15),
                             ("usermerge", [2, 3, 4, 8], 0.1),
                             ("hashsize", [1, 64, 1024], 0.15),
                             ("secure-delete", [1], 0.2),
                             ("deletemerge", [0, 1, 10, 50, 101], 0.1)):
            if chance(r, p):
                self.config(opt, r.choice(vals))

    def make_triggers(self):
        self.triggers = True
        cols = ", ".join(self.cols)
        new = ", ".join("new." + c for c in self.cols)
        old = ", ".join("old." + c for c in self.cols)
        n, s = self.name, self.src
        ins = "INSERT INTO %s(rowid, %s) VALUES(new.did, %s);" % (n, cols, new)
        dele = ("INSERT INTO %s(%s, rowid, %s) VALUES('delete', old.did, %s);"
                % (n, n, cols, old))
        self.c.add("CREATE TRIGGER %s_ai AFTER INSERT ON %s BEGIN %s END;" % (n, s, ins))
        self.c.add("CREATE TRIGGER %s_ad AFTER DELETE ON %s BEGIN %s END;" % (n, s, dele))
        self.c.add("CREATE TRIGGER %s_au AFTER UPDATE ON %s BEGIN %s %s END;"
                   % (n, s, dele, ins))

    def config(self, opt, val):
        self.c.add("INSERT INTO %s(%s, rank) VALUES(%s, %s);"
                   % (self.name, self.name, q(opt), val))

    def text(self):
        r = self.r
        n = r.choice([0, 1, 2, 3, 4, 5, 6, 8, 12, 20, 40])
        if chance(r, 0.02):
            n = r.randint(100, 300)
        words = [r.choice(self.vocab) for _ in range(n)]
        if chance(r, 0.25) and words:
            # runs of one word give adjacent and overlapping hits
            w = r.choice(self.vocab)
            k = r.randrange(len(words))
            words[k:k] = [w] * r.randint(2, 5)
        out = ""
        for i, w in enumerate(words):
            if i:
                out += r.choice([" "] * 8 + ["  ", ", ", ". ", "-", "; ", "_"])
            out += w.upper() if chance(r, 0.06) else w
        if chance(r, 0.08):
            out = r.choice([" ", "...", "("]) + out + r.choice([" ", "!", ")"])
        return out

    def new_doc(self):
        r = self.r
        doc = []
        for _ in self.cols:
            doc.append(None if chance(r, 0.04) else self.text())
        return doc

    def new_rowid(self):
        r = self.r
        if chance(r, 0.06):
            v = r.choice([0, -1, -5, 1000, 4294967296, 9223372036854775806,
                          9223372036854775807, -9223372036854775808])
            if v not in self.docs:
                return v
        while self.next_id in self.docs:
            self.next_id += 1
        v = self.next_id
        self.next_id += r.choice([1, 1, 1, 2, 7])
        return v

    @staticmethod
    def lit(v):
        return "NULL" if v is None else q(v)

    def insert(self, n=1):
        r = self.r
        while n > 0:
            k = min(n, r.choice([1, 1, 2, 4, 8]))
            rows = []
            for _ in range(k):
                rid = self.new_rowid()
                doc = self.new_doc()
                self.docs[rid] = doc
                rows.append("(%d, %s)" % (rid, ", ".join(self.lit(v) for v in doc)))
            if self.kind == "external":
                self.c.add("INSERT INTO %s(did, %s) VALUES%s;"
                           % (self.src, ", ".join(self.cols), ", ".join(rows)))
                if not self.triggers:
                    ids = [row[1:].split(",", 1)[0] for row in rows]
                    self.c.add("INSERT INTO %s(rowid, %s) SELECT did, %s FROM %s "
                               "WHERE did IN (%s);"
                               % (self.name, ", ".join(self.cols), ", ".join(self.cols),
                                  self.src, ", ".join(ids)))
            else:
                self.c.add("INSERT INTO %s(rowid, %s) VALUES%s;"
                           % (self.name, ", ".join(self.cols), ", ".join(rows)))
            n -= k

    def delete_cmd(self, rid, doc):
        self.c.add("INSERT INTO %s(%s, rowid, %s) VALUES('delete', %d, %s);"
                   % (self.name, self.name, ", ".join(self.cols), rid,
                      ", ".join(self.lit(v) for v in doc)))

    def delete(self):
        r = self.r
        if not self.docs:
            return
        rid = r.choice(sorted(self.docs))
        doc = self.docs.pop(rid)
        if self.kind == "external":
            self.c.add("DELETE FROM %s WHERE did=%d;" % (self.src, rid))
            if not self.triggers:
                self.delete_cmd(rid, doc)
        elif self.kind == "contentless":
            self.delete_cmd(rid, doc)
        else:
            self.c.add("DELETE FROM %s WHERE rowid=%d;" % (self.name, rid))

    def update(self):
        r = self.r
        if not self.docs:
            return
        rid = r.choice(sorted(self.docs))
        old = self.docs[rid]
        doc = self.new_doc()
        sets = ", ".join("%s=%s" % (c, self.lit(v)) for c, v in zip(self.cols, doc))
        self.docs[rid] = doc
        if self.kind == "external":
            self.c.add("UPDATE %s SET %s WHERE did=%d;" % (self.src, sets, rid))
            if not self.triggers:
                self.delete_cmd(rid, old)
                self.c.add("INSERT INTO %s(rowid, %s) VALUES(%d, %s);"
                           % (self.name, ", ".join(self.cols), rid,
                              ", ".join(self.lit(v) for v in doc)))
        elif self.kind == "contentless":
            self.delete_cmd(rid, old)
            self.c.add("INSERT INTO %s(rowid, %s) VALUES(%d, %s);"
                       % (self.name, ", ".join(self.cols), rid,
                          ", ".join(self.lit(v) for v in doc)))
        elif self.kind == "normal" and chance(r, 0.25):
            self.c.add("INSERT OR REPLACE INTO %s(rowid, %s) VALUES(%d, %s);"
                       % (self.name, ", ".join(self.cols), rid,
                          ", ".join(self.lit(v) for v in doc)))
        else:
            self.c.add("UPDATE %s SET %s WHERE rowid=%d;" % (self.name, sets, rid))

    # -- query syntax

    def word(self):
        r = self.r
        w = r.choice(self.vocab)
        if chance(r, 0.04):
            w = r.choice(["zzz", "A", "AB", "qu", "x"])
        return w

    def one_token_word(self):
        for _ in range(20):
            w = self.word()
            if w.isalnum():
                return w
        return "a"

    def atom(self, w):
        return w if is_bare(w) and chance(self.r, 0.8) else fts_string([w])

    def phrase(self):
        r = self.r
        full = self.detail == "full"
        if not full:
            w = self.atom(self.one_token_word())
            if chance(r, 0.25):
                w = w[:-2] + '"*' if w.endswith('"') else w[:r.randint(1, len(w))] + "*"
            return w
        k = r.random()
        if k < 0.40:
            p = self.atom(self.word())
        elif k < 0.55:
            w = self.one_token_word()
            w = w[:r.randint(1, len(w))]
            p = w + "*" if is_bare(w) else fts_string([w]) + " *"
        elif k < 0.75:
            p = fts_string([self.word() for _ in range(r.randint(2, 4))])
            if chance(r, 0.25):
                p += "*"
        elif k < 0.85:
            p = " + ".join(self.atom(self.word()) for _ in range(r.randint(2, 3)))
            if chance(r, 0.25):
                p += " *"
        else:
            p = self.atom(self.word())
        if chance(r, 0.08):
            p = "^ " + p
        return p

    def near(self):
        r = self.r
        parts = []
        for _ in range(r.choice([2, 2, 2, 3, 4])):
            p = self.phrase()
            parts.append(p[2:] if p.startswith("^ ") else p)
        dist = r.choice(["", ", 0", ", 1", ", 2", ", 3", ", 5", ", 10", ", 100"])
        return "NEAR(%s%s)" % (" ".join(parts), dist)

    def colfilter(self):
        r = self.r
        if chance(r, 0.6):
            f = r.choice(self.cols)
        else:
            f = "{%s}" % " ".join(r.sample(self.cols, r.randint(1, self.ncol)))
        if chance(r, 0.25):
            f = "-" + f
        return f + " : "

    def primary(self, depth):
        r = self.r
        full = self.detail == "full"
        if full and chance(r, 0.15):
            p = self.near()
        elif depth < 2 and chance(r, 0.12):
            p = "(" + self.expr(depth + 1) + ")"
        else:
            p = self.phrase()
        if self.detail != "none" and chance(r, 0.18) and not p.startswith("^"):
            p = self.colfilter() + p
        return p

    def expr(self, depth=0):
        r = self.r
        e = self.primary(depth)
        for _ in range(r.choice([0, 0, 0, 1, 1, 2, 3])):
            op = r.choice([" AND ", " OR ", " OR ", " NOT "])
            e += op + self.primary(depth)
        return e

    def query_string(self):
        r = self.r
        if chance(r, 0.025):
            return r.choice(['"', "a AND", "(a", "NEAR(a, b)", "a : : b", "nocol : a", "*",
                             "NEAR(a b, x)", "AND", "a)", "{x : a", "", "a ^ b"])
        if chance(r, 0.08):
            # implicit AND between plain phrases
            return " ".join(self.phrase() for _ in range(r.randint(2, 3)))
        return self.expr()

    # -- queries

    def match_clause(self, s):
        r = self.r
        n = self.name
        if self.detail != "none" and chance(r, 0.08):
            return "%s MATCH %s" % (r.choice(self.cols), q(s))
        if chance(r, 0.05):
            return "%s = %s" % (n, q(s))
        return "%s MATCH %s" % (n, q(s))

    def aux_exprs(self):
        r = self.r
        n = self.name
        out = []
        marks = r.choice([("[", "]"), ("<b>", "</b>"), ("", "|"), ("{", ""), ("", "")])
        for i in range(self.ncol):
            out.append("highlight(%s, %d, %s, %s)" % (n, i, q(marks[0]), q(marks[1])))
        col = r.choice([-1, -1] + list(range(self.ncol)))
        out.append("snippet(%s, %d, %s, %s, %s, %d)"
                   % (n, col, q(marks[0]), q(marks[1]), q(r.choice(["...", "", "~"])),
                      r.choice([1, 2, 3, 4, 5, 8, 16, 64])))
        if chance(r, 0.02):
            out.append("highlight(%s, 9, '[', ']')" % n)
        return out

    def weights(self):
        r = self.r
        k = r.randint(0, self.ncol + 1)
        return [r.choice(["0.0", "0.5", "1.0", "2", "10.0", "-1.0", "100.5"]) for _ in range(k)]

    def select(self, s=None):
        r = self.r
        n = self.name
        if s is None:
            s = self.query_string()
        m = self.match_clause(s)
        k = r.random()
        if k < 0.22:
            cols = ["rowid"] + (self.cols if self.has_content_cols else [])
            self.c.add("SELECT %s FROM %s WHERE %s ORDER BY rowid%s;"
                       % (", ".join(cols), n, m, r.choice(["", "", " DESC"])))
        elif k < 0.50:
            self.c.add("SELECT rowid, %s FROM %s WHERE %s ORDER BY rowid%s;"
                       % (", ".join(self.aux_exprs()), n, m, r.choice(["", "", " DESC"])))
        elif k < 0.66:
            w = self.weights()
            f = "bm25(%s)" % ", ".join([n] + w)
            self.c.add("SELECT rowid, %s, rank FROM %s WHERE %s ORDER BY %s%s, rowid;"
                       % (f, n, m, r.choice([f, "rank"]), r.choice(["", " DESC"])))
        elif k < 0.76:
            # the inner query takes the sorted-by-rank path of the virtual table
            extra = ""
            if chance(r, 0.5):
                extra = " AND rank MATCH %s" % q("bm25(%s)" % ", ".join(self.weights()))
            self.c.add("SELECT * FROM (SELECT rowid AS i, rank AS k FROM %s WHERE %s%s "
                       "ORDER BY rank LIMIT 1000) ORDER BY k, i;" % (n, m, extra))
        elif k < 0.80:
            self.c.add("SELECT count(*), min(rowid), max(rowid), total(rank) FROM %s "
                       "WHERE %s;" % (n, m))
        elif k < 0.84:
            self.c.add("SELECT rowid FROM %s(%s) ORDER BY rowid;" % (n, q(s)))
        elif k < 0.88 and self.has_content_cols:
            self.c.add("SELECT rowid, %s FROM %s WHERE %s ORDER BY rank, rowid LIMIT %d "
                       "OFFSET %d;" % (", ".join(self.aux_exprs()), n, m,
                                       r.randint(1, 5), r.randint(0, 3)))
        else:
            self.bounds(m)

    def bound_value(self):
        r = self.r
        if self.docs and chance(r, 0.85):
            v = r.choice(sorted(self.docs))
            if chance(r, 0.25):
                v += r.choice([-1, 1])
            if -9223372036854775808 <= v <= 9223372036854775807:
                return str(v)
        return r.choice(["0", "1", "-1", "2.5", "3.0", "'3'", "NULL", "9223372036854775807",
                         "-9223372036854775808", "1e19", "-1e19", "'abc'"])

    def bounds(self, m=None, rid=None):
        r = self.r
        n = self.name
        if m is None:
            m = self.match_clause(self.query_string())
        k = r.random()
        v = str(rid) if rid is not None else self.bound_value()
        if k < 0.65:
            cond = "rowid %s %s" % (r.choice(["<", "<=", "<=", ">", ">=", ">=", "="]), v)
        elif k < 0.80:
            cond = "rowid BETWEEN %s AND %s" % (v, self.bound_value())
        elif k < 0.90:
            cond = "rowid %s %s AND rowid %s %s" % (r.choice([">", ">="]), self.bound_value(),
                                                    r.choice(["<", "<="]), v)
        else:
            cond = "rowid IN (%s, %s, %s)" % (v, self.bound_value(), self.bound_value())
        order = r.choice(["ORDER BY rowid", "ORDER BY rowid DESC", "ORDER BY rank, rowid"])
        sel = "rowid"
        if chance(r, 0.25):
            sel += ", " + self.aux_exprs()[0]
        self.c.add("SELECT %s FROM %s WHERE %s AND %s %s;" % (sel, n, m, cond, order))

    def boundary_family(self):
        """A word of one stored row, searched with that row's id as each bound."""
        r = self.r
        rows = []
        for rid in sorted(self.docs):
            for col, v in zip(self.cols, self.docs[rid]):
                if v and col not in self.unindexed:
                    for w in v.split(" "):
                        if w.isalnum():
                            rows.append((rid, w))
        if not rows:
            return
        rid, w = r.choice(rows)
        s = fts_string([w])
        if self.detail == "full" and chance(r, 0.3):
            s = w[:max(1, len(w) - 1)] + "*" if w.isascii() else s
        for op in r.sample(["<", "<=", "=", ">=", ">"], r.randint(2, 5)):
            self.c.add("SELECT rowid FROM %s WHERE %s MATCH %s AND rowid %s %d ORDER BY "
                       "rowid%s;" % (self.name, self.name, q(s), op, rid,
                                     r.choice(["", " DESC"])))

    def command(self):
        r = self.r
        n = self.name
        k = r.choice(["optimize", "merge", "merge", "integrity-check", "integrity-check",
                      "rebuild", "delete-all", "rank", "flush", "config"])
        if k in ("optimize", "flush"):
            self.c.add("INSERT INTO %s(%s) VALUES(%s);" % (n, n, q(k)))
        elif k == "merge":
            self.config("merge", r.choice([-500, -16, -1, 1, 2, 8, 16, 500]))
        elif k == "integrity-check":
            if chance(r, 0.5):
                self.c.add("INSERT INTO %s(%s) VALUES('integrity-check');" % (n, n))
            else:
                self.config("integrity-check", r.choice([0, 1]))
        elif k == "rebuild" and self.kind in ("normal", "external"):
            self.c.add("INSERT INTO %s(%s) VALUES('rebuild');" % (n, n))
        elif k == "delete-all" and not self.kind == "normal" and chance(r, 0.4):
            self.c.add("INSERT INTO %s(%s) VALUES('delete-all');" % (n, n))
            if self.kind == "external":
                self.c.add("INSERT INTO %s(%s) VALUES('rebuild');" % (n, n))
            else:
                self.docs = {}
        elif k == "rank":
            self.config("rank", q("bm25(%s)" % ", ".join(self.weights())))
        else:
            self.config(r.choice(["pgsz", "automerge", "usermerge"]), r.choice([4, 8, 64, 200]))

    def vocab_queries(self):
        r = self.r
        n = self.name
        if not getattr(self, "has_vocab", False):
            self.has_vocab = True
            for kind in ("row", "col", "instance"):
                self.c.add("CREATE VIRTUAL TABLE %s_v%s USING fts5vocab(%s, %s);"
                           % (n, kind, q(n), q(kind)))
        k = r.choice(["row", "col", "instance"])
        where = ""
        if chance(r, 0.4):
            where = " WHERE term %s %s" % (r.choice(["=", "<", "<=", ">", ">="]),
                                           q(r.choice(self.vocab)))
        order = {"row": "term", "col": "term, col", "instance": "term, doc, col, offset"}[k]
        if k != "row" and self.detail == "none":
            order = "term, doc" if k == "instance" else "term"
        self.c.add("SELECT * FROM %s_v%s%s ORDER BY %s LIMIT 200;" % (n, k, where, order))

    def shadow(self):
        n = self.name
        self.c.add("SELECT id, length(block), hex(substr(block, 1, 48)) FROM %s_data "
                   "ORDER BY id LIMIT 80;" % n)
        self.c.add("SELECT segid, hex(term), pgno FROM %s_idx ORDER BY segid, term LIMIT 80;" % n)


def fts_general(c):
    r = c.r
    c.prologue()
    t = Fts(c, "ft")
    t.create()
    in_txn = chance(r, 0.35)
    if in_txn:
        c.add("BEGIN;")
    t.insert(r.choice([3, 8, 15, 30, 60]))
    if in_txn and chance(r, 0.5):
        for _ in range(3):
            t.select()
    if in_txn:
        c.add("COMMIT;")
    for _ in range(r.randint(10, 30)):
        k = r.random()
        if k < 0.62:
            t.select()
        elif k < 0.68:
            t.boundary_family()
        elif k < 0.74:
            t.insert(r.randint(1, 8))
        elif k < 0.80:
            t.delete()
        elif k < 0.85:
            t.update()
        elif k < 0.93:
            t.command()
        elif k < 0.97:
            t.vocab_queries()
        elif t.has_content_cols:
            # a savepoint that is rolled back must leave index and content as before
            saved, nid = dict(t.docs), t.next_id
            c.add("SAVEPOINT s1;")
            t.insert(r.randint(1, 6))
            t.select()
            t.delete()
            t.update()
            t.select()
            c.add("ROLLBACK TO s1;")
            c.add("RELEASE s1;")
            t.docs, t.next_id = saved, nid
            t.select()
    if chance(r, 0.2):
        c.add(".open test.db")
        c.add(".mode quote")
        t.select()
        t.select()
    c.add("INSERT INTO ft(ft) VALUES('integrity-check');")
    if chance(r, 0.4):
        t.shadow()
    c.epilogue()


def fts_segments(c):
    """Small index pages and many transactions: segments, merges, doclist indexes."""
    r = c.r
    c.prologue(small_page=0.5)
    t = Fts(c, "ft", kind=r.choice(["normal", "normal", "contentless_delete", "external",
                                    "contentless"]))
    t.create()
    t.config("pgsz", r.choice([32, 36, 48, 64, 80]))
    if chance(r, 0.6):
        t.config("automerge", r.choice([0, 2, 4]))
    for _ in range(r.randint(4, 14)):
        c.add("BEGIN;")
        t.insert(r.randint(3, 20))
        for _ in range(r.randint(0, 4)):
            if chance(r, 0.6):
                t.delete()
            else:
                t.update()
        c.add("COMMIT;")
        if chance(r, 0.4):
            t.command()
        if chance(r, 0.5):
            t.select()
    for _ in range(r.randint(4, 10)):
        t.select()
    t.boundary_family()
    t.boundary_family()
    t.vocab_queries()
    c.add("INSERT INTO ft(ft) VALUES('integrity-check');")
    t.shadow()
    c.epilogue()


def fts_hits(c):
    """highlight() and snippet() with adjacent, nested and overlapping phrase hits."""
    r = c.r
    c.prologue()
    tok = r.choice(["unicode61", "unicode61", "ascii"])
    t = Fts(c, "ft", kind=r.choice(["normal", "normal", "external"]), tok=tok)
    t.detail = "full"
    t.vocab = r.sample(["a", "b", "c", "d"], r.choice([2, 2, 3, 4]))
    t.create()
    t.insert(r.randint(3, 10))

    def words(lo, hi):
        return [r.choice(t.vocab) for _ in range(r.randint(lo, hi))]

    for _ in range(r.randint(12, 30)):
        parts = []
        for _ in range(r.randint(1, 3)):
            k = r.random()
            if k < 0.7:
                p = fts_string(words(1, 3))
                if chance(r, 0.1):
                    p += "*"
                if chance(r, 0.06):
                    p = "^ " + p
            else:
                p = "NEAR(%s %s, %d)" % (fts_string(words(1, 2)), fts_string(words(1, 2)),
                                         r.randint(0, 4))
            parts.append(p)
        s = r.choice([" OR ", " OR ", " AND ", " NOT "]).join(parts)
        sel = t.aux_exprs()
        c.add("SELECT rowid, %s FROM ft WHERE ft MATCH %s ORDER BY rowid;"
              % (", ".join(sel), q(s)))
        if chance(r, 0.15):
            c.add("SELECT rowid, bm25(ft) FROM ft WHERE ft MATCH %s ORDER BY bm25(ft), rowid;"
                  % q(s))
    c.epilogue()


def fts_trigram(c):
    r = c.r
    c.prologue()
    case_sensitive = chance(r, 0.3)
    tok = "trigram"
    if case_sensitive:
        tok += " case_sensitive 1"
    elif chance(r, 0.3):
        tok += " remove_diacritics 1"
    detail = r.choice(["full"] * 5 + ["column", "none"])
    args = ["x", "y", 'tokenize="%s"' % tok]
    if detail != "full":
        args.append("detail=%s" % detail)
    c.add("CREATE VIRTUAL TABLE ft USING fts5(%s);" % ", ".join(args))
    if chance(r, 0.3):
        c.add("INSERT INTO ft(ft, rank) VALUES('pgsz', %d);" % r.choice([32, 64, 128]))
    alpha = r.choice(["ab", "abc", "aAbBc ", "ab\u00e9\u00c9e ", "ab%_\\ ",
                      "abc*?[]^- ", "\u65e5\u672cab", "ab\U0001f600c"])

    def s(lo, hi):
        return "".join(r.choice(alpha) for _ in range(r.randint(lo, hi)))

    docs = []
    for i in range(1, r.randint(4, 30)):
        d = (s(0, 25), s(0, 8))
        docs.append(d)
        c.add("INSERT INTO ft(rowid, x, y) VALUES(%d, %s, %s);" % (i, q(d[0]), q(d[1])))

    def needle(lo=1, hi=7):
        if docs and chance(r, 0.7):
            d = r.choice(docs)[0]
            if d:
                a = r.randrange(len(d))
                return d[a:a + r.randint(lo, hi)]
        return s(lo, hi)

    for _ in range(r.randint(12, 30)):
        col = r.choice(["x", "x", "y"])
        k = r.random()
        if k < 0.3:
            n = needle()
            pat = r.choice(["%" + n + "%", n + "%", "%" + n, "%" + n + "_%",
                            "_" + n + "%", "%" + n[:2] + "%" + needle() + "%", n])
            esc = " ESCAPE '\\'" if chance(r, 0.12) else ""
            c.add("SELECT rowid, %s FROM ft WHERE %s LIKE %s%s ORDER BY rowid;"
                  % (col, col, q(pat), esc))
        elif k < 0.55:
            n = needle()
            pat = r.choice(["*" + n + "*", n + "*", "*" + n, "*" + n + "?*",
                            "*[" + n[:2] + "]" + needle(3, 5) + "*",
                            "*[^a]" + needle(3, 5) + "*",
                            "*" + needle(3, 4) + "*" + needle(1, 4) + "*", n])
            c.add("SELECT rowid, %s FROM ft WHERE %s GLOB %s ORDER BY rowid;"
                  % (col, col, q(pat)))
        else:
            terms = [fts_string([needle()]) for _ in range(r.randint(1, 3))]
            if detail != "full":
                terms = [fts_string([needle(3, 3)]) for _ in terms]
            elif chance(r, 0.15):
                terms[0] += "*"
            expr = r.choice([" OR ", " AND ", " NOT ", " OR "]).join(terms)
            if detail == "full" and chance(r, 0.1):
                expr = "NEAR(%s %s, %d)" % (fts_string([needle(3, 5)]),
                                           fts_string([needle(3, 5)]), r.randint(0, 5))
            if detail != "none" and chance(r, 0.15):
                expr = "%s : (%s)" % (col, expr)
            if chance(r, 0.25):
                c.add("SELECT rowid, bm25(ft) FROM ft WHERE ft MATCH %s ORDER BY rank, rowid;"
                      % q(expr))
            else:
                c.add("SELECT rowid, highlight(ft, 0, '[', ']'), highlight(ft, 1, '<', '>'), "
                      "snippet(ft, -1, '(', ')', '..', %d) FROM ft WHERE ft MATCH %s "
                      "ORDER BY rowid;" % (r.choice([1, 3, 8, 64]), q(expr)))
        if chance(r, 0.1) and docs:
            i = r.randint(1, len(docs))
            if chance(r, 0.5):
                c.add("DELETE FROM ft WHERE rowid=%d;" % i)
            else:
                c.add("UPDATE ft SET x=%s WHERE rowid=%d;" % (q(s(0, 20)), i))
    c.add("INSERT INTO ft(ft) VALUES('integrity-check');")
    c.epilogue()


def fts_porter(c):
    """The porter stemmer: every suffix on many stems, read back through fts5vocab."""
    r = c.r
    c.prologue(small_page=0.1)
    c.add('CREATE VIRTUAL TABLE ft USING fts5(x, tokenize="%s");'
          % r.choice(["porter", "porter ascii", "porter unicode61"]))
    words = []
    letters = "aeiouybdlstzrnc"
    for i in range(1, r.randint(10, 40)):
        stem = r.choice(STEMS)
        if chance(r, 0.4):
            stem = "".join(r.choice(letters) for _ in range(r.randint(1, 5)))
        ws = [stem + r.choice(SUFFIXES) + (r.choice(SUFFIXES) if chance(r, 0.25) else "")
              for _ in range(r.randint(1, 8))]
        if chance(r, 0.03):
            ws.append("a" * r.randint(60, 70) + r.choice(SUFFIXES))
        words += ws
        c.add("INSERT INTO ft(rowid, x) VALUES(%d, %s);" % (i, q(" ".join(ws))))
    c.add("CREATE VIRTUAL TABLE v USING fts5vocab(ft, 'instance');")
    c.add("SELECT term, doc, col, offset FROM v ORDER BY term, doc, col, offset;")
    for _ in range(r.randint(5, 20)):
        w = r.choice(words) if chance(r, 0.7) else r.choice(STEMS) + r.choice(SUFFIXES)
        c.add("SELECT rowid, highlight(ft, 0, '[', ']') FROM ft WHERE ft MATCH %s "
              "ORDER BY rowid;" % q(fts_string([w]) + r.choice(["", "", "*"])))
    c.epilogue()


def gen_fts(c):
    f = c.r.choices([fts_general, fts_segments, fts_hits, fts_trigram, fts_porter],
                    [45, 17, 18, 14, 6])[0]
    f(c)


# --------------------------------------------------------------------------- R-Tree

def coord_pool(r, i32):
    small = ["0", "1", "2", "3", "-1", "-2", "-3", "5", "10", "-10"]
    frac = ["0.5", "-0.5", "1.5", "-1.5", "0.0", "-0.0"]
    inexact = ["0.1", "-0.1", "0.2", "-0.2", "0.3", "-0.3", "0.7", "-0.7", "1.1", "-1.1",
               "100.01", "-100.01", "3.14159265358979", "-3.14159265358979",
               "1.0000000001", "-1.0000000001", "0.9999999999", "-0.9999999999"]
    large = ["16777215", "16777216", "16777217", "16777219", "-16777216", "-16777217",
             "-16777219", "33554433", "-33554433", "2147483520", "2147483647",
             "-2147483648", "2147483648", "-2147483649", "4294967295", "123456789.125",
             "-123456789.125", "9007199254740993", "-9007199254740993",
             "9223372036854775807", "-9223372036854775808"]
    extreme = ["1e38", "-1e38", "3.4028234e38", "-3.4028234e38", "3.4028236e38",
               "-3.4028236e38", "1e39", "-1e39", "1e-45", "-1e-45", "1e-38", "-1e-38",
               "1.4e-45", "-7e-46", "9e999", "-9e999"]
    if i32:
        base = small * 3 + ["2147483647", "-2147483648", "2147483646", "-2147483647",
                            "1000000", "-1000000", "0.5", "-0.5", "1.9", "-1.9",
                            "'7'", "'-7.5'"]
        if chance(r, 0.1):
            base += ["2147483648", "-2147483649", "4294967297"]
    else:
        base = []
        for group, p in ((small, 0.6), (frac, 0.4), (inexact, 0.8), (large, 0.35),
                         (extreme, 0.2)):
            if chance(r, p):
                base += group
        if not base:
            base = small + inexact
        if chance(r, 0.15):
            base += ["'2.5'", "'-0.1'", "' 3 '", "'x'", "NULL"]
    pool = r.sample(base, min(len(base), r.randint(4, 14)))
    if not i32:
        for _ in range(r.randint(0, 4)):
            v = r.choice([-1, -1, 1]) * r.random() * 10.0 ** r.randint(-6, 12)
            pool.append(repr(v))
    return pool


def num_key(s):
    if s == "NULL":
        return 0.0
    try:
        return float(s.strip("' "))
    except ValueError:
        return 0.0


def gen_rtree(c):
    r = c.r
    c.prologue(utf16=0.05, small_page=0.55)
    i32 = chance(r, 0.3)
    dims = r.choice([1, 1, 2, 2, 2, 3, 4, 5])
    naux = r.choice([0, 0, 1, 2])
    coords = []
    for d in range(dims):
        coords += ["a%d" % d, "b%d" % d]
    aux = ["u", "v"][:naux]
    mod = "rtree_i32" if i32 else "rtree"
    c.add("CREATE VIRTUAL TABLE rt USING %s(id, %s);"
          % (mod, ", ".join(coords + ["+" + a for a in aux])))
    pool = coord_pool(r, i32)
    used = []
    ids = []

    def box():
        vals = []
        for _ in range(dims):
            a, b = r.choice(pool), r.choice(pool)
            if num_key(a) > num_key(b):
                a, b = b, a
            if chance(r, 0.15):
                b = a
            if chance(r, 0.006):
                a, b = b, a   # may violate min <= max
            vals += [a, b]
        return vals

    def auxval():
        return r.choice(["NULL", "1", "-7", "2.5", "'text'", "'it''s'", "x'00ff'",
                         "zeroblob(%d)" % r.choice([1, 100, 600, 1500]), str(r.randint(0, 9))])

    def rows(n):
        next_id = max((i for i in ids if i < 1 << 39), default=0) + 1
        while n > 0:
            k = min(n, r.choice([1, 2, 5, 10, 20]))
            out = []
            for _ in range(k):
                b = box()
                used.extend(b)
                if chance(r, 0.05):
                    rid = "NULL"
                    auto = max(ids, default=0) + 1   # what the table will pick
                    ids.append(auto)
                    if auto < 1 << 39:
                        next_id = max(next_id, auto + 1)
                elif chance(r, 0.04):
                    v = r.choice([-1, 0, -100, 1 << 40, 9223372036854775000])
                    while v in ids:
                        v += 1
                    ids.append(v)
                    rid = str(v)
                else:
                    ids.append(next_id)
                    rid = str(next_id)
                    next_id += 1
                out.append("(%s)" % ", ".join([rid] + b + [auxval() for _ in aux]))
            verb = r.choice(["INSERT"] * 8 + ["INSERT OR REPLACE", "INSERT OR IGNORE"])
            c.add("%s INTO rt VALUES%s;" % (verb, ", ".join(out)))
            n -= k

    cols = ", ".join(["id"] + coords + aux)

    def value():
        k = r.random()
        if k < 0.75 and used:
            return r.choice(used)
        if k < 0.93:
            return r.choice(pool)
        return r.choice(["0", "-0.1", "0.1", "1e99", "-1e99", "NULL", "'1'", "x'01'"])

    def constraint():
        col = r.choice(coords)
        k = r.random()
        if k < 0.8:
            return "%s %s %s" % (col, r.choice(["<", "<=", "=", ">=", ">"]), value())
        if k < 0.85 and ids:
            # the value as stored (after rounding) as the boundary
            return "%s %s (SELECT %s FROM rt WHERE id=%d)" % (
                col, r.choice(["<", "<=", "=", ">=", ">"]), col, r.choice(ids))
        if k < 0.9:
            return "%s BETWEEN %s AND %s" % (col, value(), value())
        return "%s IN (%s, %s)" % (col, value(), value())

    def query():
        k = r.random()
        if k < 0.6:
            where = " AND ".join(constraint() for _ in range(r.choice([1, 1, 1, 2, 2, 3, 4])))
            c.add("SELECT %s FROM rt WHERE %s ORDER BY id;"
                  % (cols if chance(r, 0.3) else "id", where))
        elif k < 0.72:
            # a window: every dimension overlaps or contains, with equal boundaries
            where = []
            for d in range(dims):
                lo, hi = value(), value()
                if chance(r, 0.5):
                    where.append("b%d>=%s AND a%d<=%s" % (d, lo, d, hi))
                else:
                    where.append("a%d>=%s AND b%d<=%s" % (d, lo, d, hi))
            c.add("SELECT id FROM rt WHERE %s ORDER BY id;" % " AND ".join(where))
        elif k < 0.80:
            col = r.choice(coords)
            c.add("SELECT count(*), min(%s), max(%s), total(id %% 1000) FROM rt WHERE %s;"
                  % (col, col, constraint()))
        elif k < 0.90 and ids:
            i = r.choice(ids)
            if chance(r, 0.5):
                c.add("SELECT %s FROM rt WHERE id=%d;" % (cols, i))
            else:
                c.add("SELECT id FROM rt WHERE id %s %d AND %s ORDER BY id;"
                      % (r.choice(["<", "<=", ">=", ">", "="]), i, constraint()))
        else:
            where = "%s OR %s" % (constraint(), constraint())
            c.add("SELECT id FROM rt WHERE %s ORDER BY id%s;"
                  % (where, r.choice(["", " DESC"])))

    def checks():
        c.add("SELECT rtreecheck('main', 'rt');")
        if chance(r, 0.5):
            c.add("SELECT nodeno, rtreenode(%d, data) FROM rt_node ORDER BY nodeno LIMIT 40;"
                  % dims)
            c.add("SELECT rtreedepth(data) FROM rt_node WHERE nodeno=1;")
            c.add("SELECT * FROM rt_rowid ORDER BY rowid LIMIT 100;")
            c.add("SELECT * FROM rt_parent ORDER BY nodeno LIMIT 100;")

    in_txn = chance(r, 0.4)
    if in_txn:
        c.add("BEGIN;")
    rows(r.choice([3, 8, 20, 50, 120, 250]))
    if in_txn:
        c.add("COMMIT;")
    c.add("SELECT %s FROM rt ORDER BY id LIMIT 60;" % ", ".join(
        ["id"] + ["quote(%s)" % x for x in coords + aux]))
    for col in r.sample(coords, min(len(coords), 2)):
        v = value()
        for op in r.sample(["<", "<=", "=", ">=", ">"], 3):
            c.add("SELECT id FROM rt WHERE %s %s %s ORDER BY id;" % (col, op, v))
    for _ in range(r.randint(8, 25)):
        k = r.random()
        if k < 0.70:
            query()
        elif k < 0.76:
            rows(r.randint(1, 30))
        elif k < 0.82 and ids:
            if chance(r, 0.6):
                i = r.choice(ids)
                ids.remove(i)
                c.add("DELETE FROM rt WHERE id=%d;" % i)
            else:
                c.add("DELETE FROM rt WHERE %s;" % constraint())
        elif k < 0.90 and ids:
            i = r.choice(ids)
            what = r.random()
            if what < 0.45:
                b = box()
                used.extend(b)
                c.add("UPDATE rt SET %s WHERE id=%d;"
                      % (", ".join("%s=%s" % p for p in zip(coords, b)), i))
            elif what < 0.6 and aux:
                c.add("UPDATE rt SET %s=%s WHERE %s;" % (r.choice(aux), auxval(), constraint()))
            elif what < 0.7:
                new = max(ids) + r.randint(1, 5) if max(ids) < 1 << 50 else r.randint(5000, 9999)
                c.add("UPDATE rt SET id=%d WHERE id=%d;" % (new, i))
                ids.remove(i)
                ids.append(new)
            else:
                d = r.randrange(dims)
                c.add("UPDATE rt SET b%d=b%d+%s WHERE a%d<=%s;"
                      % (d, d, r.choice(["0", "1", "0.1"]), d, value()))
        elif k < 0.95:
            checks()
        else:
            saved = list(ids)
            c.add("SAVEPOINT s1;")
            rows(r.randint(1, 40))
            c.add("DELETE FROM rt WHERE %s;" % constraint())
            query()
            c.add("ROLLBACK TO s1;")
            c.add("RELEASE s1;")
            ids[:] = saved
            query()
    checks()
    if chance(r, 0.3):
        c.add("CREATE TABLE keep(id INTEGER PRIMARY KEY, lo, hi);")
        c.add("INSERT INTO keep SELECT id, a0, b0 FROM rt;")
        c.add("CREATE INDEX keep_lo ON keep(lo, hi);")
        c.add("SELECT k.id, quote(k.lo) FROM keep k, rt WHERE rt.id=k.id AND rt.a0=k.lo "
              "ORDER BY k.id LIMIT 50;")
    if chance(r, 0.1):
        c.add("ALTER TABLE rt RENAME TO rt2;")
        c.add("SELECT id FROM rt2 WHERE a0<=%s ORDER BY id;" % value())
        c.add("SELECT rtreecheck('rt2');")
    if chance(r, 0.15):
        c.add(".open test.db")
        c.add("SELECT count(*), total(id %% 1000) FROM %s;"
              % ("rt2" if any("RENAME TO rt2" in x for x in c.lines) else "rt"))
    c.epilogue()


# --------------------------------------------------------------------------- printf

INTS = ["0", "1", "-1", "7", "9", "10", "11", "12", "13", "21", "99", "100", "101", "111",
        "999", "1000", "-1000", "9999", "10000", "100000", "-999999", "1000000", "12345678",
        "123456789", "-123456789", "1000000000", "2147483647", "-2147483648", "4294967295",
        "4294967296", "999999999999999999", "1000000000000000000", "9223372036854775807",
        "-9223372036854775808", "-9223372036854775807"]
REALS = ["0.0", "-0.0", "1.0", "-1.0", "0.5", "-0.5", "1.5", "2.5", "-2.5", "0.05", "0.15",
         "0.25", "0.35", "1.005", "2.675", "0.1", "0.3", "3.14159265358979323846",
         "-3.14159265358979323846", "100.0", "99.995", "999999.5", "999999.4999999999",
         "1000000.0", "9.999999999999999e22", "1e23", "1e15", "1e16", "1e17", "1e21",
         "1e100", "-1e100", "1e308", "1.7976931348623157e308", "2.2250738585072014e-308",
         "4.9e-324", "1e-300", "1e-5", "1e-4", "9.9999995e-5", "0.0001", "0.00001",
         "123456.789", "9007199254740993.0", "4.35", "1e999", "-1e999", "0.999999999999999999",
         "9.5", "99.5", "0.95", "1234567.0", "12345678901234567.0"]
TEXTS = ["''", "'a'", "'hello'", "'it''s'", "''''''", "'a\"b\"c'", "'\"'", "'h\u00e9llo'",
         "'\u65e5\u672c\u8a9e'", "'\U0001f600x'", "'%d %s'", "'back\\slash'", "'  x  '",
         "'1234abc'", "' 42 '", "'-3.5e2xyz'", "char(9,10,13,1,31,127)", "char(10)",
         "CAST(x'610062' AS TEXT)", "x'414243'", "x''", "NULL",
         "replace(printf('%70s',''),' ','q')"]


def rand_real(r):
    for _ in range(10):
        v = struct.unpack("<d", struct.pack("<Q", r.getrandbits(64)))[0]
        if math.isfinite(v):
            return repr(v)
    return "1.5"


def fmt_arg(r, conv):
    if chance(r, 0.08):
        return r.choice(INTS + REALS + TEXTS)
    if conv in "diuxXoprn":
        if chance(r, 0.3):
            return str(r.randint(-(10 ** r.randint(1, 18)), 10 ** r.randint(1, 18)))
        return r.choice(INTS)
    if conv in "feEgG":
        k = r.random()
        if k < 0.5:
            return r.choice(REALS)
        if k < 0.65:
            return rand_real(r)
        if k < 0.85:
            v = r.choice([1, -1]) * r.choice([1, 5, 9.5, 9.999995, 9.99999999999999995, 1.0000005])
            return repr(v * 10.0 ** r.randint(-25, 25))
        if k < 0.9:
            return r.choice(INTS)
        return "%.*f" % (r.randint(1, 12), r.uniform(-1000, 1000))
    return r.choice(TEXTS)


def num_field(r, choices):
    return str(r.choice(choices))


def one_spec(r, conv=None, args=None):
    """One %-conversion; appends the SQL arguments that it takes to args."""
    if conv is None:
        conv = r.choice("ddiuxXoffeEggGGsscqQwzp%rn" + ("j" if chance(r, 0.1) else "s"))
    flags = "".join(r.sample("-+ 0#!,", r.choice([0, 0, 1, 1, 1, 2, 2, 3, 4])))
    out = "%" + flags
    widths = [1, 2, 3, 4, 5, 6, 7, 8, 10, 12, 15, 20, 26, 40, 69, 70, 71, 100]
    k = r.random()
    if k < 0.35:
        out += num_field(r, widths)
    elif k < 0.42:
        out += "*"
        args.append(str(r.choice(widths + [0, -1, -12, -70])))
    precs = [0, 0, 1, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 14, 15, 16, 17, 18, 20, 25, 26, 27, 30,
             50, 69, 70, 71, 100, 326, 350]
    k = r.random()
    if k < 0.40:
        out += "." + num_field(r, precs)
    elif k < 0.47:
        out += ".*"
        args.append(str(r.choice(precs + [-1, -5])))
    elif k < 0.49:
        out += "."
    out += r.choice([""] * 8 + ["l", "ll"])
    out += conv
    # %% and %n take no argument: a spare one would be read by a later "*" as a width of
    # up to 2^31, a gigabyte of padding.
    if conv not in "%n":
        args.append(fmt_arg(r, conv))
    return out


def fmt_call(r, conv=None, nspec=None):
    args = []
    fmt = r.choice(["", "", "[", "v=", "\u00e9 "])
    for i in range(nspec or r.choice([1, 1, 1, 1, 2, 3])):
        if i:
            fmt += r.choice([" ", "|", "", ", "])
        fmt += one_spec(r, conv, args)
    fmt += r.choice(["", "", "]", " end", "|"])
    if chance(r, 0.04) and args:
        args.pop()
    if chance(r, 0.02):
        fmt += r.choice(["%", "%y", "%-", "%5.", "%S", "%T"])
    fn = r.choice(["printf", "format"])
    return "%s(%s)" % (fn, ", ".join([q(fmt)] + args))


def printf_random(c):
    r = c.r
    c.add("CREATE TABLE o(id INTEGER PRIMARY KEY, s TEXT, n INTEGER);")
    c.add("CREATE INDEX o_s ON o(s);")
    for _ in range(r.randint(20, 60)):
        e = fmt_call(r)
        k = r.random()
        if k < 0.6:
            c.add("SELECT quote(%s), length(%s);" % (e, e))
        elif k < 0.9:
            c.add("INSERT INTO o(s, n) VALUES(%s, length(CAST(%s AS BLOB)));" % (e, e))
        else:
            c.add("SELECT %s;" % e)
    c.add("SELECT id, quote(s), n FROM o ORDER BY id;")


def printf_column(c):
    """One family of formats over one table of values."""
    r = c.r
    conv = r.choice(["d", "u", "x", "X", "o", "f", "e", "E", "g", "G", "s", "q", "Q", "w", "c",
                     "r", "f", "g", "d"])
    c.add("CREATE TABLE v(id INTEGER PRIMARY KEY, x);")
    n = r.randint(8, 30)
    c.add("INSERT INTO v VALUES%s;"
          % ", ".join("(%d, %s)" % (i, fmt_arg(r, conv)) for i in range(1, n)))
    c.add("CREATE TABLE o(f TEXT, id INTEGER, s TEXT, PRIMARY KEY(f, id)) WITHOUT ROWID;")
    for _ in range(r.randint(6, 18)):
        flags = "".join(r.sample("-+ 0#!,", r.choice([0, 1, 1, 2, 3])))
        width = r.choice(["", "1", "5", "8", "12", "20", "30"])
        prec = r.choice(["", ".0", ".1", ".2", ".5", ".6", ".10", ".15", ".16", ".17", ".20",
                         ".26", ".30"])
        fmt = "%" + flags + width + prec + conv
        c.add("INSERT OR IGNORE INTO o SELECT %s, id, printf(%s, x) FROM v;" % (q(fmt), q(fmt)))
    c.add("SELECT f, id, quote(s) FROM o ORDER BY f, id;")


def printf_g(c):
    """%g, %e and %f around every place where the form or the rounding changes."""
    r = c.r
    for _ in range(r.randint(20, 50)):
        prec = r.choice([None, 0, 1, 2, 3, 6, 10, 15, 16, 17])
        p = 6 if prec is None else max(prec, 1)
        exp = r.choice([-6, -5, -4, -3, -1, 0, 1, p - 2, p - 1, p, p + 1])
        mant = r.choice(["1", "-1", "9." + "9" * p, "9." + "9" * max(p - 1, 0) + "5",
                         "9." + "9" * max(p - 2, 0) + "4999", "1." + "0" * p + "5",
                         "5", "2.5", "-9." + "9" * p + "5", "1.2345678901234567"])
        v = "%se%d" % (mant, exp)
        flags = r.choice(["", "", "", "#", "!", "-", "+", "0", ",", "#!", " "])
        spec = "%" + flags + r.choice(["", "", "15"]) + ("" if prec is None else ".%d" % prec)
        conv = r.choice(["g", "g", "g", "G", "e", "f"])
        c.add("SELECT %s, quote(printf(%s, %s)), quote(%s);" % (q(spec + conv), q(spec + conv),
                                                                v, v))


def printf_empty(c):
    """Results that are empty or NULL, and what type they have."""
    r = c.r
    c.add("CREATE TABLE o(id INTEGER PRIMARY KEY, a, t TEXT);")
    fmts = [("''", []), ("NULL", []), ("'%s'", ["''"]), ("'%s'", ["NULL"]), ("'%.0s'", ["'x'"]),
            ("'%q'", ["''"]), ("'%Q'", ["NULL"]), ("'%Q'", ["''"]), ("'%w'", ["''"]),
            ("'%c'", ["''"]), ("'%c'", ["NULL"]), ("'%z'", ["''"]), ("'%.0c'", ["'x'"]),
            ("'%.0d'", ["0"]), ("'%n'", []), ("'%s%s'", ["''", "''"]), ("'%.*s'", ["0", "'abc'"]),
            ("'%*s'", ["0", "''"]), ("'%!.0s'", ["'\u00e9'"]), ("'%-0s'", ["''"]),
            ("''", ["1"]), ("'%y'", ["1"]), ("'%'", []), ("'a%'", []), ("'%.'", ["1"]),
            ("x''", []), ("x'2573'", ["x''"]), ("0", []), ("1.5", [])]
    for fmt, args in r.sample(fmts, r.randint(10, len(fmts))):
        fn = r.choice(["printf", "format"])
        e = "%s(%s)" % (fn, ", ".join([fmt] + args))
        c.add("SELECT typeof(%s), quote(%s), length(%s), %s IS NULL, %s='';" % (e, e, e, e, e))
        if chance(r, 0.5):
            c.add("INSERT INTO o(a, t) VALUES(%s, %s);" % (e, e))
    c.add("SELECT id, typeof(a), quote(a), typeof(t), quote(t) FROM o ORDER BY id;")
    # lengths around the fixed buffers of the string builder
    for _ in range(r.randint(5, 15)):
        n = r.choice([1, 63, 64, 65, 68, 69, 70, 71, 72, 127, 128, 255, 256, 350, 351, 511, 512,
                      1023, 1024, 4095, 4096, 100000, 1000000])
        n += r.choice([-1, 0, 0, 1])
        n = max(n, 0)
        e = r.choice(["printf('%%%ds', 'ab')", "printf('%%-%ds|', 'ab')", "printf('%%.%dc', 'x')",
                      "printf('%%0%dd', -5)", "printf('%%.%df', 1.5)", "printf('%%.%dd', 7)",
                      "printf('%%,.%dd', 1234567)", "printf('%%!%ds', '\u00e9')",
                      "printf('%%.%de', 1e-300)", "printf('%%%dq', 'a''b')",
                      "printf('%%.*c%%s', %d, 'y', 'tail')"]) % n
        if n <= 512:
            c.add("SELECT length(%s), quote(%s);" % (e, e))
        else:
            c.add("SELECT length(%s), quote(substr(%s, -12)), quote(substr(%s, 1, 12));"
                  % (e, e, e))


def gen_printf(c):
    c.prologue()
    f = c.r.choices([printf_random, printf_column, printf_g, printf_empty], [45, 25, 18, 12])[0]
    f(c)
    c.epilogue()


# --------------------------------------------------------------------------- numeric

HIPREC = Context(prec=1200)


def halfway_literal(r):
    """A decimal at, just above or just below the middle of two neighbouring doubles."""
    k = r.random()
    if k < 0.4:
        d = math.ldexp(r.getrandbits(53) | (1 << 52), r.randint(-60, 30))
    elif k < 0.7:
        d = float((1 << 53) + 2 * r.randrange(0, 1000)) * r.choice([1, 1024, 2048])
    else:
        d = abs(float(rand_real(r)))
    if not d or d >= 1e300 or d <= 1e-300:
        d = 1.0
    up = math.nextafter(d, math.inf)
    mid = HIPREC.divide(HIPREC.add(Decimal(d), Decimal(up)), Decimal(2))
    text = str(mid)
    mant, sep, exp = text.partition("E")
    k = r.random()
    if k < 0.25:
        mant += "" if "." in mant else "."
        mant += "0" * r.randint(0, 5) + "1"
    elif k < 0.55:
        digits = r.choice([15, 16, 17, 18, 19, 20, 21, 22, 25, 30, 40])
        return str(Context(prec=digits).plus(mid))
    return mant + sep + exp


def int_literal(r):
    base = r.choice([1 << 63, 1 << 63, 1 << 64, 1 << 62, 1 << 53, 1 << 31, 1 << 32, 10 ** 18,
                     10 ** 19, 922337203685477580, 9223372036854775800])
    v = base + r.choice([-10, -9, -8, -2, -1, 0, 0, 1, 2, 7, 8, 9, 10])
    k = r.random()
    if k < 0.2:
        v = v * 10 + r.randrange(10)
    elif k < 0.35:
        v = int("".join(r.choice("0123456789") for _ in range(r.randint(17, 26))))
    s = str(v)
    if chance(r, 0.1):
        s = "0" * r.randint(1, 20) + s
    return s


def decimal_literal(r):
    """A numeric literal without a sign."""
    k = r.random()
    if k < 0.34:
        return int_literal(r)
    if k < 0.46:
        s = int_literal(r)
        cut = r.randrange(len(s) + 1)
        return r.choice([s + ".0", s + ".", s + ".5", s[:cut] + "." + s[cut:],
                         s + ".000000000000000000001", s + "e0", s + "e+0", s + "0e-1",
                         s + "E-%d" % r.randint(1, 25), s + "e%d" % r.randint(0, 300)])
    if k < 0.56:
        return halfway_literal(r)
    if k < 0.66:
        return rand_real(r).lstrip("-")
    if k < 0.74:
        n = r.choice([17, 18, 19, 20, 21, 22, 23, 24, 25, 30, 40, 100, 400])
        s = "".join(r.choice("0123456789") for _ in range(n))
        cut = r.randrange(n + 1)
        s = r.choice([s, s[:cut] + "." + s[cut:], "0." + "0" * r.choice([0, 5, 30, 320]) + s])
        if chance(r, 0.5):
            s += "e%s%d" % (r.choice(["", "+", "-"]), r.choice([0, 1, 5, 22, 100, 290, 308, 330,
                                                                400]))
        return s
    if k < 0.84:
        return r.choice(["1.7976931348623157e308", "1.7976931348623159e308", "1.8e308", "1e309",
                         "9e999", "1e-999", "4.9e-324", "2.4703282292062328e-324",
                         "2.4703282292062327e-324", "2.2250738585072014e-308",
                         "2.2250738585072011e-308", "1e22", "1e23", "8.589934592e9",
                         "9.223372036854775807e18", "9223372036854775807e0", "0e999999",
                         "1e2147483648", "0." + "0" * 340 + "1e340", "1" + "0" * 330 + "e-330",
                         "1.0e+000000000000000000001"])
    if k < 0.90:
        return r.choice(["0", "1", "5", "10", "100", "255", "256", "1000000", "0.0", "0.1",
                         "1.0", ".5", "5.", "1.5", "100.0", "1e2", "1e+2", "1e-2", "3.0e0"])
    return str(r.randrange(0, 10 ** r.randint(1, 16))) + r.choice(["", ".0", ".25"])


def sql_literal(r):
    """A literal as the SQL parser reads it (hex and digit separators included)."""
    k = r.random()
    if k < 0.10:
        n = r.choice([1, 2, 7, 8, 9, 15, 16, 16, 16])
        h = "".join(r.choice("0123456789abcdefABCDEF") for _ in range(n))
        h = r.choice([h, "8" + "0" * (n - 1), "7" + "f" * (n - 1), "F" * n])
        if chance(r, 0.1):
            h = "000" + h
        if chance(r, 0.04):
            h = "1" + "0" * 16
        s = r.choice(["0x", "0X"]) + h
    elif k < 0.16:
        s = decimal_literal(r)
        pos = [i for i in range(1, len(s)) if s[i - 1].isdigit() and s[i].isdigit()]
        for i in sorted(r.sample(pos, min(len(pos), r.randint(1, 3))), reverse=True):
            s = s[:i] + "_" + s[i:]
    else:
        s = decimal_literal(r)
    if chance(r, 0.35):
        s = "-" + s
    elif chance(r, 0.05):
        s = "+" + s
    return s


def text_value(r):
    """SQL expression for a text (or blob) that may look like a number."""
    s = decimal_literal(r) if chance(r, 0.85) else r.choice(
        ["", " ", ".", "e5", "1e", "1e+", "1.e", ".e1", "+", "-", "--1", "+-1", "0x10", "1_000",
         "Inf", "-Inf", "inf", "NaN", "abc", "12abc", "1 2", "1,5", "\uff11\uff12", "- 1",
         "1.2.3", "0b1", "1d", "1f"])
    if chance(r, 0.4):
        s = r.choice(["-", "-", "+"]) + s
    k = r.random()
    if k < 0.45:
        return q(s)
    if k < 0.70:
        return q(r.choice(["", " ", "  ", "   "]) + s + r.choice([" ", "  ", "x", ".", "e", " 1",
                                                                  "", "_"]))
    if k < 0.90:
        ws = [9, 10, 11, 12, 13, 32, 160]
        e = q(s)
        if chance(r, 0.7):
            e = "char(%d)||%s" % (r.choice(ws), e)
        if chance(r, 0.7):
            e = "%s||char(%s)" % (e, ",".join(str(r.choice(ws)) for _ in range(r.randint(1, 3))))
        return e
    data = s.encode("utf-8")
    if chance(r, 0.5):
        data += b"\x00" + r.choice([b"", b"1", b" "])
    blob = "x'%s'" % data.hex()
    return r.choice([blob, "CAST(%s AS TEXT)" % blob])


def num_value(r):
    k = r.random()
    if k < 0.45:
        return sql_literal(r)
    if k < 0.92:
        return text_value(r)
    return r.choice(["NULL", "x''", "''", "0", "-0.0", "9223372036854775807",
                     "-9223372036854775808", "9223372036854775807.0",
                     "-9223372036854775808.0", "9223372036854774784.0", "9.3e18", "-9.3e18"])


def numeric_scalar(c):
    r = c.r
    for _ in range(r.randint(15, 45)):
        k = r.random()
        v = num_value(r)
        if k < 0.30:
            c.add("SELECT typeof(x), quote(x), quote(CAST(x AS INTEGER)), quote(CAST(x AS REAL)), "
                  "quote(CAST(x AS NUMERIC)), quote(CAST(x AS TEXT)) FROM (SELECT %s AS x);" % v)
        elif k < 0.45:
            s = sql_literal(r)
            c.add("SELECT typeof(%s), quote(%s), %s;" % (s, s, s))
        elif k < 0.62:
            w = num_value(r)
            c.add("SELECT quote(a+b), quote(a-b), quote(a*b), quote(a/b), quote(a%%b), a||'' "
                  "FROM (SELECT %s AS a, %s AS b);" % (v, w))
        elif k < 0.76:
            w = num_value(r)
            cast = r.choice(["a", "CAST(a AS INTEGER)", "CAST(a AS REAL)", "CAST(a AS NUMERIC)",
                             "CAST(a AS TEXT)", "+a", "-a"])
            c.add("SELECT %s=b, %s<b, %s>b, a IS b, a IN (b, 1), a BETWEEN b AND %s, "
                  "quote(max(a,b)), quote(min(a,b)) FROM (SELECT %s AS a, %s AS b);"
                  % (cast, cast, cast, num_value(r), v, w))
        elif k < 0.86:
            f = r.choice(["round(x)", "round(x,%d)" % r.choice([0, 1, 2, 10, 15, 17, 30, 40, -1]),
                          "abs(x)", "sign(x)", "ceil(x)", "floor(x)", "trunc(x)", "x|0", "~x",
                          "x<<%d" % r.choice([0, 1, 31, 62, 63, 64, -1, -64]),
                          "x>>%d" % r.choice([0, 1, 31, 63, 64, -1]), "x&255", "-x", "NOT x",
                          "mod(x,3)", "sqrt(x)", "ln(x)", "pow(x,2)", "log2(x)", "exp(x)",
                          "zeroblob(0)||x", "coalesce(+x,0)", "hex(x)", "x%-1", "x/-1"])
            c.add("SELECT quote(%s), typeof(%s) FROM (SELECT %s AS x);" % (f, f, v))
        elif k < 0.94:
            vals = ", ".join("(%s)" % num_value(r) for _ in range(r.randint(2, 6)))
            agg = r.choice(["sum", "total", "avg", "total", "min", "max"])
            c.add("WITH t(x) AS (VALUES%s) SELECT quote(%s(x)), typeof(%s(x)) FROM t;"
                  % (vals, agg, agg))
        else:
            c.add("SELECT quote(json_extract(%s, '$')), quote(unhex(%s));"
                  % (q("[" + int_literal(r) + "]"), v))


def numeric_table(c):
    r = c.r
    cols = ["i", "r", "m", "t", "b"]
    c.add("CREATE TABLE n(id INTEGER PRIMARY KEY, i INTEGER, r REAL, m NUMERIC, t TEXT, b BLOB);")
    early = chance(r, 0.5)

    def indexes():
        for col in r.sample(cols, r.randint(2, 5)):
            c.add("CREATE INDEX n_%s ON n(%s%s);" % (col, col, r.choice(["", "", " DESC"])))

    if early:
        indexes()
    values = []
    rowid = 0
    for _ in range(r.randint(6, 30)):
        v = num_value(r)
        values.append(v)
        rowid += 1
        c.add("INSERT INTO n VALUES(%d, %s, %s, %s, %s, %s);" % (rowid, v, v, v, v, v))
        if chance(r, 0.25):
            # a second spelling of nearly the same number
            w = r.choice(["CAST(%s AS REAL)", "CAST(%s AS INTEGER)", "CAST(%s AS TEXT)",
                          "' '||(%s)", "(%s)||' '", "(%s)||'.0'", "(%s)+1", "(%s)-1"]) % v
            values.append(w)
            rowid += 1
            c.add("INSERT INTO n VALUES(%d, %s, %s, %s, %s, %s);" % (rowid, w, w, w, w, w))
    if not early:
        indexes()
    c.add("SELECT id, quote(i), quote(r), quote(m), quote(t), quote(b) FROM n ORDER BY id;")
    c.add("SELECT id, typeof(i), typeof(r), typeof(m), typeof(t), typeof(b) FROM n ORDER BY id;")
    for _ in range(r.randint(10, 30)):
        col = r.choice(cols)
        v = r.choice(values) if chance(r, 0.75) else num_value(r)
        op = r.choice(["=", "=", "<", "<=", ">", ">=", "<>", "IS"])
        k = r.random()
        if k < 0.50:
            c.add("SELECT id FROM n WHERE %s %s %s ORDER BY id;" % (col, op, v))
        elif k < 0.60:
            c.add("SELECT id FROM n WHERE %s IN (%s, %s, %s) ORDER BY id;"
                  % (col, v, r.choice(values), num_value(r)))
        elif k < 0.75:
            other = r.choice(cols)
            c.add("SELECT x.id, y.id FROM n x, n y WHERE x.%s %s y.%s ORDER BY x.id, y.id "
                  "LIMIT 100;" % (col, op, other))
        elif k < 0.85:
            c.add("SELECT id, quote(%s) FROM n ORDER BY %s%s, id;"
                  % (col, col, r.choice(["", " DESC"])))
        elif k < 0.90:
            c.add("SELECT quote(%s), count(*), min(id) FROM n GROUP BY %s ORDER BY %s;"
                  % (col, col, col))
        elif k < 0.95:
            c.add("SELECT quote(min(%s)), quote(max(%s)), quote(total(%s)) FROM n WHERE %s %s %s;"
                  % (col, col, col, col, op, v))
        else:
            c.add("UPDATE n SET %s=%s WHERE id=%d;" % (col, v, r.randint(1, rowid)))
    if chance(r, 0.35):
        c.add("CREATE TABLE s(id INTEGER PRIMARY KEY, i INT, r REAL, t TEXT, a ANY) STRICT;")
        for k in range(r.randint(4, 12)):
            col = r.choice(["i", "r", "t", "a", "a"])
            c.add("INSERT INTO s(id, %s) VALUES(%d, %s);" % (col, k + 1, r.choice(values)))
        c.add("SELECT id, quote(i), quote(r), quote(t), quote(a), typeof(a) FROM s ORDER BY id;")
    if chance(r, 0.3):
        c.add("CREATE TABLE p(k INTEGER PRIMARY KEY, v);")
        for v in r.sample(values, min(len(values), 6)):
            # never NULL: after k=9223372036854775807 the next automatic rowid is random
            c.add("INSERT OR REPLACE INTO p VALUES(coalesce(%s, -1), 1);" % v)
        c.add("SELECT k, quote(v) FROM p ORDER BY k;")
        c.add("SELECT quote(k) FROM p WHERE k=%s;" % r.choice(values))


def gen_numeric(c):
    c.prologue()
    if chance(c.r, 0.5):
        numeric_scalar(c)
    else:
        numeric_table(c)
    c.epilogue()


# --------------------------------------------------------------------------- date and time

def date_part(r):
    y = r.choice(["0000", "0001", "0099", "0100", "1582", "1600", "1699", "1900", "1969",
                  "1970", "1999", "2000", "2023", "2024", "2025", "2038", "2100", "2400",
                  "9999", "-0001", "-4712", "-4713", "-4714", "10000", "202", "%04d"
                  % r.randint(0, 9999)])
    m = r.choice(["01", "02", "02", "03", "04", "06", "09", "11", "12", "12", "00", "13", "1",
                  "%02d" % r.randint(1, 12)])
    d = r.choice(["01", "27", "28", "29", "30", "31", "31", "00", "32", "1",
                  "%02d" % r.randint(1, 28)])
    return "%s-%s-%s" % (y, m, d)


def time_part(r):
    h = r.choice(["00", "00", "01", "11", "12", "13", "22", "23", "23", "24", "24", "25", "1",
                  "%02d" % r.randint(0, 23)])
    m = r.choice(["00", "00", "01", "29", "30", "59", "59", "60", "%02d" % r.randint(0, 59)])
    s = "%s:%s" % (h, m)
    k = r.random()
    if k < 0.65:
        s += ":" + r.choice(["00", "01", "30", "59", "59", "60", "%02d" % r.randint(0, 59)])
        if chance(r, 0.5):
            s += "." + r.choice(["0", "1", "5", "000", "001", "4994", "4995", "4996", "999",
                                 "9994", "9995", "9999999", "123456789012345678", ""])
    return s


def zone_part(r):
    if chance(r, 0.6):
        return ""
    h = r.choice(["00", "01", "05", "12", "13", "14", "14", "15", "23", "24"])
    m = r.choice(["00", "00", "30", "45", "59", "60"])
    return r.choice(["Z", "z", " Z", "+%s:%s" % (h, m), "-%s:%s" % (h, m), " +%s:%s" % (h, m),
                     "Z ", "+%s:%s " % (h, m), "+%s" % h, "-%s%s" % (h, m)])


def time_value(r):
    k = r.random()
    if k < 0.14:
        return q(date_part(r))
    if k < 0.50:
        return q(date_part(r) + r.choice([" ", " ", "T", "T", "  ", "t"]) + time_part(r)
                 + zone_part(r))
    if k < 0.62:
        return q(time_part(r) + zone_part(r))
    if k < 0.76:
        v = r.choice(["0", "0.0", "-1", "-0.5", "1721059.5", "1721423.5", "2440587.5", "2451545",
                      "2460000.5", "5373484.4999999", "5373484.49999999", "5373484.5",
                      "5373484", "106751991167.3", "1e20", "-1e20", "9e999", "2440587.4999999999",
                      repr(r.uniform(0, 5373485)), str(r.randint(1721000, 2500000)) + ".5"])
        return v if chance(r, 0.6) else q(v)
    if k < 0.90:
        v = r.choice(["0", "-1", "1", "59", "60", "86399", "86400", "-86400", "951782400",
                      "1709164799", "1709164800", "2147483647", "2147483648",
                      "-210866760000", "-210866760001", "253402300799", "253402300800",
                      "1700000000.999", "1700000000.9995", "-0.001",
                      str(r.randint(-62167219200, 253402300799))])
        return v
    return r.choice([q(s) for s in ["", "abc", "2024-01-01x", "2024/01/01", "20240101",
                                    " 2024-01-01", "2024-01-01 ", "2024-01-01 12", "12",
                                    "12:", "2024-1-1", "\uff12024-01-01"]]
                    + ["NULL", "x'323032342d30312d3031'", "CAST(x'00' AS TEXT)"])


def modifier(r):
    k = r.random()
    if k < 0.34:
        n = r.choice(["0", "1", "2", "7", "11", "12", "13", "24", "30", "31", "59", "60", "61",
                      "100", "365", "366", "400", "1000", "10000", "100000", "1000000",
                      "464269060799", "464269060800", "5373484", "5373485", "176546", "14713",
                      "14714", "1.5", "0.5", "0.001", "0.0005", "2.25", ".5", "1e2", "1.", " 3"])
        unit = r.choice(["day", "days", "hour", "hours", "minute", "minutes", "second",
                         "seconds", "month", "months", "year", "years", "DAYS", "Month"])
        return q("%s%s%s%s" % (r.choice(["+", "-", ""]), n, r.choice([" ", " ", "  "]), unit))
    if k < 0.44:
        return q(r.choice(["+", "-", ""]) + time_part(r))
    if k < 0.54:
        s = "%04d-%02d-%02d" % (r.choice([0, 1, 4, 100, 400, 9999]), r.choice([0, 1, 11, 12]),
                                r.choice([0, 1, 28, 30, 31]))
        s = r.choice(["+", "-", "+", ""]) + s
        if chance(r, 0.5):
            s += " " + time_part(r)
        return q(s)
    if k < 0.62:
        return q(r.choice(["start of month", "start of year", "start of day", "START OF MONTH",
                           "start of week", "start of  day"]))
    if k < 0.70:
        return q("weekday " + r.choice(["0", "1", "2", "3", "4", "5", "6", "7", "-1", "1.5",
                                        "6.0", "1e0"]))
    if k < 0.82:
        return q(r.choice(["ceiling", "floor", "floor", "ceiling"]))
    if k < 0.87:
        return q(r.choice(["subsec", "subsecond", "SUBSEC"]))
    if k < 0.95:
        return q(r.choice(["unixepoch", "julianday", "auto", "localtime", "utc"]))
    return r.choice(["''", "'+1'", "'1 week'", "'+-1 day'", "'ceil'", "NULL", "'day'",
                     "'+24:00'", "'+1 days '"])


def modifiers(r, value):
    mods = [modifier(r) for _ in range(r.choice([0, 0, 1, 1, 1, 2, 2, 3, 4]))]
    # a number as time value is usually read with one of these first
    if not value.startswith("'") and value != "NULL" and chance(r, 0.6):
        mods.insert(0, q(r.choice(["unixepoch", "auto", "julianday"])))
    if mods and chance(r, 0.15):
        mods.append(q(r.choice(["ceiling", "floor", "subsec"])))
    return mods


FORMATS = "defFHIjJklmMpPRsSTuwWGgVUY%"


def strftime_format(r):
    if chance(r, 0.3):
        return " ".join("%" + x for x in FORMATS)
    out = "".join("%" + r.choice(FORMATS) + r.choice(["", " ", "-", ":"])
                  for _ in range(r.randint(1, 6)))
    if chance(r, 0.04):
        out += r.choice(["%", "%x", "%E", "%1"])
    return out


def date_call(r):
    v = time_value(r)
    args = [v] + modifiers(r, v)
    fn = r.choice(["datetime", "datetime", "date", "time", "julianday", "unixepoch",
                   "strftime", "strftime"])
    if fn == "strftime":
        args = [q(strftime_format(r))] + args
    return "%s(%s)" % (fn, ", ".join(args))


def date_scalar(c):
    r = c.r
    for _ in range(r.randint(20, 60)):
        k = r.random()
        if k < 0.45:
            c.add("SELECT quote(%s);" % date_call(r))
        elif k < 0.70:
            v = time_value(r)
            a = ", ".join([v] + modifiers(r, v))
            c.add("SELECT quote(datetime(%s)), quote(julianday(%s)), quote(unixepoch(%s)), "
                  "quote(time(%s)), quote(date(%s));" % (a, a, a, a, a))
        elif k < 0.82:
            v = time_value(r)
            a = ", ".join([v] + modifiers(r, v))
            c.add("SELECT quote(strftime(%s, %s));" % (q(strftime_format(r)), a))
        else:
            a, b = time_value(r), time_value(r)
            if chance(r, 0.4):
                a, b = q(date_part(r)), q(date_part(r) + " " + time_part(r))
            c.add("SELECT quote(timediff(%s, %s)), quote(timediff(%s, %s));" % (a, b, b, a))
            if chance(r, 0.5):
                # adding the difference back gives the other date
                c.add("SELECT quote(datetime(%s, timediff(%s, %s))), quote(datetime(%s));"
                      % (b, a, b, a))


def date_family(c):
    """Month and day boundaries: one base date walked through many steps."""
    r = c.r
    base = "%s-%02d-%02d" % (r.choice(["1899", "1900", "1999", "2000", "2023", "2024", "0000",
                                       "9998", "9999", "-4713"]),
                             r.choice([1, 2, 3, 12]), r.choice([1, 28, 29, 30, 31]))
    if chance(r, 0.6):
        base += " " + r.choice(["00:00", "12:00", "23:59:59", "23:59:59.999", "24:00",
                                "24:00:00", "00:00:00.001"])
    unit = r.choice(["months", "months", "years", "days", "hours", "minutes", "seconds"])
    step = r.choice([1, 1, 2, 3, 11, 12, 13])
    rounding = r.choice(["", ", 'ceiling'", ", 'floor'", ", 'floor'"])
    c.add("WITH RECURSIVE s(n) AS (VALUES(-24) UNION ALL SELECT n+1 FROM s WHERE n<24) SELECT n, "
          "quote(datetime(%s, printf('%%+d %s', n*%d)%s)) FROM s ORDER BY n;"
          % (q(base), unit, step, rounding))
    c.add("WITH RECURSIVE s(n) AS (VALUES(0) UNION ALL SELECT n+1 FROM s WHERE n<40) SELECT n, "
          "quote(strftime('%%F %%T %%j %%w %%u %%W %%U %%V %%G %%g', %s, "
          "printf('%%+d days', n))) FROM s ORDER BY n;" % q(base))
    c.add("WITH RECURSIVE s(n) AS (VALUES(0) UNION ALL SELECT n+1 FROM s WHERE n<14) SELECT n, "
          "quote(date(%s, printf('%%+d days', n), 'weekday %d')), "
          "quote(timediff(%s, date(%s, printf('%%+d months', n*%d)))) FROM s ORDER BY n;"
          % (q(base), r.randrange(7), q(base), q(base), r.choice([1, -1, 13])))


def date_table(c):
    r = c.r
    c.add("CREATE TABLE d(id INTEGER PRIMARY KEY, v, "
          "g TEXT GENERATED ALWAYS AS (datetime(v)) %s);" % r.choice(["STORED", "VIRTUAL"]))
    for e in r.sample(["julianday(v)", "date(v)", "unixepoch(v)", "time(v)",
                       "strftime('%j %W %H:%M:%f', v)", "g", "datetime(v, '+1 month', 'floor')",
                       "unixepoch(v, 'subsec')"], r.randint(1, 3)):
        c.add("CREATE INDEX d_%d ON d(%s);" % (len(c.lines), e))
    n = r.randint(10, 50)
    for i in range(1, n):
        c.add("INSERT INTO d(id, v) VALUES(%d, %s);" % (i, time_value(r)))
    c.add("SELECT id, quote(v), quote(g), quote(julianday(v)), quote(unixepoch(v)) FROM d "
          "ORDER BY id;")
    for _ in range(r.randint(5, 20)):
        v = time_value(r)
        e = r.choice(["julianday", "date", "unixepoch", "time", "datetime"])
        k = r.random()
        if k < 0.5:
            c.add("SELECT id FROM d WHERE %s(v) %s %s(%s) ORDER BY id;"
                  % (e, r.choice(["<", "<=", "=", ">=", ">"]), e, v))
        elif k < 0.7:
            c.add("SELECT id, quote(%s(v)) FROM d ORDER BY %s(v), id;" % (e, e))
        elif k < 0.85:
            c.add("SELECT id, quote(%s(v, %s)) FROM d ORDER BY id;" % (e, modifier(r)))
        else:
            c.add("UPDATE d SET v=%s WHERE id=%d;" % (date_call(r), r.randrange(1, n)))
    c.add("CREATE TABLE o AS SELECT id, datetime(v, %s) AS a, timediff(v, %s) AS b FROM d;"
          % (modifier(r), time_value(r)))
    c.add("SELECT id, quote(a), quote(b) FROM o ORDER BY id;")


def gen_date(c):
    c.prologue()
    f = c.r.choices([date_scalar, date_family, date_table], [55, 15, 30])[0]
    f(c)
    c.epilogue()


# --------------------------------------------------------------------------- driver

AREAS = [gen_fts, gen_rtree, gen_printf, gen_numeric, gen_fts, gen_date,
         gen_rtree, gen_fts, gen_printf, gen_numeric, gen_fts, gen_date]


def make_case(seed, index):
    r = random.Random("weak:%d:%d" % (seed, index))
    c = Case(r)
    AREAS[index % len(AREAS)](c)
    return "\n".join(c.lines) + "\n"


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--seed", type=int, required=True)
    ap.add_argument("--count", type=int, required=True)
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    for i in range(a.count):
        path = os.path.join(a.out, "weak-%d-%05d.sql" % (a.seed, i))
        with open(path, "wb") as f:
            f.write(make_case(a.seed, i).encode("utf-8"))


if __name__ == "__main__":
    main()
