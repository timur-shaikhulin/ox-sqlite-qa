#!/usr/bin/env python3
"""Source "damaged": scenarios paired with damaged or unusual databases.

    python3 damaged.py --seed N --count K --out DIR     write K cases
    python3 damaged.py --selfcheck --seed N --count K   CI only, needs ORIG_SQLITE3

Each case is DIR/damaged-N-00000.sql, mostly with .base.sql (run by the original shell
to build the database) and .patch (lines "OFFSET HEXBYTES", offset in decimal).

The patch offsets come from a model of the file layout: all CREATE statements come first,
so the root pages are known; the first rows of the table `ov` take the first free pages;
the small table `s` and its index `s_a` stay on one page each, so every cell, record
header and freeblock has a computable place. --selfcheck builds each base database with
the original shell and reports where the model and the file disagree, and how many
statements of the damaged cases fail.
"""
import argparse
import os
import random
import struct
import subprocess
import sys
import tempfile

# ---------------------------------------------------------------- file format model


def varint(v):
    v &= (1 << 64) - 1
    if v >= 1 << 56:
        out = [v & 0xFF]
        v >>= 8
        for _ in range(8):
            out.append((v & 0x7F) | 0x80)
            v >>= 7
        return bytes(reversed(out))
    out = [v & 0x7F]
    v >>= 7
    while v:
        out.append((v & 0x7F) | 0x80)
        v >>= 7
    return bytes(reversed(out))


def serial(value, enc):
    """(serial type, body) of one value as stored in a record."""
    if value is None:
        return 0, b""
    if isinstance(value, float):
        return 7, struct.pack(">d", value)
    if isinstance(value, int):
        if value in (0, 1):
            return 8 + value, b""
        for st, n in ((1, 1), (2, 2), (3, 3), (4, 4), (5, 6), (6, 8)):
            if -(1 << (8 * n - 1)) <= value < 1 << (8 * n - 1):
                return st, value.to_bytes(n, "big", signed=True)
    if isinstance(value, bytes):
        return 12 + 2 * len(value), value
    raw = value.encode({"UTF-8": "utf-8", "UTF-16le": "utf-16-le", "UTF-16be": "utf-16-be"}[enc])
    return 13 + 2 * len(raw), raw


def record(values, enc):
    """Record bytes and the (offset, length, name) of each of its parts."""
    parts = [serial(v, enc) for v in values]
    types = [varint(st) for st, _ in parts]
    n = sum(map(len, types))
    hdr = n + 1
    if hdr > 127:
        hdr = n + len(varint(n + 2))
    out = bytearray(varint(hdr))
    fields = [(0, len(out), "hdrsize")]
    for i, t in enumerate(types):
        fields.append((len(out), len(t), "type%d" % i))
        out += t
    for i, (_, body) in enumerate(parts):
        if body:
            fields.append((len(out), len(body), "value%d" % i))
            out += body
    return bytes(out), fields


def make_cell(values, enc, rowid=None):
    """A leaf cell that fits its page: table leaf with rowid, index leaf without."""
    rec, fields = record(values, enc)
    head = varint(len(rec))
    out = bytearray(head)
    all_fields = [(0, len(head), "paylen")]
    if rowid is not None:
        rv = varint(rowid)
        all_fields.append((len(out), len(rv), "rowid"))
        out += rv
    all_fields += [(len(out) + o, n, nm) for o, n, nm in fields]
    out += rec
    while len(out) < 4:
        out.append(0)
    return bytes(out), all_fields


