"""Shard 3: 1D-5D R-Tree, rtree_i32, +aux, float32 bounds, STAT4 histograms & dbstat."""
import random

HEADER = ".nullvalue NULL\n"


def _q(s: str) -> str:
    return "'" + s.replace("'", "''") + "'"


def generate():
    cases = []
    rng = random.Random(2026122503)

    # ------------------------------------------------------------------
    # 1. R-Tree & rtree_i32 across 1D..5D, with/without +aux, splits & rtreenode (35 cases)
    # ------------------------------------------------------------------
    for mod in ("rtree", "rtree_i32"):
        for ndim in range(1, 6):
            for aux_mode in (False, True):
                if ndim % 2 == 0 and aux_mode and mod == "rtree_i32":
                    continue
                cols = ["id"] + [f"d{d}{b}" for d in range(ndim) for b in ("min", "max")]
                if aux_mode:
                    cols += ["+label TEXT", "+payload BLOB", "+score REAL"]
                pgsz = 512 if ndim <= 3 else 1024
                n_rows = 450 if pgsz == 512 else 600
                stmts = [
                    HEADER,
                    f"PRAGMA page_size={pgsz};",
                    f"CREATE VIRTUAL TABLE rt USING {mod}({', '.join(cols)});",
                ]
                # Bulk deterministic insert via recursive CTE to force multi-level splits
                coord_exprs = []
                for d in range(ndim):
                    if mod == "rtree":
                        base = f"((i * {7919 + d * 104729}) % 500) * 0.25 - 50.0"
                        span = f"(i % {3 + d}) * 0.5"
                    else:
                        base = f"((i * {7919 + d * 104729}) % 500) - 250"
                        span = f"(i % {5 + d})"
                    coord_exprs.append(base)
                    coord_exprs.append(f"({base}) + ({span})")
                if aux_mode:
                    coord_exprs += [
                        "'lbl_' || (i % 13)",
                        "zeroblob((i % 7) + 1)",
                        "(i % 19) * 0.125",
                    ]
                stmts.append(
                    f"WITH RECURSIVE seq(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM seq WHERE i < {n_rows}) "
                    f"INSERT INTO rt SELECT i, {', '.join(coord_exprs)} FROM seq;"
                )
                stmts.append("SELECT rtreecheck('rt');")
                stmts.append("SELECT rtreedepth(data), count(*) FROM rt_node GROUP BY rtreedepth(data) ORDER BY 1;")
                stmts.append(f"SELECT nodeno, rtreedepth(data), rtreenode({ndim}, data) FROM rt_node ORDER BY nodeno LIMIT 15;")
                # Range queries on first and last dimension
                stmts.append("SELECT count(*), sum(id) FROM rt WHERE d0min >= -10 AND d0max <= 30;")
                if ndim >= 2:
                    stmts.append(f"SELECT count(*), sum(id) FROM rt WHERE d{ndim-1}min <= 0 AND d{ndim-1}max >= -20;")
                if aux_mode:
                    stmts.append("SELECT id, label, hex(payload), score FROM rt WHERE label = 'lbl_3' AND d0min >= 0 ORDER BY id LIMIT 20;")
                # Updates, deletes, savepoint rollback mid-split/underflow
                stmts.append("SAVEPOINT sp_rt;")
                stmts.append("DELETE FROM rt WHERE id % 3 = 0;")
                stmts.append("SELECT rtreecheck('rt');")
                stmts.append("ROLLBACK TO sp_rt;")
                stmts.append("RELEASE sp_rt;")
                stmts.append("DELETE FROM rt WHERE id % 4 = 1;")
                stmts.append("UPDATE rt SET d0min = d0min - 1, d0max = d0max + 2 WHERE id % 5 = 0;")
                stmts.append("SELECT rtreecheck('rt'), count(*), sum(id) FROM rt;")
                stmts.append("PRAGMA integrity_check;")
                cases.append((f"{mod}_{ndim}d_{'aux' if aux_mode else 'plain'}", "\n".join(stmts)))

    # R-Tree float32 boundaries, subnormals, 1e38, min > max, NaN, i32 extremes (16 cases)
    rtree_edge_batches = [
        ("rtree_float32_precision", [
            (1, "16777216", "16777216"),
            (2, "16777217", "16777217"),
            (3, "-16777217", "-16777217"),
            (4, "16777216.5", "16777217.5"),
            (5, "0.1", "0.1"),
            (6, "-0.0", "0.0"),
            (7, "1e-40", "1e-38"),
            (8, "-1e38", "1e38"),
            (9, "-3.4028235e38", "3.4028235e38"),
        ]),
        ("rtree_float32_overflow_nan", [
            (1, "0", "1"),
            (2, "1e39", "1e39"),
            (3, "-1e39", "0"),
            (4, "9e999", "9e999"),
            (5, "-9e999", "9e999"),
        ]),
    ]
    for name, rows in rtree_edge_batches:
        stmts = [
            HEADER,
            "CREATE VIRTUAL TABLE re USING rtree(id, x0, x1);",
        ]
        for rid, x0, x1 in rows:
            stmts.append(f"INSERT INTO re VALUES({rid}, {x0}, {x1});")
        stmts.extend([
            "SELECT id, printf('%.17g', x0), printf('%.17g', x1) FROM re ORDER BY id;",
            "SELECT id FROM re WHERE x0 <= 16777217 AND x1 >= 16777217 ORDER BY id;",
            "SELECT id FROM re WHERE x0 = 16777216 ORDER BY id;",
            "SELECT id FROM re WHERE x0 >= -1e38 AND x1 <= 1e38 ORDER BY id;",
            "SELECT rtreecheck('re');",
        ])
        # Error cases: min > max, NaN, invalid coords
        stmts.append("INSERT INTO re VALUES(100, 10, 9);")
        stmts.append("INSERT INTO re VALUES(101, 'nan', 1);")
        stmts.append("INSERT INTO re VALUES(102, 1, NULL);")
        cases.append((name, "\n".join(stmts)))

    # rtree_i32 bounds & error parity
    stmts_i32 = [
        HEADER,
        "CREATE VIRTUAL TABLE ri USING rtree_i32(id, x0, x1, y0, y1);",
        "INSERT INTO ri VALUES(1, -2147483648, 2147483647, -2147483648, 2147483647);",
        "INSERT INTO ri VALUES(2, -2147483648, -2147483647, 0, 1);",
        "INSERT INTO ri VALUES(3, 2147483646, 2147483647, -1, 0);",
        "SELECT id, x0, x1, y0, y1 FROM ri ORDER BY id;",
        "SELECT id FROM ri WHERE x0 <= -2147483648 ORDER BY id;",
        "SELECT id FROM ri WHERE x1 >= 2147483647 ORDER BY id;",
        "SELECT rtreecheck('ri');",
        "INSERT INTO ri VALUES(10, 5, 4, 0, 1);",
        "INSERT INTO ri VALUES(11, 2147483648, 2147483649, 0, 1);",
        "INSERT INTO ri VALUES(12, -2147483649, -2147483648, 0, 1);",
    ]
    cases.append(("rtree_i32_bounds", "\n".join(stmts_i32)))

    # Quadratic split tie-breakers & massive shrink/re-grow cycles (12 cases)
    for idx in range(12):
        pgsz = 512 if idx % 2 == 0 else 1024
        stmts = [
            HEADER,
            f"PRAGMA page_size={pgsz};",
            "CREATE VIRTUAL TABLE rq USING rtree(id, a0, a1, b0, b1, +note TEXT);",
        ]
        # Overlapping identical and concentric boxes to hit quadratic split ties
        for r_i in range(1, 301):
            if r_i <= 100:
                a0, a1 = (r_i % 5) * 1.0, (r_i % 5) * 1.0 + 10.0
                b0, b1 = (r_i % 4) * 1.0, (r_i % 4) * 1.0 + 10.0
            else:
                a0 = float((r_i * (idx + 7)) % 100)
                a1 = a0 + float((r_i % 17) + 0.25)
                b0 = float((r_i * (idx + 13)) % 100)
                b1 = b0 + float((r_i % 11) + 0.5)
            stmts.append(f"INSERT INTO rq VALUES({r_i}, {a0}, {a1}, {b0}, {b1}, 'n{r_i % 7}');")
        stmts.extend([
            "SELECT rtreecheck('rq'), count(*) FROM rq;",
            "SELECT rtreedepth(data), count(*) FROM rq_node GROUP BY rtreedepth(data) ORDER BY 1;",
            f"DELETE FROM rq WHERE id BETWEEN {10 + idx * 5} AND {160 + idx * 5};",
            "SELECT rtreecheck('rq'), count(*) FROM rq;",
            "INSERT OR REPLACE INTO rq VALUES(5, 0, 50, 0, 50, 'replaced'), (301, -100, 100, -100, 100, 'big');",
            "SELECT id, a0, a1, note FROM rq WHERE a0 <= 5 AND a1 >= 5 AND b0 <= 5 AND b1 >= 5 ORDER BY id LIMIT 30;",
            "ANALYZE rq;",
            "SELECT tbl, idx, stat FROM sqlite_stat1 ORDER BY tbl, idx;",
            "PRAGMA integrity_check;",
        ])
        cases.append((f"rtree_splits_shrink_{idx:02d}", "\n".join(stmts)))

    # R-Tree join + auxiliary + custom query shapes (12 cases)
    for idx in range(12):
        mod1 = "rtree" if idx % 2 == 0 else "rtree_i32"
        mod2 = "rtree_i32" if idx % 3 == 0 else "rtree"
        stmts = [
            HEADER,
            f"PRAGMA page_size={512 if idx % 2 == 0 else 1024};",
            f"CREATE VIRTUAL TABLE r1 USING {mod1}(id, x0, x1, y0, y1, +tag TEXT, +meta BLOB);",
            f"CREATE VIRTUAL TABLE r2 USING {mod2}(id, x0, x1, y0, y1, +weight REAL);",
            f"""WITH RECURSIVE s(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM s WHERE i < {100 + idx * 10})
               INSERT INTO r1 SELECT i, (i*{(idx+3)})%40, (i*{(idx+3)})%40 + (i%5), (i*7)%40, (i*7)%40 + (i%4), 't'||(i%6), zeroblob((i%5)+1) FROM s;""",
            f"""WITH RECURSIVE s(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM s WHERE i < {100 + idx * 8})
               INSERT INTO r2 SELECT i, (i*{(idx+5)})%40, (i*{(idx+5)})%40 + (i%3), (i*11)%40, (i*11)%40 + (i%6), i*0.5 FROM s;""",
            f"SELECT r1.id, r2.id, r1.tag, hex(r1.meta), r2.weight FROM r1 JOIN r2 ON r1.x0 <= r2.x1 AND r1.x1 >= r2.x0 AND r1.y0 <= r2.y1 AND r1.y1 >= r2.y0 WHERE r1.tag = 't{idx % 6}' AND r2.weight < {20 + idx * 3} ORDER BY r1.id, r2.id LIMIT 60;",
            "SELECT name, pagetype, count(*), sum(ncell), sum(payload) FROM dbstat WHERE name LIKE 'r1%' OR name LIKE 'r2%' GROUP BY name, pagetype ORDER BY name, pagetype;",
            "SELECT rtreecheck('r1'), rtreecheck('r2');",
        ]
        cases.append((f"rtree_join_aux_{idx:02d}", "\n".join(stmts)))

    # ------------------------------------------------------------------
    # 2. STAT4 histograms, collations, DESC, partial/expr indexes, WITHOUT ROWID (42 cases)
    # ------------------------------------------------------------------
    coll_combos = [
        ("BINARY", "ASC", "NOCASE", "DESC"),
        ("NOCASE", "DESC", "RTRIM", "ASC"),
        ("RTRIM", "ASC", "BINARY", "DESC"),
        ("NOCASE", "ASC", "NOCASE", "ASC"),
    ]
    for cidx, (c1, d1, c2, d2) in enumerate(coll_combos):
        for partial in (False, True):
            for without_rowid in (False, True):
                if without_rowid and partial:
                    continue
                pk = "PRIMARY KEY(a, b, id)" if without_rowid else "id INTEGER PRIMARY KEY"
                cols = "id INT, a TEXT, b TEXT, c INT, d REAL" if without_rowid else "id INTEGER PRIMARY KEY, a TEXT, b TEXT, c INT, d REAL"
                wo = " WITHOUT ROWID" if without_rowid else ""
                stmts = [
                    HEADER,
                    f"CREATE TABLE st({cols}{', ' + pk if without_rowid else ''}){wo};",
                    f"CREATE INDEX idx_comp ON st(a COLLATE {c1} {d1}, b COLLATE {c2} {d2}, c DESC){' WHERE c IS NOT NULL AND c >= 0' if partial else ''};",
                    "CREATE INDEX idx_expr ON st(lower(a), (c * 2 + 1));",
                ]
                # Skewed Zipfian-like population (500 rows)
                stmts.append(
                    """WITH RECURSIVE s(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM s WHERE i < 500)
                       INSERT INTO st SELECT
                         i,
                         CASE
                           WHEN i <= 200 THEN 'Hot'
                           WHEN i <= 320 THEN 'Warm_' || (i % 4)
                           WHEN i <= 420 THEN 'tail_' || (i % 25) || '  '
                           WHEN i <= 470 THEN NULL
                           ELSE 'U_' || i
                         END,
                         CASE
                           WHEN i % 10 = 0 THEN NULL
                           WHEN i % 3 = 0 THEN 'Key_' || (i % 7) || ' '
                           ELSE 'key_' || (i % 19)
                         END,
                         CASE WHEN i % 17 = 0 THEN NULL WHEN i % 11 = 0 THEN -1 ELSE i % 31 END,
                         (i % 23) * 0.5
                       FROM s;"""
                )
                stmts.extend([
                    "ANALYZE;",
                    "SELECT tbl, idx, stat FROM sqlite_stat1 ORDER BY tbl, idx;",
                    "SELECT tbl, idx, neq, nlt, ndlt, hex(sample) FROM sqlite_stat4 ORDER BY tbl, idx, nlt, hex(sample);",
                    "EXPLAIN QUERY PLAN SELECT id FROM st WHERE a = 'hot' COLLATE NOCASE AND b IN ('key_1', 'Key_2 ') ORDER BY id;",
                    "SELECT id FROM st WHERE a = 'hot' COLLATE NOCASE AND b IN ('key_1', 'Key_2 ') ORDER BY id;",
                    "SELECT id FROM st WHERE a > 'W' AND c >= 5 AND c < 20 ORDER BY id;",
                    "SELECT count(*), sum(c) FROM st WHERE lower(a) = 'hot' AND (c * 2 + 1) > 15;",
                    "SELECT count(*) FROM st WHERE b IS NULL AND c IS NOT NULL;",
                    "PRAGMA integrity_check;",
                ])
                tag = f"stat4_c{cidx}_{'part' if partial else 'full'}_{'wor' if without_rowid else 'rowid'}"
                cases.append((tag, "\n".join(stmts)))

    # Skip-scan & IN(...) selectivity & analysis_limit & PRAGMA optimize (24 cases)
    for idx in range(24):
        alim = [0, 10, 50, 200, 1000, 0][idx % 6]
        n_rows = 600 + (idx % 4) * 200
        dir1 = "DESC" if (idx // 6) % 2 else "ASC"
        coll = ["BINARY", "NOCASE", "RTRIM"][idx % 3]
        stmts = [
            HEADER,
            f"PRAGMA analysis_limit={alim};",
            "CREATE TABLE sk(id INTEGER PRIMARY KEY, low_card INT, mid_card TEXT, hi_card INT, val INT);",
            f"""WITH RECURSIVE s(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM s WHERE i < {n_rows})
               INSERT INTO sk SELECT
                 i,
                 CASE WHEN i % {80 + idx} = 0 THEN 9 ELSE i % {2 + (idx % 3)} END,
                 'M' || (i % {10 + (idx % 7)}) || CASE WHEN i % 2 = 0 THEN ' ' ELSE '' END,
                 i,
                 i * {5 + idx}
               FROM s;""",
            f"CREATE INDEX idx_skip ON sk(low_card {dir1}, mid_card COLLATE {coll}, hi_card);",
            "CREATE INDEX idx_hi ON sk(hi_card);",
            "ANALYZE;",
            "SELECT tbl, idx, stat FROM sqlite_stat1 ORDER BY tbl, idx;",
            "SELECT tbl, idx, neq, nlt, ndlt, hex(sample) FROM sqlite_stat4 ORDER BY tbl, idx, nlt, hex(sample);",
            # Skip-scan opportunity on mid_card / hi_card without low_card
            f"SELECT id, val FROM sk WHERE mid_card = 'M{idx % 7}' AND hi_card BETWEEN {50 + idx * 5} AND {250 + idx * 5} ORDER BY id;",
            "SELECT id, val FROM sk WHERE low_card IN (0, 1, 9) AND mid_card IN ('M1', 'm2', 'M3 ') AND hi_card > 500 ORDER BY id;",
            # Update distribution & PRAGMA optimize
            f"DELETE FROM sk WHERE low_card = 0 AND id <= {400 + idx * 5};",
            "PRAGMA optimize(0xffff);",
            "SELECT tbl, idx, stat FROM sqlite_stat1 ORDER BY tbl, idx;",
            "SELECT count(*), sum(val) FROM sk WHERE low_card = 9 OR hi_card BETWEEN 50 AND 150;",
            "SELECT name, pagetype, count(*), sum(ncell), sum(payload) FROM dbstat GROUP BY name, pagetype ORDER BY name, pagetype;",
            "PRAGMA integrity_check;",
        ]
        cases.append((f"stat4_skipscan_alim_{idx:02d}", "\n".join(stmts)))

    # Multi-column STAT4 sample record edge types (NULL, int64, float, text, blob) (12 cases)
    for idx in range(12):
        coll = ["BINARY", "NOCASE", "RTRIM"][idx % 3]
        part = " WHERE k1 IS NOT NULL" if idx >= 6 else ""
        stmts = [
            HEADER,
            f"PRAGMA analysis_limit={0 if idx < 6 else 50};",
            "CREATE TABLE mix(id INTEGER PRIMARY KEY, k1 ANY, k2 ANY, k3 ANY);",
        ]
        for r_i in range(1, 220):
            k1 = ["NULL", str(r_i % 5), str((r_i % 7) * 0.5), _q(f"s{r_i % 4}"), f"X'0{r_i % 9}ff'"][r_i % 5]
            k2 = ["NULL", str(-(r_i % 13)), _q("abc" * ((r_i % 4) + 1)), "9223372036854775807", "-9223372036854775808"][(r_i + idx) % 5]
            k3 = str(r_i)
            stmts.append(f"INSERT INTO mix VALUES({r_i}, {k1}, {k2}, {k3});")
        stmts.extend([
            f"CREATE INDEX idx_mix ON mix(k1 COLLATE {coll}, k2 DESC, k3){part};",
            "ANALYZE;",
            "SELECT tbl, idx, stat FROM sqlite_stat1 ORDER BY tbl, idx;",
            "SELECT tbl, idx, neq, nlt, ndlt, hex(sample) FROM sqlite_stat4 ORDER BY tbl, idx, nlt, hex(sample);",
            "SELECT id FROM mix WHERE k1 IS NULL AND k2 >= 0 ORDER BY id;",
            "SELECT id FROM mix WHERE k1 = X'01ff' OR k1 = 's2' ORDER BY id;",
            "PRAGMA integrity_check;",
        ])
        cases.append((f"stat4_mixed_types_{idx:02d}", "\n".join(stmts)))

    # ------------------------------------------------------------------
    # 3. dbstat virtual table, page_size 512..65536, overflow, auto_vacuum, freelist, VACUUM (28 cases)
    # ------------------------------------------------------------------
    for pgsz in (512, 1024, 4096, 8192, 65536):
        for av in ("NONE", "FULL", "INCREMENTAL"):
            stmts = [
                HEADER,
                f"PRAGMA page_size={pgsz};",
                f"PRAGMA auto_vacuum={av};",
                "CREATE TABLE big(id INTEGER PRIMARY KEY, k TEXT, payload BLOB);",
                "CREATE INDEX idx_big_k ON big(k);",
                "CREATE TABLE wor(a INT, b TEXT, PRIMARY KEY(a, b)) WITHOUT ROWID;",
                # Insert rows with overflow chains + interior B-tree pages
                """WITH RECURSIVE s(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM s WHERE i < 160)
                   INSERT INTO big SELECT i, printf('key_%04d_%s', i, hex(zeroblob(16))), zeroblob(CASE WHEN i % 10 = 0 THEN 12000 WHEN i % 3 = 0 THEN 1800 ELSE 120 END) FROM s;""",
                """WITH RECURSIVE s(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM s WHERE i < 160)
                   INSERT INTO wor SELECT i % 20, printf('wor_%04d_%s', i, hex(zeroblob(20))) FROM s;""",
                "SELECT name, path, pageno, pagetype, ncell, payload, unused, mx_payload FROM dbstat ORDER BY pageno LIMIT 120;",
                "SELECT name, pagetype, count(*), sum(ncell), sum(payload), sum(unused), max(mx_payload) FROM dbstat GROUP BY name, pagetype ORDER BY name, pagetype;",
                "SELECT name, sum(ncell), sum(payload), sum(unused), max(mx_payload), count(*) FROM dbstat(main, 1) GROUP BY name ORDER BY name;",
                # Delete half to generate freelist / ptrmap reclamation
                "DELETE FROM big WHERE id % 2 = 0;",
                "DELETE FROM wor WHERE a % 2 = 0;",
            ]
            if av == "INCREMENTAL":
                stmts.append("PRAGMA incremental_vacuum(3);")
                stmts.append("PRAGMA incremental_vacuum(0);")
            stmts.extend([
                "SELECT count(*), sum(ncell), sum(unused) FROM dbstat;",
                "SELECT name, pagetype, count(*), sum(payload) FROM dbstat GROUP BY name, pagetype ORDER BY name, pagetype;",
                "PRAGMA freelist_count;",
                "PRAGMA page_count;",
                "VACUUM;",
                "SELECT name, pagetype, count(*), sum(ncell), sum(payload), sum(unused) FROM dbstat GROUP BY name, pagetype ORDER BY name, pagetype;",
                "VACUUM INTO 'vac.db';",
                "PRAGMA integrity_check;",
            ])
            cases.append((f"dbstat_pg{pgsz}_av_{av.lower()}", "\n".join(stmts)))

    # Additional dbstat deep overflow chain & freelist trunk/leaf tests (13 cases)
    for idx in range(13):
        pgsz = [512, 1024, 4096][idx % 3]
        av = ["NONE", "FULL", "INCREMENTAL"][idx % 3]
        stmts = [
            HEADER,
            f"PRAGMA page_size={pgsz};",
            f"PRAGMA auto_vacuum={av};",
            "CREATE TABLE ov(id INTEGER PRIMARY KEY, b BLOB);",
        ]
        for r_i in range(1, 35):
            sz = 400 + ((r_i * (idx + 3)) % 25) * 400
            stmts.append(f"INSERT INTO ov VALUES({r_i}, zeroblob({sz}));")
        stmts.extend([
            "DELETE FROM ov WHERE id <= 20;",
            "SELECT pagetype, count(*), sum(ncell), sum(payload), sum(unused) FROM dbstat GROUP BY pagetype ORDER BY pagetype;",
            "SELECT name, sum(ncell), sum(payload), sum(unused), count(*) FROM dbstat(main, 1) GROUP BY name ORDER BY name;",
        ])
        for r_i in range(101, 120):
            stmts.append(f"INSERT INTO ov VALUES({r_i}, zeroblob({500 + r_i * 17}));")
        if av == "INCREMENTAL":
            stmts.append("PRAGMA incremental_vacuum(5);")
        stmts.extend([
            "SELECT count(*), sum(payload), sum(unused) FROM dbstat;",
            "PRAGMA integrity_check;",
        ])
        cases.append((f"dbstat_overflow_freelist_{idx:02d}", "\n".join(stmts)))

    # Combined R-Tree + STAT4 + dbstat seeded mutation/query stress (15 cases)
    for idx in range(15):
        r = random.Random(6500 + idx)
        stmts = [
            HEADER,
            f"PRAGMA page_size={512 if idx % 2 == 0 else 1024};",
            "CREATE VIRTUAL TABLE rt USING rtree(id, x0, x1, y0, y1, +cls TEXT);",
            "CREATE TABLE meta(id INTEGER PRIMARY KEY, cls TEXT, weight INT, note TEXT);",
            "CREATE INDEX idx_meta ON meta(cls COLLATE NOCASE, weight DESC);",
        ]
        for row_i in range(1, 121):
            x0 = r.randint(-100, 100) * 0.5
            x1 = x0 + r.randint(0, 10) * 0.5
            y0 = r.randint(-100, 100) * 0.5
            y1 = y0 + r.randint(0, 10) * 0.5
            cls = f"C{r.choice([0, 0, 0, 1, 2, 3, 4])}"
            stmts.append(f"INSERT INTO rt VALUES({row_i}, {x0}, {x1}, {y0}, {y1}, '{cls}');")
            stmts.append(f"INSERT INTO meta VALUES({row_i}, '{cls}', {row_i % 17}, printf('%020d', {row_i}));")
        stmts.extend([
            "ANALYZE;",
            "SELECT tbl, idx, stat FROM sqlite_stat1 ORDER BY tbl, idx;",
            "SELECT tbl, idx, neq, nlt, ndlt, hex(sample) FROM sqlite_stat4 ORDER BY tbl, idx, nlt, hex(sample);",
            "SELECT rt.id, rt.cls, m.weight FROM rt JOIN meta m ON rt.id = m.id WHERE rt.x0 >= -20 AND rt.x1 <= 30 AND m.cls = 'c0' COLLATE NOCASE ORDER BY rt.id;",
            "DELETE FROM rt WHERE id % 5 = 0;",
            "DELETE FROM meta WHERE id % 5 = 0;",
            "ANALYZE;",
            "SELECT rtreecheck('rt');",
            "SELECT name, pagetype, count(*), sum(ncell), sum(payload) FROM dbstat GROUP BY name, pagetype ORDER BY name, pagetype;",
            "PRAGMA integrity_check;",
        ])
        cases.append((f"rtree_stat4_combo_{idx:02d}", "\n".join(stmts)))

    # Wave 2: Deep 5D R-Tree splits (1500 rows), multi-ptrmap auto_vacuum=INCREMENTAL, 20 aux cols, i64 rowids (24 cases)
    for idx in range(6):
        mod = "rtree" if idx % 2 == 0 else "rtree_i32"
        pgsz = [512, 1024, 512, 1024, 512, 4096][idx]
        aux_cols = [f"+a{k} TEXT" for k in range(12)]
        stmts = [
            HEADER,
            f"PRAGMA page_size={pgsz};",
            f"CREATE VIRTUAL TABLE r5 USING {mod}(id, d00, d01, d10, d11, d20, d21, d30, d31, d40, d41, {', '.join(aux_cols)});",
            f"""WITH RECURSIVE s(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM s WHERE i < {1000 + idx * 100})
               INSERT INTO r5 SELECT i,
                 (i*7)%100, (i*7)%100 + 2, (i*11)%100, (i*11)%100 + 3,
                 (i*13)%100, (i*13)%100 + 1, (i*17)%100, (i*17)%100 + 4,
                 (i*19)%100, (i*19)%100 + 2,
                 {', '.join(f"'v_' || (i % {k + 3})" for k in range(12))}
               FROM s;""",
            "SELECT rtreecheck('r5');",
            "SELECT rtreedepth(data), count(*) FROM r5_node GROUP BY rtreedepth(data) ORDER BY 1;",
            "SELECT count(*), sum(id) FROM r5 WHERE d00 >= 20 AND d01 <= 60 AND d40 >= 10 AND d41 <= 80;",
            "DELETE FROM r5 WHERE id % 3 = 0;",
            "UPDATE r5 SET id = id + 100000 WHERE id % 7 = 1;",
            "SELECT rtreecheck('r5'), count(*) FROM r5;",
            "PRAGMA integrity_check;",
        ]
        cases.append((f"rtree_5d_deep_{idx:02d}", "\n".join(stmts)))

    for idx in range(10):
        # Multi-ptrmap (page_size=512 -> 102 pages per ptrmap, >350 pages!) & freelist trunk/leaf chains
        av = "INCREMENTAL" if idx % 2 == 0 else "FULL"
        stmts = [
            HEADER,
            "PRAGMA page_size=512;",
            f"PRAGMA auto_vacuum={av};",
            "CREATE TABLE bigp(id INTEGER PRIMARY KEY, k TEXT, b BLOB);",
            "CREATE INDEX idx_bigp ON bigp(k);",
            f"""WITH RECURSIVE s(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM s WHERE i < {280 + idx * 20})
               INSERT INTO bigp SELECT i, printf('k_%05d', i), zeroblob(450 + (i % 7) * 200) FROM s;""",
            "SELECT count(*), sum(ncell), sum(payload), sum(unused) FROM dbstat;",
            "SELECT name, pagetype, count(*) FROM dbstat GROUP BY name, pagetype ORDER BY name, pagetype;",
            "DELETE FROM bigp WHERE id % 5 != 0;",
            "PRAGMA freelist_count;",
        ]
        if av == "INCREMENTAL":
            stmts.append(f"PRAGMA incremental_vacuum({5 + idx * 3});")
            stmts.append("PRAGMA freelist_count;")
        stmts.extend([
            """WITH RECURSIVE s(i) AS (SELECT 1000 UNION ALL SELECT i+1 FROM s WHERE i < 1120)
               INSERT INTO bigp SELECT i, printf('n_%05d', i), zeroblob(600) FROM s;""",
            "SELECT name, pagetype, count(*), sum(ncell) FROM dbstat GROUP BY name, pagetype ORDER BY name, pagetype;",
            "VACUUM;",
            "SELECT name, sum(ncell), sum(payload), count(*) FROM dbstat(main, 1) GROUP BY name ORDER BY name;",
            "PRAGMA integrity_check;",
        ])
        cases.append((f"dbstat_multiptrmap_{idx:02d}", "\n".join(stmts)))

    for idx in range(8):
        # STAT4 UNIQUE multi-column NULLs + 6-col composite index mixed affinity
        stmts = [
            HEADER,
            f"PRAGMA analysis_limit={0 if idx < 4 else 100};",
            "CREATE TABLE st6(id INTEGER PRIMARY KEY, c1 ANY, c2 ANY, c3 TEXT, c4 INT, c5 REAL, c6 BLOB);",
            "CREATE UNIQUE INDEX idx_st6_u ON st6(c1, c2, c3);",
            f"CREATE INDEX idx_st6_6 ON st6(c1, c2 DESC, c3 COLLATE NOCASE, c4 DESC, c5, c6);",
            f"""WITH RECURSIVE s(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM s WHERE i < {300 + idx * 30})
               INSERT INTO st6 SELECT i,
                 CASE WHEN i % 4 = 0 THEN NULL WHEN i % 4 = 1 THEN i % 3 ELSE 't' || (i % 5) END,
                 CASE WHEN i % 5 = 0 THEN NULL ELSE (i % 11) * 0.5 END,
                 CASE WHEN i % 6 = 0 THEN NULL ELSE 'S' || (i % 9) END,
                 i % 13,
                 (i % 17) * 0.25,
                 zeroblob((i % 4) + 1)
               FROM s;""",
            "ANALYZE;",
            "SELECT tbl, idx, stat FROM sqlite_stat1 ORDER BY tbl, idx;",
            "SELECT tbl, idx, neq, nlt, ndlt, hex(sample) FROM sqlite_stat4 ORDER BY tbl, idx, nlt, hex(sample);",
            "SELECT id FROM st6 WHERE c1 IS NULL AND c2 IS NULL ORDER BY id;",
            "SELECT id FROM st6 WHERE c1 = 't1' AND c3 = 's3' COLLATE NOCASE AND c4 >= 5 ORDER BY id;",
            "PRAGMA integrity_check;",
        ]
        cases.append((f"stat4_6col_unique_nulls_{idx:02d}", "\n".join(stmts)))

    return cases
