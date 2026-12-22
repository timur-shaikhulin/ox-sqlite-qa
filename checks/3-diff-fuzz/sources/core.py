#!/usr/bin/env python3
"""Type-aware random generator of general SQL for differential fuzzing.

    python3 core.py --seed N --count K --out DIR

Writes DIR/core-N-00000.sql ...  Every case is built from a model of the schema,
so that most statements refer to things that exist and succeed.  One statement
per line, no source of nondeterminism, relative file names only, Python standard
library only (nothing here runs SQL).

Never iterate over a set of strings in this file: the order would change between
runs and the same seed would no longer give the same bytes.
"""

import argparse
import copy
import os
import random

# Column names are shared between tables so that NATURAL and USING joins match.
COL_NAMES = ["a", "b", "c", "d", "e", "x", "y", "z", "k", "v", "name", "val",
             "qty", "tag", "note", "w", '"order"', '"a b"', "[G h]", "`Mixed`", '"é"']

# No text here may contain, or be cut into, a word the date functions read as
# the current time; date functions are applied to literals and numbers only.
TEXTS = ["", " ", "a", "A", "b", "abc", "ABC", "Abc", "abc ", "  abc  ", "abd", "ab%c", "a_c",
         "a'b", 'q"r', "back\\slash", "x,y", "é", "É", "e\u0301", "ß", "straße", "STRASSE", "İ",
         "中文字符", "😀", "a😀b", "\uffff", "\ud7ff\ue000", "123", "0123", "1.5", " 12 ", "-0",
         "+5", "0x10", "1e3", "1e999", ".5", "5.", "12abc", "true", "NULL", "Inf", "9223372036854775807",
         "9223372036854775808", "-9223372036854775809", "2024-01-31", "12:34:56", "hello world",
         "Hello World", "zzz", "%", "_", "*", "?", "[a-c]", "tab\there"]

INTS = ["0", "1", "1", "2", "3", "5", "7", "10", "42", "100", "-1", "-2", "-100", "127", "128",
        "-128", "-129", "255", "256", "32767", "32768", "8388607", "8388608", "2147483647",
        "2147483648", "-2147483648", "4294967296", "140737488355327", "140737488355328",
        "4503599627370496", "9007199254740993", "9223372036854775807", "-9223372036854775807",
        "-9223372036854775808", "0x7f", "0xffffffffffffffff", "1_000"]

REALS = ["0.0", "-0.0", "0.5", "1.0", "-1.5", "2.5", "3.14159265358979", "0.1", "0.3", "1e10",
         "1.0e-10", "100.0", "123456789.123456789", "1e15", "1e16", "1.5e300", "1e308", "-1e308",
         "9e999", "-9e999", "4.9e-324", "2.2250738585072014e-308", "9223372036854775807.0",
         "-9223372036854775808.0", "4503599627370497.5", "99999999999999999999"]

COLLATIONS = ["BINARY", "NOCASE", "RTRIM"]

PLAIN_DECLS = {
    "int": ["INTEGER", "INTEGER", "INT", "BIGINT", "SMALLINT", "UNSIGNED BIG INT"],
    "real": ["REAL", "REAL", "DOUBLE", "FLOAT", "DOUBLE PRECISION"],
    "text": ["TEXT", "TEXT", "VARCHAR(20)", "CHARACTER(10)", "NVARCHAR(100)", "CLOB"],
    "blob": ["BLOB"],
    "any": ["", "", "BLOB"],
    "num": ["NUMERIC", "DECIMAL(10,5)", "BOOLEAN", "DATE", "DATETIME"],
    "json": ["TEXT", "BLOB", "JSON", ""],
}
STRICT_DECLS = {
    "int": ["INTEGER", "INT"], "real": ["REAL"], "text": ["TEXT"], "blob": ["BLOB"],
    "any": ["ANY"], "num": ["ANY"], "json": ["TEXT", "BLOB"],
}
CAST_OF = {"int": "INTEGER", "real": "REAL", "text": "TEXT", "blob": "BLOB"}


def q(s):
    return "'" + s.replace("'", "''") + "'"


class Col:
    def __init__(self, name, cls, decl):
        self.name = name
        self.cls = cls
        self.decl = decl
        self.coll = None
        self.notnull = False
        self.default = False
        self.gen = False
        self.pk = False
        self.unique = False
        self.fk = None          # (parent Table, parent column name)
        self.deferred = False   # DEFERRABLE INITIALLY DEFERRED
        self.added = False      # added by ALTER TABLE, may be dropped

    def storage(self):
        return "jsonb" if self.cls == "json" and self.decl == "BLOB" else "text"


class Table:
    def __init__(self, name, schema="main"):
        self.name = name
        self.schema = schema
        self.cols = []
        self.keys = []          # column lists of PRIMARY KEY / UNIQUE constraints
        self.without_rowid = False
        self.strict = False
        self.ipk = None
        self.pk = []
        self.next = 1
        self.rows = 0
        self.indexes = []       # (name, partial)
        self.hints = []         # indexed expressions and partial index WHERE clauses
        self.log = False

    def ref(self):
        return "aux." + self.name if self.schema == "aux" else self.name

    def col(self, name):
        for c in self.cols:
            if c.name == name:
                return c
        return None


class View:
    def __init__(self, name, cols, deps, temp):
        self.name = name
        self.cols = cols        # (name, cls)
        self.deps = deps
        self.temp = temp
        self.writable = False
        self.join = False

    def rows(self):
        """An upper bound from the model, so that joins and windows stay small."""
        if not self.join:
            return sum(t.rows for t in self.deps)
        a, b = self.deps
        return a.rows * b.rows


class Trigger:
    def __init__(self, name, table, deps, temp, event, recursive=False):
        self.event = event
        self.recursive = recursive
        self.name = name
        self.table = table
        self.deps = deps
        self.temp = temp


class Model:
    def __init__(self):
        self.tables = []
        self.views = []
        self.triggers = []
        self.aux = False        # attached
        self.may_rollback = False