def overflow_shape(n_blob, usable):
    """(payload, local bytes, overflow pages) of a table row (NULL rowid alias, blob)."""
    payload = 2 + len(varint(12 + 2 * n_blob)) + n_blob
    x = usable - 35
    if payload <= x:
        return payload, payload, 0
    m = (usable - 12) * 32 // 255 - 23
    k = m + (payload - m) % (usable - 4)
    local = k if k <= x else m
    return payload, local, -(-(payload - local) // (usable - 4))


def blob_for_pages(pages, extra, usable):
    """A blob size whose row needs `pages` overflow pages and a small local part."""
    m = (usable - 12) * 32 // 255 - 23
    target = m + pages * (usable - 4) + extra
    n = target - 2 - len(varint(12 + 2 * target))
    return n


def blob_sql(n, ch):
    return "unhex(printf('%%.*c', %d, '%s'))" % (2 * n, ch)


def sql_literal(v):
    if v is None:
        return "NULL"
    if isinstance(v, bytes):
        return "X'%s'" % v.hex()
    if isinstance(v, str):
        return "'%s'" % v.replace("'", "''")
    return repr(v)


# ---------------------------------------------------------------- the damaged base

S_SQL = "CREATE TABLE s(id INTEGER PRIMARY KEY, a TEXT, b INTEGER, c BLOB)"
TABLES_SMALL = [
    ("table", "ov", "ov", "CREATE TABLE ov(id INTEGER PRIMARY KEY, x BLOB)"),
    ("table", "s", "s", S_SQL),
    ("index", "s_a", "s", "CREATE INDEX s_a ON s(a)"),
]
TABLES_FULL = [
    ("table", "big", "big", "CREATE TABLE big(id INTEGER PRIMARY KEY, k INTEGER, v TEXT)"),
    ("index", "big_kv", "big", "CREATE INDEX big_kv ON big(k, v)"),
    ("table", "w", "w", "CREATE TABLE w(k TEXT, n INTEGER, v TEXT, PRIMARY KEY(k, n)) WITHOUT ROWID"),
    ("table", "lg", "lg", "CREATE TABLE lg(n INTEGER PRIMARY KEY, what TEXT)"),
    ("table", "u", "u", "CREATE TABLE u(x TEXT UNIQUE, y)"),
]
EXTRA_FULL = [
    ("view", "v", "v", "CREATE VIEW v AS SELECT s.id AS id, s.a AS a, big.v AS v FROM s LEFT JOIN big ON big.id = s.id"),
    ("trigger", "big_del", "big", "CREATE TRIGGER big_del AFTER DELETE ON big WHEN old.id % 7 = 0 BEGIN INSERT INTO lg(what) VALUES('del ' || old.id); END"),
]
STAT = [
    ("table", "sqlite_stat1", "sqlite_stat1", "CREATE TABLE sqlite_stat1(tbl,idx,stat)"),
    ("table", "sqlite_stat4", "sqlite_stat4", "CREATE TABLE sqlite_stat4(tbl,idx,neq,nlt,ndlt,sample)"),
]
WORDS = ["ant", "bee", "cat", "dog", "eel", "fox", "gnu", "hen", "ibis", "jay", "koi", "lynx"]


class Layout:
    """Everything known about one base database: its script and where things are."""

    def __init__(self, r):
        self.ps = ps = r.choice([512, 512, 1024, 4096, 4096, 4096, 8192, 32768, 65536])
        self.usable = usable = ps
        self.av = r.choice([0, 0, 0, 1, 2, 2])
        self.enc = r.choice(["UTF-8"] * 6 + ["UTF-16le", "UTF-16be"])
        self.wal = r.random() < 0.12
        self.full = r.random() < (0.6 if ps < 4096 else 0.9)
        self.analyze = self.full and r.random() < 0.3

        entries = TABLES_SMALL + (TABLES_FULL + EXTRA_FULL if self.full else [])
        if self.analyze:
            entries = entries + STAT
        size = self._schema_bytes(entries)
        self.schema_fits = 108 + size + 48 <= usable
        # Without auto_vacuum a schema that outgrows page 1 moves the later roots.
        if not self.schema_fits and self.av == 0 and r.random() < 0.7:
            self.av = r.choice([1, 2])
        self.exact_roots = self.av != 0 or self.schema_fits
        self.entries = entries

        page = 3 if self.av else 2
        self.roots = {}
        for typ, name, _, _ in entries:
            if typ in ("view", "trigger"):
                continue
            self.roots[name] = page
            page += 1
            if name == "u":
                self.roots["u_auto"] = page
                page += 1
        # A schema bigger than page 1 takes pages of its own before any row is stored,
        # so the first free page is then only an estimate.
        self.first_free = page if self.schema_fits else page + size // (usable - 12) + 1

        self.lines = ["PRAGMA page_size = %d;" % ps, "PRAGMA auto_vacuum = %d;" % self.av]
        if self.enc != "UTF-8":
            self.lines.append("PRAGMA encoding = '%s';" % self.enc)
        if self.wal:
            self.lines.append("PRAGMA journal_mode = WAL;")
        self.lines += [e[3] + ";" for e in entries if not e[1].startswith("sqlite_")]
        if self.analyze:
            self.lines.append("ANALYZE;")
        self.anchors = []  # (offset, bytes, label): what the unpatched file should hold
        self._fill_ov(r)
        self._fill_s(r)
        self._fill_rest(r)
        self._schema_cells()

    def base(self, page):
        return (page - 1) * self.ps

    def _schema_bytes(self, entries):
        total = 0
        for i, (typ, name, tbl, sql) in enumerate(entries):
            cell, _ = make_cell([typ, name, tbl, 2, sql], self.enc, i + 1)
            total += len(cell) + 2
            if name == "u":
                cell, _ = make_cell(["index", "sqlite_autoindex_u_1", "u", 2, None], self.enc, i + 2)
                total += len(cell) + 2 + 8
        return total

    def _fill_ov(self, r):
        self.ov_blob = blob_for_pages(1, 9, self.usable)
        self.ov_rows = []
        for i, ch in enumerate("abc"):
            pages = r.choice([1, 2, 3]) if self.ps < 32768 else 1
            n = blob_for_pages(pages, r.randrange(0, 12), self.usable)
            self.ov_rows.append((n, overflow_shape(n, self.usable)))
            self.lines.append("INSERT INTO ov VALUES(%d, %s);" % (i + 1, blob_sql(n, ch)))
        n, (payload, local, pages) = self.ov_rows[0]
        self.ov_pages = pages
        cell_len = len(varint(payload)) + 1 + local + 4
        self.ov_cell = self.usable - cell_len
        if self.schema_fits:
            self.anchors.append((self.base(self.roots["ov"]) + self.usable - 4,
                                 struct.pack(">I", self.first_free), "ov overflow pointer"))

    def _fill_s(self, r):
        count = r.randrange(8, 11)
        rows = []
        for i in range(count):
            a = "%s-%s" % (WORDS[i], "q" * r.randrange(0, 4))
            b = r.choice([None, 0, 1, -1, 7, 127, -129, 300, 70000, 1 << 30, 1 << 40,
                          -(1 << 62), 2.5, -0.125, "x"])
            c = r.choice([None, b"", bytes(r.randrange(256) for _ in range(r.randrange(1, 9)))])
            rows.append((i + 1, a, b, c))
        self.s_count = count
        self.lines.append("INSERT INTO s VALUES %s;" % ", ".join(
            "(%s)" % ", ".join(map(sql_literal, row)) for row in rows))
        first = r.randrange(2, 4)
        deleted = [first] + ([first + r.randrange(2, 4)] if r.random() < 0.6 else [])
        self.lines.append("DELETE FROM s WHERE id IN (%s);" % ", ".join(map(str, deleted)))
        self.s_deleted = deleted

        self.pages = {}
        for name, make in (
            ("s", lambda row: make_cell([None, row[1], row[2], row[3]], self.enc, row[0])),
            ("s_a", lambda row: make_cell([row[1], row[0]], self.enc)),
        ):
            top = self.usable
            cells, free = [], []
            for row in rows:
                data, fields = make(row)
                top -= len(data)
                (free if row[0] in deleted else cells).append((top, data, fields))
            self.pages[name] = {"cells": cells, "free": free}
            if not self.exact_roots:
                continue
            base = self.base(self.roots[name])
            # header: type, first freeblock (the lowest one), number of cells, content start
            self.anchors.append((base, bytes([0x0D if name == "s" else 0x0A])
                                 + struct.pack(">HHH", free[-1][0], len(cells), top & 0xFFFF),
                                 name + " page header"))
            for j, (off, data, _) in enumerate(cells):
                self.anchors.append((base + 8 + 2 * j, struct.pack(">H", off), name + " cell pointer"))
                self.anchors.append((base + off, data, name + " cell"))
            chain = sorted(free)
            for j, (off, data, _) in enumerate(chain):
                nxt = chain[j + 1][0] if j + 1 < len(chain) else 0
                self.anchors.append((base + off, struct.pack(">HH", nxt, len(data)), name + " freeblock"))

    def _fill_rest(self, r):
        ps = self.ps
        self.rows = n = min(max(3 * ps // 40, 150), 2500)
        big_bytes = 0
        if self.full:
            self.lines.append(
                "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c WHERE n < %d) "
                "INSERT INTO big SELECT n, (n * 37) %% 101, printf('%%0*d', 10 + (n * 13) %% 40, n) FROM c;" % n)
            self.lines.append("UPDATE big SET v = printf('%%.*c', %d, 'z') || id WHERE id IN (5, 102, %d);"
                              % (ps + ps // 2, n - 3))
            self.lines.append(
                "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c WHERE n < %d) "
                "INSERT INTO w SELECT printf('k%%03d', n %% 50), n, printf('%%.*c', (n * 7) %% 90, 'w') FROM c;"
                % min(n, 500))
            self.lines.append(
                "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c WHERE n < 40) "
                "INSERT INTO u SELECT 'u' || n, n * n FROM c;")
            big_bytes = n * 24
        if self.analyze:
            self.lines.append("ANALYZE;")
        # Last, so that the first trunk of the freelist is the first page of row 2.
        self.lines.append("DELETE FROM ov WHERE id > 1;")
        if self.full:
            self.lines.append("DELETE FROM big WHERE id BETWEEN %d AND %d;" % (n // 3, n // 3 + n // 6))
        self.trunk = self.first_free + self.ov_pages if self.av != 1 else None
        if self.trunk and self.schema_fits:
            self.anchors.append((32, struct.pack(">I", self.trunk), "freelist head"))
        # A lower bound of the file's size in pages: damage stays inside it.
        self.safe_pages = self.first_free - 1 + self.ov_pages + big_bytes // ps
        if self.av != 1:
            self.safe_pages += self.ov_rows[1][1][2] + self.ov_rows[2][1][2]

    def _schema_cells(self):
        self.schema = []  # (page offset, bytes, fields, name)
        if not self.schema_fits:
            return
        top = self.usable
        for i, (typ, name, tbl, sql) in enumerate(self.entries):
            if name == "u":
                break  # the automatic index leaves a gap from here on
            root = 0 if typ in ("view", "trigger") else self.roots[name]
            data, fields = make_cell([typ, name, tbl, root, sql], self.enc, i + 1)
            top -= len(data)
            self.schema.append((top, data, fields, name))
            self.anchors.append((top, data, "schema cell " + name))


# ---------------------------------------------------------------- damage

def u16(v):
    return struct.pack(">H", v & 0xFFFF)


def u32(v):
    return struct.pack(">I", v & 0xFFFFFFFF)


def some_page(r, L):
    return r.choice([0, 1, 2, L.first_free - 1, L.first_free, L.trunk or 3, L.safe_pages,
                     L.safe_pages + 1, L.safe_pages + 1000, 0x7FFFFFFF, 0xFFFFFFFF,
                     r.choice(list(L.roots.values()))])


def near(r, old):
    """A byte close to the old one, or one that means something in a record."""
    pick = r.choice([old + 1, old - 1, old + 2, old - 2, old ^ 0x80, old ^ 1, old ^ 0x10,
                     0, 1, 5, 6, 7, 8, 9, 10, 11, 12, 13, 0x7F, 0x80, 0x81, 0xFF])
    return pick & 0xFF


def d_header(r, L):
    fields = [
        (0, lambda: bytes([r.randrange(256)])),
        (16, lambda: u16(r.choice([0, 1, 256, 512, 1024, 3000, 4096, 8192, 32768, 65535]))),
        (18, lambda: bytes([r.choice([0, 1, 2, 3, 255])])),
        (19, lambda: bytes([r.choice([0, 1, 2, 3, 255])])),
        (20, lambda: bytes([r.choice([1, 8, 32, 33, 64, 255])])),
        (21, lambda: bytes([r.choice([0, 63, 65, 255])])),
        (24, lambda: u32(r.randrange(1 << 32))),
        (28, lambda: u32(r.choice([0, 1, 2, L.safe_pages, L.safe_pages + 5, 1 << 20, 0xFFFFFFFF]))),
        (32, lambda: u32(some_page(r, L))),
        (36, lambda: u32(r.choice([0, 1, 2, 100, 0x7FFFFFFF, 0xFFFFFFFF]))),
        (40, lambda: u32(r.randrange(1 << 32))),
        (44, lambda: u32(r.choice([0, 1, 2, 3, 4, 5, 255]))),
        (48, lambda: u32(r.choice([1, 0x7FFFFFFF, 0x80000000, 0xFFFFFFFF, 10]))),
        (52, lambda: u32(r.choice([0, 1, 2, L.first_free - 1, L.first_free, 1000000]))),
        (56, lambda: u32(r.choice([0, 1, 2, 3, 4, 7]))),
        (60, lambda: u32(r.randrange(1 << 32))),
        (64, lambda: u32(r.choice([0, 1, 2]))),
        (72, lambda: bytes([r.randrange(1, 256)])),
        (92, lambda: u32(r.choice([0, 1, 2, 3, 0xFFFFFFFF]))),
        (96, lambda: u32(r.choice([0, 3000000, 3055000, 0xFFFFFFFF]))),
    ]
    # magic and page size make the whole file unreadable: keep them rare
    off, make = r.choice(fields[2:] if r.random() < 0.95 else fields[:2])
    out = [(off, make())]
    if off == 28 and r.random() < 0.3:
        out.append((92, u32(r.randrange(100))))
    return out


def any_page(r, L):
    pages = [1] + list(L.roots.values()) * 3 + [L.first_free, L.safe_pages]
    if L.trunk:
        pages.append(L.trunk)
    return r.choice(pages)


def hdr_of(L, page):
    return L.base(page) + (100 if page == 1 else 0)


def d_pagetype(r, L):
    return [(hdr_of(L, any_page(r, L)), bytes([r.choice([0, 1, 2, 5, 10, 13, 2, 5, 10, 13, 7, 255])]))]


def d_pagehdr(r, L):
    page = r.choice([1] + list(L.roots.values()))
    h = hdr_of(L, page)
    field = r.choice([1, 3, 3, 5, 5, 7, 8])
    edge = [0, 1, 4, 8, 12, L.usable - 4, L.usable - 1, L.usable, L.usable + 1, 0xFFFF]
    if field == 1:
        return [(h + 1, u16(r.choice(edge + [r.randrange(L.usable)])))]
    if field == 3:
        ncell = len(L.pages["s"]["cells"])
        return [(h + 3, u16(r.choice([0, 1, ncell - 1, ncell + 1, ncell + 2, 255, L.ps // 4, 0xFFFF])))]
    if field == 5:
        return [(h + 5, u16(r.choice(edge + [r.randrange(L.usable)])))]
    if field == 7:
        return [(h + 7, bytes([r.choice([1, 3, 4, 60, 61, 255])]))]
    return [(h + 8, u32(some_page(r, L)))]


def d_cellptr(r, L):
    name = r.choice(["s", "s", "s_a", "s_a"] + [n for n in L.roots])
    h = hdr_of(L, L.roots[name])
    if name in L.pages:
        cells = L.pages[name]["cells"]
        i = r.randrange(len(cells))
        here = 8
        old = cells[i][0]
        other = r.choice(cells)[0]
    else:
        i = r.randrange(0, 6)
        here = r.choice([8, 12])
        old = L.usable - r.randrange(4, 80)
        other = L.usable - r.randrange(4, 80)
    new = r.choice([0, 1, 8, old + 1, old - 1, old + 3, old - 4, other, L.usable - 3, L.usable - 1,
                    L.usable, 0xFFFF, r.randrange(L.usable)])
    return [(h + here + 2 * i, u16(new))]


def d_record(r, L):
    name = r.choice(["s", "s", "s_a"])
    group = L.pages[name]
    off, data, fields = r.choice(group["cells"])
    o, n, kind = r.choice(fields)
    at = o + r.randrange(n)
    new = near(r, data[at])
    out = [(L.base(L.roots[name]) + off + at, bytes([new]))]
    if kind.startswith("type") and r.random() < 0.1:
        out = [(L.base(L.roots[name]) + off + o, varint(r.choice([13 + 2 * 100000, 12 + 2 * 100000, 1 << 40, -1])))]
    return out


def d_schema(r, L):
    if not L.schema:
        return [(L.usable - r.randrange(1, L.usable - 100), bytes([r.randrange(256)]))]
    off, data, fields, _ = r.choice(L.schema)
    wanted = r.choice(["rootpage", "rootpage", "type", "any", "sql", "sql"])
    if wanted == "rootpage":
        for o, n, kind in fields:
            if kind == "value3" and n == 1:
                pages = [p for p in L.roots.values()] + [0, 1, L.first_free, 127, 255]
                return [(off + o, bytes([r.choice(pages) & 0xFF]))]
    if wanted == "sql":
        for o, n, kind in fields:
            if kind == "value4":
                at = o + r.randrange(n)
                return [(off + at, bytes([r.choice([data[at] ^ 0x20, ord(" "), ord("("), ord(")"),
                                                    ord(","), ord("'"), ord("x"), 0])]))]
    if wanted == "type":
        fields = [f for f in fields if f[2].startswith("type")] or fields
    o, n, _ = r.choice(fields)
    at = o + r.randrange(n)
    return [(off + at, bytes([near(r, data[at])]))]


def d_overflow(r, L):
    kind = r.choice(["cell", "next", "next", "last", "data"])
    if kind == "cell":
        return [(L.base(L.roots["ov"]) + L.usable - 4, u32(some_page(r, L)))]
    if kind == "next":
        return [(L.base(L.first_free + r.randrange(L.ov_pages)), u32(some_page(r, L)))]
    if kind == "last":
        return [(L.base(L.first_free + L.ov_pages - 1), u32(r.choice([L.first_free, L.first_free + 1, 1, 2])))]
    return [(L.base(L.first_free) + 4 + r.randrange(L.usable - 4), bytes([r.randrange(256)]))]


def d_freelist(r, L):
    if not L.trunk:
        return [(32, u32(some_page(r, L))), (36, u32(r.choice([1, 2, 5])))]
    t = L.base(L.trunk)
    kind = r.choice(["head", "count", "next", "nleaf", "leaf", "leaf"])
    if kind == "head":
        return [(32, u32(some_page(r, L)))]
    if kind == "count":
        return [(36, u32(r.choice([0, 1, 2, 3, 200, 0xFFFFFFFF])))]
    if kind == "next":
        return [(t, u32(r.choice([L.trunk, some_page(r, L)])))]
    if kind == "nleaf":
        return [(t + 4, u32(r.choice([0, 1, 2, L.usable // 4 - 8, L.usable // 4 - 2, L.usable // 4, 0xFFFFFFFF])))]
    return [(t + 8 + 4 * r.randrange(0, 4), u32(some_page(r, L)))]


def d_freeblock(r, L):
    name = r.choice(["s", "s_a"])
    group = L.pages[name]
    off, data, _ = r.choice(group["free"])
    base = L.base(L.roots[name])
    kind = r.choice(["next", "size", "size", "head"])
    if kind == "next":
        return [(base + off, u16(r.choice([off, off - 1, off + 2, off + len(data), 3, L.usable - 2, 0xFFFF])))]
    if kind == "size":
        return [(base + off + 2, u16(r.choice([0, 1, 3, len(data) - 1, len(data) + 1, len(data) + 8,
                                                L.usable - off, L.usable, 0xFFFF])))]
    cell = r.choice(group["cells"])[0]
    return [(base + 1, u16(r.choice([off + 1, off - 4, cell, 8, L.usable - 4])))]


def d_ptrmap(r, L):
    if not L.av:
        return d_random(r, L)
    page = r.randrange(3, max(4, min(L.safe_pages, L.first_free + 12)) + 1)
    at = L.base(2) + 5 * (page - 3)
    if r.random() < 0.5:
        return [(at, bytes([r.choice([0, 1, 2, 3, 4, 5, 6, 255])]))]
    return [(at + 1, u32(some_page(r, L)))]


def d_interior(r, L):
    names = [n for n in ("big", "big_kv", "w") if n in L.roots] or ["ov", "s"]
    page = L.roots[r.choice(names)]
    base = L.base(page)
    kind = r.choice(["right", "tail", "tail", "ptr", "child"])
    if kind == "right":
        return [(base + 8, u32(some_page(r, L)))]
    if kind == "tail":
        return [(base + L.usable - r.randrange(1, 40), bytes([r.randrange(256)]))]
    if kind == "ptr":
        return [(base + 12 + 2 * r.randrange(0, 4), u16(L.usable - r.randrange(1, 60)))]
    # table interior cells are at least 5 bytes, packed at the end of the page
    return [(base + L.usable - 5 * r.randrange(1, 5), u32(some_page(r, L)))]


def d_random(r, L):
    out = []
    for _ in range(r.choice([1, 1, 2, 4, 8])):
        page = r.randrange(1, L.safe_pages + 1)
        lo = 100 if page == 1 else 0
        at = r.choice([r.randrange(lo, L.ps), r.randrange(lo, lo + 16), r.randrange(L.ps - 64, L.ps)])
        out.append((L.base(page) + at, bytes(r.randrange(256) for _ in range(r.choice([1, 1, 2, 4])))))
    return out


DAMAGE = [(d_header, 12), (d_pagetype, 8), (d_pagehdr, 14), (d_cellptr, 12), (d_record, 18),
          (d_schema, 9), (d_overflow, 9), (d_freelist, 8), (d_freeblock, 7), (d_ptrmap, 5),
          (d_interior, 10), (d_random, 10)]


def make_patch(r, L):
    funcs = [f for f, _ in DAMAGE]
    weights = [w for _, w in DAMAGE]
    out = []
    for _ in range(r.choice([1] * 12 + [2] * 6 + [3, 4])):
        out += r.choices(funcs, weights)[0](r, L)
    # never before the file, never far behind it
    return [(max(0, off), data) for off, data in out]


# ---------------------------------------------------------------- the damaged scenario

def read_pool(L):
    n = L.rows
    pool = [
        "SELECT type, name, tbl_name, rootpage FROM sqlite_schema ORDER BY name, type;",
        "SELECT id, a, b, hex(c), typeof(b), typeof(c) FROM s ORDER BY id;",
        "SELECT a, id FROM s INDEXED BY s_a ORDER BY a, id;",
        "SELECT b, a FROM s NOT INDEXED ORDER BY b, a;",
        "SELECT id, a, quote(b) FROM s WHERE a BETWEEN 'b' AND 'h~' ORDER BY a, id;",
        "SELECT count(*), count(b), total(length(c)), min(a), max(a) FROM s;",
        "SELECT id, length(x), typeof(x), hex(substr(x, 1, 8)), hex(substr(x, -8)) FROM ov ORDER BY id;",
        "SELECT count(*), sum(length(x)), max(id) FROM ov;",
        "PRAGMA page_count;",
        "PRAGMA freelist_count;",
        "PRAGMA page_size;",
        "PRAGMA encoding;",
        "PRAGMA auto_vacuum;",
        "PRAGMA journal_mode;",
        "PRAGMA schema_version;",
        "PRAGMA table_info(s);",
        "SELECT name, count(*), sum(ncell), sum(payload), sum(unused), max(mx_payload) FROM dbstat GROUP BY name ORDER BY name;",
        "SELECT name, path, pageno, pagetype, ncell, payload, unused FROM dbstat ORDER BY name, path, pageno LIMIT 60;",
    ]
    if L.full:
        pool += [
            "SELECT count(*), sum(id), sum(k), sum(length(v)) FROM big;",
            "SELECT id, k, length(v), substr(v, 1, 30) FROM big ORDER BY id LIMIT 20;",
            "SELECT id, k, length(v) FROM big ORDER BY id DESC LIMIT 12;",
            "SELECT k, count(*) FROM big GROUP BY k ORDER BY k LIMIT 15;",
            "SELECT id, length(v) FROM big WHERE k = %d ORDER BY v, id;" % (n % 101),
            "SELECT id, k, hex(substr(v, -6)) FROM big WHERE id IN (1, 5, 50, 102, %d, %d) ORDER BY id;" % (n - 3, n),
            "SELECT k, substr(v, 1, 20), id FROM big ORDER BY k, v, id LIMIT 25;",
            "SELECT count(*), sum(n), sum(length(v)) FROM w;",
            "SELECT k, n, length(v) FROM w WHERE k = 'k007' ORDER BY k, n;",
            "SELECT k, n FROM w ORDER BY k DESC, n DESC LIMIT 10;",
            "SELECT x, y FROM u ORDER BY x, y LIMIT 12;",
            "SELECT count(*), sum(y) FROM u WHERE x > 'u2';",
            "SELECT y FROM u WHERE x = 'u17';",
            "SELECT id, a, substr(v, 1, 12) FROM v ORDER BY id, a, v LIMIT 12;",
            "SELECT count(*), max(what) FROM lg;",
            "SELECT s.a, count(w.n) FROM s LEFT JOIN w ON w.n = s.id GROUP BY s.a ORDER BY s.a;",
        ]
    if L.analyze:
        pool.append("SELECT tbl, idx, stat FROM sqlite_stat1 ORDER BY tbl, idx, stat;")
    return pool


def write_pool(r, L):
    big = blob_sql(L.ov_blob, "d")
    pool = [
        "INSERT INTO s(a, b, c) VALUES('mm', 5, X'0102');",
        "INSERT INTO s(a, b, c) WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c WHERE n < %d) "
        "SELECT printf('z%%03d', n), n, zeroblob(n %% 7) FROM c;" % r.choice([20, 80, 400]),
        "UPDATE s SET b = b + 1 WHERE id % 2 = 0;",
        "UPDATE s SET a = a || '-longer-than-before' WHERE id <= 5;",
        "UPDATE s SET a = upper(a);",
        "DELETE FROM s WHERE id IN (1, 4, %d);" % L.s_count,
        "REPLACE INTO s VALUES(%d, 'again', 1.5, X'ff');" % r.randrange(1, L.s_count + 1),
        "DELETE FROM s;",
        "INSERT INTO ov(x) VALUES(%s);" % big,
        "UPDATE ov SET x = %s WHERE id = 1;" % blob_sql(r.choice([1, 40, 2 * L.ps, L.ov_blob]), "e"),
        "DELETE FROM ov WHERE id = 1;",
        "CREATE TABLE nt(z, y);",
        "INSERT INTO nt SELECT a, id FROM s;",
        "CREATE INDEX s_b ON s(b, c);",
        "ALTER TABLE s ADD COLUMN d DEFAULT 7;",
        "REINDEX;",
        "ANALYZE;",
        "VACUUM;",
        "VACUUM INTO 'copy.db';",
        "PRAGMA incremental_vacuum(%d);" % r.choice([1, 3, 1000]),
        "PRAGMA user_version = 77;",
        "PRAGMA journal_mode = %s;" % r.choice(["WAL", "DELETE", "TRUNCATE", "PERSIST", "MEMORY"]),
    ]
    if L.full:
        pool += [
            "INSERT INTO big SELECT id + 100000, k, v FROM big WHERE id < 60;",
            "UPDATE big SET v = v || 'u' WHERE k < 5;",
            "UPDATE big SET k = k + 1 WHERE id % 11 = 0;",
            "DELETE FROM big WHERE id % 3 = 0;",
            "DELETE FROM big WHERE k = 9;",
            "DELETE FROM big WHERE id > %d;" % (L.rows // 2),
            "INSERT INTO big(k, v) VALUES(7, printf('%%.*c', %d, 'n'));" % (2 * L.ps),
            "INSERT INTO w VALUES('k007', 100001, 'new'), ('a', 1, 'first'), ('zzz', 2, 'last');",
            "DELETE FROM w WHERE k < 'k010';",
            "UPDATE w SET v = v || v WHERE n % 5 = 0;",
            "INSERT OR REPLACE INTO u VALUES('u1', 99), ('u7', 98);",
            "INSERT INTO u VALUES('u3', 1) ON CONFLICT(x) DO UPDATE SET y = y + 1;",
            "DELETE FROM u WHERE y % 2 = 1;",
        ]
    return pool


def damaged_sql(r, L):
    lines = []
    if r.random() < 0.35:
        lines.append("PRAGMA cell_size_check = ON;")
    if r.random() < 0.15:
        lines.append("PRAGMA cache_size = %d;" % r.choice([1, 5, 10]))
    if r.random() < 0.1:
        lines.append("PRAGMA secure_delete = %s;" % r.choice(["ON", "FAST"]))
    if r.random() < 0.08:
        lines.append("PRAGMA writable_schema = ON;")
    reads = read_pool(L)
    writes = write_pool(r, L)
    checks = ["PRAGMA integrity_check;", "PRAGMA quick_check;", "PRAGMA integrity_check(s);",
              "PRAGMA integrity_check(3);", "PRAGMA foreign_key_check;"]
    lines += r.sample(reads, r.randrange(6, 11))
    lines.append(r.choice(checks[:2]))
    lines += r.sample(reads, 2)
    txn = r.choice([None, None, None, ("BEGIN;", "ROLLBACK;"), ("BEGIN;", "COMMIT;"),
                    ("SAVEPOINT p;", "ROLLBACK TO p;"), ("SAVEPOINT p;", "RELEASE p;")])
    if txn:
        lines.append(txn[0])
    for _ in range(r.randrange(3, 9)):
        write = r.choice(writes)
        if write.endswith("= PERSIST;"):
            # A persistent journal holds randomly salted checksums; cut to its zeroed
            # header it is the same on every run.
            lines.append("PRAGMA journal_size_limit = 28;")
        lines.append(write)
        if r.random() < 0.3:
            lines.append(r.choice(reads + checks))
    if r.random() < 0.15:  # rare: later statements on a dropped object only fail
        lines.append(r.choice(["DROP TABLE ov;", "DROP TABLE s;", "DROP INDEX s_a;"]
                              + (["DROP TABLE big;", "DROP TABLE w;"] if L.full else [])))
    if txn:
        lines.append(txn[1])
    lines.append("PRAGMA integrity_check;")
    lines += r.sample(reads, 4)
    if r.random() < 0.12:
        lines.append(".dump")
    return lines


# ---------------------------------------------------------------- unusual, valid schemas

def qid(r, name):
    """One of the ways SQL can quote this identifier."""
    ways = ['"%s"' % name.replace('"', '""')]
    if "]" not in name:
        ways.append("[%s]" % name)
    ways.append("`%s`" % name.replace("`", "``"))
    return r.choice(ways)


def dq(name):
    return '"%s"' % name.replace('"', '""')


ODD = ["a b", 'a"b', "a'b", "a]b", "a`b", "[x]", "select", "table", "order", "1abc", "é漢😀", "", " ",
       "rowid", "_rowid_", "oid", "a.b", "main", "temp", "%s%n", "x;y", "--c", "/*c*/", ".quit",
       "a\tb", "NULL", "true", "current_time", "ß", "ǅ", "SQLITEX", "a,b", "(a)", "?1", ":x", "@y", "$z"]


def long_name(r, tag):
    unit = r.choice(["n", "Ab_", "é", "x y", 'q"', "漢字"])
    return tag + unit * (r.choice([64, 126, 127, 128, 255, 1000, 4000]) // len(unit))


def u_names(r):
    long = r.random() < 0.5
    pick = (lambda tag: long_name(r, tag)) if long else None
    if long:
        t, t2, idx, view, trig = (pick(x) for x in ("t", "u", "i", "v", "g"))
        cols = [pick("c%d" % i) for i in range(3)]
    else:
        names = r.sample(ODD, 9)
        t, t2, idx, view, trig = ("t" + names[0], names[1], "i" + names[2], "v" + names[3], "g" + names[4])
        cols = names[5:8]
    Q = lambda n: qid(r, n)
    c0, c1, c2 = cols
    base = [
        "PRAGMA page_size = %d;" % r.choice([512, 1024, 4096]),
        "CREATE TABLE %s(%s INTEGER PRIMARY KEY, %s TEXT, %s);" % (Q(t), Q(c0), Q(c1), Q(c2)),
        "CREATE TABLE %s(%s, %s UNIQUE, FOREIGN KEY(%s) REFERENCES %s(%s) ON DELETE CASCADE ON UPDATE CASCADE);"
        % (Q(t2), Q(c0), Q(c1), Q(c0), Q(t), Q(c0)),
        "CREATE INDEX %s ON %s(%s, %s DESC);" % (Q(idx), Q(t), Q(c1), Q(c2)),
        "CREATE VIEW %s AS SELECT %s, %s AS %s, count(*) FROM %s GROUP BY 1, 2;"
        % (Q(view), Q(c0), Q(c1), Q(c2), Q(t)),
        "CREATE TRIGGER %s AFTER INSERT ON %s BEGIN INSERT INTO %s VALUES(new.%s, new.%s); END;"
        % (Q(trig), Q(t), Q(t2), Q(c0), Q(c1)),
    ]
    for i in range(1, 8):
        base.append("INSERT INTO %s VALUES(%d, 'v%d', %s);" % (Q(t), i, i, r.choice(["1", "'z'", "X'00ff'", "NULL", "2.5"])))
    new = r.choice(ODD + [long_name(r, "z")])
    sql = [
        ".headers on",
        "SELECT * FROM %s ORDER BY 1, 2, 3;" % Q(t),
        "SELECT * FROM %s ORDER BY 1, 2;" % Q(t2),
        "SELECT * FROM %s ORDER BY 1, 2, 3;" % Q(view),
        "SELECT %s, %s FROM %s WHERE %s > 'v2' ORDER BY 1, 2;" % (Q(c0), Q(c1), Q(t), Q(c1)),
        "EXPLAIN QUERY PLAN SELECT %s FROM %s WHERE %s = 'v2';" % (Q(c2), Q(t), Q(c1)),
        "SELECT type, name, tbl_name, sql FROM sqlite_schema ORDER BY type, name;",
        "PRAGMA table_xinfo(%s);" % dq(t),
        "PRAGMA index_list(%s);" % dq(t),
        "PRAGMA index_xinfo(%s);" % dq(idx),
        "PRAGMA foreign_key_list(%s);" % dq(t2),
        ".tables",
        ".schema",
        "DELETE FROM %s WHERE %s = 3;" % (Q(t), Q(c0)),
        "UPDATE %s SET %s = %s + 100 WHERE %s = 4;" % (Q(t), Q(c0), Q(c0), Q(c0)),
        "ALTER TABLE %s RENAME COLUMN %s TO %s;" % (Q(t), Q(c1), Q(new)),
        "SELECT sql FROM sqlite_schema ORDER BY name, type;",
        "ALTER TABLE %s RENAME TO %s;" % (Q(t), Q(new + "_t")),
        "SELECT sql FROM sqlite_schema ORDER BY name, type;",
        "INSERT INTO %s VALUES(50, 'after', 0);" % Q(new + "_t"),
        "SELECT * FROM %s ORDER BY 1, 2, 3;" % Q(view),
        "ALTER TABLE %s DROP COLUMN %s;" % (Q(new + "_t"), Q(c2)),
        "PRAGMA foreign_key_check;",
        "PRAGMA integrity_check;",
        "VACUUM;",
        ".dump",
        ".headers off",
        "SELECT * FROM %s ORDER BY 1, 2;" % Q(new + "_t"),
    ]
    return base, sql, []


def u_manycols(r):
    n = r.choice([64, 127, 128, 130, 500, 1000, 1999, 2000, 2000])
    ps = r.choice([512, 1024, 4096, 65536])
    decl = []
    for i in range(n):
        decl.append("c%d%s" % (i, r.choice(["", "", " INTEGER", " TEXT", " REAL", " BLOB", " NUMERIC",
                                            " DEFAULT %d" % i, " TEXT COLLATE NOCASE"])))
    wr = r.random() < 0.25
    create = "CREATE TABLE m(%s%s)%s;" % (", ".join(decl), ", PRIMARY KEY(c1, c0)" if wr else "",
                                          " WITHOUT ROWID" if wr else "")
    base = ["PRAGMA page_size = %d;" % ps, create]
    idx_cols = ", ".join("c%d" % i for i in sorted(r.sample(range(n), r.choice([3, 30, 64]))))
    values = []
    for row in range(3):
        vals = [r.choice(["NULL", "0", "1", str(i * 1000 + row), "'t%d'" % i, "'%s'" % ("w" * r.randrange(0, 20)),
                          "2.5", "X'%02x'" % (i % 256)]) for i in range(n)]
        vals[0], vals[1] = str(row + 1), "'k%d'" % row
        values.append("(%s)" % ", ".join(vals))
    base += ["INSERT INTO m VALUES %s;" % ", ".join(values), "CREATE INDEX mi ON m(%s);" % idx_cols]
    last = "c%d" % (n - 1)
    mid = "c%d" % (n // 2)
    sql = [
        "SELECT * FROM m ORDER BY c0, c1;",
        "SELECT c0, %s, %s, typeof(%s) FROM m ORDER BY c0, c1;" % (mid, last, last),
        "SELECT count(*), sum(length(sql)) FROM sqlite_schema;",
        "SELECT count(*), max(cid), group_concat(type, ',') FROM pragma_table_info('m');",
        "INSERT INTO m(c0, c1) VALUES(9, 'nine');",
        "UPDATE m SET %s = 'updated', c2 = %s WHERE c0 = 2;" % (last, mid),
        "UPDATE m SET %s = printf('%%.*c', %d, 'L') WHERE c0 = 1;" % (mid, 3 * ps),
        "SELECT c0, length(%s), %s FROM m ORDER BY c0, c1;" % (mid, last),
        "ALTER TABLE m ADD COLUMN extra DEFAULT 'e';",
        "SELECT c0, extra, %s FROM m ORDER BY c0, c1;" % last,
        "ALTER TABLE m DROP COLUMN %s;" % r.choice(["c2", mid, last, "extra"]),
        "PRAGMA integrity_check;",
        "SELECT name, pagetype, ncell, payload, unused FROM dbstat ORDER BY name, path;",
        "CREATE TABLE m2 AS SELECT * FROM m;",
        "SELECT * FROM m2 ORDER BY c0, c1;",
        "CREATE VIEW mv AS SELECT * FROM m, m AS o;",
        "SELECT count(*) FROM mv;",
        "VACUUM;",
        "PRAGMA quick_check;",
    ]
    if n <= 128:
        sql.append(".dump")
    if r.random() < 0.15:  # one column over the limit
        sql.append("CREATE TABLE m3(%s);" % ", ".join("c%d" % i for i in range(2001)))
    return base, sql, []


def u_sequence(r):
    base = [
        "CREATE TABLE a(id INTEGER PRIMARY KEY AUTOINCREMENT, x);",
        "CREATE TABLE b(id INTEGER PRIMARY KEY AUTOINCREMENT, y);",
        "CREATE TABLE lg(z);",
        "CREATE TRIGGER t AFTER INSERT ON a WHEN new.id < 1000 BEGIN INSERT INTO b(y) VALUES(new.x); END;",
        "INSERT INTO a(x) VALUES('one'), ('two'), ('three');",
    ]
    edits = [
        "UPDATE sqlite_sequence SET seq = %s WHERE name = 'a';" % r.choice(
            ["100", "-5", "0", "'50'", "'abc'", "2.9", "NULL", "X'31'", "9223372036854775806",
             "9223372036854775807", "1e30"]),
        "DELETE FROM sqlite_sequence WHERE name = 'a';",
        "DELETE FROM sqlite_sequence;",
        "INSERT INTO sqlite_sequence VALUES('a', %d);" % r.choice([1, 500, -1]),
        "INSERT INTO sqlite_sequence VALUES('b', 7000);",
        "INSERT INTO sqlite_sequence VALUES(NULL, NULL);",
        "INSERT INTO sqlite_sequence VALUES('nosuch', 3);",
        "UPDATE sqlite_sequence SET name = 'A' WHERE name = 'a';",
    ]
    base += r.sample(edits, r.randrange(0, 3))
    ops = edits + [
        "INSERT INTO a(x) VALUES('n');",
        "INSERT INTO a DEFAULT VALUES;",
        "INSERT INTO a VALUES(%s, 'explicit');" % r.choice(["9223372036854775807", "-3", "200", "0"]),
        "INSERT INTO a(x) SELECT x FROM a;",
        "INSERT OR REPLACE INTO a VALUES(2, 'repl');",
        "INSERT INTO a VALUES(2, 'up') ON CONFLICT(id) DO UPDATE SET x = 'upd';",
        "UPDATE a SET id = id + 1000 WHERE id = 1;",
        "DELETE FROM a WHERE id > 2;",
        "DELETE FROM a;",
        "ALTER TABLE a RENAME TO c;",
        "ALTER TABLE c RENAME TO a;",
        "DROP TABLE b;",
        "DROP TABLE sqlite_sequence;",
        "CREATE TABLE d(id INTEGER PRIMARY KEY AUTOINCREMENT);",
        "INSERT INTO d DEFAULT VALUES;",
        "VACUUM;",
        "REINDEX;",
        "ANALYZE;",
    ]
    look = [
        "SELECT name, quote(seq), typeof(seq), rowid FROM sqlite_sequence ORDER BY rowid;",
        "SELECT id, x FROM a ORDER BY id;",
        "SELECT id, y FROM b ORDER BY id;",
        "SELECT last_insert_rowid(), changes();",
    ]
    sql = list(look)
    for _ in range(r.randrange(8, 16)):
        sql.append(r.choice(ops))
        sql.append(r.choice(look))
    sql += look + ["PRAGMA integrity_check;", ".dump"]
    return base, sql, []


def u_legacy_alter(r):
    base = [
        "CREATE TABLE p(id INTEGER PRIMARY KEY, name TEXT);",
        "CREATE TABLE ch(id INTEGER PRIMARY KEY, pid INTEGER REFERENCES p(id), v INTEGER CHECK (ch.v > 0));",
        "CREATE INDEX ch_pid ON ch(pid) WHERE v > 1;",
        "CREATE VIEW vp AS SELECT p.name, ch.v FROM p JOIN ch ON ch.pid = p.id;",
        "CREATE TRIGGER chi AFTER INSERT ON ch BEGIN UPDATE p SET name = name || '+' WHERE id = new.pid; END;",
        "INSERT INTO p VALUES(1, 'a'), (2, 'b');",
        "INSERT INTO ch VALUES(1, 1, 5), (2, 2, 6), (3, 1, 1);",
    ]
    if r.random() < 0.5:
        base += ["PRAGMA foreign_keys = OFF;", "PRAGMA legacy_alter_table = ON;",
                 "ALTER TABLE p RENAME TO p_old;",
                 "CREATE TABLE p(id INTEGER PRIMARY KEY, name TEXT, extra DEFAULT 1);",
                 "INSERT INTO p(id, name) SELECT id, name FROM p_old WHERE id = 1;"]
    ops = [
        "PRAGMA legacy_alter_table = ON;",
        "PRAGMA legacy_alter_table = OFF;",
        "PRAGMA foreign_keys = OFF;",
        "PRAGMA foreign_keys = ON;",
        "ALTER TABLE p RENAME TO p2;",
        "ALTER TABLE p2 RENAME TO p;",
        "ALTER TABLE ch RENAME TO ch2;",
        "ALTER TABLE ch2 RENAME TO ch;",
        "ALTER TABLE p RENAME COLUMN name TO title;",
        "ALTER TABLE ch RENAME COLUMN v TO val;",
        "ALTER TABLE ch ADD COLUMN w DEFAULT 'w';",
        "ALTER TABLE ch DROP COLUMN pid;",
        "DROP TABLE p;",
        "DROP TABLE p_old;",
        "CREATE TABLE p(id INTEGER PRIMARY KEY, name TEXT);",
        "CREATE TABLE p2(id, name);",
        "DROP VIEW vp;",
    ]
    look = [
        "SELECT type, name, tbl_name, sql FROM sqlite_schema ORDER BY type, name;",
        "SELECT * FROM vp ORDER BY 1, 2;",
        "SELECT * FROM ch ORDER BY 1, 2, 3;",
        "SELECT * FROM p ORDER BY 1, 2;",
        "INSERT INTO ch(pid) VALUES(1);",
        "INSERT INTO ch VALUES(NULL, 2, 3);",
        "PRAGMA foreign_key_check;",
        "PRAGMA integrity_check;",
    ]
    sql = []
    for _ in range(r.randrange(6, 12)):
        sql.append(r.choice(ops))
        sql += r.sample(look, r.randrange(1, 3))
    sql += [".schema", "VACUUM;", "PRAGMA quick_check;", ".dump"]
    return base, sql, []


def u_writable(r):
    base = [
        "PRAGMA page_size = %d;" % r.choice([512, 1024, 4096]),
        "CREATE TABLE t(a INTEGER, b TEXT, c);",
        "CREATE INDEX tb ON t(b);",
        "CREATE TABLE o(k TEXT PRIMARY KEY, v) WITHOUT ROWID;",
        "CREATE VIEW vt AS SELECT a, b FROM t WHERE a > 1;",
        "CREATE TRIGGER tg AFTER DELETE ON t BEGIN DELETE FROM o WHERE k = old.b; END;",
        "INSERT INTO t VALUES(1, 'beta', 10), (2, 'Alpha', NULL), (3, 'gamma', 'x'), (4, NULL, 2.5), (5, 'BETA', X'01');",
        "INSERT INTO o VALUES('beta', 1), ('Alpha', 2), ('z', 3);",
    ]

    def sql_of(name, text):
        return "UPDATE sqlite_schema SET sql = '%s' WHERE name = '%s';" % (text.replace("'", "''"), name)

    table = [
        "CREATE TABLE t(a INTEGER, b TEXT, c, d DEFAULT 'added')",
        "CREATE TABLE t(a INTEGER, b TEXT)",
        "CREATE TABLE t(a REAL, b INTEGER, c TEXT)",
        "CREATE TABLE t(a INTEGER NOT NULL, b TEXT NOT NULL, c NOT NULL)",
        "CREATE TABLE t(a INTEGER CHECK (a < 3), b TEXT, c)",
        "CREATE TABLE t(a INTEGER, b TEXT COLLATE NOCASE, c)",
        "CREATE TABLE t(a INTEGER PRIMARY KEY, b TEXT, c)",
        "CREATE TABLE t(a INTEGER, b TEXT UNIQUE, c)",
        "CREATE TABLE t(a INTEGER, b TEXT, c, g AS (a * 2))",
        "CREATE TABLE t(a INTEGER, b TEXT, c) STRICT",
        "CREATE TABLE t(a INTEGER, b TEXT, c ANY) STRICT",
        "CREATE TABLE t(a INTEGER, b TEXT, c, PRIMARY KEY(a)) WITHOUT ROWID",
        "CREATE TABLE other(a INTEGER, b TEXT, c)",
        "CREATE TABLE t(a INTEGER, b TEXT, c,)",
        "CREATE TABLE t(a INTEGER, a TEXT, c)",
        "CREATE VIEW t AS SELECT 1",
        "garbage",
        "",
    ]
    edits = [sql_of("t", x) for x in table] + [
        sql_of("tb", x) for x in (
            "CREATE INDEX tb ON t(b DESC)", "CREATE INDEX tb ON t(b COLLATE NOCASE)",
            "CREATE UNIQUE INDEX tb ON t(b COLLATE NOCASE)", "CREATE INDEX tb ON t(a)",
            "CREATE INDEX tb ON t(nosuch)", "CREATE INDEX tb ON t(b) WHERE a > 2",
            "CREATE INDEX tb ON t(lower(b))")
    ] + [
        sql_of("o", "CREATE TABLE o(k TEXT COLLATE NOCASE PRIMARY KEY DESC, v) WITHOUT ROWID"),
        sql_of("o", "CREATE TABLE o(k TEXT, v)"),
        sql_of("vt", "CREATE VIEW vt AS SELECT * FROM nosuch"),
        sql_of("vt", "CREATE VIEW vt AS SELECT * FROM vt"),
        sql_of("tg", "CREATE TRIGGER tg AFTER DELETE ON t BEGIN SELECT RAISE(ABORT, 'no'); END"),
        "UPDATE sqlite_schema SET rootpage = (SELECT rootpage FROM sqlite_schema WHERE name = 'tb') WHERE name = 't';",
        "UPDATE sqlite_schema SET rootpage = (SELECT rootpage FROM sqlite_schema WHERE name = 'o') WHERE name = 't';",
        "UPDATE sqlite_schema SET rootpage = (SELECT rootpage FROM sqlite_schema WHERE name = 't') WHERE name = 'tb';",
        "UPDATE sqlite_schema SET rootpage = %d WHERE name = '%s';" % (r.choice([0, 1, 2, 99, -1]), r.choice(["t", "tb", "o"])),
        "UPDATE sqlite_schema SET tbl_name = 'o' WHERE name = 'tb';",
        "UPDATE sqlite_schema SET type = '%s' WHERE name = 'tb';" % r.choice(["table", "view", "junk"]),
        "UPDATE sqlite_schema SET name = 'T2' WHERE name = 't';",
        "UPDATE sqlite_schema SET sql = NULL WHERE name = '%s';" % r.choice(["t", "tb", "vt", "tg"]),
        "DELETE FROM sqlite_schema WHERE name = '%s';" % r.choice(["t", "tb", "o", "vt", "tg"]),
        "INSERT INTO sqlite_schema VALUES('index', 'sqlite_autoindex_t_1', 't', 0, NULL);",
        "INSERT INTO sqlite_schema VALUES('view', 'vx', 'vx', 0, 'CREATE VIEW vx AS SELECT count(*) FROM t');",
        "INSERT INTO sqlite_schema SELECT * FROM sqlite_schema WHERE name = '%s';" % r.choice(["t", "tb", "vt"]),
    ]
    chosen = r.sample(edits, r.choice([1, 1, 1, 2, 3]))
    look = [
        "SELECT type, name, tbl_name, rootpage, sql FROM sqlite_schema ORDER BY name, type, rootpage, sql;",
        "SELECT rowid, * FROM t ORDER BY 1, 2, 3, 4;",
        "SELECT b, a FROM t WHERE b >= 'A' ORDER BY b, a;",
        "SELECT b FROM t WHERE b = 'beta' ORDER BY b;",
        "SELECT k, v FROM o ORDER BY k, v;",
        "SELECT * FROM vt ORDER BY 1, 2;",
        "PRAGMA table_xinfo(t);",
        "PRAGMA index_list(t);",
        "PRAGMA integrity_check;",
        "PRAGMA quick_check;",
    ]
    writes = [
        "INSERT INTO t(a, b) VALUES(6, 'delta');",
        "UPDATE t SET b = b || '!' WHERE a < 3;",
        "DELETE FROM t WHERE a = 3;",
        "INSERT INTO o VALUES('new', 4);",
        "ALTER TABLE t ADD COLUMN e;",
        "ALTER TABLE t RENAME TO t3;",
        "REINDEX;",
        "ANALYZE;",
        "VACUUM;",
    ]
    sql = []
    if r.random() < 0.5:
        base += ["PRAGMA writable_schema = ON;"] + chosen
    else:
        sql += ["PRAGMA writable_schema = ON;"] + chosen
        sql += [r.choice(["PRAGMA writable_schema = RESET;", "PRAGMA writable_schema = OFF;",
                          "PRAGMA schema_version = 99;"])]
    if r.random() < 0.4:
        sql.append("PRAGMA writable_schema = ON;")
    sql += r.sample(look, 7)
    for _ in range(r.randrange(2, 6)):
        sql.append(r.choice(writes))
        sql.append(r.choice(look))
    sql += ["PRAGMA integrity_check;", look[0], ".dump"]
    return base, sql, []


def u_stats(r):
    base = [
        "PRAGMA page_size = %d;" % r.choice([512, 1024, 4096]),
        "CREATE TABLE t(a, b, c TEXT);",
        "CREATE INDEX ta ON t(a);",
        "CREATE INDEX tbc ON t(b, c);",
        "CREATE TABLE d(a PRIMARY KEY, n) WITHOUT ROWID;",
        "WITH RECURSIVE s(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM s WHERE n < 600) "
        "INSERT INTO t SELECT n % 7, n % 101, printf('c%04d', n) FROM s;",
        "INSERT INTO d SELECT DISTINCT a, a * 2 FROM t;",
        "ANALYZE;",
    ]
    stat = lambda: r.choice(["600 1", "1 600", "0 0", "600 600 600", "", "x y z", "600", "-1 -1",
                             "99999999999999999999 1", "600 2 unordered", "600 2 noskipscan", "600 2 sz=1",
                             "600 2 sz=100000"])
    edits = [
        "UPDATE sqlite_stat1 SET stat = '%s' WHERE idx = 'ta';" % stat(),
        "UPDATE sqlite_stat1 SET stat = '%s' WHERE idx = 'tbc';" % stat(),
        "UPDATE sqlite_stat1 SET stat = NULL WHERE tbl = 't';",
        "INSERT INTO sqlite_stat1 VALUES('t', 'nosuch', '5 5');",
        "INSERT INTO sqlite_stat1 VALUES(NULL, NULL, NULL);",
        "DELETE FROM sqlite_stat1;",
        "UPDATE sqlite_stat4 SET sample = X'%s' WHERE idx = 'ta';" % r.choice(["", "00", "02010100", "0381800001", "ffffffff"]),
        "UPDATE sqlite_stat4 SET neq = '%s';" % stat(),
        "UPDATE sqlite_stat4 SET nlt = '%s' WHERE idx = 'tbc';" % stat(),
        "UPDATE sqlite_stat4 SET sample = zeroblob(%d) WHERE rowid %% 3 = 0;" % r.choice([1, 9, 500]),
        "DELETE FROM sqlite_stat4 WHERE rowid % 2 = 0;",
        "UPDATE sqlite_stat4 SET idx = 'tbc' WHERE idx = 'ta';",
        "DROP TABLE sqlite_stat4;",
    ]
    base += r.sample(edits, r.randrange(1, 5))
    queries = [
        "SELECT count(*), min(c), max(c) FROM t WHERE a = 3 AND b = 5;",
        "SELECT count(*), sum(b) FROM t WHERE a BETWEEN 2 AND 4 AND b > 90;",
        "SELECT c FROM t WHERE b = 7 ORDER BY c;",
        "SELECT c FROM t WHERE c > 'c0590' ORDER BY c;",
        "SELECT a, count(*) FROM t WHERE b IN (1, 2, 3) GROUP BY a ORDER BY a;",
        "SELECT t.c, d.n FROM d JOIN t ON t.a = d.a WHERE t.b = 1 ORDER BY t.c, d.n;",
        "SELECT count(*) FROM t WHERE a = 1 OR b = 2;",
        "SELECT DISTINCT a FROM t ORDER BY a;",
    ]
    sql = ["SELECT tbl, idx, stat FROM sqlite_stat1 ORDER BY tbl, idx, stat;"]
    for q in r.sample(queries, 5):
        sql += ["EXPLAIN QUERY PLAN " + q, q]
    sql += r.sample(edits, 2) + ["ANALYZE sqlite_schema;"]
    for q in r.sample(queries, 3):
        sql += ["EXPLAIN QUERY PLAN " + q, q]
    sql += ["PRAGMA integrity_check;", "ANALYZE;",
            "SELECT tbl, idx, stat FROM sqlite_stat1 ORDER BY tbl, idx, stat;"]
    return base, sql, []


def u_reserved(r):
    """A valid database with reserved bytes at the end of every page (empty, then patched)."""
    ps = r.choice([512, 1024, 4096, 65536])
    reserve = r.choice([1, 2, 8, 12, 31, 32] if ps == 512 else [1, 4, 16, 32, 40, 200, 255])
    enc = r.choice(["UTF-8", "UTF-8", "UTF-16le", "UTF-16be"])
    av = r.choice([0, 0, 1, 2])
    base = ["PRAGMA page_size = %d;" % ps, "PRAGMA auto_vacuum = %d;" % av,
            "PRAGMA encoding = '%s';" % enc,
            # the encoding is stored only once a table has existed
            "CREATE TABLE z(a);", "DROP TABLE z;", "PRAGMA user_version = 5;"]
    patch = [(20, bytes([reserve])), (105, u16(ps - reserve))]
    u = ps - reserve
    sizes = sorted({1, u - 36, u - 35, u - 34, u - 4, u, 2 * u - 40, 3 * u, (u - 12) * 64 // 255 - 23})
    sql = [
        "CREATE TABLE t(id INTEGER PRIMARY KEY, x BLOB, y TEXT);",
        "CREATE INDEX ty ON t(y);",
        "CREATE TABLE w(k TEXT PRIMARY KEY, v) WITHOUT ROWID;",
    ]
    for i, n in enumerate(r.sample(sizes, 6)):
        sql.append("INSERT INTO t VALUES(%d, %s, printf('%%.*c', %d, '%s'));"
                   % (i + 1, blob_sql(max(1, n + r.randrange(-3, 4)), "f"), max(1, n // 2), "abcdef"[i]))
    sql += [
        "INSERT INTO w SELECT y, length(x) FROM t;",
        "WITH RECURSIVE c(n) AS (SELECT 100 UNION ALL SELECT n + 1 FROM c WHERE n < %d) "
        "INSERT INTO t SELECT n, zeroblob(n %% 50), 'r' || n FROM c;" % r.choice([150, 600]),
        "PRAGMA integrity_check;",
        "DELETE FROM t WHERE id % 3 = 0;",
        "UPDATE t SET y = y || y WHERE id < 10;",
        "SELECT id, length(x), length(y), substr(y, 1, 5) FROM t ORDER BY id LIMIT 40;",
        "SELECT k = y, v FROM w JOIN t ON k = y ORDER BY v, 1;",
        "SELECT name, count(*), sum(ncell), sum(payload), sum(unused) FROM dbstat GROUP BY name ORDER BY name;",
        "PRAGMA freelist_count;",
        "PRAGMA incremental_vacuum(2);",
        "VACUUM INTO 'copy.db';",
        "VACUUM;",
        "PRAGMA page_count;",
        "PRAGMA integrity_check;",
    ]
    return base, sql, patch


UNUSUAL = [(u_names, 3), (u_manycols, 2), (u_sequence, 2), (u_legacy_alter, 2), (u_writable, 4),
           (u_stats, 2), (u_reserved, 2)]


# ---------------------------------------------------------------- cases

def make_case(seed, i):
    """-> (case lines, base lines, patch [(offset, bytes)], Layout or None)"""
    r = random.Random("damaged %d %d" % (seed, i))
    if r.random() < 0.2:
        func = r.choices([f for f, _ in UNUSUAL], [w for _, w in UNUSUAL])[0]
        base, sql, patch = func(r)
        return sql, base, patch, None
    L = Layout(r)
    patch = make_patch(r, L)
    return damaged_sql(r, L), L.lines, patch, L


def text(lines):
    return ("".join(line + "\n" for line in lines)).encode("utf-8")


def patch_text(patch):
    return "".join("%d %s\n" % (off, data.hex()) for off, data in patch).encode("ascii")


def generate(seed, count, out):
    os.makedirs(out, exist_ok=True)
    for i in range(count):
        sql, base, patch, _ = make_case(seed, i)
        stem = os.path.join(out, "damaged-%d-%05d" % (seed, i))
        for suffix, data in ((".sql", text(sql)), (".base.sql", text(base)),
                             (".patch", patch_text(patch) if patch else None)):
            if data is not None:
                with open(stem + suffix, "wb") as f:
                    f.write(data)


def selfcheck(seed, count):
    """Compare the layout model with files the original shell really writes (CI only)."""
    shell = os.environ["ORIG_SQLITE3"]
    checked, wrong, base_errors = 0, {}, []
    statements, errors = 0, 0

    def run(cwd, script):
        return subprocess.run([shell, "-batch", "test.db"], cwd=cwd, input=script,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60)

    for i in range(count):
        sql, base, patch, L = make_case(seed, i)
        with tempfile.TemporaryDirectory() as tmp:
            db = os.path.join(tmp, "test.db")
            p = run(tmp, text(base))
            if p.stderr:
                base_errors.append((i, p.stderr[:300].decode("utf-8", "replace")))
            with open(db, "rb") as f:
                data = f.read()
            for off, expected, label in (L.anchors if L else []):
                checked += 1
                if data[off:off + len(expected)] != expected:
                    wrong.setdefault(label, []).append(i)
            if L and len(data) < L.safe_pages * L.ps:
                wrong.setdefault("file shorter than safe_pages", []).append(i)
            with open(db, "r+b") as f:
                for off, new in patch:
                    f.seek(off)
                    f.write(new)
            try:
                p = run(tmp, text(sql))
            except subprocess.TimeoutExpired:
                print("case %d: timeout" % i)
                continue
            statements += sum(1 for line in sql if not line.startswith("."))
            errors += p.stderr.count(b"error near line")
    print("anchors checked: %d, labels with mismatches: %d" % (checked, len(wrong)))
    for label, cases in sorted(wrong.items()):
        print("  %s: %d mismatches, cases %s" % (label, len(cases), sorted(set(cases))[:8]))
    print("base scripts with errors: %d" % len(base_errors))
    for i, msg in base_errors[:10]:
        print("  case %d: %s" % (i, msg.strip()))
    print("statements: %d, failed: %d (%.1f%%)" % (statements, errors, 100.0 * errors / max(1, statements)))
    return 1 if wrong or base_errors else 0


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--seed", type=int, required=True)
    ap.add_argument("--count", type=int, required=True)
    ap.add_argument("--out")
    ap.add_argument("--selfcheck", action="store_true")
    args = ap.parse_args()
    if args.selfcheck:
        sys.exit(selfcheck(args.seed, args.count))
    if not args.out:
        ap.error("--out is required")
    generate(args.seed, args.count, args.out)


if __name__ == "__main__":
    main()
