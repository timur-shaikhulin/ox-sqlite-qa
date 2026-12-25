"""Shard 4: STRICT tables, GENERATED columns, ALTER TABLE rewrites, UPSERT + RETURNING, CTEs & windows."""
import random

HEADER = ".nullvalue NULL\n"


def _q(s: str) -> str:
    return "'" + s.replace("'", "''") + "'"


def generate():
    cases = []
    rng = random.Random(2026122504)

    # ------------------------------------------------------------------
    # 1. STRICT tables & coercion boundaries (24 cases)
    # ------------------------------------------------------------------
    strict_inputs = [
        ("int_text_coercion", [
            "42", "-42", "0", "'42'", "'-42'", "' 42'", "'42 '", "'42.0'", "'42.5'",
            "'1e2'", "42.0", "-0.0", "42.5", "9223372036854775807", "-9223372036854775808",
            "9223372036854775808", "1e20", "1e308", "X'3432'", "''", "'abc'", "NULL",
        ]),
        ("real_blob_any_coercion", [
            "0", "100", "9223372036854775807", "3.14", "'3.14'", "'3'", "'-1e5'",
            "'inf'", "'nan'", "9e999", "-9e999", "X'deadbeef'", "X''", "'text'", "NULL",
        ]),
    ]
    for name, vals in strict_inputs:
        for without_rowid in (False, True):
            suffix = ", WITHOUT ROWID" if without_rowid else ""
            pk_col = "id INTEGER PRIMARY KEY" if not without_rowid else "id INT PRIMARY KEY"
            stmts = [
                HEADER,
                f"CREATE TABLE s1({pk_col}, ci INT, cie INTEGER, cr REAL, ct TEXT, cb BLOB, ca ANY) STRICT{suffix};",
                f"CREATE TABLE s2({pk_col}, ci INT NOT NULL DEFAULT 0, cr REAL DEFAULT '1.5', ct TEXT DEFAULT 42, ca ANY DEFAULT X'01') STRICT{suffix};",
            ]
            for i, v in enumerate(vals, 1):
                for col in ("ci", "cie", "cr", "ct", "cb", "ca"):
                    stmts.append(f"INSERT INTO s1(id, {col}) VALUES({i * 10 + ['ci','cie','cr','ct','cb','ca'].index(col)}, {v});")
            stmts.append("SELECT id, typeof(ci), quote(ci), typeof(cie), quote(cie), typeof(cr), quote(cr), typeof(ct), quote(ct), typeof(cb), quote(cb), typeof(ca), quote(ca) FROM s1 ORDER BY id;")
            stmts.append("INSERT INTO s2(id) VALUES(1), (2);")
            stmts.append("SELECT id, typeof(ci), ci, typeof(cr), cr, typeof(ct), ct, typeof(ca), quote(ca) FROM s2 ORDER BY id;")
            stmts.append("PRAGMA integrity_check;")
            cases.append((f"strict_{name}_{'wor' if without_rowid else 'rowid'}", "\n".join(stmts)))

    # STRICT INT PRIMARY KEY vs INTEGER PRIMARY KEY NULL behavior & ON CONFLICT / UPDATE coercion (10 cases)
    edge_vals = [
        ("1", "'10'", "'2.5'", "99", "X'aa'", "123"),
        ("NULL", "'20'", "3", "'ok'", "X'bb'", "'abc'"),
        ("'3'", "'30.0'", "4", "5.5", "X'cc'", "X'dd'"),
        ("4.0", "'40'", "'nan'", "NULL", "NULL", "9e999"),
        ("5.5", "'50'", "1", "'x'", "X'00'", "1"),
        ("'9223372036854775807'", "'-9223372036854775808'", "'1e20'", "0", "X'01'", "'big'"),
        ("'1e5'", "'1e5'", "1e308", "-1", "X'ff'", "0.0"),
        ("0", "'007'", "'-0.0'", "''", "X''", "NULL"),
        ("'-1'", "'+42'", "'.5'", "1e-5", "X'1234'", "'plus'"),
        ("9223372036854775808", "'abc'", "'badreal'", "X'31'", "'notblob'", "999"),
    ]
    for idx in range(10):
        pk_type = "INTEGER PRIMARY KEY" if idx % 2 == 0 else "INT PRIMARY KEY"
        wor = ", WITHOUT ROWID" if (idx // 2) % 2 == 1 and pk_type == "INT PRIMARY KEY" else ""
        ev = edge_vals[idx]
        stmts = [
            HEADER,
            f"CREATE TABLE spk(id {pk_type}, v INT, r REAL, t TEXT, b BLOB, a ANY) STRICT{wor};",
            f"INSERT INTO spk VALUES({', '.join(ev)});",
            "INSERT INTO spk VALUES(100, '10', '2.5', 99, X'aa', 123);",
            "INSERT INTO spk VALUES(NULL, 20, 3, 'ok', X'bb', 'abc');",
            "INSERT INTO spk VALUES(100, '30', '4.5', 55, X'cc', X'dd') ON CONFLICT(id) DO UPDATE SET v = excluded.v, r = excluded.r, t = excluded.t RETURNING id, typeof(v), v, typeof(r), r;",
            f"UPDATE spk SET v = {ev[1]}, r = {ev[2]}, t = {ev[3]} WHERE id = 100;",
            "UPDATE spk SET v = '99.5' WHERE id = 100;",
            "UPDATE spk SET b = 'notblob' WHERE id = 100;",
            "SELECT id, typeof(id), typeof(v), v, typeof(r), r, typeof(t), t, typeof(b), quote(b), typeof(a), quote(a) FROM spk ORDER BY id;",
            "PRAGMA integrity_check;",
        ]
        cases.append((f"strict_pk_update_{idx:02d}", "\n".join(stmts)))

    # STRICT CHECK / DEFAULT / ALTER ADD strictness rejections (10 cases)
    for idx in range(10):
        wor = ", WITHOUT ROWID" if idx % 2 == 1 else ""
        dflt = ["'123'", "'45.0'", "'-7'", "99", "0", "'0'", "42.0", "'-0'", "'100'", "'9223372036854775807'"][idx]
        bad_dflt = ["'not_int'", "'12.5'", "X'31'", "'1e5'", "1e20", "'NaN'", "9e999", "'abc'", "' 1 '", "1.5"][idx]
        stmts = [
            HEADER,
            f"CREATE TABLE sc(id INT PRIMARY KEY, x INT CHECK(x > {idx - 2}), y REAL CHECK(typeof(y) = 'real'), z ANY) STRICT{wor};",
            f"INSERT INTO sc VALUES(1, '{idx + 5}', {idx + 1}, 'hi_{idx}');",
            f"INSERT INTO sc VALUES(2, {idx - 3}, 1, 'bad_check');",
            "INSERT INTO sc VALUES(3, 'abc', 1, 'bad_type');",
            f"INSERT INTO sc VALUES(4, {idx + 1}, '{idx + 2}.5', X'1234');",
            f"ALTER TABLE sc ADD COLUMN w INT DEFAULT {dflt};",
            f"ALTER TABLE sc ADD COLUMN w_bad INT DEFAULT {bad_dflt};",
            "ALTER TABLE sc ADD COLUMN g INT GENERATED ALWAYS AS (x * 2) STORED;",
            "ALTER TABLE sc ADD COLUMN gv INT GENERATED ALWAYS AS (x * 2) VIRTUAL;",
            "SELECT id, x, typeof(y), y, quote(z), w, typeof(w), g, gv FROM sc ORDER BY id;",
            "PRAGMA integrity_check;",
        ]
        cases.append((f"strict_check_alter_{idx:02d}", "\n".join(stmts)))

    # ------------------------------------------------------------------
    # 2. GENERATED ALWAYS AS (...) VIRTUAL & STORED + indexes, FKs, CHECK, UNIQUE, triggers (28 cases)
    # ------------------------------------------------------------------
    for strict_mode in (False, True):
        for wor_mode in (False, True):
            for idx_kind in ("none", "idx", "unique", "partial"):
                if strict_mode and wor_mode and idx_kind == "none":
                    continue
                opts = []
                if wor_mode:
                    opts.append("WITHOUT ROWID")
                if strict_mode:
                    opts.append("STRICT")
                opt_sql = (" " + ", ".join(opts)) if opts else ""
                stmts = [
                    HEADER,
                    f"""CREATE TABLE gen_t(
                          id INT PRIMARY KEY,
                          a INT NOT NULL,
                          b INT NOT NULL,
                          s TEXT,
                          g1 INT GENERATED ALWAYS AS (a + b * 2) VIRTUAL,
                          g2 INT GENERATED ALWAYS AS (g1 * 10 + length(coalesce(s, ''))) STORED,
                          g3 TEXT AS (lower(coalesce(s, 'none')) || ':' || g2) VIRTUAL,
                          g4 INT AS (a - b) STORED UNIQUE,
                          CHECK (g1 >= 0 AND g2 >= 0)
                        ){opt_sql};""",
                ]
                if idx_kind == "idx":
                    stmts.append("CREATE INDEX idx_g1 ON gen_t(g1, g2 DESC);")
                    stmts.append("CREATE INDEX idx_g3 ON gen_t(g3);")
                elif idx_kind == "unique":
                    stmts.append("CREATE UNIQUE INDEX idx_g1 ON gen_t(g1, g2 DESC);")
                    stmts.append("CREATE UNIQUE INDEX idx_g3 ON gen_t(g3);")
                elif idx_kind == "partial":
                    stmts.append("CREATE INDEX idx_gpart ON gen_t(g1, s) WHERE g2 > 50;")
                stmts.extend([
                    "CREATE TABLE gen_log(op TEXT, id INT, g1 INT, g2 INT, g3 TEXT);",
                    """CREATE TRIGGER tr_gen_ai AFTER INSERT ON gen_t BEGIN
                         INSERT INTO gen_log VALUES('AI', new.id, new.g1, new.g2, new.g3);
                       END;
                       CREATE TRIGGER tr_gen_au AFTER UPDATE ON gen_t BEGIN
                         INSERT INTO gen_log VALUES('AU', new.id, old.g1 + new.g1, new.g2, new.g3);
                       END;
                       CREATE TRIGGER tr_gen_ad AFTER DELETE ON gen_t BEGIN
                         INSERT INTO gen_log VALUES('AD', old.id, old.g1, old.g2, old.g3);
                       END;""",
                    "INSERT INTO gen_t(id, a, b, s) VALUES(1, 5, 3, 'Alpha'), (2, 10, 4, 'Beta'), (3, 7, 1, NULL) RETURNING id, g1, g2, g3, g4;",
                    # Direct assignment to generated column MUST fail
                    "INSERT INTO gen_t(id, a, b, s, g1) VALUES(9, 1, 1, 'x', 99);",
                    "INSERT INTO gen_t VALUES(9, 1, 1, 'x', 99, 99, 'x', 99);",
                    "UPDATE gen_t SET g2 = 100 WHERE id = 1;",
                    # Check violation via generated column
                    "INSERT INTO gen_t(id, a, b, s) VALUES(10, -100, 1, 'neg');",
                    # Valid update & upsert
                    "UPDATE gen_t SET b = 6 WHERE id = 1 RETURNING id, g1, g2, g3, g4;",
                    "INSERT INTO gen_t(id, a, b, s) VALUES(2, 20, 5, 'Beta2') ON CONFLICT(id) DO UPDATE SET a = excluded.a, s = excluded.s RETURNING id, g1, g2, g3;",
                    "DELETE FROM gen_t WHERE id = 3 RETURNING id, g1, g2;",
                    "SELECT id, a, b, s, g1, g2, g3, g4 FROM gen_t ORDER BY id;",
                    "SELECT * FROM gen_log ORDER BY rowid;",
                    "SELECT id, g1 FROM gen_t WHERE g2 > 50 ORDER BY g1;",
                    "PRAGMA integrity_check;",
                ])
                tag = f"gen_{'str' if strict_mode else 'non'}_{'wor' if wor_mode else 'rid'}_{idx_kind}"
                cases.append((tag, "\n".join(stmts)))

    # Generated columns with FOREIGN KEY references (parent & child) + error cases (6 cases)
    fk_acts = ["CASCADE", "SET NULL", "SET DEFAULT", "RESTRICT", "NO ACTION", "CASCADE"]
    for idx in range(6):
        act = fk_acts[idx]
        gen_kind = "VIRTUAL" if idx % 2 == 1 else "STORED"
        stmts = [
            HEADER,
            f"CREATE TABLE gp(k INT PRIMARY KEY, v INT, gk INT GENERATED ALWAYS AS (v * 10) STORED UNIQUE);",
            "INSERT INTO gp(k, v) VALUES(1, 5), (2, 10), (3, 15);",
            f"CREATE TABLE gc(id INT PRIMARY KEY, base INT DEFAULT 5, ref_k INT GENERATED ALWAYS AS (base * 10) {gen_kind} REFERENCES gp(gk) ON UPDATE {act} ON DELETE {act});",
            "INSERT INTO gc(id, base) VALUES(1, 5), (2, 10);",
            "INSERT INTO gc(id, base) VALUES(3, 99);",  # FK violation
            "UPDATE gp SET v = 7 WHERE k = 1;",
            "DELETE FROM gp WHERE k = 2;",
            "SELECT * FROM gp ORDER BY k;",
            "SELECT * FROM gc ORDER BY id;",
            "PRAGMA foreign_key_check;",
            "PRAGMA integrity_check;",
        ]
        cases.append((f"gen_fk_{idx:02d}", "\n".join(stmts)))

    # ------------------------------------------------------------------
    # 3. ALTER TABLE AST rewrites: RENAME COLUMN, RENAME TO, DROP COLUMN (34 cases)
    # ------------------------------------------------------------------
    # Complex schema with views, CTE views, triggers, partial/expr indexes, FKs, CHECK, GENERATED
    for idx in range(14):
        tbl_opts = " STRICT" if idx % 3 == 1 else (" WITHOUT ROWID" if idx % 3 == 2 else "")
        ren_col = ["x", "y", "unused2", "g_virt", "g_stor", "pid", "unused1"][idx % 7]
        drop_target = ["unused1", "unused2", "g_virt", "g_stor", "x", "y", "cid"][idx % 7]
        stmts = [
            HEADER,
            f"CREATE TABLE parent(pid INT PRIMARY KEY, code TEXT UNIQUE, drop_me INT DEFAULT {idx + 1}){tbl_opts};",
            "INSERT INTO parent VALUES(1, 'P1', 10), (2, 'P2', 20);",
            f"""CREATE TABLE child(
                 cid INT PRIMARY KEY,
                 pid INT REFERENCES parent(pid) ON DELETE CASCADE ON UPDATE CASCADE,
                 x INT NOT NULL,
                 y INT NOT NULL,
                 unused1 TEXT DEFAULT 'u',
                 unused2 INT DEFAULT 7,
                 g_virt INT GENERATED ALWAYS AS (x + y) VIRTUAL,
                 g_stor INT GENERATED ALWAYS AS (x * 2 + unused2) STORED,
                 CHECK (x >= 0 AND unused1 IS NOT NULL)
               ){tbl_opts};""",
            "CREATE INDEX idx_c_expr ON child(pid, (x + y)) WHERE y > 0;",
            "CREATE INDEX idx_c_u1 ON child(unused1);",
            "CREATE VIEW v_child AS WITH c AS (SELECT cid, pid, x, y, g_virt, g_stor FROM child WHERE x > 0) SELECT cid, pid, x + y AS tot, g_virt, g_stor FROM c;",
            "CREATE TABLE audit(msg TEXT);",
            """CREATE TRIGGER tr_c_au AFTER UPDATE OF x, y ON child WHEN new.x > old.x BEGIN
                 INSERT INTO audit VALUES('upd:' || old.cid || ':' || old.x || '->' || new.x || ':' || new.g_stor);
               END;""",
            "INSERT INTO child(cid, pid, x, y) VALUES(1, 1, 3, 4), (2, 2, 5, 6);",
            "UPDATE child SET x = 10 WHERE cid = 1;",
            f"ALTER TABLE child RENAME COLUMN {ren_col} TO {ren_col}_new;",
            "ALTER TABLE parent RENAME COLUMN code TO pcode;",
            f"ALTER TABLE child RENAME TO child_v{idx};",
            f"ALTER TABLE parent RENAME TO parent_v{idx};",
            f"UPDATE child_v{idx} SET {'x_new' if ren_col == 'x' else 'x'} = 20 WHERE cid = 1;",
            f"INSERT INTO child_v{idx}(cid, pid, {'x_new' if ren_col == 'x' else 'x'}, {'y_new' if ren_col == 'y' else 'y'}) VALUES(3, 1, 7, 8);",
            "SELECT * FROM v_child ORDER BY cid;",
            "SELECT * FROM audit ORDER BY rowid;",
            "SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL ORDER BY name, type;",
            f"ALTER TABLE child_v{idx} DROP COLUMN {drop_target + ('_new' if drop_target == ren_col else '')};",
            f"ALTER TABLE child_v{idx} DROP COLUMN cid;",
            f"ALTER TABLE child_v{idx} DROP COLUMN {'pid_new' if ren_col == 'pid' else 'pid'};",
            "DROP INDEX idx_c_u1;",
            f"ALTER TABLE child_v{idx} DROP COLUMN {'unused1_new' if ren_col == 'unused1' else 'unused1'};",
            f"ALTER TABLE parent_v{idx} DROP COLUMN drop_me;",
            f"SELECT * FROM parent_v{idx} ORDER BY pid;",
            f"SELECT * FROM child_v{idx} ORDER BY cid;",
            "PRAGMA foreign_key_check;",
            "PRAGMA integrity_check;",
        ]
        cases.append((f"alter_ast_rewrite_{idx:02d}", "\n".join(stmts)))

    # DROP COLUMN allowed & disallowed matrix across STRICT, WITHOUT ROWID, triggers, views, FKs (20 cases)
    drop_tests = [
        ("drop_col_plain", "CREATE TABLE t(a INT PRIMARY KEY, b TEXT, c REAL, d BLOB);",
         "INSERT INTO t VALUES(1, 'hi', 1.5, X'aa');",
         ["ALTER TABLE t DROP COLUMN b;", "ALTER TABLE t DROP COLUMN d;", "ALTER TABLE t DROP COLUMN a;"]),
        ("drop_col_strict_wor", "CREATE TABLE t(a INT PRIMARY KEY, b TEXT, c REAL, d INT) STRICT, WITHOUT ROWID;",
         "INSERT INTO t VALUES(1, 'hi', 1.5, 99);",
         ["ALTER TABLE t DROP COLUMN b;", "ALTER TABLE t DROP COLUMN c;", "ALTER TABLE t DROP COLUMN a;"]),
        ("drop_col_ref_view", "CREATE TABLE t(a INT PRIMARY KEY, b INT, c INT); CREATE VIEW v AS SELECT a, b FROM t;",
         "INSERT INTO t VALUES(1, 2, 3);",
         ["ALTER TABLE t DROP COLUMN c;", "ALTER TABLE t DROP COLUMN b;", "DROP VIEW v;", "ALTER TABLE t DROP COLUMN b;"]),
        ("drop_col_ref_trigger", "CREATE TABLE t(a INT PRIMARY KEY, b INT, c INT); CREATE TABLE log(v INT); CREATE TRIGGER tr AFTER INSERT ON t BEGIN INSERT INTO log VALUES(new.b); END;",
         "INSERT INTO t VALUES(1, 2, 3);",
         ["ALTER TABLE t DROP COLUMN c;", "ALTER TABLE t DROP COLUMN b;", "DROP TRIGGER tr;", "ALTER TABLE t DROP COLUMN b;"]),
        ("drop_col_ref_gen", "CREATE TABLE t(a INT PRIMARY KEY, b INT, c INT, g INT GENERATED ALWAYS AS (b + 1) VIRTUAL);",
         "INSERT INTO t(a, b, c) VALUES(1, 2, 3);",
         ["ALTER TABLE t DROP COLUMN c;", "ALTER TABLE t DROP COLUMN b;", "ALTER TABLE t DROP COLUMN g;", "ALTER TABLE t DROP COLUMN b;"]),
    ]
    for name, ddl, ins, alters in drop_tests:
        for with_rename in (False, True):
            stmts = [HEADER, ddl, ins]
            if with_rename:
                stmts.append("ALTER TABLE t RENAME COLUMN c TO c_ren;")
                alters_use = [a.replace("DROP COLUMN c;", "DROP COLUMN c_ren;") for a in alters]
            else:
                alters_use = alters
            stmts.extend(alters_use)
            stmts.append("SELECT * FROM t ORDER BY 1;")
            stmts.append("SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL ORDER BY name;")
            stmts.append("PRAGMA integrity_check;")
            cases.append((f"{name}_{'ren' if with_rename else 'dir'}", "\n".join(stmts)))

    # RENAME COLUMN inside complex expressions: CTEs, window functions, UPSERT, subqueries in views/triggers (10 cases)
    for idx in range(10):
        frame = ["ROWS BETWEEN 1 PRECEDING AND CURRENT ROW", "RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW", "GROUPS BETWEEN 1 PRECEDING AND 1 FOLLOWING"][idx % 3]
        wor = " STRICT, WITHOUT ROWID" if idx % 2 else ""
        stmts = [
            HEADER,
            f"CREATE TABLE items(id INT PRIMARY KEY, grp INT, qty INT, price INT){wor};",
            "CREATE TABLE hist(id INT, old_q INT, new_q INT, wsum INT);",
            f"""CREATE VIEW v_win AS
                 WITH base AS (SELECT id, grp, qty, price FROM items WHERE qty > {idx % 3})
                 SELECT id, grp, qty,
                        sum(qty) OVER (PARTITION BY grp ORDER BY id {frame}) AS running_q
                 FROM base;""",
            f"""CREATE TRIGGER tr_up AFTER UPDATE OF qty ON items BEGIN
                 INSERT INTO hist VALUES(new.id, old.qty, new.qty, old.price + new.price + {idx});
               END;""",
            f"INSERT INTO items VALUES(1, 1, {5 + idx}, 10), (2, 1, {8 + idx}, 20), (3, 2, {4 + idx}, 15);",
            "ALTER TABLE items RENAME COLUMN qty TO quantity;",
            "ALTER TABLE items RENAME COLUMN grp TO group_id;",
            f"ALTER TABLE items RENAME TO items_r{idx};",
            f"UPDATE items_r{idx} SET quantity = quantity + 3 WHERE id IN (1, 3);",
            "SELECT * FROM v_win ORDER BY id;",
            "SELECT * FROM hist ORDER BY rowid;",
            "SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL ORDER BY name, type;",
            "PRAGMA integrity_check;",
        ]
        cases.append((f"alter_rename_complex_{idx:02d}", "\n".join(stmts)))

    # ------------------------------------------------------------------
    # 4. Multi-clause UPSERT + RETURNING + Triggers + Foreign Keys (28 cases)
    # ------------------------------------------------------------------
    for rec_trig in ("OFF", "ON"):
        for fk_action in ("CASCADE", "SET NULL", "SET DEFAULT", "RESTRICT"):
            for idx in range(2):
                wor = ", WITHOUT ROWID" if idx == 1 else ""
                stmts = [
                    HEADER,
                    f"PRAGMA recursive_triggers = {rec_trig};",
                    f"CREATE TABLE p(pid INT PRIMARY KEY DEFAULT 1, tag TEXT UNIQUE){wor};",
                    "INSERT INTO p VALUES(1, 'p1'), (2, 'p2'), (3, 'p3');",
                    f"""CREATE TABLE u(
                          id INT PRIMARY KEY,
                          k1 INT UNIQUE,
                          k2 TEXT UNIQUE,
                          pid INT DEFAULT 1 REFERENCES p(pid) ON DELETE {fk_action} ON UPDATE {fk_action},
                          cnt INT NOT NULL DEFAULT 1,
                          note TEXT
                        ){wor};""",
                    "CREATE TABLE ulog(ev TEXT, id INT, k1 INT, cnt INT, note TEXT);",
                    """CREATE TRIGGER tr_u_bi BEFORE INSERT ON u BEGIN
                         INSERT INTO ulog VALUES('BI', new.id, new.k1, new.cnt, new.note);
                       END;
                       CREATE TRIGGER tr_u_ai AFTER INSERT ON u BEGIN
                         INSERT INTO ulog VALUES('AI', new.id, new.k1, new.cnt, new.note);
                       END;
                       CREATE TRIGGER tr_u_bu BEFORE UPDATE ON u BEGIN
                         INSERT INTO ulog VALUES('BU', new.id, new.k1, new.cnt, new.note);
                       END;
                       CREATE TRIGGER tr_u_au AFTER UPDATE ON u BEGIN
                         INSERT INTO ulog VALUES('AU', new.id, new.k1, new.cnt, new.note);
                       END;""",
                    "INSERT INTO u VALUES(1, 10, 'a', 1, 1, 'init1'), (2, 20, 'b', 2, 1, 'init2'), (3, 30, 'c', 3, 1, 'init3') RETURNING id, k1, cnt;",
                    # Multi-clause ON CONFLICT targeting id, k1 (with WHERE), k2, and fallback DO NOTHING + RETURNING
                    """INSERT INTO u(id, k1, k2, pid, cnt, note) VALUES
                         (1, 99, 'z', 2, 5, 'hit_id'),
                         (4, 20, 'y', 2, 3, 'hit_k1'),
                         (5, 50, 'c', 3, 7, 'hit_k2'),
                         (6, 60, 'd', 1, 2, 'fresh')
                       ON CONFLICT(id) WHERE u.cnt < 10 DO UPDATE SET cnt = u.cnt + excluded.cnt, note = excluded.note WHERE u.note != 'locked'
                       ON CONFLICT(k1) DO UPDATE SET cnt = u.cnt + 100, note = 'k1:' || excluded.note
                       ON CONFLICT(k2) DO UPDATE SET cnt = u.cnt + 1000, note = 'k2:' || excluded.note
                       ON CONFLICT DO NOTHING
                       RETURNING id, k1, k2, pid, cnt, note;""",
                    # UPDATE ... FROM ... RETURNING
                    """WITH delta(did, add_c) AS (VALUES (1, 11), (2, 22), (99, 33))
                       UPDATE u SET cnt = cnt + delta.add_c FROM delta WHERE u.id = delta.did
                       RETURNING u.id, u.cnt, delta.add_c;""",
                    # FK delete / update action
                    "UPDATE p SET pid = 20 WHERE pid = 2;",
                    "DELETE FROM p WHERE pid = 3;",
                    "SELECT id, k1, k2, pid, cnt, note FROM u ORDER BY id;",
                    "SELECT * FROM ulog ORDER BY rowid;",
                    "PRAGMA foreign_key_check;",
                    "PRAGMA integrity_check;",
                ]
                cases.append((f"upsert_ret_fk_{rec_trig.lower()}_{fk_action.replace(' ', '_').lower()}_{idx}", "\n".join(stmts)))

    # INSTEAD OF triggers on views + RETURNING / UPSERT errors / DEFERRABLE FKs (12 cases)
    for idx in range(6):
        def_mode = "DEFERRABLE INITIALLY DEFERRED" if idx % 2 == 0 else "DEFERRABLE INITIALLY IMMEDIATE"
        stmts = [
            HEADER,
            "CREATE TABLE base_a(id INT PRIMARY KEY, name TEXT);",
            f"CREATE TABLE base_b(id INT PRIMARY KEY REFERENCES base_a(id) ON DELETE CASCADE {def_mode}, val INT);",
            "CREATE VIEW v_ab AS SELECT a.id, a.name, b.val FROM base_a a LEFT JOIN base_b b ON a.id = b.id;",
            """CREATE TRIGGER tr_v_ins INSTEAD OF INSERT ON v_ab BEGIN
                 INSERT INTO base_a(id, name) VALUES(new.id, new.name) ON CONFLICT(id) DO UPDATE SET name = excluded.name;
                 INSERT INTO base_b(id, val) VALUES(new.id, coalesce(new.val, 0)) ON CONFLICT(id) DO UPDATE SET val = excluded.val;
               END;
               CREATE TRIGGER tr_v_upd INSTEAD OF UPDATE ON v_ab BEGIN
                 UPDATE base_b SET val = new.val WHERE id = old.id;
               END;
               CREATE TRIGGER tr_v_del INSTEAD OF DELETE ON v_ab BEGIN
                 DELETE FROM base_b WHERE id = old.id;
                 DELETE FROM base_a WHERE id = old.id;
               END;""",
            "BEGIN;",
            "PRAGMA defer_foreign_keys = ON;" if idx >= 3 else "SELECT 1;",
            f"INSERT INTO base_b VALUES(1, {100 + idx});",
            "INSERT INTO base_a VALUES(1, 'one');",
            "COMMIT;",
            f"INSERT INTO v_ab VALUES(2, 'two', {200 + idx}), (1, 'one_upd', {150 + idx});",
            "UPDATE v_ab SET val = val + 5 WHERE id = 2;",
            "DELETE FROM v_ab WHERE id = 1;",
            "SELECT * FROM v_ab ORDER BY id;",
            "BEGIN;",
            "INSERT INTO base_b VALUES(99, 999);",
            "COMMIT;",
            "ROLLBACK;",
            "PRAGMA foreign_key_check;",
            "PRAGMA integrity_check;",
        ]
        cases.append((f"deferred_fk_insteadof_{idx:02d}", "\n".join(stmts)))

    for idx in range(6):
        strict_kw = " STRICT" if idx % 2 else ""
        stmts = [
            HEADER,
            f"CREATE TABLE rt(id INTEGER PRIMARY KEY, a INT, b TEXT, g INT GENERATED ALWAYS AS (a * {idx + 2}) VIRTUAL){strict_kw};",
            f"INSERT INTO rt(a, b) VALUES({10 + idx}, 'x'), ({20 + idx}, 'y'), ({30 + idx}, 'z') RETURNING id, a * 2, upper(b), g;",
            "UPDATE rt SET a = a + 1 WHERE id >= 2 RETURNING *, a - 1 AS prev_a;",
            "DELETE FROM rt WHERE id = 1 RETURNING id, b, g;",
            "INSERT INTO rt(a, b) SELECT a + 100, b || '2' FROM rt ORDER BY id RETURNING id, a, b, g;",
            "INSERT INTO rt(a, b) VALUES(1, 'bad') RETURNING sum(a);",
            "SELECT id, a, b, g FROM rt ORDER BY id;",
        ]
        cases.append((f"returning_edges_{idx:02d}", "\n".join(stmts)))

    # ------------------------------------------------------------------
    # 5. MATERIALIZED / NOT MATERIALIZED CTEs, GROUPS/RANGE windows, INDEXED BY (24 cases)
    # ------------------------------------------------------------------
    for mat in ("MATERIALIZED", "NOT MATERIALIZED", ""):
        mat_kw = f"AS {mat} " if mat else "AS "
        for union_kind in ("UNION ALL", "UNION"):
            stmts = [
                HEADER,
                "CREATE TABLE edges(src INT, dst INT, w INT, PRIMARY KEY(src, dst));",
                "INSERT INTO edges VALUES(1,2,5),(2,3,7),(3,4,2),(4,2,1),(1,5,10),(5,6,3),(2,6,8);",
                f"""WITH RECURSIVE reach(node, depth, path_sum) {mat_kw}(
                      SELECT 1, 0, 0
                      {union_kind}
                      SELECT e.dst, r.depth + 1, r.path_sum + e.w
                      FROM reach r JOIN edges e ON e.src = r.node
                      WHERE r.depth < 6
                    ),
                    agg {mat_kw}(
                      SELECT node, min(depth) AS md, max(path_sum) AS ms, count(*) AS cnt
                      FROM reach GROUP BY node
                    )
                    SELECT node, md, ms, cnt FROM agg ORDER BY node;""",
                # VALUES CTE + chained CTEs
                f"""WITH v(a, b) {mat_kw}(VALUES (1, 'a'), (2, 'b'), (3, 'c')),
                         w(x, y) {mat_kw}(SELECT a * 10, b || '!' FROM v)
                    SELECT x, y FROM w ORDER BY x DESC;""",
            ]
            cases.append((f"cte_{mat.lower().replace(' ', '_') or 'default'}_{union_kind.lower().replace(' ', '_')}", "\n".join(stmts)))

    # GROUPS / RANGE window frames with NULLs, DESC, EXCLUDE
    win_frames = [
        ("GROUPS BETWEEN 1 PRECEDING AND 1 FOLLOWING EXCLUDE NO OTHERS", "ASC"),
        ("GROUPS BETWEEN 1 PRECEDING AND 1 FOLLOWING EXCLUDE CURRENT ROW", "DESC"),
        ("GROUPS BETWEEN 1 PRECEDING AND 1 FOLLOWING EXCLUDE GROUP", "ASC"),
        ("GROUPS BETWEEN 1 PRECEDING AND 1 FOLLOWING EXCLUDE TIES", "DESC"),
        ("RANGE BETWEEN 5 PRECEDING AND 10 FOLLOWING EXCLUDE CURRENT ROW", "ASC"),
        ("RANGE BETWEEN 10 PRECEDING AND 5 FOLLOWING EXCLUDE GROUP", "DESC"),
        ("RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW EXCLUDE TIES", "ASC"),
        ("ROWS BETWEEN 2 PRECEDING AND 2 FOLLOWING EXCLUDE CURRENT ROW", "DESC"),
    ]
    for widx, (frame, direction) in enumerate(win_frames):
        for nulls_pos in ("NULLS FIRST", "NULLS LAST"):
            stmts = [
                HEADER,
                "CREATE TABLE wf(id INT PRIMARY KEY, grp INT, k INT, v INT);",
                """INSERT INTO wf VALUES
                   (1, 1, NULL, 10), (2, 1, NULL, 20), (3, 1, 5, 30), (4, 1, 5, 40),
                   (5, 1, 10, NULL), (6, 1, 15, 50), (7, 1, 25, 60),
                   (8, 2, NULL, 1), (9, 2, 0, 2), (10, 2, 0, 3), (11, 2, 100, 4);""",
                f"""SELECT id, grp, k, v,
                      count(*) OVER w,
                      sum(v) OVER w,
                      group_concat(coalesce(cast(v AS TEXT), 'N'), ',') OVER w,
                      first_value(v) OVER w,
                      last_value(v) OVER w,
                      nth_value(v, 2) OVER w
                    FROM wf
                    WINDOW w AS (PARTITION BY grp ORDER BY k {direction} {nulls_pos} {frame})
                    ORDER BY id;""",
                # Also aggregate FILTER + window
                f"""SELECT id,
                      sum(v) FILTER (WHERE v >= 20) OVER (PARTITION BY grp ORDER BY k {direction} {nulls_pos} {frame}),
                      count(v) FILTER (WHERE id % 2 = 1) OVER (PARTITION BY grp ORDER BY k {direction} {nulls_pos} {frame})
                    FROM wf ORDER BY id;""",
            ]
            cases.append((f"win_frame_{widx:02d}_{nulls_pos.lower().replace(' ', '_')}", "\n".join(stmts)))

    # INDEXED BY / NOT INDEXED + partial index query errors
    for idx in range(6):
        op = [">", ">=", ">", ">=", ">", ">="][idx]
        thresh = idx * 2
        stmts = [
            HEADER,
            f"CREATE TABLE ix(id INT PRIMARY KEY, a INT, b INT, c TEXT){' STRICT' if idx % 2 else ''};",
            "CREATE INDEX ix_a ON ix(a);",
            f"CREATE INDEX ix_part ON ix(b) WHERE a {op} {thresh};",
            f"INSERT INTO ix VALUES(1, {thresh + 1}, 10, 'p'), (2, {thresh - 1}, 20, 'n'), (3, {thresh + 2}, 30, 'p2');",
            f"SELECT id FROM ix INDEXED BY ix_a WHERE a >= {thresh} ORDER BY id;",
            f"SELECT id FROM ix NOT INDEXED WHERE a >= {thresh} ORDER BY id;",
            f"SELECT id FROM ix INDEXED BY ix_part WHERE a {op} {thresh} AND b >= 10 ORDER BY id;",
            "SELECT id FROM ix INDEXED BY ix_part WHERE b >= 10;",
            "SELECT id FROM ix INDEXED BY ix_missing WHERE a = 1;",
        ]
        cases.append((f"indexed_by_{idx:02d}", "\n".join(stmts)))

    # Combined stress: STRICT + GENERATED + UPSERT + RETURNING + SAVEPOINT + ALTER + Window (16 cases)
    for idx in range(16):
        r = random.Random(9000 + idx)
        wor = ", WITHOUT ROWID" if idx % 2 else ""
        stmts = [
            HEADER,
            f"""CREATE TABLE ms(
                  id INT PRIMARY KEY,
                  k INT UNIQUE,
                  a INT NOT NULL DEFAULT 0,
                  b REAL NOT NULL DEFAULT 0.0,
                  tag TEXT NOT NULL DEFAULT 't0',
                  gv INT GENERATED ALWAYS AS (a * 3 + length(tag)) VIRTUAL,
                  gs INT GENERATED ALWAYS AS (a + cast(b AS INT)) STORED
                ) STRICT{wor};""",
            "CREATE INDEX idx_ms_gs ON ms(gs, k);",
        ]
        for step in range(1, 65):
            rid = (step % 10) + 1
            k = ((step * 3) % 11) + 1
            a = r.randint(-20, 50)
            b = r.choice(["0.5", "1.0", "2.5", "10.0"])
            tag = _q(f"t{r.randint(0, 4)}")
            if step % 7 == 0:
                stmts.append("SAVEPOINT sp;")
            stmts.append(
                f"INSERT INTO ms(id, k, a, b, tag) VALUES({rid}, {k}, {a}, {b}, {tag}) "
                f"ON CONFLICT(id) DO UPDATE SET a = ms.a + excluded.a, b = excluded.b, tag = excluded.tag "
                f"ON CONFLICT(k) DO UPDATE SET a = ms.a + 1, tag = 'dup_k' "
                f"RETURNING id, k, a, gv, gs;"
            )
            if step % 7 == 3:
                stmts.append("ROLLBACK TO sp;")
                stmts.append("RELEASE sp;")
            elif step % 7 == 6:
                stmts.append("RELEASE sp;")
        stmts.extend([
            "ALTER TABLE ms RENAME COLUMN tag TO label;",
            "ALTER TABLE ms ADD COLUMN extra INT DEFAULT '42';",
            "SELECT id, k, a, b, label, gv, gs, extra, sum(gs) OVER (ORDER BY id ROWS BETWEEN 1 PRECEDING AND 1 FOLLOWING) FROM ms ORDER BY id;",
            "PRAGMA integrity_check;",
        ])
        cases.append((f"modern_sql_stress_{idx:02d}", "\n".join(stmts)))

    # Seeded STRICT + ALTER + FK + UPSERT + CTE + Window DML stress (15 cases)
    for idx in range(15):
        r = random.Random(9500 + idx)
        stmts = [
            HEADER,
            "CREATE TABLE cat(cid INT PRIMARY KEY, cname TEXT UNIQUE) STRICT;",
            "INSERT INTO cat VALUES(1, 'c1'), (2, 'c2'), (3, 'c3');",
            """CREATE TABLE item(
                 id INT PRIMARY KEY,
                 sku TEXT UNIQUE,
                 cid INT REFERENCES cat(cid) ON UPDATE CASCADE ON DELETE SET NULL,
                 qty INT NOT NULL DEFAULT 0,
                 price REAL NOT NULL DEFAULT 1.0,
                 total REAL GENERATED ALWAYS AS (qty * price) STORED,
                 label TEXT GENERATED ALWAYS AS (coalesce(sku, '') || '#' || qty) VIRTUAL
               ) STRICT;""",
            "CREATE INDEX idx_item_tot ON item(cid, total DESC);",
            "CREATE VIEW v_item AS SELECT id, sku, cid, qty, total, label FROM item WHERE qty >= 0;",
        ]
        for step in range(1, 55):
            iid = (step % 15) + 1
            sku = f"'sku_{(step * 7) % 17}'"
            cid = r.choice([1, 2, 3])
            qty = r.randint(0, 20)
            price = r.choice([1.0, 1.5, 2.25, 3.5])
            stmts.append(
                f"INSERT INTO item(id, sku, cid, qty, price) VALUES({iid}, {sku}, {cid}, {qty}, {price}) "
                f"ON CONFLICT(id) DO UPDATE SET qty = item.qty + excluded.qty, price = excluded.price "
                f"ON CONFLICT(sku) DO UPDATE SET qty = item.qty + 1 "
                f"RETURNING id, sku, qty, total, label;"
            )
            if step % 15 == 0:
                stmts.append(
                    "WITH cte AS MATERIALIZED (SELECT cid, sum(total) AS stot FROM v_item GROUP BY cid) "
                    "SELECT c.cid, c.cname, coalesce(cte.stot, 0) FROM cat c LEFT JOIN cte ON c.cid = cte.cid ORDER BY c.cid;"
                )
        stmts.extend([
            "ALTER TABLE item RENAME COLUMN qty TO stock_qty;",
            "UPDATE cat SET cid = 20 WHERE cid = 2;",
            "DELETE FROM cat WHERE cid = 3;",
            "SELECT id, sku, cid, stock_qty, price, total, label, sum(total) OVER (PARTITION BY cid ORDER BY id GROUPS BETWEEN 1 PRECEDING AND 1 FOLLOWING EXCLUDE CURRENT ROW) FROM item ORDER BY id;",
            "PRAGMA foreign_key_check;",
            "PRAGMA integrity_check;",
        ])
        cases.append((f"modern_sql_dml_fuzz_{idx:02d}", "\n".join(stmts)))

    # Wave 2: Quoted/Unicode/Keyword idents in ALTER TABLE, 4-level chained GENERATED, partial/expr UPSERT targets (20 cases)
    for idx in range(10):
        stmts = [
            HEADER,
            """CREATE TABLE "select"(
                 "id" INT PRIMARY KEY,
                 "my col" INT NOT NULL,
                 "café" TEXT DEFAULT 'x',
                 "a""b" INT GENERATED ALWAYS AS ("my col" * 2) VIRTUAL,
                 "g2" INT GENERATED ALWAYS AS ("a""b" + 1) STORED,
                 "g3" TEXT GENERATED ALWAYS AS ("café" || ':' || "g2") VIRTUAL,
                 "g4" INT GENERATED ALWAYS AS (length("g3") + "g2") STORED
               ) STRICT;""",
            'CREATE INDEX "idx_expr" ON "select"(("my col" + "g2")) WHERE "g4" > 5;',
            'CREATE VIEW "v_q" AS SELECT "id", "my col", "café", "a""b", "g2", "g3", "g4" FROM "select" WHERE "g4" >= 0;',
            """CREATE TRIGGER "tr_q" AFTER UPDATE OF "my col", "café" ON "select" BEGIN
                 INSERT INTO "audit_q" VALUES(old."id", old."g4", new."g4");
               END;""",
            'CREATE TABLE "audit_q"(id INT, og INT, ng INT);',
            f'INSERT INTO "select"("id", "my col", "café") VALUES(1, {idx + 1}, \'hi\'), (2, {idx + 5}, \'yo\') RETURNING "id", "a""b", "g4";',
            'ALTER TABLE "select" RENAME COLUMN "my col" TO "new col";',
            'ALTER TABLE "select" RENAME COLUMN "a""b" TO "ab_ren";',
            'ALTER TABLE "select" RENAME TO "from";',
            'UPDATE "from" SET "new col" = "new col" + 10 WHERE "id" = 1 RETURNING "id", "ab_ren", "g4";',
            'SELECT * FROM "v_q" ORDER BY "id";',
            'SELECT * FROM "audit_q" ORDER BY rowid;',
            'SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL ORDER BY name, type;',
            'PRAGMA integrity_check;',
        ]
        cases.append((f"alter_quoted_chained_gen_{idx:02d}", "\n".join(stmts)))

    for idx in range(10):
        # Expression-index & partial-unique-index UPSERT conflict targets + AUTOINCREMENT RETURNING
        stmts = [
            HEADER,
            f"CREATE TABLE up(id INTEGER PRIMARY KEY AUTOINCREMENT, a INT, b INT, tag TEXT, val INT DEFAULT {idx});",
            "CREATE UNIQUE INDEX idx_up_comp ON up(a, b) WHERE tag IS NOT NULL;",
            "CREATE UNIQUE INDEX idx_up_expr ON up((a + b)) WHERE a > 0;",
            "INSERT INTO up(a, b, tag, val) VALUES(1, 2, 't1', 10), (3, 4, NULL, 20), (-2, 5, 't2', 30) RETURNING id, a, b, val;",
            # Conflict on partial composite index (a, b) WHERE tag IS NOT NULL
            "INSERT INTO up(a, b, tag, val) VALUES(1, 2, 't1_new', 99) ON CONFLICT(a, b) WHERE tag IS NOT NULL DO UPDATE SET val = up.val + excluded.val RETURNING id, a, b, tag, val;",
            # Non-conflict when tag IS NULL (partial index doesn't include NULL)
            "INSERT INTO up(a, b, tag, val) VALUES(3, 4, NULL, 40) ON CONFLICT(a, b) WHERE tag IS NOT NULL DO UPDATE SET val = 999 RETURNING id, a, b, tag, val;",
            # Conflict on expression index (a + b) WHERE a > 0
            "INSERT INTO up(a, b, tag, val) VALUES(2, 1, NULL, 55) ON CONFLICT((a + b)) WHERE a > 0 DO UPDATE SET val = up.val + excluded.val RETURNING id, a, b, val;",
            # REPLACE INTO ... RETURNING
            "REPLACE INTO up(id, a, b, tag, val) VALUES(2, 10, 20, 'rep', 77) RETURNING id, a, b, tag, val;",
            "SELECT * FROM up ORDER BY id;",
            "SELECT * FROM sqlite_sequence ORDER BY name;",
            "PRAGMA integrity_check;",
        ]
        cases.append((f"upsert_partial_expr_autoinc_{idx:02d}", "\n".join(stmts)))

    return cases