class Gen:
    def __init__(self, rng):
        self.r = rng
        self.m = Model()
        self.out = []
        self.serial = 0
        self.alias = 0
        self.in_txn = False
        self.keeps_journal = False

    # ------------------------------------------------------------ small helpers

    def limit_journal(self, schema=None):
        """A journal file that stays after a commit (PERSIST, or locking_mode=EXCLUSIVE)
        holds checksums salted with a random number, so the files of two runs differ.
        Cut down to its zeroed 28 byte header it is the same every time."""
        self.keeps_journal = True
        schemas = [schema] if schema else ["", "aux."] if self.m.aux else [""]
        for s in schemas:
            self.emit("PRAGMA %sjournal_size_limit=28" % s)

    def p(self, chance):
        return self.r.random() < chance

    def pick(self, seq):
        return seq[self.r.randrange(len(seq))]

    def weighted(self, pairs):
        total = sum(w for _, w in pairs)
        x = self.r.random() * total
        for item, w in pairs:
            x -= w
            if x < 0:
                return item
        return pairs[-1][0]

    def name(self, prefix):
        self.serial += 1
        return "%s%d" % (prefix, self.serial)

    def new_alias(self):
        self.alias += 1
        return "q%d" % self.alias

    def emit(self, sql):
        assert "\n" not in sql and "\r" not in sql, sql
        if not sql.startswith("."):
            sql += ";"
        self.out.append(sql)

    # ----------------------------------------------------------------- literals

    def lit_int(self):
        if self.p(0.7):
            return str(self.r.randint(-20, 120))
        return self.pick(INTS)

    def lit_real(self):
        if self.p(0.5):
            return "%r" % (self.r.randint(-4000, 4000) / self.pick([1, 2, 4, 8, 10, 100, 3, 7]))
        return self.pick(REALS)

    def lit_text(self):
        x = self.r.random()
        if x < 0.75:
            s = self.pick(TEXTS)
        elif x < 0.93:
            s = "".join(self.pick("abcABC 012_%é") for _ in range(self.r.randint(0, 9)))
        else:
            s = self.pick(["a", "ab", "é", "中", "x "]) * self.r.randint(20, 120)
        return q(s).replace("\t", "'||char(9)||'")

    def lit_blob(self):
        x = self.r.random()
        if x < 0.6:
            return "x'%s'" % "".join(self.pick(["00", "01", "41", "61", "7f", "80", "ff", "c3", "a9"])
                                     for _ in range(self.r.randint(0, 6)))
        if x < 0.85:
            return "zeroblob(%d)" % self.pick([0, 1, 3, 10, 100, 700])
        return "CAST(%s AS BLOB)" % self.lit_text()

    def json_value(self, depth):
        x = self.r.randrange(10 if depth > 0 else 7)
        if x == 0:
            return self.pick(["null", "true", "false"])
        if x == 1:
            return str(self.r.randint(-50, 1000))
        if x == 2:
            return self.pick(["1.5", "-2.25e3", "1e400", "0.1", "-0", "9223372036854775808",
                              "12345678901234567890", "1E+2"])
        if x in (3, 4):
            return self.pick(['""', '"a"', '"abc"', '"é"', '"\\u00e9"', '"\\ud83d\\ude00"', '"q\\"r"',
                              '"a\\nb"', '"\\\\"', '"/"', '"😀"', '"2024-01-01"'])
        if x in (5, 6):
            return str(self.r.randint(0, 9))
        if x in (7, 8):
            keys = self.r.sample(["a", "b", "c", "k", "a b", "é", "x.y", ""], self.r.randint(0, 4))
            return "{%s}" % ",".join('"%s":%s' % (k, self.json_value(depth - 1)) for k in keys)
        return "[%s]" % ",".join(self.json_value(depth - 1) for _ in range(self.r.randint(0, 5)))

    def json5_value(self):
        return self.pick([
            "{a:1,b:[1,2,],}", "{'a':'x', b:0x1F}", "[+1, .5, 5., -.5]", "{a:Infinity,b:-Infinity,c:NaN}",
            "[1,/*c*/2]", '{"a":{"b":{"c":[1,{"d":2}]}}}', "[0x7fffffffffffffff, 0XABC]",
            "'single \\x41 quoted'", '{$k:1, _k2:"v\\0"}', "[1,2,3] ", " { } ", '"\\v\\\'"'])

    def lit_json(self):
        if self.p(0.12):
            return q(self.json5_value())
        if self.p(0.6):
            return q('{"a":%s,"b":%s,"c":[%s,%s]}' % (self.json_value(1), self.json_value(2),
                                                     self.json_value(0), self.json_value(1)))
        return q(self.json_value(3))

    def lit(self, cls, strict=False, storage="text"):
        """A value that a column of this class accepts (also a STRICT column)."""
        if cls == "int":
            if not strict and self.p(0.07):
                return self.pick([self.lit_text(), self.lit_real(), "'12'", "' 34 '", "'5.0'"])
            return self.lit_int()
        if cls == "real":
            if self.p(0.2):
                return self.lit_int()
            return self.lit_real()
        if cls == "text":
            if self.p(0.08):
                return self.lit_int()
            return self.lit_text()
        if cls == "blob":
            return self.lit_blob()
        if cls == "json":
            if storage == "jsonb":
                return "jsonb(%s)" % self.lit_json()
            return "json(%s)" % self.lit_json() if self.p(0.5) else self.lit_json()
        if cls == "bool":
            return self.pick(["0", "1", "TRUE", "FALSE", "NULL"])
        kind = self.weighted([("int", 4), ("real", 2), ("text", 4), ("blob", 1), ("null", 1)])
        if kind == "null":
            return "NULL"
        return self.lit(kind, strict)

    # -------------------------------------------------------------- expressions

    def column_of(self, scope, want):
        fits = {"int": ("int", "bool", "num"), "real": ("real", "int"), "num": ("int", "real", "num"),
                "text": ("text",), "blob": ("blob",), "json": ("json",), "bool": ("bool", "int")}
        if want == "any" or (want != "json" and self.p(0.12)):
            cands = scope
        else:
            cands = [s for s in scope if s[1] in fits.get(want, ())]
        return self.pick(cands)[0] if cands else None

    def leaf(self, scope, want):
        if scope and self.p(0.7):
            c = self.column_of(scope, want)
            if c:
                return c
        if want == "json":
            return self.lit_json()
        if self.p(0.07):
            return "NULL"
        if want == "num":
            want = "int" if self.p(0.6) else "real"
        return self.lit(want)

    def json_arg(self, scope):
        """An argument that is surely well formed JSON (or NULL)."""
        cands = [s for s in scope if s[1] == "json"]
        if cands and self.p(0.6):
            return self.pick(cands)[0]
        if self.p(0.1):
            return "jsonb(%s)" % self.lit_json()
        return self.lit_json()

    def json_path(self):
        return q(self.pick(["$", "$.a", "$.b", "$.c", "$.a.b", "$.b[0]", "$.c[1]", "$[0]", "$[1]",
                            "$[#-1]", "$[#]", '$."a b"', "$.é", "$.c[#-1]", "$.a.b.c[1].d", "$.zz"]))

    def json_scalar(self, scope, d, pure):
        """A value that may be stored inside JSON: never a plain blob."""
        kind = self.pick(["int", "real", "text", "json"])
        if kind == "json":
            return "json(%s)" % self.lit_json()
        cands = [s for s in scope if s[1] == kind]
        if cands and self.p(0.6):
            return self.pick(cands)[0]
        return self.lit(kind, strict=True) if self.p(0.9) else "NULL"

    def cut(self, e):
        return "substr(%s,1,%d)" % (e, self.pick([200, 200, 40, 7]))

    def expr(self, scope, want="any", d=2, pure=False):
        """A scalar expression.  pure: usable in CHECK, index and generated column."""
        if d <= 0 or self.p(0.3):
            return self.leaf(scope, want)
        if want == "any" or want == "num":
            pool = ["int", "real"] if want == "num" else ["int", "real", "text", "bool", "int", "text", "blob"]
            want = self.pick(pool)
        e = lambda w, dd=d - 1: self.expr(scope, w, dd, pure)
        if self.p(0.14):
            return self.generic_expr(scope, want, d, pure)
        if want == "int":
            return self.int_expr(scope, e, d, pure)
        if want == "real":
            return self.real_expr(e, pure)
        if want == "text":
            return self.text_expr(scope, e, d, pure)
        if want == "blob":
            k = self.r.randrange(5)
            if k == 0:
                return "CAST(%s AS BLOB)" % e("text")
            if k == 1:
                return "unhex(%s)" % self.pick(["'41ff00'", "'0g'", "'41-42','-'", "''", "hex(%s)" % e("text")])
            if k == 2 and not pure:
                return "jsonb(%s)" % self.json_arg(scope)
            if k == 3:
                return "zeroblob(%d)" % self.r.randint(0, 40)
            return self.leaf(scope, "blob")
        if want == "json":
            return self.json_expr(scope, d, pure)
        return self.bool_expr(scope, d, pure)

    def generic_expr(self, scope, want, d, pure):
        e = lambda w: self.expr(scope, w, d - 1, pure)
        k = self.r.randrange(8)
        if k == 0:
            return "coalesce(%s, %s, %s)" % (e(want), e(want), e(want))
        if k == 1:
            return "ifnull(%s, %s)" % (e(want), e(want))
        if k == 2:
            return "nullif(%s, %s)" % (e(want), e(want))
        if k == 3:
            if self.p(0.3):
                return "iif(%s, %s, %s, %s, %s)" % (e("bool"), e(want), e("bool"), e(want), e(want))
            return "%s(%s, %s, %s)" % (self.pick(["iif", "if"]), e("bool"), e(want), e(want))
        if k == 4:
            els = " ELSE %s" % e(want) if self.p(0.7) else ""
            return "CASE WHEN %s THEN %s WHEN %s THEN %s%s END" % (e("bool"), e(want), e("bool"), e(want), els)
        if k == 5:
            base = self.pick(["int", "text", "any", "real"])
            return "CASE %s WHEN %s THEN %s WHEN %s THEN %s ELSE %s END" % (
                e(base), e(base), e(want), e(base), e(want), e(want))
        if k == 6:
            return "%s(%s, %s%s)" % (self.pick(["max", "min"]), e(want), e(want),
                                     ", " + e("any") if self.p(0.3) else "")
        return "%s(%s)" % (self.pick(["likely", "unlikely"]), e(want))

    def int_expr(self, scope, e, d, pure):
        k = self.r.randrange(13)
        if k == 0:
            return "(%s %s %s)" % (e("int"), self.pick(["+", "-", "*", "/", "%"]), e("int"))
        if k == 1:
            return "(%s %s %s)" % (e("int"), self.pick(["&", "|"]), e("int"))
        if k == 2:
            return "(%s %s %s)" % (e("int"), self.pick(["<<", ">>"]),
                                   self.pick(["0", "1", "7", "31", "63", "64", "-1", "-64"]))
        if k == 3:
            return "%s%s" % (self.pick(["~", "- ", "+ "]), e("int"))
        if k == 4:
            return "%s(%s)" % (self.pick(["length", "octet_length", "unicode", "sign"]), e("any"))
        if k == 5:
            return "instr(%s, %s)" % (e("text"), e("text"))
        if k == 6:
            return "CAST(%s AS INTEGER)" % e("any")
        if k == 7 and not pure:
            return "abs(%s)" % e("int")
        if k == 8 and not pure:
            return "json_array_length(%s)" % self.json_arg(scope)
        if k == 9 and not pure:
            return self.pick(["changes()", "total_changes()", "last_insert_rowid()"])
        if k == 10:
            return "json_valid(%s, %d)" % (e("any"), self.r.randint(1, 15))
        if k == 11:
            return "json_error_position(%s)" % e("text")
        return self.bool_expr(scope, d - 1, pure)

    def real_expr(self, e, pure):
        k = self.r.randrange(8)
        if k == 0:
            return "round(%s, %s)" % (e("real"), self.pick(["0", "1", "2", "5", "15", "30", "-1"]))
        if k == 1:
            return "CAST(%s AS REAL)" % e("any")
        if k == 2:
            return "(%s %s %s)" % (e("real"), self.pick(["+", "-", "*", "/"]), e("num"))
        if k == 3:
            return "%s(%s)" % (self.pick(["sqrt", "exp", "ln", "log", "log10", "log2", "sin", "cos",
                                          "tan", "asin", "acos", "atan", "sinh", "cosh", "tanh",
                                          "asinh", "acosh", "atanh", "degrees", "radians", "ceil",
                                          "ceiling", "floor", "trunc"]), e("num"))
        if k == 4:
            return "%s(%s, %s)" % (self.pick(["pow", "power", "mod", "atan2", "log"]), e("num"), e("num"))
        if k == 5:
            return "round(%s)" % e("num")
        if k == 6 and not pure:
            return self.pick(["julianday(%s)", "unixepoch(%s, 'subsec')"]) % self.time_value()
        return self.pick(["pi()", "(%s / 3.0)" % e("num"), "(%s * 1.1)" % e("num")])

    def time_value(self):
        return q(self.pick(["2024-03-15", "2024-02-29 23:59:59.999", "1969-12-31T23:59:59Z",
                            "0000-01-01", "9999-12-31 23:59:59", "2000-01-01 12:00:00+05:30",
                            "12:34:56.789", "2023-02-31", "2024-13-01", "junk"]))

    def date_expr(self):
        mods = ["'+1 day'", "'-1 month'", "'+1 year'", "'+3 hours'", "'start of month'", "'start of year'",
                "'start of day'", "'weekday 0'", "'weekday 6'", "'+90.5 seconds'", "'floor'", "'ceiling'",
                "'+0000-01-15'", "'-0001-02-03 04:05'"]
        args = [self.time_value()]
        if self.p(0.2):
            args = [self.pick(["0", "1700000000", "2460000.5", "-62167219200", "1e10", "253402300799"])]
            args.append(self.pick(["'unixepoch'", "'julianday'", "'auto'"]))
        args += [self.pick(mods) for _ in range(self.r.randint(0, 2))]
        a = ", ".join(args)
        k = self.r.randrange(5)
        if k == 0:
            return "strftime(%s, %s)" % (q(self.pick(["%Y-%m-%d %H:%M:%f", "%j %w %W %U %V", "%s %J",
                                                     "%e %k %l %I %p %P", "%F %T %R %u %G %g", "%%"])), a)
        if k == 1:
            return "timediff(%s, %s)" % (self.time_value(), self.time_value())
        return "%s(%s)" % (["date", "time", "datetime"][k - 2], a)

    def text_expr(self, scope, e, d, pure):
        k = self.r.randrange(17)
        if k == 0:
            return self.cut("%s || %s" % (e("text"), e("any")))
        if k == 1:
            a = "%s, %s" % (e("text"), self.pick(["1", "2", "-2", "0", "-10", "5"]))
            if self.p(0.6):
                a += ", " + self.pick(["0", "1", "3", "-1", "-3", "100"])
            return "%s(%s)" % (self.pick(["substr", "substring"]), a)
        if k == 2:
            return self.cut("replace(%s, %s, %s)" % (e("text"), self.pick(["'a'", "''", "'é'", "'bc'", "' '"]),
                                                    self.pick(["'xx'", "''", "'中'", "'a'"])))
        if k == 3:
            return "%s(%s)" % (self.pick(["upper", "lower", "soundex"]), e("text"))
        if k == 4:
            chars = self.pick(["", "", ", 'a'", ", 'abc '", ", 'é😀'", ", ''"])
            return "%s(%s%s)" % (self.pick(["trim", "ltrim", "rtrim"]), e("text"), chars)
        if k == 5:
            fmt = self.pick(["%d", "%i|%5d|%-5d|", "%+06d", "%,d", "%x %X %#o", "%u", "%.3f", "%10.4f|",
                             "%e", "%.12G", "%!.20g", "%#g", "%!f", "%s", "%10s|", "%-10.3s|", "%!10.3s|",
                             "%q", "%Q", "%w", "%c", "%5.3c|", "%%", "%.*f", "%*s|", "%lld", "%s-%d-%.2f"])
            fn = self.pick(["printf", "format"])
            if "*" in fmt:
                return self.cut("%s(%s, %d, %s)" % (fn, q(fmt), self.r.randint(-8, 8), e("num" if "f" in fmt else "text")))
            args = [e(self.pick(["int", "real", "text"])) for _ in range(self.r.randint(1, 3))]
            return self.cut("%s(%s, %s)" % (fn, q(fmt), ", ".join(args)))
        if k == 6:
            return self.cut("%s(%s)" % (self.pick(["quote", "hex"]), e("any")))
        if k == 7:
            return "%s(%s)" % (self.pick(["typeof", "typeof", "subtype"]), e("any"))
        if k == 8:
            return "char(%s)" % ", ".join(self.pick(["65", "97", "233", "20013", "128512", "32", "10", "1114112",
                                                    "-1", "55296", "65533"]) for _ in range(self.r.randint(1, 4)))
        if k == 9:
            return self.cut("concat(%s, %s, %s)" % (e("any"), e("any"), e("any")))
        if k == 10:
            return self.cut("concat_ws(%s, %s, %s, %s)" % (self.pick(["','", "''", "NULL", "' - '"]),
                                                          e("any"), e("any"), e("any")))
        if k == 11:
            return "CAST(%s AS TEXT)" % e("any")
        if k == 12:
            return "%s COLLATE %s" % (e("text"), self.pick(COLLATIONS))
        if k == 13:
            return "unistr(%s)" % q(self.pick(["\\0041\\00e9", "\\+01F600", "\\u4e2d", "\\U0001F600x", "a\\\\b"]))
        if k == 14 and not pure:
            return self.date_expr()
        if k == 15 and not pure:
            return self.cut("unistr_quote(%s)" % e("text"))
        if not pure:
            j = self.json_arg(scope)
            return self.pick(["(%s ->> %s)" % (j, self.json_path()),
                              "(%s -> %s)" % (j, self.json_path()),
                              "(%s ->> %s)" % (j, self.pick(["'a'", "0", "-1", "'c'"])),
                              "json_type(%s, %s)" % (j, self.json_path()),
                              self.cut("json_quote(%s)" % self.json_scalar(scope, d, pure))])
        return self.cut("%s || %s" % (e("text"), e("text")))

    def json_expr(self, scope, d, pure, stored=None):
        if d <= 0:
            return self.json_arg(scope)
        j = self.json_expr(scope, d - 1, pure) if self.p(0.3) else self.json_arg(scope)
        b = stored if stored is not None else ("b" if self.p(0.4) else "")
        fn = "json" + ("b" if b else "") + "_"
        v = lambda: self.json_scalar(scope, d, pure)
        k = self.r.randrange(9)
        if k == 0:
            return "%sarray(%s)" % (fn, ", ".join(v() for _ in range(self.r.randint(0, 4))))
        if k == 1:
            keys = self.r.sample(["a", "b", "c", "k", "é"], self.r.randint(0, 3))
            return "%sobject(%s)" % (fn, ", ".join("%s, %s" % (q(x), v()) for x in keys))
        if k in (2, 3):
            op = self.pick(["set", "insert", "replace", "array_insert"])
            path = q(self.pick(["$[0]", "$.c[1]", "$[#]", "$.c[#-1]"])) if op == "array_insert" else self.json_path()
            return "%s%s(%s, %s, %s)" % (fn, op, j, path, v())
        if k == 4:
            return "%sremove(%s, %s)" % (fn, j, q(self.pick(["$.a", "$.b", "$.c[0]", "$[0]", "$[#-1]", "$.a.b"])))
        if k == 5:
            return "%spatch(%s, %s)" % (fn, j, self.lit_json())
        if k == 6:
            return "%sextract(%s, %s, %s)" % (fn, j, self.json_path(), self.json_path())
        if k == 7:
            return "json%s(%s)" % ("b" if b else "", j)
        if b:
            return "jsonb(%s)" % j
        return "json_pretty(%s%s)" % (j, self.pick(["", ", '  '", ", '\t'"]).replace("\t", "-"))

    def bool_expr(self, scope, d, pure):
        return "(%s)" % self.predicate(scope, d, pure)

    def predicate(self, scope, d, pure):
        base = self.pick(scope)[1] if scope and self.p(0.75) else self.pick(["int", "text", "real", "any"])
        if base == "json":
            base = "text"
        e = lambda w=base: self.expr(scope, w, max(d - 1, 0), pure)
        col = self.column_of(scope, base) if scope else None
        left = col if col and self.p(0.7) else e()
        k = self.r.randrange(17)
        cmpop = self.pick(["=", "==", "!=", "<>", "<", "<=", ">", ">="])
        if k in (0, 1):
            coll = " COLLATE " + self.pick(COLLATIONS) if self.p(0.1) else ""
            return "%s %s %s%s" % (left, cmpop, e(), coll)
        if k == 2:
            return "%s %s %s" % (left, self.pick(["IS", "IS NOT", "IS DISTINCT FROM", "IS NOT DISTINCT FROM"]), e())
        if k == 3:
            return "%s %sBETWEEN %s AND %s" % (left, self.pick(["", "NOT "]), e(), e())
        if k == 4:
            return "%s %sIN (%s)" % (left, self.pick(["", "NOT "]),
                                     ", ".join(e() for _ in range(self.r.randint(0, 5))))
        if k == 5:
            pat = self.pick(["'a%'", "'%c'", "'_b%'", "'%é%'", "'A_C'", "'%'", "''", "'abc'", "'ab!%c' ESCAPE '!'",
                             "'%中%'", "'1%'"])
            return "%s %sLIKE %s" % (left, self.pick(["", "NOT "]), pat)
        if k == 6:
            pat = self.pick(["'a*'", "'*c'", "'?b*'", "'[a-c]*'", "'[^a]*'", "'*é*'", "'*'", "'abc'", "'[]]*'", "'1*'"])
            return "%s %sGLOB %s" % (left, self.pick(["", "NOT "]), pat)
        if k == 7:
            return "%s %s" % (left, self.pick(["IS NULL", "IS NOT NULL", "ISNULL", "NOTNULL", "NOT NULL", "IS TRUE",
                                               "IS NOT FALSE"]))
        if k in (8, 9):
            return "(%s %s %s)" % (self.bool_expr(scope, d - 1, pure) if d > 0 else left,
                                   self.pick(["AND", "OR"]),
                                   self.bool_expr(scope, d - 1, pure) if d > 0 else e("bool"))
        if k == 10:
            return "NOT (%s)" % (self.bool_expr(scope, d - 1, pure) if d > 0 else left)
        if k == 11:
            return "(%s, %s) %s (%s, %s)" % (left, e("any"), self.pick(["=", "<", "<=", ">", ">=", "<>", "IS"]),
                                            e(), e("any"))
        if k == 12:
            return "likelihood(%s %s %s, %s)" % (left, cmpop, e(), self.pick(["0.0", "0.1", "0.5", "0.9", "1.0"]))
        if k in (13, 14) and not pure and d > 0:
            sub = self.subquery(scope, base)
            if sub:
                if k == 13:
                    return "%sEXISTS (%s)" % (self.pick(["", "NOT "]), sub)
                return "%s %sIN (%s)" % (left, self.pick(["", "NOT "]), sub)
        return "%s %s %s" % (left, cmpop, e())

    def small_tables(self):
        return [t for t in self.live_tables() if t.rows <= 500]

    def live_tables(self):
        return [t for t in self.m.tables if t.schema != "aux" or self.m.aux]

    def scope_of(self, t, alias=None):
        return [("%s.%s" % (alias, c.name) if alias else c.name, c.cls) for c in t.cols]

    def subquery(self, outer, want):
        """A one-column SELECT, often correlated with the outer scope."""
        tables = self.small_tables()
        if not tables:
            return None
        t = self.pick(tables)
        a = self.new_alias()
        inner = self.scope_of(t, a)
        col = self.column_of(inner, want) or self.pick(inner)[0]
        sql = "SELECT %s FROM %s AS %s" % (col, t.ref(), a)
        # Only qualified outer names: a bare one would bind to the inner table.
        outer = [s for s in outer if "." in s[0]]
        if self.p(0.75):
            left, cls = self.pick(inner)
            matching = [s for s in outer if s[1] == cls] or outer
            right = self.pick(matching)[0] if matching and self.p(0.7) else self.lit(cls if cls != "json" else "text")
            sql += " WHERE %s %s %s" % (left, self.pick(["=", "=", "<", ">", "IS", "<>"]), right)
        return sql

    def scalar_subquery(self, outer):
        tables = self.small_tables()
        if not tables:
            return None
        t = self.pick(tables)
        a = self.new_alias()
        inner = self.scope_of(t, a)
        col = self.pick(inner)[0]
        outer = [s for s in outer if "." in s[0]]
        where = ""
        if outer and self.p(0.75):
            left, lc = self.pick(inner)
            matching = [s for s in outer if s[1] == lc] or outer
            where = " WHERE %s %s %s" % (left, self.pick(["=", "=", "<=", ">"]), self.pick(matching)[0])
        if self.p(0.6):
            agg = self.pick(["max(%s)", "min(%s)", "count(%s)", "count(*)", "total(%s)",
                             "group_concat(substr(%s,1,6), ',' ORDER BY quote(%s))"])
            return "(SELECT %s FROM %s AS %s%s)" % (agg.replace("%s", col), t.ref(), a, where)
        # (only the first row counts, also with a larger LIMIT)
        return "(SELECT %s FROM %s AS %s%s ORDER BY %s%s, quote(%s) LIMIT %s)" % (
            col, t.ref(), a, where, col, self.pick(["", " DESC"]), col,
            self.pick(["1", "1", "2", "5", "1 OFFSET 1", "2 OFFSET 2"]))

    # ------------------------------------------------------------------ queries

    def relation(self):
        """(name, [(column, cls)], rows, table or None) usable in FROM."""
        cands = [(t.ref(), [(c.name, c.cls) for c in t.cols], t.rows, t) for t in self.live_tables()]
        cands += [(v.name, v.cols, v.rows(), None) for v in self.m.views]
        return self.pick(cands)

    def source(self, cap, correlate=None):
        """One FROM term: (sql, alias, cols, table)."""
        name, cols, rows, t = self.relation()
        a = self.new_alias()
        if self.p(0.08):
            inner = self.new_alias()
            take = self.r.sample(cols, self.r.randint(1, len(cols)))
            sel = ", ".join("%s.%s" % (inner, c) for c, _ in take)
            where = " WHERE " + self.where([("%s.%s" % (inner, c), k) for c, k in cols], 1) if self.p(0.5) else ""
            return ("(SELECT %s FROM %s AS %s%s ORDER BY %s LIMIT %d) AS %s"
                    % (sel, name, inner, where, ", ".join("quote(%s.%s)" % (inner, c) for c, _ in cols),
                       min(cap, 30), a), a, take, None)
        if rows > cap:
            inner = self.new_alias()
            order = ", ".join("quote(%s.%s)" % (inner, c) for c, _ in cols)
            return "(SELECT * FROM %s AS %s ORDER BY %s LIMIT %d) AS %s" % (name, inner, order, cap, a), a, cols, None
        hint = ""
        if t is not None and self.p(0.06):
            full = [n for n, partial in t.indexes if not partial]
            hint = " INDEXED BY " + self.pick(full) if full and self.p(0.4) else " NOT INDEXED"
        return "%s AS %s%s" % (name, a, hint), a, cols, t

    def from_clause(self, most=3, single_cap=100000):
        n = min(most, self.weighted([(1, 55), (2, 33), (3, 12)]))
        cap = {1: single_cap, 2: 90, 3: 24}[n]
        sql, a, cols, t = self.source(cap)
        scope = [("%s.%s" % (a, c), k) for c, k in cols]
        seen = [(a, cols)]
        single = t if n == 1 else None
        for i in range(1, n):
            ssql, a2, cols2, _ = self.source(cap)
            jt = self.weighted([("JOIN", 30), ("INNER JOIN", 8), ("LEFT JOIN", 22), ("LEFT OUTER JOIN", 5),
                                ("RIGHT JOIN", 10), ("FULL JOIN", 8), ("FULL OUTER JOIN", 3), ("CROSS JOIN", 5),
                                (",", 6)])
            right = [("%s.%s" % (a2, c), k) for c, k in cols2]
            common = [c for c, _ in cols2 if i == 1 and any(c == c1 for c1, _ in seen[0][1])]
            x = self.r.random()
            if jt == ",":
                sql += ", " + ssql
            elif common and x < 0.22:
                sql += " %s %s USING (%s)" % (jt.replace("CROSS JOIN", "JOIN"), ssql,
                                              ", ".join(self.r.sample(common, self.r.randint(1, min(2, len(common))))))
            elif i == 1 and x < 0.32:
                sql += " NATURAL %s %s" % (jt.replace("CROSS JOIN", "JOIN"), ssql)
            else:
                on = ""
                if jt != "CROSS JOIN" or self.p(0.4):
                    l, lk = self.pick(scope)
                    match = [s for s in right if s[1] == lk] or right
                    on = " ON %s %s %s" % (l, self.pick(["=", "=", "=", "<", ">=", "IS", "<>"]), self.pick(match)[0])
                    if self.p(0.2):
                        on += " %s %s" % (self.pick(["AND", "OR"]), self.bool_expr(scope + right, 1, True))
                sql += " %s %s%s" % (jt, ssql, on)
            scope = scope + right
            seen.append((a2, cols2))
        return sql, scope, single

    def where(self, scope, d=2, table=None):
        if scope and self.p(0.65):
            conds = []
            for _ in range(self.weighted([(1, 6), (2, 3), (3, 1)])):
                c, k = self.pick(scope)
                kind = k if k not in ("json", "bool") else "int"
                x = self.r.randrange(8)
                lit = self.lit(kind, strict=True) if kind != "any" else self.lit("any")
                if x < 4:
                    conds.append("%s %s %s" % (c, self.pick(["=", "<", "<=", ">", ">=", "<>"]), lit))
                elif x == 4:
                    conds.append("%s IN (%s, %s, %s)" % (c, lit, self.lit(kind, strict=True), self.lit_int()))
                elif x == 5:
                    conds.append("%s BETWEEN %s AND %s" % (c, self.lit_int(), self.lit_int()))
                elif x == 6:
                    conds.append("%s IS %sNULL" % (c, self.pick(["", "NOT "])))
                else:
                    conds.append(self.bool_expr(scope, d, False))
            res = conds[0]
            for c in conds[1:]:
                res += " %s %s" % (self.pick(["AND", "AND", "OR"]), c)
            return res
        return self.bool_expr(scope, d, False)

    def hinted_where(self, scope, table):
        """A WHERE clause that an expression index or partial index can serve."""
        if table is not None and table.hints and self.p(0.45):
            kind, text = self.pick(table.hints)
            if kind == "expr":
                cond = "%s %s %s" % (text, self.pick(["=", ">", "<", ">="]), self.pick([self.lit_int(), self.lit_text()]))
            else:
                cond = "(%s)" % text
            if self.p(0.3):
                cond += " AND " + self.where(scope, 1)
            return cond
        return self.where(scope)

    def ordered(self, inner, n, limit=True):
        """Wrap a query whose columns are r1..rn so that the row order is fixed."""
        terms = []
        for i in self.r.sample(range(1, n + 1), n):
            t = str(i)
            if self.p(0.25):
                t += self.pick([" DESC", " ASC", " COLLATE nocase", " COLLATE rtrim DESC"])
            if self.p(0.12):
                t += self.pick([" NULLS FIRST", " NULLS LAST"])
            terms.append(t)
        terms += ["quote(r%d)" % (i + 1) for i in range(n)]
        sql = "SELECT * FROM (%s) ORDER BY %s" % (inner, ", ".join(terms))
        if limit:
            sql += self.limit()
        return sql

    def limit(self):
        x = self.r.random()
        if x < 0.55:
            return " LIMIT 60"
        if x < 0.8:
            return " LIMIT %d OFFSET %d" % (self.r.randint(0, 40), self.r.randint(0, 10))
        if x < 0.85:
            return " LIMIT -1 OFFSET %d" % self.r.randint(0, 5)
        return " LIMIT %d, %d" % (self.r.randint(0, 5), self.r.randint(1, 30))

    def result_exprs(self, scope, n):
        res = []
        for i in range(n):
            x = self.r.random()
            if x < 0.45 and scope:
                e = self.pick(scope)[0]
            elif x < 0.53:
                e = self.scalar_subquery(scope) or self.expr(scope, "any")
            else:
                e = self.expr(scope, "any", self.pick([1, 2, 2, 3]))
            res.append("%s AS r%d" % (e, i + 1))
        return res

    def simple_select(self):
        frm, scope, single = self.from_clause()
        bare = scope
        if single is not None:
            bare = self.scope_of(single)
        n = self.r.randint(1, 5)
        cols = self.result_exprs(scope, n)
        where = ""
        if self.p(0.7):
            if single is not None and single.hints and self.p(0.5):
                where = " WHERE " + self.hinted_where(bare, single)
            else:
                where = " WHERE " + self.where(scope)
        distinct = "DISTINCT " if self.p(0.12) else ""
        sql = "SELECT %s%s FROM %s%s" % (distinct, ", ".join(cols), frm, where)
        if distinct or self.p(0.3):
            return self.ordered(sql, n), n
        terms = []
        for _ in range(self.r.randint(0, 2)):
            c = self.pick(scope)[0]
            terms.append(c + self.pick(["", "", " DESC", " ASC NULLS LAST", " DESC NULLS FIRST", " COLLATE nocase"]))
        terms += ["quote(r%d)" % (i + 1) for i in range(n)]
        return sql + " ORDER BY " + ", ".join(terms) + self.limit(), n

    def aggregate(self, scope, over=None):
        col, cls = self.pick(scope)
        num = self.column_of(scope, "num") or col
        flt = " FILTER (WHERE %s)" % self.where(scope, 1) if self.p(0.18) else ""
        order = ""
        if over is None and self.p(0.25):
            o, _ = self.pick(scope)
            order = " ORDER BY %s%s, quote(%s)" % (o, self.pick(["", " DESC"]), col)
        distinct = "DISTINCT " if over is None and self.p(0.15) else ""
        short = "substr(%s,1,8)" % col
        jsonable = [s for s in scope if s[1] in ("int", "real", "text", "json")]
        jc = "1"
        if jsonable:
            jc, jk = self.pick(jsonable)
            if jk == "text":
                jc = "substr(%s,1,20)" % jc
        if over is None and self.p(0.3) and (order or distinct):
            order = " ORDER BY quote(%s)" % col
        k = self.r.randrange(11)
        if k == 0:
            return "count(*)%s" % flt
        if k == 1:
            return "count(%s%s%s)%s" % (distinct, col, order, flt)
        if k == 2:
            return "%s(%s%s%s)%s" % (self.pick(["min", "max"]), distinct, col, order, flt)
        if k in (3, 4):
            return "%s(%s%s%s)%s" % (self.pick(["sum", "total", "avg"]), distinct, num, order, flt)
        if k == 5:
            if distinct:
                return "group_concat(DISTINCT %s)%s" % (short, flt)
            return "group_concat(%s, %s%s)%s" % (short, self.pick(["','", "''", "'; '"]), order, flt)
        if k == 6:
            return "string_agg(%s, ','%s)%s" % (short, order, flt)
        if k == 7:
            return "%s(%s%s)%s" % (self.pick(["json_group_array", "json_group_array", "jsonb_group_array"]), jc, order, flt)
        if k == 8:
            return "%s(%s, %s)%s" % (self.pick(["json_group_object", "jsonb_group_object"]), short, jc, flt)
        if k == 9:
            return "sum(%s %s %s)%s" % (num, self.pick(["+", "*", "-"]), self.pick(["1", "0.5", "2"]), flt)
        return "count(%s)%s" % (col, flt)

    def aggregate_select(self):
        frm, scope, single = self.from_clause(2)
        groups = []
        if self.p(0.75):
            for _ in range(self.r.randint(1, 2)):
                c, k = self.pick(scope)
                if self.p(0.2):
                    c = self.expr(scope, "int", 1)
                    c = "(%s) %% 4" % c
                groups.append(c)
        cols = list(groups)
        for _ in range(self.r.randint(1, 4)):
            a = self.aggregate(scope)
            if a.startswith("jsonb_"):
                a = "json(%s)" % a
            cols.append(a)
        if self.p(0.1):
            cols.append(self.pick(scope)[0])  # a bare column
        named = ["%s AS r%d" % (c, i + 1) for i, c in enumerate(cols)]
        sql = "SELECT %s FROM %s" % (", ".join(named), frm)
        if self.p(0.45):
            sql += " WHERE " + (self.hinted_where(self.scope_of(single), single) if single else self.where(scope))
        if groups:
            sql += " GROUP BY " + ", ".join(groups)
            if self.p(0.3):
                sql += " HAVING %s %s %s" % (self.pick(["count(*)", "max(%s)" % self.pick(scope)[0],
                                                       "count(DISTINCT %s)" % self.pick(scope)[0]]),
                                             self.pick([">", ">=", "<", "<>"]), self.r.randint(0, 4))
        return self.ordered(sql, len(cols)), len(cols)

    def frame(self, has_single_order):
        unit = self.pick(["ROWS", "RANGE", "GROUPS"])
        offsets = unit != "RANGE" or has_single_order

        def off():
            if unit == "RANGE" and self.p(0.4):
                return self.pick(["0", "0.5", "1.5", "10", "1000000", "9223372036854775807", "1e300"])
            return self.pick(["0", "1", "2", "3", "5", "100"])

        order = ["UNBOUNDED PRECEDING", "P", "CURRENT ROW", "F", "UNBOUNDED FOLLOWING"]
        allowed = [0, 1, 2, 3, 4] if offsets else [0, 2, 4]

        def text(i):
            if order[i] == "P":
                return off() + " PRECEDING"
            if order[i] == "F":
                return off() + " FOLLOWING"
            return order[i]

        if self.p(0.15):
            spec = "%s %s" % (unit, text(self.pick([i for i in allowed if i <= 2])))
        else:
            s = self.pick([i for i in allowed if i <= 3])
            e = self.pick([i for i in allowed if i >= max(s, 1)])
            spec = "%s BETWEEN %s AND %s" % (unit, text(s), text(e))
        if self.p(0.35):
            spec += " EXCLUDE " + self.pick(["NO OTHERS", "CURRENT ROW", "GROUP", "TIES"])
        return spec

    def window_spec(self, scope):
        parts = []
        if self.p(0.45):
            parts.append("PARTITION BY " + ", ".join(self.pick(scope)[0] for _ in range(self.r.randint(1, 2))))
        norder = self.weighted([(0, 2), (1, 5), (2, 2)])
        if norder:
            terms = []
            for i in range(norder):
                num = self.column_of(scope, "num")
                c = num if num and self.p(0.6) else self.pick(scope)[0]
                terms.append(c + self.pick(["", "", " DESC", " NULLS LAST", " DESC NULLS FIRST", " COLLATE nocase"]))
            parts.append("ORDER BY " + ", ".join(terms))
        if self.p(0.7):
            parts.append(self.frame(norder == 1))
        return " ".join(parts)

    def window_func(self, scope, over):
        c = self.pick(scope)[0]
        k = self.r.randrange(12)
        if k == 0:
            f = self.pick(["row_number()", "rank()", "dense_rank()", "percent_rank()", "cume_dist()"])
        elif k == 1:
            f = "ntile(%d)" % self.pick([1, 2, 3, 4, 7, 100])
        elif k == 2:
            f = "%s(%s)" % (self.pick(["lag", "lead"]), c)
        elif k == 3:
            f = "%s(%s, %d, %s)" % (self.pick(["lag", "lead"]), c, self.r.randint(0, 3), self.pick(["-1", "'x'", "NULL", c]))
        elif k == 4:
            f = "%s(%s)" % (self.pick(["first_value", "last_value"]), c)
        elif k == 5:
            f = "nth_value(%s, %d)" % (c, self.pick([1, 2, 3, 5]))
        else:
            f = self.aggregate(scope, over=over)
            if f.startswith("jsonb_"):
                return "json(%s OVER %s)" % (f, over)
        return "%s OVER %s" % (f, over)

    def window_select(self):
        # Some frames are quadratic in the number of rows.
        frm, scope, single = self.from_clause(2, 400)
        cols = [self.pick(scope)[0] for _ in range(self.r.randint(1, 2))]
        named = self.p(0.3)
        base = self.window_spec(scope) if named else None
        for _ in range(self.r.randint(1, 3)):
            if named and self.p(0.7):
                over = "w" if self.p(0.7) or "ROWS" in base or "RANGE" in base or "GROUPS" in base else \
                    "(w %s)" % self.frame(False)
            else:
                over = "(%s)" % self.window_spec(scope)
            cols.append(self.window_func(scope, over))
        sql = "SELECT %s FROM %s" % (", ".join("%s AS r%d" % (c, i + 1) for i, c in enumerate(cols)), frm)
        if self.p(0.3):
            sql += " WHERE " + self.where(scope)
        if named:
            sql += " WINDOW w AS (%s)" % base
        return self.ordered(sql, len(cols)), len(cols)

    def core_select(self, n):
        if self.p(0.15):
            return "VALUES " + ", ".join("(%s)" % ", ".join(self.lit("any") for _ in range(n))
                                         for _ in range(self.r.randint(1, 4))), False
        frm, scope, _ = self.from_clause(2)
        cols = []
        for i in range(n):
            e = self.pick(scope)[0] if self.p(0.7) else self.expr(scope, "any", 1)
            cols.append("%s AS r%d" % (e, i + 1))
        sql = "SELECT %s%s FROM %s" % ("DISTINCT " if self.p(0.1) else "", ", ".join(cols), frm)
        if self.p(0.6):
            sql += " WHERE " + self.where(scope, 1)
        return sql, True

    def compound_select(self):
        n = self.r.randint(1, 3)
        first, ok = self.core_select(n)
        while not ok:
            first, ok = self.core_select(n)
        sql = first
        for _ in range(self.weighted([(1, 7), (2, 2), (3, 1)])):
            sql += " %s %s" % (self.pick(["UNION", "UNION ALL", "INTERSECT", "EXCEPT"]), self.core_select(n)[0])
        if self.p(0.35):
            tail = " ORDER BY " + ", ".join("%d%s" % (i + 1, self.pick(["", " DESC", " COLLATE nocase"]))
                                            for i in range(n))
            if self.p(0.6):
                tail += " LIMIT %d" % self.r.randint(1, 40)
            sql += tail
        return self.ordered(sql, n), n

    def recursive_cte(self):
        k = self.r.randrange(6)
        top = self.r.randint(1, 40)
        if k == 0:
            body = ("WITH RECURSIVE c(n, s) AS (SELECT 1, %s UNION ALL SELECT n+1, substr(s || char(97+n%%26),1,30) "
                    "FROM c WHERE n < %d) " % (self.lit_text(), top))
        elif k == 1:
            body = ("WITH RECURSIVE c(n, s) AS (SELECT %d, 0 UNION SELECT (n*%d+%d) %% %d, 0 FROM c LIMIT %d) "
                    % (self.r.randint(0, 9), self.r.randint(2, 9), self.r.randint(0, 9), self.pick([7, 31, 101]), top))
        elif k == 2:
            body = ("WITH RECURSIVE c(n, s) AS (SELECT 1, '1' UNION ALL SELECT n+1, n+1 FROM c WHERE n < %d "
                    "UNION ALL SELECT n*2, 'd' FROM c WHERE n < %d ORDER BY %s LIMIT %d) "
                    % (self.pick([4, 6, 8]), self.pick([3, 5]), self.pick(["1", "1 DESC", "2, 1", "2 DESC, 1 DESC"]),
                       self.pick([20, 60])))
        elif k == 3:
            step = self.pick(["0.1", "0.3", "1.5", "1e15", "-2.5"])
            body = ("WITH RECURSIVE c(n, s) AS (SELECT %s, 1 UNION ALL SELECT n + %s, s * 3 FROM c LIMIT %d) "
                    % (self.lit_real(), step, top))
        elif k == 4:
            body = ("WITH RECURSIVE c(n, s) AS (SELECT 0, 1 UNION ALL SELECT s, n+s FROM c LIMIT %d) " % self.r.randint(1, 100))
        else:
            trees = [(t, c) for t in self.small_tables() for c in t.cols if c.fk and c.fk[0] is t]
            if trees:
                t, c = self.pick(trees)
                pk = c.fk[1]
                body = ("WITH RECURSIVE c(n, s) AS (SELECT %s, 0 FROM %s WHERE %s IS NULL UNION ALL SELECT t.%s, s+1 "
                        "FROM %s AS t JOIN c ON t.%s = c.n WHERE s < 8 ORDER BY %s LIMIT 200) "
                        % (pk, t.ref(), c.name, pk, t.ref(), c.name, self.pick(["2, 1", "2 DESC, 1", "1"])))
            else:
                body = ("WITH RECURSIVE c(n, s) AS MATERIALIZED (SELECT 1, 'a' UNION ALL SELECT n+1, s FROM c "
                        "WHERE n < %d) " % top)
        sel = self.pick([
            "SELECT n AS r1, s AS r2 FROM c",
            "SELECT count(*) AS r1, total(n) AS r2 FROM c",
            "SELECT n % 5 AS r1, group_concat(s, '' ORDER BY n, s) AS r2 FROM c GROUP BY 1",
            "SELECT n AS r1, sum(n) OVER (ORDER BY n %s) AS r2 FROM c" % self.frame(True),
            "SELECT a.n AS r1, b.s AS r2 FROM c AS a LEFT JOIN c AS b ON a.n = b.n + 1",
        ])
        return body + self.ordered(sel, 2), 2

    def cte_select(self):
        if self.p(0.45):
            return self.recursive_cte()
        inner, n = self.core_select(2)
        while not n:
            inner, n = self.core_select(2)
        hint = self.pick(["", "", "MATERIALIZED ", "NOT MATERIALIZED "])
        scope = [("r1", "any"), ("r2", "any")]
        sel = self.pick([
            "SELECT r1, r2 FROM w1",
            "SELECT r1, r2 FROM w1 WHERE %s" % self.where(scope, 1),
            "SELECT a.r1 AS r1, b.r2 AS r2 FROM (SELECT * FROM w1 ORDER BY quote(r1), quote(r2) LIMIT 30) AS a "
            "%sJOIN (SELECT * FROM w1 ORDER BY quote(r2), quote(r1) LIMIT 30) AS b ON a.r1 = b.r1"
            % self.pick(["", "LEFT ", "FULL ", "RIGHT "]),
            "SELECT r1, count(*) AS r2 FROM w1 GROUP BY r1",
            "SELECT r1, r2 FROM w1 WHERE r1 IN (SELECT r2 FROM w1)",
        ])
        sql = "WITH w1 AS %s(%s) " % (hint, inner)
        if self.p(0.25):
            sql = "WITH w0(z1, z2) AS (%s), w1(r1, r2) AS %s(SELECT z1, z2 FROM w0) " % (inner, hint)
        return sql + self.ordered(sel, 2), 2

    def json_select(self):
        fn = self.pick(["json_each", "json_each", "json_tree", "json_tree", "jsonb_each", "jsonb_tree"])
        root = ""
        if self.p(0.2):
            root = ", " + q(self.pick(["$.a", "$.c", "$.b", "$[0]", "$.zz"]))
        cols = "j.key AS r1, j.value AS r2, j.type AS r3, j.atom AS r4, j.fullkey AS r5, j.path AS r6"
        if self.p(0.2):
            cols = cols.replace("j.path AS r6", "j.id - j.parent AS r6")
        tables = [(t, c) for t in self.small_tables() for c in t.cols if c.cls == "json"]
        if tables and self.p(0.6):
            t, c = self.pick(tables)
            sql = "SELECT %s FROM (SELECT * FROM %s AS q0 ORDER BY quote(q0.%s) LIMIT 15) AS s, %s(s.%s%s) AS j" % (
                cols, t.ref(), c.name, fn, c.name, root)
        else:
            sql = "SELECT %s FROM %s(%s%s) AS j" % (cols, fn, self.lit_json(), root)
        if self.p(0.3):
            sql += " WHERE j.type %s 'integer'" % self.pick(["=", "<>"])
        return self.ordered(sql, 6), 6

    def rowid_select(self):
        tables = [t for t in self.live_tables() if not t.without_rowid]
        if not tables:
            return self.simple_select()
        t = self.pick(tables)
        rid = self.pick(["rowid", "_rowid_", "oid"])
        where = "%s %s %d" % (rid, self.pick(["=", "<", ">", "<=", ">="]), self.r.randint(-1, 60))
        if self.p(0.3):
            where = "%s IN (%d, %d, %d)" % (rid, self.r.randint(0, 40), self.r.randint(0, 40), self.r.randint(0, 40))
        c = self.pick(t.cols).name
        return ("SELECT %s, %s FROM %s WHERE %s ORDER BY %s%s LIMIT 40"
                % (rid, c, t.ref(), where, rid, self.pick(["", " DESC"]))), 2

    def query_sql(self):
        kind = self.weighted([(self.simple_select, 36), (self.aggregate_select, 17), (self.window_select, 16),
                              (self.compound_select, 9), (self.cte_select, 10), (self.json_select, 5),
                              (self.rowid_select, 4)])
        return kind()[0]

    def query(self):
        self.emit(self.query_sql())

    def expr_query(self):
        """Expressions over constants only."""
        cols = [self.expr([], self.pick(["any", "int", "real", "text", "bool", "json", "blob"]), 3)
                for _ in range(self.r.randint(1, 4))]
        if self.p(0.3):
            cols.append("typeof(%s)" % cols[0])
        self.emit("SELECT " + ", ".join(cols))

    # ------------------------------------------------------------------- schema

    def default_lit(self, col, strict):
        cls = col.cls
        if cls == "json":
            return "(jsonb('{\"a\":1}'))" if col.storage() == "jsonb" else "'{\"a\":[1,2]}'"
        if cls == "int":
            return self.pick(["0", "7", "-1", "9223372036854775807", "TRUE"])
        if cls == "real":
            return self.pick(["0.5", "-1.5", "1e10", "3"])
        if cls == "text":
            return self.pick(["''", "'dflt'", "'é'", "'A '"])
        if cls == "blob":
            return self.pick(["x'00ff'", "x''"])
        return self.pick(["0", "'d'", "1.5", "NULL", "x'01'"])

    def check_for(self, col):
        n = col.name
        if col.cls in ("int", "num"):
            return self.pick(["%s IS NULL OR %s > -1000000000000000000" % (n, n), "%s IS NOT -2147483648" % n,
                              "typeof(%s) <> 'blob'" % n])
        if col.cls == "real":
            return "%s IS NOT -9e999" % n
        if col.cls == "text":
            return self.pick(["length(%s) <= 500" % n, "%s IS NOT 'forbidden'" % n, "%s NOT GLOB '*forbidden*'" % n])
        if col.cls == "json":
            return "%s IS NULL OR json_valid(%s, 6)" % (n, n)
        return "coalesce(length(%s), 0) < 5000" % n

    def fk_parents(self):
        res = []
        for t in self.m.tables:
            if t.schema != "main" or t.log:
                continue
            for key in t.keys:
                if len(key) == 1 and t.col(key[0]).cls == "int":
                    res.append((t, key[0]))
        return res

    def constraint_conflict(self):
        if not self.p(0.1):
            return ""
        act = self.weighted([("REPLACE", 4), ("IGNORE", 4), ("ABORT", 2), ("FAIL", 2), ("ROLLBACK", 1)])
        if act == "ROLLBACK":
            self.m.may_rollback = True
        return " ON CONFLICT " + act

    def new_column(self, t, name, cls=None):
        if cls is None:
            cls = self.weighted([("int", 26), ("text", 26), ("real", 12), ("any", 14), ("blob", 6),
                                 ("num", 7), ("json", 9)])
        decl = self.pick(STRICT_DECLS[cls] if t.strict else PLAIN_DECLS[cls])
        return Col(name, cls, decl)

    def create_table(self, schema="main"):
        r = self.r
        t = Table(self.name({"main": "t", "aux": "u", "temp": "tt"}[schema]), schema)
        t.strict = self.p(0.2)
        kind = self.weighted([("ipk", 42), ("plain", 20), ("wr", 24), ("wrc", 9), ("pk", 5)])
        t.without_rowid = kind in ("wr", "wrc")
        names = r.sample(COL_NAMES, r.randint(2, 6))
        defs, table_cons = [], []
        if kind == "ipk":
            c = Col("id", "int", "INTEGER")
            c.pk, t.ipk, t.pk = True, "id", ["id"]
            auto = " AUTOINCREMENT" if self.p(0.15) else ""
            conf = self.constraint_conflict()
            defs.append("id INTEGER PRIMARY KEY%s%s" % (conf, auto))
            t.cols.append(c)
            t.keys.append(["id"])
        elif kind in ("wr", "pk"):
            cls = self.weighted([("int", 6), ("text", 3), ("real", 1), ("blob", 1), ("any", 1)])
            c = self.new_column(t, "id", cls)
            c.pk, t.pk = True, ["id"]
            c.notnull = t.without_rowid
            if cls == "text" and self.p(0.4):
                c.coll = self.pick(COLLATIONS)
            order = " DESC" if self.p(0.2) else ""
            if kind == "pk" and c.decl == "INTEGER" and not order:
                t.ipk = "id"
            defs.append("id %s%s PRIMARY KEY%s%s" % (c.decl, " COLLATE " + c.coll if c.coll else "", order,
                                                     self.constraint_conflict()))
            t.cols.append(c)
            t.keys.append(["id"])
        elif kind == "wrc":
            for nm, cls in (("k1", "int"), ("k2", self.pick(["text", "int", "any"]))):
                c = self.new_column(t, nm, cls)
                c.pk, c.notnull = True, True
                if cls == "text" and self.p(0.4):
                    c.coll = self.pick(COLLATIONS)
                t.cols.append(c)
                defs.append("%s %s%s" % (nm, c.decl, " COLLATE " + c.coll if c.coll else ""))
            t.pk = ["k1", "k2"]
            t.keys.append(["k1", "k2"])
            table_cons.append("PRIMARY KEY(k1%s, k2%s)%s" % (self.pick(["", " DESC"]), self.pick(["", " DESC"]),
                                                             self.constraint_conflict()))
        for nm in names:
            c = self.new_column(t, nm)
            d = "%s %s" % (nm, c.decl) if c.decl else nm
            if c.cls in ("text", "any") and self.p(0.25):
                c.coll = self.pick(COLLATIONS)
                d += " COLLATE " + c.coll
            plain = [x for x in t.cols if not x.gen and x.cls != "json"]
            if plain and c.cls != "json" and self.p(0.13):
                c.gen = True
                scope = [(x.name, x.cls) for x in plain]
                ex = self.expr(scope, c.cls if c.cls != "num" else "any", 2, pure=True)
                if t.strict and c.cls in CAST_OF:
                    ex = "CAST(%s AS %s)" % (ex, CAST_OF[c.cls])
                d += " %sAS (%s)%s" % (self.pick(["", "GENERATED ALWAYS "]), ex, self.pick(["", " VIRTUAL", " STORED"]))
                if self.p(0.1) and not t.without_rowid:
                    d += " CHECK (%s)" % self.check_for(c)
            else:
                if self.p(0.14):
                    c.notnull = True
                    d += " NOT NULL" + self.constraint_conflict()
                if self.p(0.3 if c.notnull else 0.14):
                    c.default = True
                    d += " DEFAULT %s" % self.default_lit(c, t.strict)
                if c.cls in ("int", "text", "real", "any") and self.p(0.08):
                    c.unique = True
                    d += " UNIQUE" + self.constraint_conflict()
                    t.keys.append([nm])
                if self.p(0.09):
                    d += " CHECK (%s)" % self.check_for(c)
            t.cols.append(c)
            defs.append(d)
        parents = self.fk_parents() if schema == "main" else []
        if t.ipk and self.p(0.2) and schema == "main":
            parents = [(t, t.ipk)] * max(1, len(parents)) + parents
        if parents and self.p(0.4):
            parent, pcol = self.pick(parents)
            c = Col("pid", "int", "INTEGER")
            c.fk = (parent, pcol)
            act = [("CASCADE", 5), ("SET NULL", 3), ("SET DEFAULT", 1), ("NO ACTION", 1), ("RESTRICT", 1), ("", 2)]
            d = "pid INTEGER REFERENCES %s(%s)" % (parent.name, pcol)
            for ev in ("DELETE", "UPDATE"):
                a = self.weighted(act)
                if a:
                    d += " ON %s %s" % (ev, a)
            if self.p(0.2):
                d += " DEFERRABLE INITIALLY DEFERRED"
                c.deferred = True
            t.cols.append(c)
            defs.append(d)
        stored = [c for c in t.cols if not c.gen and not c.pk]
        if not [c for c in t.cols if not c.gen]:
            c = self.new_column(t, "base", "int")
            t.cols.append(c)
            defs.append("base " + c.decl)
            stored = [c]
        uniq_ok = [c for c in stored if c.cls in ("int", "text", "real") and not c.fk]
        if len(uniq_ok) >= 2 and self.p(0.12):
            pair = r.sample(uniq_ok, 2)
            table_cons.append("UNIQUE(%s, %s)%s" % (pair[0].name, pair[1].name, self.constraint_conflict()))
            t.keys.append([pair[0].name, pair[1].name])
        if stored and self.p(0.1):
            table_cons.append("CHECK (coalesce(length(%s), 0) + coalesce(length(%s), 0) < 4000)"
                              % (self.pick(stored).name, self.pick(stored).name))
        opts = []
        if t.without_rowid:
            opts.append("WITHOUT ROWID")
        if t.strict:
            opts.append("STRICT")
        temp = "TEMP " if schema == "temp" else ""
        ifn = "IF NOT EXISTS " if self.p(0.05) else ""
        full = "aux." + t.name if schema == "aux" else t.name
        self.emit("CREATE %sTABLE %s%s(%s) %s" % (temp, ifn, full, ", ".join(defs + table_cons), ", ".join(opts)))
        self.m.tables.append(t)
        return t

    def create_log_table(self):
        t = Table("lg")
        t.log = True
        for nm, cls, decl in (("id", "int", "INTEGER"), ("op", "text", "TEXT"), ("a", "any", ""), ("b", "any", "")):
            t.cols.append(Col(nm, cls, decl))
        t.ipk, t.pk, t.keys = "id", ["id"], [["id"]]
        t.cols[0].pk = True
        t.rows = 600
        self.emit("CREATE TABLE lg(id INTEGER PRIMARY KEY, op TEXT, a, b)")
        self.m.tables.append(t)

    def index_expr(self, t):
        cols = t.cols
        c = self.pick(cols)
        scope = [(x.name, x.cls) for x in cols if x.cls != "json"] or [(c.name, c.cls)]
        k = self.r.randrange(7)
        n = c.name
        if c.cls == "json":
            return "(%s ->> '$.a')" % n
        if k == 0:
            return "lower(%s)" % n
        if k == 1:
            return "length(%s)" % n
        if k == 2:
            return "substr(%s, 2, 3)" % n
        if k == 3:
            return "(%s + %d)" % (n, self.r.randint(1, 5))
        if k == 4:
            return "coalesce(%s, %s)" % (n, self.pick(scope)[0])
        if k == 5:
            return "typeof(%s)" % n
        ex = self.expr(scope, "any", 2, pure=True)
        # The expression must name a column.
        return "%s || %s" % (n, "(%s)" % ex) if self.p(0.5) else "iif(%s IS NULL, 0, %s)" % (n, ex)

    def create_index(self, t=None):
        if t is None:
            cands = [x for x in self.live_tables() if not x.log or self.p(0.3)]
            if not cands:
                return
            t = self.pick(cands)
        name = self.name("i")
        items, hints = [], []
        for _ in range(self.weighted([(1, 6), (2, 3), (3, 1)])):
            if self.p(0.28):
                ex = self.index_expr(t)
                items.append(ex)
                hints.append(("expr", ex))
            else:
                items.append(self.pick(t.cols).name)
            if self.p(0.15):
                items[-1] += " COLLATE " + self.pick(COLLATIONS)
            if self.p(0.2):
                items[-1] += " DESC"
        unique = ""
        if t.pk and self.p(0.15):
            unique = "UNIQUE "
            items += [p for p in t.pk if p not in items]
        where = ""
        partial = self.p(0.22)
        if partial:
            c = self.pick(t.cols)
            n = c.name
            cond = self.pick(["%s IS NOT NULL" % n, "%s > %d" % (n, self.r.randint(-5, 50)),
                              "%s = %s" % (n, self.pick(["1", "'a'", "'abc'"])), "%s < 'm'" % n,
                              "%s IS NULL" % n, "%s IN (1, 2, 3)" % n])
            if self.p(0.2):
                cond = self.bool_expr([(x.name, x.cls) for x in t.cols if x.cls != "json"] or [(n, c.cls)], 1, True)
                cond = "%s IS NOT NULL AND (%s)" % (n, cond)
            where = " WHERE " + cond
            hints.append(("where", cond))
        full = "aux." + name if t.schema == "aux" else name
        self.emit("CREATE %sINDEX %s ON %s(%s)%s" % (unique, full, t.name, ", ".join(items), where))
        t.indexes.append((name, partial))
        t.hints += hints

    def create_view(self, temp=False):
        tables = [t for t in self.m.tables if t.schema == "main" or (temp and t.schema == "temp")]
        if not tables:
            return
        name = self.name("vw")
        t = self.pick(tables)
        a = self.new_alias()
        deps = [t]
        scope = self.scope_of(t, a)
        take = self.r.sample(t.cols, self.r.randint(1, len(t.cols)))
        k = self.r.randrange(10)
        writable = False
        if k < 4:
            cols = [(c.name, c.cls) for c in take]
            sel = ", ".join("%s.%s AS %s" % (a, c.name, c.name) for c in take)
            sql = "SELECT %s FROM %s AS %s" % (sel, t.name, a)
            if self.p(0.5):
                sql += " WHERE " + self.bool_expr(scope, 2, True)
            writable = True
        elif k < 6 and not t.log:
            u = self.pick([x for x in tables if not x.log])
            b = self.new_alias()
            deps.append(u)
            c2 = self.pick(u.cols)
            match = [c for c in t.cols if c.cls == c2.cls] or t.cols
            cols = [("v1", take[0].cls), ("v2", c2.cls)]
            sql = "SELECT %s.%s AS v1, %s.%s AS v2 FROM %s AS %s %sJOIN %s AS %s ON %s.%s = %s.%s" % (
                a, take[0].name, b, c2.name, t.name, a, self.pick(["", "LEFT ", "LEFT ", "RIGHT ", "FULL "]),
                u.name, b, a, self.pick(match).name, b, c2.name)
        elif k < 8:
            g = take[0]
            o = self.pick(t.cols)
            cols = [("g", g.cls), ("n", "int"), ("m", o.cls if o.cls != "json" else "text")]
            sql = "SELECT %s.%s AS g, count(*) AS n, max(%s.%s) AS m FROM %s AS %s GROUP BY 1" % (
                a, g.name, a, o.name, t.name, a)
        elif k == 8:
            u = self.pick(tables)
            b = self.new_alias()
            deps.append(u)
            c2 = self.pick(u.cols)
            cols = [("v1", "any")]
            sql = "SELECT %s.%s AS v1 FROM %s AS %s %s SELECT %s.%s FROM %s AS %s" % (
                a, take[0].name, t.name, a, self.pick(["UNION", "UNION ALL", "EXCEPT", "INTERSECT"]), b, c2.name, u.name, b)
        else:
            o = self.pick(t.cols)
            cols = [("v1", take[0].cls), ("rn", "int")]
            sql = "SELECT %s.%s AS v1, row_number() OVER (ORDER BY quote(%s.%s), quote(%s.%s)) AS rn FROM %s AS %s" % (
                a, take[0].name, a, o.name, a, take[0].name, t.name, a)
        names = [c[0] for c in cols]
        if len(names) != len({n.lower() for n in names}):
            return
        self.emit("CREATE %sVIEW %s AS %s" % ("TEMP " if temp else "", name, sql))
        v = View(name, cols, deps, temp)
        v.writable = writable
        v.join = 4 <= k < 6 and not t.log
        self.m.views.append(v)

    def create_trigger(self):
        lg = next((t for t in self.m.tables if t.log), None)
        if lg is None:
            return
        temp = self.p(0.1)
        head = "CREATE %sTRIGGER " % ("TEMP " if temp else "")
        views = [v for v in self.m.views if v.writable]
        if views and self.p(0.18):
            v = self.pick(views)
            name = self.name("tr")
            ev = self.pick(["INSERT", "UPDATE", "DELETE"])
            ref = "OLD" if ev == "DELETE" else "NEW"
            c = v.cols[0][0]
            self.emit("%s%s INSTEAD OF %s ON %s BEGIN INSERT INTO lg(op, a, b) VALUES(%s, %s.%s, %s.%s); END"
                      % (head, name, ev, v.name, q(ev.lower()), ref, c, ref, v.cols[-1][0]))
            self.m.triggers.append(Trigger(name, v, [lg], temp or v.temp, ev))
            return
        tables = [t for t in self.m.tables if t.schema == "main" and not t.log]
        if not tables:
            return
        t = self.pick(tables)
        name = self.name("tr")
        plain = [c for c in t.cols if not c.gen]
        free = [c for c in plain if not c.pk and not c.unique and not c.fk]
        key = t.pk[0] if t.pk else "rowid"
        # The row that fired the trigger, and no other one.
        same_row = " AND ".join("%s IS NEW.%s" % (k, k) for k in (t.pk if t.without_rowid else ["rowid"]))
        c1, c2 = self.pick(t.cols), self.pick(t.cols)
        ev = self.pick(["INSERT", "UPDATE", "DELETE"])
        ref = "OLD" if ev == "DELETE" else "NEW"
        newscope = [("%s.%s" % (ref, c.name), c.cls) for c in t.cols]
        when = " WHEN " + self.bool_expr(newscope, 1, True) if self.p(0.25) else ""
        k = self.r.randrange(10)
        deps = [lg]
        timing = self.pick(["AFTER", "AFTER", "BEFORE", ""])
        counters = [c for c in free if c.cls in ("int", "num")]
        recursive = k in (7, 8) and bool(counters) and not any(g.table is t and g.recursive
                                                               for g in self.m.triggers)
        # With recursive_triggers on, two triggers that update in answer to an update
        # would double the work at every level.  So: only one kind of trigger updates
        # after an UPDATE (the counting one, once per table).
        if k < 4:
            of = " OF " + c1.name if ev == "UPDATE" and self.p(0.4) else ""
            old = "OLD" if ev != "INSERT" else "NEW"
            new = "NEW" if ev != "DELETE" else "OLD"
            body = "INSERT INTO lg(op, a, b) VALUES(%s, %s.%s, %s.%s);" % (q(ev.lower()), old, c1.name, new, c2.name)
            sql = "%s %s%s ON %s%s" % (timing, ev, of, t.name, when)
        elif k == 4:
            cond = self.pick(["%s.%s IS NULL" % (ref, c1.name), "%s.%s %% 7 = 3" % (ref, key),
                              "typeof(%s.%s) = 'blob'" % (ref, c1.name)])
            act = self.weighted([("RAISE(IGNORE)", 6), ("RAISE(ABORT, 'blocked')", 2),
                                 ("RAISE(FAIL, 'failed')", 1), ("RAISE(ROLLBACK, 'gone')", 0.5),
                                 ("RAISE(ABORT, 'row ' || %s.%s)" % (ref, c2.name), 1)])
            if "ROLLBACK" in act:
                self.m.may_rollback = True
            body = "SELECT %s WHERE %s;" % (act, cond)
            sql = "BEFORE %s ON %s" % (ev, t.name)
        elif k in (5, 6) and free:
            ev = "INSERT"
            c = self.pick(free)
            if c.cls == "json":
                fn = "jsonb" if c.storage() == "jsonb" else "json"
                val = "%s_set(coalesce(%s, '{}'), '$.t', 1)" % (fn, c.name)
            else:
                val = self.typed_value(t, c, [("NEW.%s" % x.name, x.cls) for x in t.cols], pure=True)
            body = "UPDATE %s SET %s = %s WHERE %s;" % (t.name, c.name, val, same_row)
            sql = "AFTER INSERT ON %s" % t.name
        elif recursive:
            # Recursive when PRAGMA recursive_triggers is on; the range bounds it.
            ev = "UPDATE"
            c = self.pick(counters)
            deep = self.pick([3, 8, 30])
            body = ("INSERT INTO lg(op, a, b) VALUES('rec', NEW.%s, NEW.%s); UPDATE %s SET %s = NEW.%s - 1 WHERE %s;"
                    % (c.name, c1.name, t.name, c.name, c.name, same_row))
            sql = "AFTER UPDATE OF %s ON %s WHEN NEW.%s BETWEEN 1 AND %d" % (c.name, t.name, c.name, deep)
        else:
            if ev == "UPDATE":
                ev, ref = "INSERT", "NEW"

            def targets(u):
                return [c for c in u.cols if not c.gen and not c.pk and not c.unique and not c.fk
                        and c.cls in ("int", "any", "text")]
            others = [u for u in tables if u is not t and targets(u)]
            if not others:
                body = "INSERT INTO lg(op, a) VALUES('other', (SELECT count(*) FROM %s));" % t.name
            else:
                u = self.pick(others)
                c = self.pick(targets(u))
                ukey = u.pk[0] if u.pk else "rowid"
                if c.cls == "int" and not u.strict:
                    val = "coalesce(%s, 0) + 1" % c.name
                else:
                    val = self.lit(c.cls, strict=True) if c.cls != "any" else "%s.%s" % (ref, c1.name)
                    if c.notnull and val.startswith(ref):
                        val = "coalesce(%s, 0)" % val
                body = "UPDATE OR IGNORE %s SET %s = %s WHERE %s IS %s.%s;" % (u.name, c.name, val, ukey, ref, key)
                deps.append(u)
            sql = "AFTER %s ON %s" % (ev, t.name)
        self.emit("%s%s %s BEGIN %s END" % (head, name, sql.strip(), body))
        self.m.triggers.append(Trigger(name, t, deps, temp, ev, recursive))

    def alter(self):
        tables = [t for t in self.live_tables() if not t.log]
        if not tables:
            return
        t = self.pick(tables)
        k = self.weighted([("add", 40), ("rencol", 20), ("rentab", 14), ("drop", 16), ("constraint", 10),
                           ("legacy", 2)])
        if k == "drop":
            cands = [(u, c) for u in tables for c in u.cols if c.added]
            if not cands:
                k = "add"
            else:
                u, c = self.pick(cands)
                self.emit("ALTER TABLE %s DROP %s%s" % (u.ref(), self.pick(["COLUMN ", ""]), c.name))
                u.cols.remove(c)
                u.hints = []
                return
        if k == "add":
            used = [c.name for c in t.cols]
            nm = self.name("n")
            c = self.new_column(t, nm if self.p(0.8) else self.pick([n for n in COL_NAMES if n not in used] or [nm]))
            c.added = True
            d = "%s %s" % (c.name, c.decl) if c.decl else c.name
            parents = self.fk_parents() if t.schema == "main" else []
            if c.cls == "json":
                if self.p(0.4):
                    c.default = True
                    d += " DEFAULT '{\"a\":1}'" if c.storage() == "text" else " DEFAULT x'0c'"
            elif parents and self.p(0.1):
                parent, pcol = self.pick(parents)
                c = Col(c.name, "int", "INTEGER")
                c.fk, c.added = (parent, pcol), True
                d = "%s INTEGER REFERENCES %s(%s) ON DELETE SET NULL" % (c.name, parent.name, pcol)
            elif self.p(0.15):
                base = [x for x in t.cols if not x.gen and x.cls != "json"]
                if base:
                    c.gen = True
                    ex = self.expr([(x.name, x.cls) for x in base], c.cls if c.cls != "num" else "any", 2, pure=True)
                    if t.strict and c.cls in CAST_OF:
                        ex = "CAST(%s AS %s)" % (ex, CAST_OF[c.cls])
                    d += " AS (%s) VIRTUAL" % ex
            else:
                if c.cls in ("text", "any") and self.p(0.3):
                    c.coll = self.pick(COLLATIONS)
                    d += " COLLATE " + c.coll
                if self.p(0.5):
                    c.default = True
                    val = self.default_lit(c, t.strict).replace("TRUE", "1")
                    if val == "NULL":
                        val = "0"
                    d += " DEFAULT " + val
                    if self.p(0.3):
                        c.notnull = True
                        d += " NOT NULL"
                if self.p(0.1):
                    d += " CHECK (%s)" % self.check_for(c)
            self.emit("ALTER TABLE %s ADD %s%s" % (t.ref(), self.pick(["COLUMN ", ""]), d))
            t.cols.append(c)
            return
        if k == "rencol":
            c = self.pick(t.cols)
            new = self.name("rc")
            self.emit("ALTER TABLE %s RENAME %s%s TO %s" % (t.ref(), self.pick(["COLUMN ", ""]), c.name, new))
            old, c.name = c.name, new
            t.keys = [[new if x == old else x for x in key] for key in t.keys]
            t.pk = [new if x == old else x for x in t.pk]
            if t.ipk == old:
                t.ipk = new
            for u in self.m.tables:
                for x in u.cols:
                    if x.fk and x.fk[0] is t and x.fk[1] == old:
                        x.fk = (t, new)
            t.hints = []
            return
        if k in ("rentab", "legacy"):
            if k == "legacy":
                # There and back with the old behaviour, so the schema stays valid.
                tmp = self.name("zz")
                if t.schema != "main":
                    return
                self.emit("PRAGMA legacy_alter_table=1")
                self.emit("ALTER TABLE %s RENAME TO %s" % (t.name, tmp))
                self.emit("ALTER TABLE %s RENAME TO %s" % (tmp, t.name))
                self.emit("PRAGMA legacy_alter_table=0")
                return
            new = self.name({"main": "t", "aux": "u", "temp": "tt"}[t.schema])
            self.emit("ALTER TABLE %s RENAME TO %s" % (t.ref(), new))
            t.name = new
            return
        stored = [c for c in t.cols if not c.gen and not c.pk]
        if not stored:
            return
        c = self.pick(stored)
        x = self.r.randrange(4)
        if x == 0:
            self.emit("ALTER TABLE %s ALTER COLUMN %s SET NOT NULL" % (t.ref(), c.name))
            # It fails when a NULL is stored; either way avoid writing NULL from now on.
            c.notnull = True
        elif x == 1:
            self.emit("ALTER TABLE %s ALTER COLUMN %s DROP NOT NULL" % (t.ref(), c.name))
        else:
            cname = self.name("ck")
            self.emit("ALTER TABLE %s ADD CONSTRAINT %s CHECK (%s)" % (t.ref(), cname, self.check_for(c)))
            if self.p(0.5):
                self.emit("ALTER TABLE %s DROP CONSTRAINT %s" % (t.ref(), cname))

    def droppable(self, obj):
        if any(obj in v.deps for v in self.m.views):
            return False
        if any(obj in g.deps for g in self.m.triggers):
            return False
        return not any(c.fk and c.fk[0] is obj for u in self.m.tables if u is not obj for c in u.cols)

    def drop(self):
        k = self.pick(["table", "view", "trigger", "index", "index"])
        if k == "table":
            cands = [t for t in self.live_tables() if not t.log and self.droppable(t)]
            if len(self.live_tables()) > 2 and cands:
                t = self.pick(cands)
                self.emit("DROP TABLE %s%s" % (self.pick(["", "IF EXISTS "]), t.ref()))
                self.m.tables.remove(t)
                self.m.triggers = [g for g in self.m.triggers if g.table is not t]
        elif k == "view":
            cands = [v for v in self.m.views if self.droppable(v)]
            if cands:
                v = self.pick(cands)
                self.emit("DROP VIEW " + v.name)
                self.m.views.remove(v)
                self.m.triggers = [g for g in self.m.triggers if g.table is not v]
        elif k == "trigger":
            if self.m.triggers:
                g = self.pick(self.m.triggers)
                self.emit("DROP TRIGGER " + g.name)
                self.m.triggers.remove(g)
        else:
            cands = [(t, i) for t in self.live_tables() for i in t.indexes]
            if cands:
                t, i = self.pick(cands)
                self.emit("DROP INDEX " + ("aux." if t.schema == "aux" else "") + i[0])
                t.indexes.remove(i)

    # ---------------------------------------------------------------------- DML

    def key_value(self, t, c, n):
        """The value of a key column of the n-th row ever made for this table."""
        if len(t.pk) == 2 and c.pk:
            if c.name == t.pk[0]:
                return str(n % 7)
        if c.cls == "int":
            return str(n)
        if c.cls == "real":
            return "%d.5" % n
        if c.cls == "text":
            return "'%s%04d'" % (self.pick(["k", "k", "K"]) if not c.coll else "k", n)
        if c.cls == "blob":
            return "x'%06x'" % n
        return self.pick([str(n), "'s%d'" % n, "%d.25" % n])

    def value_for(self, t, c, n, clash):
        if c.fk:
            if self.p(0.2):
                return "NULL"
            parent, pcol = c.fk
            return "(SELECT %s FROM %s ORDER BY %s LIMIT 1 OFFSET %d)" % (pcol, parent.ref(), pcol, self.r.randint(0, 8))
        if c.pk or c.unique:
            if c.pk and t.ipk == c.name and self.p(0.3):
                return "NULL"
            if clash and self.p(0.45):
                return self.key_value(t, c, self.r.randint(1, max(1, n - 1)))
            return self.key_value(t, c, n)
        if not c.notnull and self.p(0.11):
            return "NULL"
        if any(c.name in key for key in t.keys):
            return self.key_value(t, c, self.r.randint(1, max(1, n - 1)) if clash else n)
        if c.notnull and c.cls in ("any", "num"):
            return self.lit_int()
        return self.lit(c.cls, t.strict, c.storage())

    def insert_cols(self, t):
        cols = [c for c in t.cols if not c.gen]
        if self.p(0.25):
            need = [c for c in cols if (c.notnull and not c.default) or (c.pk and t.ipk != c.name) or c.unique]
            extra = [c for c in cols if c not in need and self.p(0.5)]
            cols = [c for c in cols if c in need or c in extra] or cols
        if self.p(0.2):
            cols = self.r.sample(cols, len(cols))
        return cols

    def conflict(self):
        return self.weighted([("", 60), ("OR IGNORE ", 12), ("OR REPLACE ", 14), ("OR ABORT ", 4),
                              ("OR FAIL ", 4), ("OR ROLLBACK ", 0 if self.in_txn else 2)])

    def returning(self, t):
        if self.p(0.82):
            return ""
        if self.p(0.4):
            return " RETURNING *"
        scope = [(c.name, c.cls) for c in t.cols]
        cols = [self.expr(scope, "any", 2) for _ in range(self.r.randint(1, 3))]
        if not t.without_rowid and self.p(0.3):
            cols.append("rowid")
        return " RETURNING " + ", ".join(cols)

    def upsert(self, t):
        clauses = []
        keys = list(t.keys)
        self.r.shuffle(keys)
        for i in range(self.weighted([(1, 8), (2, 2)])):
            last = i == 1
            target = ""
            if keys and not (last and self.p(0.5)):
                target = "(%s)" % ", ".join(keys.pop())
            free = [c for c in t.cols if not c.gen and not c.pk and not c.unique and not c.fk
                    and not any(c.name in key for key in t.keys)]
            if not free or self.p(0.3):
                clauses.append(" ON CONFLICT%s DO NOTHING" % target)
            else:
                sets = []
                scope = [("%s.%s" % (t.name, c.name), c.cls) for c in t.cols] + \
                        [("excluded.%s" % c.name, c.cls) for c in t.cols if not c.gen]
                for c in self.r.sample(free, self.r.randint(1, min(3, len(free)))):
                    if self.p(0.4):
                        val = "excluded." + c.name
                        if c.notnull:
                            val = "coalesce(%s, %s.%s)" % (val, t.name, c.name)
                    else:
                        val = self.typed_value(t, c, scope)
                    sets.append("%s = %s" % (c.name, val))
                where = " WHERE " + self.where(scope, 1) if self.p(0.3) else ""
                clauses.append(" ON CONFLICT%s DO UPDATE SET %s%s" % (target, ", ".join(sets), where))
            if not target:
                break
        return "".join(clauses)

    def insert(self, t=None, rows=None):
        if t is None:
            cands = [x for x in self.live_tables() if not x.log]
            if not cands:
                return
            t = self.pick(cands)
        conflict = self.conflict()
        upsert = ""
        if not conflict and self.p(0.22):
            upsert = self.upsert(t)
        cols = self.insert_cols(t)
        verb = "INSERT " + conflict
        if conflict == "OR REPLACE " and self.p(0.4):
            verb = "REPLACE "
        names = ", ".join(c.name for c in cols)
        clash = bool(upsert) or conflict in ("OR REPLACE ", "OR IGNORE ") or self.p(0.03)
        target = t.ref()
        if t.schema == "main" and self.p(0.05):
            target = "main." + t.name
        x = self.r.random()
        if x < 0.02 and not upsert and all(c.default or c.gen or not (c.notnull or (c.pk and t.ipk != c.name))
                                           for c in t.cols):
            self.emit("%sINTO %s DEFAULT VALUES%s" % (verb, target, self.returning(t)))
            t.rows += 1
            return
        if x < 0.13 and rows is None:
            self.insert_select(t, cols, verb, names, target, upsert)
            return
        count = rows or self.weighted([(1, 5), (2, 2), (4, 2), (9, 1)])
        tuples = []
        for _ in range(count):
            n = t.next
            t.next += 1
            tuples.append("(%s)" % ", ".join(self.value_for(t, c, n, clash) for c in cols))
        t.rows += count
        self.emit("%sINTO %s(%s) VALUES %s%s%s" % (verb, target, names, ", ".join(tuples), upsert, self.returning(t)))

    def insert_select(self, t, cols, verb, names, target, upsert):
        u = self.pick(self.live_tables())
        a = self.new_alias()
        scope = self.scope_of(u, a)
        items = []
        base = t.next
        limit = self.r.randint(1, 25)
        t.next += limit
        t.rows += limit
        rn = "row_number() OVER (ORDER BY %s)" % ", ".join("quote(%s)" % s[0] for s in scope)
        for c in cols:
            if c.pk and t.ipk == c.name:
                items.append("NULL" if self.p(0.6) else "%d + %s" % (base, rn))
            elif c.pk or c.unique or any(c.name in key for key in t.keys) or c.fk:
                if c.fk:
                    items.append("NULL")
                elif c.cls == "int" or c.cls == "any":
                    items.append("%d + %s" % (base, rn))
                elif c.cls == "text":
                    items.append("'k' || (%d + %s)" % (base, rn))
                elif c.cls == "blob":
                    items.append("CAST(%d + %s AS BLOB)" % (base, rn))
                else:
                    items.append("%d.5 + %s" % (base, rn))
            elif c.cls == "json":
                same = [x for x in u.cols if x.cls == "json" and x.storage() == c.storage()]
                items.append("%s.%s" % (a, self.pick(same).name) if same and not c.notnull else
                             self.lit("json", t.strict, c.storage()))
            else:
                items.append(self.typed_value(t, c, scope))
        where = " WHERE " + self.where(scope, 1) if self.p(0.5) else (" WHERE true" if upsert else "")
        order = ", ".join("quote(%s)" % s[0] for s in scope)
        self.emit("%sINTO %s(%s) SELECT %s FROM %s AS %s%s ORDER BY %s LIMIT %d%s%s" % (
            verb, target, names, ", ".join(items), u.ref(), a, where, order, limit, upsert, self.returning(t)))

    def bulk_insert(self, t, count=None, big=False):
        cols = [c for c in t.cols if not c.gen]
        if count is None:
            count = self.pick([20, 40, 80, 150, 300])
        if big:
            count = min(count, 40)
        prime = self.pick([101, 211, 307, 401])
        base = t.next
        t.next += max(count, prime) + 1
        perm = "(n*%d)%%%d" % (self.pick([1, 1, 37, 59]), prime)
        items = []
        for c in cols:
            m = self.pick([3, 7, 13, 50])
            if c.fk:
                parent, pcol = c.fk
                items.append("(SELECT %s FROM %s ORDER BY %s LIMIT 1 OFFSET n %% %d)" % (pcol, parent.ref(), pcol, m))
                continue
            if c.pk or c.unique or any(c.name in key for key in t.keys):
                key = "(%d + %s)" % (base, perm)
                if c.pk and len(t.pk) == 2 and c.name == t.pk[0]:
                    items.append("n % 7")
                elif c.cls == "int" or c.cls == "any":
                    items.append(key)
                elif c.cls == "real":
                    items.append(key + " + 0.5")
                elif c.cls == "text":
                    items.append("printf('k%%04d', %s)" % key)
                else:
                    items.append("CAST(printf('k%%04d', %s) AS BLOB)" % key)
                continue
            width = "%d + n %% %d" % (600 if big else 0, 3000 if big and self.p(0.5) else m * 3)
            if c.cls in ("int", "num"):
                ex = self.pick(["n %% %d" % m, "n * %d" % m, "%d - n" % m, "n"])
            elif c.cls == "real":
                ex = self.pick(["n * 0.25", "n / 7.0", "(n %% %d) * 1.5" % m])
            elif c.cls == "text":
                ex = self.pick(["printf('%%s-%%d', %s, n %% %d)" % (self.lit_text(), m),
                                "printf('%%.*c', %s, '%s')" % (width, self.pick("abxY")),
                                "substr('abcABCabdaBc', 1 + n %% %d, 3)" % self.pick([3, 7, 9])])
            elif c.cls == "blob":
                ex = self.pick(["zeroblob(%s)" % width, "CAST(printf('%%.*c', %s, 'b') AS BLOB)" % width])
            elif c.cls == "json":
                fn = "jsonb" if c.storage() == "jsonb" else "json"
                ex = "%s_object('a', n %% %d, 'b', %s_array(n, printf('s%%d', n %% 3)), 'c', n * 0.5)" % (fn, m, fn)
            else:
                ex = "CASE n %% 5 WHEN 0 THEN n WHEN 1 THEN n * 0.5 WHEN 2 THEN 't' || (n %% %d) WHEN 3 THEN x'00ff' ELSE %s END" % (
                    m, "0" if c.notnull else "NULL")
            if not c.notnull and self.p(0.2):
                ex = "iif(n %% %d, %s, NULL)" % (self.pick([3, 5, 11]), ex)
            items.append(ex)
        verb = "INSERT " + self.weighted([("", 6), ("OR IGNORE ", 3), ("OR REPLACE ", 1)])
        t.rows += count
        self.emit("%sINTO %s(%s) WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n < %d) SELECT %s FROM c" % (
            verb, t.ref(), ", ".join(c.name for c in cols), count, ", ".join(items)))

    def typed_value(self, t, c, scope, pure=False):
        """An expression that may be assigned to column c."""
        if c.cls == "json":
            own = [s for s in scope if s[0] in (c.name, "%s.%s" % (t.name, c.name))]
            if own and not pure:
                fn = "jsonb" if c.storage() == "jsonb" else "json"
                k = self.r.randrange(4)
                if k == 0:
                    return "%s_set(coalesce(%s, '{}'), %s, %s)" % (
                        fn, own[0][0], q(self.pick(["$.a", "$.z", "$.c[#]", "$.b"])), self.lit_int())
                if k == 1:
                    return "%s_remove(%s, %s)" % (fn, own[0][0], q(self.pick(["$.a", "$.c[0]", "$.b"])))
                if k == 2:
                    return "%s_patch(coalesce(%s, '{}'), %s)" % (fn, own[0][0], q('{"p":%s}' % self.json_value(1)))
            return self.lit("json", t.strict, c.storage())
        x = self.r.random()
        if x < 0.35:
            val = self.lit(c.cls, t.strict)
        else:
            want = c.cls if c.cls != "num" else "any"
            if not t.strict and self.p(0.15):
                want = "any"
            val = self.expr(scope, want, self.pick([1, 2, 2]), pure)
            if c.cls in ("text", "any", "blob", "num"):
                val = "substr(%s, 1, 300)" % val if c.cls == "text" else val
            if t.strict and c.cls in CAST_OF:
                val = "CAST(%s AS %s)" % (val, CAST_OF[c.cls])
        if c.notnull:
            val = "coalesce(%s, %s)" % (val, self.lit_int() if c.cls not in ("text", "blob") else
                                        self.lit(c.cls, t.strict) if c.cls == "blob" else self.lit_text())
        return val

    def update(self):
        cands = self.live_tables()
        if not cands:
            return
        t = self.pick(cands)
        free = [c for c in t.cols if not c.gen and not c.pk and not c.unique]
        a = self.new_alias() if self.p(0.3) else None
        scope = [("%s.%s" % (a or t.name, c.name), c.cls) for c in t.cols]
        if not a and self.p(0.5):
            scope = [(c.name, c.cls) for c in t.cols]
        head = "UPDATE %s%s%s SET " % (self.weighted([("", 80), ("OR IGNORE ", 8), ("OR REPLACE ", 6),
                                                      ("OR FAIL ", 3), ("OR ABORT ", 2)]),
                                      t.ref(), " AS " + a if a else "")
        sets = []
        if not free or self.p(0.05):
            ints = [c for c in t.cols if c.pk and c.cls == "int"]
            if not ints:
                return
            c = self.pick(ints)
            sets.append("%s = %s + %d" % (c.name, c.name, self.pick([1000, 100000, -10000])))
            free = []
        frm = ""
        if free and self.p(0.12):
            u = self.pick(self.live_tables())
            b = self.new_alias()
            frm = " FROM (SELECT * FROM %s AS q0 ORDER BY %s LIMIT 20) AS %s" % (
                u.ref(), ", ".join("quote(q0.%s)" % c.name for c in u.cols), b)
            scope = [("%s.%s" % (a or t.name, c.name), c.cls) for c in t.cols] + self.scope_of(u, b)
        if free:
            chosen = self.r.sample(free, self.r.randint(1, min(3, len(free))))
            values = []
            for c in chosen:
                if c.fk:
                    parent, pcol = c.fk
                    values.append("(SELECT %s FROM %s ORDER BY %s LIMIT 1 OFFSET %d)"
                                  % (pcol, parent.ref(), pcol, self.r.randint(0, 6)))
                else:
                    values.append(self.typed_value(t, c, scope))
            if len(chosen) > 1 and self.p(0.25):
                sets.append("(%s) = (%s)" % (", ".join(c.name for c in chosen), ", ".join(values)))
            else:
                sets += ["%s = %s" % (c.name, v) for c, v in zip(chosen, values)]
        where = ""
        if frm:
            key = t.pk[0] if t.pk else t.cols[0].name
            left = "%s.%s" % (a or t.name, key)
            where = " WHERE %s %s %s" % (left, self.pick(["=", "<", "<>"]), self.pick(scope)[0])
        elif self.p(0.85):
            where = " WHERE " + (self.where(scope) if a or self.p(0.6) else
                                 self.hinted_where([(c.name, c.cls) for c in t.cols], t))
        pre = ""
        if self.p(0.06):
            pre = "WITH w1 AS (SELECT 1 AS z) "
            where = (where + " AND " if where else " WHERE ") + "EXISTS (SELECT z FROM w1)"
        ret = "" if frm or a else self.returning(t)
        self.emit(pre + head + ", ".join(sets) + frm + where + ret)

    def delete(self):
        cands = self.live_tables()
        if not cands:
            return
        t = self.pick(cands)
        a = self.new_alias() if self.p(0.2) else None
        scope = [("%s.%s" % (a or t.name, c.name), c.cls) for c in t.cols]
        where = ""
        if self.p(0.93):
            x = self.r.random()
            if x < 0.4 and t.pk:
                key = t.col(t.pk[0])
                if key.cls == "int":
                    where = " WHERE %s %% %d = %d" % (key.name, self.r.randint(2, 9), self.r.randint(0, 2))
                else:
                    where = " WHERE %s IN (SELECT %s FROM %s ORDER BY quote(%s) LIMIT %d)" % (
                        key.name, key.name, t.ref(), key.name, self.r.randint(1, 10))
            else:
                where = " WHERE " + self.where(scope)
        ret = "" if a else self.returning(t)
        self.emit("DELETE FROM %s%s%s%s" % (t.ref(), " AS " + a if a else "", where, ret))

    def view_dml(self):
        hooks = [g for g in self.m.triggers if isinstance(g.table, View)]
        if not hooks:
            return
        g = self.pick(hooks)
        v = g.table
        c = v.cols[0][0]
        if g.event == "INSERT":
            self.emit("INSERT INTO %s(%s) VALUES (%s)" % (v.name, c, self.lit_int()))
        elif g.event == "UPDATE":
            self.emit("UPDATE %s SET %s = %s WHERE %s" % (v.name, c, self.lit_int(), self.where(list(v.cols), 1)))
        else:
            self.emit("DELETE FROM %s WHERE %s" % (v.name, self.where(list(v.cols), 1)))

    # --------------------------------------------------------- everything else

    def transaction(self):
        if self.in_txn:
            return
        self.in_txn = True
        snaps = []          # (savepoint name or None, model copy)
        before = copy.deepcopy(self.m)
        ddl_ok = not self.m.may_rollback and self.p(0.5)
        if self.p(0.3):
            first = self.name("sp")
            self.emit("SAVEPOINT " + first)
            snaps.append((first, before))
            outer = first
        else:
            self.emit("BEGIN" + self.pick(["", " DEFERRED", " IMMEDIATE", " EXCLUSIVE", " TRANSACTION"]))
            outer = None
        deferred = self.p(0.12)
        if deferred:
            self.emit("PRAGMA defer_foreign_keys=1")
        for _ in range(self.r.randint(2, 9)):
            k = self.weighted([("dml", 55), ("query", 14), ("save", 12), ("back", 8), ("release", 6),
                               ("ddl", 12 if ddl_ok else 0), ("check", 3)])
            if k == "dml":
                self.weighted([(self.insert, 5), (self.update, 3), (self.delete, 2)])()
            elif k == "query":
                self.query()
            elif k == "save":
                sp = self.name("sp")
                snaps.append((sp, copy.deepcopy(self.m)))
                self.emit("SAVEPOINT " + sp)
            elif k in ("back", "release"):
                live = [i for i, (n, _) in enumerate(snaps) if n != outer]
                if not live:
                    continue
                i = self.pick(live)
                if k == "release":
                    self.emit("RELEASE " + snaps[i][0])
                    del snaps[i:]
                else:
                    self.emit("ROLLBACK TO " + snaps[i][0])
                    self.restore(snaps[i][1])
                    snaps[i] = (snaps[i][0], copy.deepcopy(self.m))
                    del snaps[i + 1:]
            elif k == "ddl":
                self.weighted([(self.alter, 5), (self.create_index, 3), (self.create_table, 1), (self.drop, 2),
                               (self.create_view, 1), (self.create_trigger, 1)])()
            else:
                self.emit(self.pick(["PRAGMA integrity_check", "PRAGMA quick_check", "PRAGMA page_count"]))
        rollback = self.p(0.3)
        deferred = deferred or any(c.deferred for t in self.m.tables for c in t.cols)
        if outer:
            if rollback:
                self.emit("ROLLBACK TO " + outer)
                self.restore(before)
            self.emit("RELEASE " + outer)
        else:
            if rollback:
                self.emit("ROLLBACK")
                self.restore(before)
            else:
                self.emit(self.pick(["COMMIT", "COMMIT", "END"]))
        if deferred:
            # "no transaction is active" unless the commit was refused.
            self.emit("ROLLBACK")
        self.in_txn = False

    def restore(self, saved):
        """Go back to a saved model, keeping the key counters moving forward."""
        ahead = {t.name: t.next for t in self.m.tables}
        aux = self.m.aux
        self.m = copy.deepcopy(saved)
        self.m.aux = aux
        for t in self.m.tables:
            t.next = max(t.next, ahead.get(t.name, 1))

    def analyze(self):
        k = self.r.randrange(5)
        tables = self.live_tables()
        if k < 2 or not tables:
            self.emit("ANALYZE")
        elif k == 2:
            self.emit("ANALYZE " + self.pick(tables).ref())
        else:
            self.emit("PRAGMA analysis_limit=%d" % self.pick([0, 1, 10, 100, 1000]))
            self.emit("ANALYZE")
        if self.p(0.4):
            self.emit("SELECT * FROM sqlite_stat1 ORDER BY tbl, idx, stat")
        if self.p(0.15):
            self.emit("SELECT tbl, idx, neq, nlt, ndlt, hex(sample) FROM sqlite_stat4 ORDER BY 1, 2, 3, 4, 5, 6")
        if self.p(0.1):
            self.emit("UPDATE sqlite_stat1 SET stat = %s WHERE idx %s" % (
                q(self.pick(["100000 10 1", "1000000 500000 1", "10 10 10", "100 1 1 unordered",
                             "10000 100 noskipscan", "5000 2500 sz=10"])), self.pick(["IS NOT NULL", "IS NULL"])))
            self.emit("ANALYZE sqlite_schema")

    def plan(self):
        if self.p(0.8):
            self.emit("EXPLAIN QUERY PLAN " + self.query_sql())
        else:
            # A bytecode listing of a virtual table prints a pointer.
            for _ in range(5):
                sql = self.query_sql()
                if "json_each" not in sql and "json_tree" not in sql and "jsonb_" not in sql:
                    self.emit("EXPLAIN " + sql)
                    break

    def pragma(self):
        tables = self.live_tables()
        t = self.pick(tables) if tables else None
        k = self.r.randrange(30)
        if k == 0 and t:
            self.emit("PRAGMA %s(%s)" % (self.pick(["table_info", "table_xinfo", "index_list", "foreign_key_list"]), t.name))
        elif k == 1 and t and t.indexes:
            self.emit("PRAGMA %s(%s)" % (self.pick(["index_info", "index_xinfo"]), self.pick(t.indexes)[0]))
        elif k == 2:
            self.emit("SELECT * FROM pragma_table_list ORDER BY schema, name")
        elif k == 3:
            self.emit("PRAGMA cache_size=%d" % self.pick([0, 1, 5, 10, 2000, -64, -2000]))
        elif k == 4:
            self.emit("PRAGMA cache_spill=%s" % self.pick(["0", "1", "5", "ON", "OFF"]))
        elif k == 5:
            self.emit("PRAGMA synchronous=%s" % self.pick(["OFF", "NORMAL", "FULL", "EXTRA"]))
        elif k == 6:
            self.emit("PRAGMA secure_delete=%s" % self.pick(["0", "1", "FAST"]))
        elif k == 7:
            self.emit("PRAGMA reverse_unordered_selects=%d" % self.r.randint(0, 1))
        elif k == 8:
            self.emit("PRAGMA automatic_index=%d" % self.r.randint(0, 1))
        elif k == 9:
            self.emit("PRAGMA case_sensitive_like=%d" % self.r.randint(0, 1))
        elif k == 10:
            self.emit("PRAGMA temp_store=%s" % self.pick(["0", "1", "2"]))
        elif k == 11:
            mode = self.pick(["EXCLUSIVE", "NORMAL"])
            if mode == "EXCLUSIVE":
                self.limit_journal()
            self.emit("PRAGMA locking_mode=%s" % mode)
        elif k == 12:
            self.emit("PRAGMA %s=%d" % (self.pick(["user_version", "application_id"]), self.r.randint(-5, 2 ** 31 - 1)))
        elif k == 13:
            for name in self.r.sample(["page_count", "freelist_count", "page_size", "auto_vacuum", "journal_mode",
                                       "encoding", "user_version", "schema_version", "cache_size", "locking_mode"], 3):
                self.emit("PRAGMA " + name)
        elif k == 14:
            limits = [0, 28] if self.keeps_journal else [-1, 0, 4096]
            self.emit("PRAGMA %s" % self.pick(["optimize", "optimize=0x10002", "shrink_memory", "cell_size_check=1",
                                               "journal_size_limit=%d" % self.pick(limits)]))
        elif k == 15:
            self.emit("PRAGMA incremental_vacuum(%d)" % self.pick([0, 1, 3, 100]))
        elif k == 16:
            self.emit("PRAGMA wal_checkpoint(%s)" % self.pick(["PASSIVE", "FULL", "RESTART", "TRUNCATE"]))
        elif k == 17:
            self.emit("PRAGMA foreign_keys=%d" % (0 if self.p(0.3) else 1))
        elif k == 18:
            self.emit("PRAGMA recursive_triggers=%d" % self.r.randint(0, 1))
        elif k == 19:
            self.emit("PRAGMA ignore_check_constraints=%d" % (1 if self.p(0.3) else 0))
        elif k in (20, 21):
            mode = self.pick(["DELETE", "TRUNCATE", "PERSIST", "MEMORY", "WAL", "WAL"])
            if mode == "PERSIST":
                self.limit_journal()
            self.emit("PRAGMA journal_mode=%s" % mode)
        elif k == 22:
            self.emit("PRAGMA page_size=%d" % self.pick([512, 1024, 4096, 8192, 65536]))
            self.emit("VACUUM")
        elif k == 23:
            self.emit("PRAGMA auto_vacuum=%d" % self.r.randint(0, 2))
            self.emit("VACUUM")
        elif k == 24:
            self.emit("PRAGMA foreign_key_check")
        elif k == 25:
            self.emit("SELECT name, path, pageno, pagetype, ncell, payload, unused, mx_payload, pgoffset, pgsize "
                      "FROM dbstat ORDER BY name, path LIMIT 80")
        elif k == 26:
            self.emit("SELECT type, name, tbl_name, rootpage, sql FROM sqlite_schema ORDER BY type, name")
        elif k == 27 and self.p(0.3):
            # Known difference (ox-sqlite #17): kept, the driver labels it.
            self.emit("PRAGMA mmap_size=%d" % self.pick([0, 65536, 1048576]))
            self.emit("PRAGMA mmap_size")
        elif k == 28:
            self.emit("PRAGMA max_page_count=%d" % self.pick([100000, 1000000]))
        else:
            self.emit(self.pick(["PRAGMA integrity_check", "PRAGMA quick_check(3)"]))

    def vacuum(self):
        if self.p(0.5):
            self.emit("VACUUM")
            return
        name = self.name("copy") + ".db"
        schema = "aux " if self.m.aux and self.p(0.3) else ""
        self.emit("VACUUM %sINTO '%s'" % (schema, name))
        if self.p(0.4):
            self.emit("ATTACH '%s' AS vc" % name)
            self.emit("PRAGMA vc.integrity_check")
            self.emit("SELECT type, name, rootpage FROM vc.sqlite_schema ORDER BY type, name")
            self.emit("DETACH vc")

    def attach(self):
        if not self.m.aux:
            self.emit("ATTACH %s'aux1.db' AS aux" % self.pick(["", "DATABASE "]))
            self.m.aux = True
            if self.keeps_journal:
                self.limit_journal("aux.")
            if not any(t.schema == "aux" for t in self.m.tables):
                t = self.create_table("aux")
                self.insert(t, rows=self.r.randint(1, 10))
            return
        aux = [t for t in self.m.tables if t.schema == "aux"]
        k = self.r.randrange(8)
        if k == 0 and aux:
            self.create_index(self.pick(aux))
        elif k == 1:
            if len(aux) < 3:
                t = self.create_table("aux")
                self.bulk_insert(t)
        elif k == 2:
            self.emit("DETACH %saux" % self.pick(["", "DATABASE "]))
            self.m.aux = False
            if aux and self.p(0.07):
                # A read-only open; with a WAL file this is ox-sqlite #31.
                t = self.pick(aux)
                self.emit("ATTACH 'file:aux1.db?mode=ro' AS ro")
                self.emit("SELECT count(*) FROM ro.%s" % t.name)
                self.emit("DETACH ro")
        elif k == 3:
            mode = self.pick(["DELETE", "TRUNCATE", "PERSIST", "WAL", "MEMORY"])
            if mode == "PERSIST":
                self.limit_journal("aux.")
            self.emit("PRAGMA aux.journal_mode=%s" % mode)
        elif k == 4 and aux:
            # One transaction over two database files.
            mains = [t for t in self.m.tables if t.schema == "main" and not t.log]
            if mains:
                self.in_txn = True
                self.emit("BEGIN")
                self.insert(self.pick(aux))
                self.insert(self.pick(mains))
                self.emit(self.pick(["COMMIT", "COMMIT", "ROLLBACK"]))
                self.in_txn = False
        elif k == 5:
            self.emit("PRAGMA aux.integrity_check")
        elif aux:
            self.insert(self.pick(aux))

    def temp_object(self):
        temps = [t for t in self.m.tables if t.schema == "temp"]
        k = self.r.randrange(4)
        if len(temps) < 2 and (k < 2 or not temps):
            t = self.create_table("temp")
            self.insert(t, rows=self.r.randint(1, 10))
        elif k == 2:
            self.create_view(temp=True)
        else:
            self.create_index(self.pick(temps))

    def reopen(self):
        self.emit(".open test.db")
        self.m.aux = False
        self.m.tables = [t for t in self.m.tables if t.schema != "temp"]
        self.m.views = [v for v in self.m.views if not v.temp]
        self.m.triggers = [g for g in self.m.triggers if not g.temp]
        if self.p(0.4):
            self.emit("PRAGMA recursive_triggers=1")

    def dot(self):
        k = self.r.randrange(5)
        if k == 0:
            self.emit(".mode " + self.pick(["quote", "list", "csv", "line"]))
        elif k == 1:
            self.emit(".headers " + self.pick(["on", "off"]))
        elif k == 2:
            self.emit(".schema")
        elif k == 3:
            self.emit(".tables")
        else:
            self.emit(".dump")

    def integrity(self):
        self.emit("PRAGMA integrity_check")

    def create_table_later(self):
        if len([t for t in self.m.tables if t.schema == "main"]) < 6:
            t = self.create_table()
            if self.p(0.7):
                self.bulk_insert(t)

    def stat_query(self):
        self.emit("SELECT type, name, tbl_name, rootpage, sql FROM sqlite_schema ORDER BY type, name")

    def final_checks(self):
        self.emit("PRAGMA integrity_check")
        if self.p(0.5):
            self.emit("PRAGMA foreign_key_check")
        for t in self.live_tables():
            if t.cols:
                cols = ", ".join("quote(%s)" % c.name for c in t.cols)
                self.emit("SELECT * FROM %s ORDER BY %s LIMIT 120" % (t.ref(), cols))
                self.emit("SELECT count(*) FROM %s" % t.ref())
        for v in self.m.views:
            if self.p(0.6):
                order = ", ".join("quote(%s)" % c for c, _ in v.cols)
                self.emit("SELECT * FROM %s ORDER BY %s LIMIT 40" % (v.name, order))
        self.stat_query()
        x = self.r.random()
        if x < 0.12:
            self.emit(".dump")
        elif x < 0.18:
            self.emit(".schema")
        self.emit("PRAGMA page_count")
        self.emit("PRAGMA freelist_count")

    # --------------------------------------------------------------------- case

    def case(self):
        self.emit(".mode " + self.weighted([("quote", 75), ("list", 12), ("csv", 8), ("line", 5)]))
        if self.p(0.15):
            self.emit(".headers on")
        if self.p(0.15):
            self.emit(".nullvalue NULL")
        if self.p(0.16):
            self.emit("PRAGMA encoding=%s" % q(self.pick(["UTF-16le", "UTF-16be", "UTF-16", "UTF-8"])))
        if self.p(0.45):
            self.emit("PRAGMA page_size=%d" % self.weighted([(512, 5), (1024, 3), (2048, 1), (8192, 1),
                                                             (16384, 1), (32768, 1), (65536, 1)]))
        if self.p(0.25):
            self.emit("PRAGMA auto_vacuum=%s" % self.pick(["FULL", "INCREMENTAL", "1", "2"]))
        if self.p(0.22):
            mode = self.weighted([("WAL", 10), ("TRUNCATE", 3), ("PERSIST", 3),
                                  ("MEMORY", 3), ("DELETE", 1), ("OFF", 1)])
            if mode == "PERSIST":
                self.limit_journal()
            self.emit("PRAGMA journal_mode=%s" % mode)
        if self.p(0.3):
            self.emit("PRAGMA recursive_triggers=1")
        if self.p(0.06):
            self.emit("PRAGMA foreign_keys=0")
        if self.p(0.08):
            self.emit("PRAGMA cache_size=%d" % self.pick([1, 5, 10]))
        if self.p(0.7):
            self.create_log_table()
        for _ in range(self.weighted([(1, 2), (2, 5), (3, 4), (4, 1)])):
            self.create_table()
        for t in [t for t in self.m.tables if not t.log]:
            if self.p(0.6):
                self.create_index(t)
            if self.p(0.45):
                self.bulk_insert(t, big=self.p(0.15))
            self.insert(t, rows=self.r.randint(2, 8))
        if self.p(0.5):
            self.create_view()
        for _ in range(self.weighted([(0, 4), (1, 3), (2, 2), (3, 1)])):
            self.create_trigger()

        actions = [
            (self.query, 40), (self.expr_query, 3), (self.insert, 13), (self.update, 10), (self.delete, 5),
            (self.transaction, 6), (self.create_index, 4), (self.create_view, 2), (self.create_trigger, 3),
            (self.alter, 4.5), (self.drop, 1.5), (self.analyze, 2), (self.plan, 3.5), (self.pragma, 5),
            (self.vacuum, 1.5), (self.attach, 2.5), (self.temp_object, 1), (self.reopen, 0.8), (self.dot, 1),
            (self.integrity, 1), (self.create_table_later, 1), (self.view_dml, 1.5),
        ]
        focus = None
        if self.p(0.35):
            focus = self.pick(actions)[0]
        if focus is not None and focus.__name__ not in ("reopen", "drop"):
            actions = [(f, w + (15 if f == focus else 0)) for f, w in actions]
        for _ in range(self.r.randint(15, 45)):
            # .open and DETACH take temp and aux tables away, possibly the last ones.
            if not self.live_tables():
                self.create_table_later()
            self.weighted(actions)()
            if len(self.out) > 220:
                break
        self.final_checks()
        return "".join(line + "\n" for line in self.out)


def make_case(seed, index):
    return Gen(random.Random("core:%d:%d" % (seed, index))).case()


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--seed", type=int, required=True)
    ap.add_argument("--count", type=int, required=True)
    ap.add_argument("--out", required=True)
    args = ap.parse_args()
    os.makedirs(args.out, exist_ok=True)
    for i in range(args.count):
        path = os.path.join(args.out, "core-%d-%05d.sql" % (args.seed, i))
        with open(path, "wb") as f:
            f.write(make_case(args.seed, i).encode("utf-8", "surrogatepass"))


if __name__ == "__main__":
    main()
