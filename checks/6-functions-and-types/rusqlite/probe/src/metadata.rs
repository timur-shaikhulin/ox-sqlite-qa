use crate::util::*;
use rusqlite::blob::ZeroBlob;
use rusqlite::hooks::{AuthContext, Authorization};
use rusqlite::limits::Limit;
use rusqlite::types::Null;
use rusqlite::{named_params, DropBehavior, Result, TransactionBehavior};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

fn dump_cols(s: &rusqlite::Statement<'_>) -> String {
    let cols: Vec<String> = s
        .columns()
        .map(|col| format!("{}:{:?}", col.name(), col.decl_type()))
        .collect();
    let names: Vec<&str> = s.column_names().into_iter().collect();
    format!("cnt={} names={names:?} cols={cols:?}", s.column_count())
}

fn dump_meta(s: &rusqlite::Statement<'_>) -> String {
    let md: Vec<String> = s
        .columns_with_metadata()
        .map(|m| {
            format!(
                "{}:{:?}/{:?}/{:?}",
                m.name(),
                m.database_name(),
                m.table_name(),
                m.origin_name()
            )
        })
        .collect();
    let per_col: Vec<String> = (0..=s.column_count())
        .map(|i| val(s.column_metadata(i)))
        .collect();
    format!("md={md:?} per_col={}", per_col.join(" | "))
}

pub fn run(case: &str, _: &Path) -> Result<Option<String>> {
    let mut c = memory()?;
    Ok(Some(match case {
        "meta_columns_decltype_tables" => {
            c.execute_batch("CREATE TABLE t(a INTEGER, b VARCHAR(40), c NUMERIC(10,2), d BLOB, u);")?;
            let sqls = [
                "SELECT a, b, c, d, u, a + 1 AS sum_a, CAST(a AS TEXT) AS cast_a FROM t",
                "INSERT INTO t(a, b) VALUES (1, 'x') RETURNING a, b, a + 2",
            ];
            let mut out: Vec<String> = sqls
                .iter()
                .map(|q| {
                    let s = c.prepare(q).unwrap();
                    format!(
                        "{} idx_A={} idx_miss={}",
                        dump_cols(&s),
                        val(s.column_index("A")),
                        val(s.column_index("missing")),
                    )
                })
                .collect();
            let s = c.prepare("SELECT a FROM t")?;
            out.push(val(s.column_name(99)));
            out.join(" ; ")
        }
        "meta_columns_decltype_views_ctes" => {
            c.execute_batch(
                "CREATE TABLE t(a INTEGER, b VARCHAR(40));
                 CREATE VIEW v AS SELECT a AS va, a + 1 AS expr FROM t;",
            )?;
            let sqls = [
                "SELECT * FROM v",
                "WITH cte(x, y) AS (SELECT a, b FROM t) SELECT x, y FROM cte",
                "SELECT a FROM t UNION SELECT b FROM t",
            ];
            sqls.iter().map(|q| dump_cols(&c.prepare(q).unwrap())).collect::<Vec<_>>().join(" ; ")
        }
        "meta_columns_with_metadata" => {
            c.execute_batch(
                "ATTACH ':memory:' AS aux;
                 CREATE TABLE main.t(a INTEGER, b TEXT);
                 CREATE TEMP TABLE tmp(x REAL);
                 CREATE TABLE aux.atbl(z BLOB);
                 CREATE VIEW mv AS SELECT a AS va, b || '!' AS vb FROM main.t;",
            )?;
            let sqls = [
                "SELECT m.a AS ma, m.b, tmp.x, atbl.z, count(*) AS cnt, m.a + 1 FROM main.t m, tmp, aux.atbl",
                "SELECT va, vb FROM mv",
                "WITH cte AS (SELECT a FROM main.t) SELECT a FROM cte",
            ];
            sqls.iter()
                .map(|q| {
                    let s = c.prepare(q).unwrap();
                    s.columns_with_metadata()
                        .map(|m| {
                            format!(
                                "{}:{:?}/{:?}/{:?}",
                                m.name(),
                                m.database_name(),
                                m.table_name(),
                                m.origin_name()
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(",")
                })
                .collect::<Vec<_>>()
                .join(" ; ")
        }
        "meta_stmt_column_metadata" => {
            c.create_collation("my_coll", |a, b| a.cmp(b))?;
            c.execute_batch(
                "CREATE TABLE t(
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT NOT NULL COLLATE NOCASE,
                    tag TEXT COLLATE my_coll,
                    u,
                    g INTEGER GENERATED ALWAYS AS (id * 2) VIRTUAL
                 );
                 CREATE VIEW v AS SELECT id, name FROM t;",
            )?;
            let s1 = c.prepare("SELECT id, name, tag, u, g, id + 1 FROM t")?;
            let s2 = c.prepare("SELECT id, name FROM v")?;
            format!("t: {} ; v: {}", dump_meta(&s1), dump_meta(&s2))
        }
        "meta_conn_column_metadata_valid" => {
            c.execute_batch(
                "ATTACH ':memory:' AS aux;
                 CREATE TABLE main.t(id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL COLLATE NOCASE, u);
                 CREATE TEMP TABLE tmp(k TEXT PRIMARY KEY) WITHOUT ROWID;
                 CREATE TABLE aux.st(id INT PRIMARY KEY, v TEXT) STRICT;",
            )?;
            let checks = [
                val(c.column_metadata(None, "t", "id")),
                val(c.column_metadata(Some("main"), "t", "name")),
                val(c.column_metadata(Some("main"), "t", "u")),
                val(c.column_metadata(Some("main"), "t", "rowid")),
                val(c.column_metadata(Some("main"), "t", "_rowid_")),
                val(c.column_metadata(Some("temp"), "tmp", "k")),
                val(c.column_metadata(Some("aux"), "st", "id")),
                val(c.table_exists(None, "t")),
                val(c.table_exists(Some("aux"), "st")),
                val(c.column_exists(None, "t", "name")),
            ];
            checks.join(" ; ")
        }
        "meta_conn_column_metadata_errors" => {
            c.execute_batch("CREATE TABLE t(id INTEGER); CREATE TEMP TABLE tmp(k TEXT PRIMARY KEY) WITHOUT ROWID;")?;
            let checks = [
                val(c.column_metadata(None, "t", "missing")),
                val(c.column_metadata(None, "missing_tbl", "id")),
                val(c.table_exists(None, "nope")),
                val(c.column_exists(None, "t", "nope")),
                val(c.column_exists(Some("temp"), "tmp", "rowid")),
            ];
            checks.join(" ; ")
        }
        "meta_reprepare_schema_change" => {
            c.execute_batch("CREATE TABLE t(a INTEGER, b TEXT); INSERT INTO t VALUES (1, 'x');")?;
            let mut s = c.prepare("SELECT * FROM t")?;
            let before = format!("{} {}", dump_cols(&s), dump_meta(&s));
            c.execute_batch("ALTER TABLE t ADD COLUMN c REAL DEFAULT 2.5;")?;
            let mut rows = s.query([])?;
            let row = rows.next()?.unwrap();
            let at_row = format!(
                "r=({:?},{:?},{:?}) {} {}",
                row.get_ref(0)?,
                row.get_ref(1)?,
                row.get_ref(2)?,
                dump_cols(row.as_ref()),
                dump_meta(row.as_ref())
            );
            drop(rows);
            let after_reset = format!("{} {}", dump_cols(&s), dump_meta(&s));
            format!("before=[{before}] ; at_row=[{at_row}] ; after=[{after_reset}]")
        }
        "meta_params_and_names" => {
            let s = c.prepare("SELECT ?1, ?5, :a, @b, $c, ?, :a")?;
            let cnt = s.parameter_count();
            let names: Vec<_> = (0..=cnt + 1).map(|i| s.parameter_name(i).map(str::to_owned)).collect();
            let idxs = ["?1", "?2", "?5", ":a", "@b", "$c", "?", ":missing", ""]
                .iter()
                .map(|n| format!("{n}={}", val(s.parameter_index(n))))
                .collect::<Vec<_>>();
            // Call twice to also exercise param_indexes cache path after names_asked >= params
            let idxs2 = [":a", "@b", "$c", ":missing"]
                .iter()
                .map(|n| format!("{n}={}", val(s.parameter_index(n))))
                .collect::<Vec<_>>();
            format!("cnt={cnt} names={names:?} idxs={idxs:?} idxs2={idxs2:?}")
        }
        "meta_expanded_sql_types" => {
            let mut s = c.prepare("SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, :n")?;
            let e0 = s.expanded_sql();
            s.raw_bind_parameter(1, Null)?;
            s.raw_bind_parameter(2, i64::MIN)?;
            s.raw_bind_parameter(3, f64::NAN)?;
            s.raw_bind_parameter(4, f64::INFINITY)?;
            s.raw_bind_parameter(5, "it's\0nul")?;
            s.raw_bind_parameter(6, vec![0u8, 1, 255])?;
            s.raw_bind_parameter(7, ZeroBlob(5))?;
            s.raw_bind_parameter(8, 1.5)?;
            s.raw_bind_parameter(":n", "named")?;
            let e1 = s.expanded_sql();
            format!("e0={e0:?} ; e1={e1:?}")
        }
        "meta_expanded_sql_lifecycle" => {
            let mut s = c.prepare("SELECT ?1, :n")?;
            s.raw_bind_parameter(1, "it's")?;
            s.raw_bind_parameter(":n", 42)?;
            let mut rows = s.raw_query();
            let _ = rows.next()?;
            let e2 = rows.as_ref().unwrap().expanded_sql();
            drop(rows);
            let e3 = s.expanded_sql();
            s.clear_bindings();
            let e4 = s.expanded_sql();
            let mut s2 = c.prepare("SELECT :x, :y")?;
            let _ = s2.query_row(named_params! { ":x": 10, ":y": "ok" }, |_| Ok(()))?;
            let e5 = s2.expanded_sql();
            format!("e2={e2:?} ; e3={e3:?} ; e4={e4:?} ; e5={e5:?}")
        }
        "meta_readonly_and_is_explain" => {
            c.execute_batch("CREATE TABLE t(x INTEGER);")?;
            let sqls = [
                "SELECT 1",
                "INSERT INTO t VALUES (1)",
                "INSERT INTO t VALUES (1) RETURNING x",
                "UPDATE t SET x = 2",
                "CREATE TABLE t2(x)",
                "BEGIN",
                "EXPLAIN SELECT 1",
                "EXPLAIN QUERY PLAN SELECT 1",
                "PRAGMA user_version",
                "PRAGMA user_version = 1",
            ];
            sqls.iter()
                .map(|q| {
                    let s = c.prepare(q).unwrap();
                    format!("{q}:ro={},exp={}", s.readonly(), s.is_explain())
                })
                .collect::<Vec<_>>()
                .join(" ; ")
        }
        "cache_lru_eviction" => {
            let prep_count = Arc::new(AtomicUsize::new(0));
            let pc = prep_count.clone();
            c.authorizer(Some(move |_: AuthContext<'_>| {
                pc.fetch_add(1, Ordering::SeqCst);
                Authorization::Allow
            }))?;
            c.set_prepared_statement_cache_capacity(3);
            for q in ["SELECT 1", "SELECT 2", "SELECT 3"] {
                let _ = c.prepare_cached(q)?;
            }
            let c1 = prep_count.swap(0, Ordering::SeqCst);
            // Hit SELECT 1 so SELECT 2 becomes LRU
            let _ = c.prepare_cached("SELECT 1")?;
            let c2 = prep_count.swap(0, Ordering::SeqCst);
            // Insert SELECT 4 -> evicts SELECT 2
            let _ = c.prepare_cached("SELECT 4")?;
            let c3 = prep_count.swap(0, Ordering::SeqCst);
            // SELECT 1 and SELECT 3 should still hit (0 auth calls), SELECT 2 should miss
            let _ = c.prepare_cached("SELECT 1")?;
            let h1 = prep_count.swap(0, Ordering::SeqCst);
            let _ = c.prepare_cached("SELECT 3")?;
            let h3 = prep_count.swap(0, Ordering::SeqCst);
            let _ = c.prepare_cached("SELECT 2")?;
            let m2 = prep_count.swap(0, Ordering::SeqCst);
            format!("init={c1} hit1={c2} ins4={c3} h1={h1} h3={h3} miss2={m2}")
        }
        "cache_capacity_zero_and_flush" => {
            let prep_count = Arc::new(AtomicUsize::new(0));
            let pc = prep_count.clone();
            c.authorizer(Some(move |_: AuthContext<'_>| {
                pc.fetch_add(1, Ordering::SeqCst);
                Authorization::Allow
            }))?;
            c.set_prepared_statement_cache_capacity(0);
            let _ = c.prepare_cached("SELECT 1")?;
            let _ = c.prepare_cached("SELECT 1")?;
            let z = prep_count.swap(0, Ordering::SeqCst);

            c.set_prepared_statement_cache_capacity(4);
            let s1 = c.prepare_cached("SELECT 10")?;
            let s2 = c.prepare_cached("SELECT 20")?;
            drop(s2);
            c.flush_prepared_statement_cache();
            // s1 is still checked out; dropping it returns it to cache
            drop(s1);
            let _ = prep_count.swap(0, Ordering::SeqCst);
            let _ = c.prepare_cached("SELECT 10")?;
            let after_s1 = prep_count.swap(0, Ordering::SeqCst);
            let _ = c.prepare_cached("SELECT 20")?;
            let after_s2 = prep_count.swap(0, Ordering::SeqCst);

            let s3 = c.prepare_cached("SELECT 30")?;
            s3.discard();
            let _ = prep_count.swap(0, Ordering::SeqCst);
            let _ = c.prepare_cached("SELECT 30")?;
            let after_discard = prep_count.swap(0, Ordering::SeqCst);
            format!("cap0={z} s1_hit={after_s1} s2_flushed={after_s2} discard={after_discard}")
        }
        "cache_whitespace_and_special_sql" => {
            let prep_count = Arc::new(AtomicUsize::new(0));
            let pc = prep_count.clone();
            c.authorizer(Some(move |_: AuthContext<'_>| {
                pc.fetch_add(1, Ordering::SeqCst);
                Authorization::Allow
            }))?;
            let _ = c.prepare_cached("SELECT 1")?;
            let _ = prep_count.swap(0, Ordering::SeqCst);
            let _ = c.prepare_cached("  SELECT 1  ")?;
            let ws = prep_count.swap(0, Ordering::SeqCst);
            let e_empty = val(c.prepare_cached("").map(|_| ()));
            let e_cmt = val(c.prepare_cached("-- just a comment").map(|_| ()));
            let e_multi = val(c.prepare_cached("SELECT 1; SELECT 2").map(|_| ()));
            format!("ws_prep={ws} empty={e_empty} cmt={e_cmt} multi={e_multi}")
        }
        "cache_early_drop_and_reprepare" => {
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x INTEGER); INSERT INTO t VALUES (1,10),(2,20);")?;
            {
                let mut s = c.prepare_cached("SELECT id, x FROM t ORDER BY id")?;
                let mut rows = s.query([])?;
                let _ = rows.next()?;
            }
            let r1: Vec<i64> = c.prepare_cached("SELECT id, x FROM t ORDER BY id")?.query_map([], |r| r.get(1))?.collect::<Result<_>>()?;
            {
                let mut s = c.prepare_cached("INSERT INTO t(x) VALUES (?1), (?2) RETURNING id")?;
                let mut rows = s.query([30, 40])?;
                let _ = rows.next()?;
            }
            let cnt = int(&c, "SELECT count(*) FROM t")?;
            let _ = c.prepare_cached("SELECT * FROM t")?;
            c.execute_batch("ALTER TABLE t ADD COLUMN y TEXT DEFAULT 'd';")?;
            let mut s = c.prepare_cached("SELECT * FROM t")?;
            let before = dump_cols(&s);
            let mut rows = s.query([])?;
            let _ = rows.next()?;
            let at_row = dump_cols(rows.as_ref().unwrap());
            drop(rows);
            format!("r1={r1:?} cnt={cnt} before=[{before}] at_row=[{at_row}]")
        }
        "limit_read_and_set" => {
            let variants = [
                ("LENGTH", Limit::SQLITE_LIMIT_LENGTH),
                ("SQL_LENGTH", Limit::SQLITE_LIMIT_SQL_LENGTH),
                ("COLUMN", Limit::SQLITE_LIMIT_COLUMN),
                ("EXPR_DEPTH", Limit::SQLITE_LIMIT_EXPR_DEPTH),
                ("COMPOUND_SELECT", Limit::SQLITE_LIMIT_COMPOUND_SELECT),
                ("VDBE_OP", Limit::SQLITE_LIMIT_VDBE_OP),
                ("FUNCTION_ARG", Limit::SQLITE_LIMIT_FUNCTION_ARG),
                ("ATTACHED", Limit::SQLITE_LIMIT_ATTACHED),
                ("LIKE_PATTERN_LENGTH", Limit::SQLITE_LIMIT_LIKE_PATTERN_LENGTH),
                ("VARIABLE_NUMBER", Limit::SQLITE_LIMIT_VARIABLE_NUMBER),
                ("TRIGGER_DEPTH", Limit::SQLITE_LIMIT_TRIGGER_DEPTH),
                ("WORKER_THREADS", Limit::SQLITE_LIMIT_WORKER_THREADS),
                ("PARSER_DEPTH", Limit::SQLITE_LIMIT_PARSER_DEPTH),
                ("SCHEMA", Limit::SQLITE_LIMIT_SCHEMA),
                ("TRIGGER_STEPS", Limit::SQLITE_LIMIT_TRIGGER_STEPS),
            ];
            variants
                .iter()
                .map(|(name, l)| {
                    let cur = val(c.limit(*l));
                    let prev = val(c.set_limit(*l, 5));
                    let now = val(c.limit(*l));
                    format!("{name}:{cur}->{prev}/{now}")
                })
                .collect::<Vec<_>>()
                .join(" ; ")
        }
        "limit_negative_errors" => {
            [
                Limit::SQLITE_LIMIT_LENGTH,
                Limit::SQLITE_LIMIT_ATTACHED,
                Limit::SQLITE_LIMIT_TRIGGER_STEPS,
            ]
            .iter()
            .map(|l| val(c.set_limit(*l, -1)))
            .collect::<Vec<_>>()
            .join(" ; ")
        }
        "limit_enforce_lengths_and_sql" => {
            let mut out = Vec::new();
            c.set_limit(Limit::SQLITE_LIMIT_LENGTH, 5)?;
            out.push(format!("len={}", val(text(&c, "SELECT '123456'"))));
            c.set_limit(Limit::SQLITE_LIMIT_LENGTH, 1_000_000)?;

            c.set_limit(Limit::SQLITE_LIMIT_SQL_LENGTH, 10)?;
            out.push(format!("sql={}", val(int(&c, "SELECT 123456789"))));
            c.set_limit(Limit::SQLITE_LIMIT_SQL_LENGTH, 1_000_000)?;

            c.set_limit(Limit::SQLITE_LIMIT_COLUMN, 2)?;
            out.push(format!("col={}", val(c.execute_batch("SELECT 1, 2, 3"))));
            c.set_limit(Limit::SQLITE_LIMIT_COLUMN, 100)?;

            c.set_limit(Limit::SQLITE_LIMIT_EXPR_DEPTH, 2)?;
            out.push(format!("expr={}", val(int(&c, "SELECT (((1+2)+3)+4)"))));
            c.set_limit(Limit::SQLITE_LIMIT_EXPR_DEPTH, 100)?;

            c.set_limit(Limit::SQLITE_LIMIT_COMPOUND_SELECT, 2)?;
            out.push(format!("comp={}", val(c.execute_batch("SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3"))));
            c.set_limit(Limit::SQLITE_LIMIT_COMPOUND_SELECT, 500)?;

            c.set_limit(Limit::SQLITE_LIMIT_FUNCTION_ARG, 2)?;
            out.push(format!("farg={}", val(int(&c, "SELECT coalesce(1, 2, 3)"))));
            out.join(" ; ")
        }
        "limit_enforce_schema_and_triggers" => {
            let mut out = Vec::new();
            c.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 1)?;
            out.push(format!("att={}", val(c.execute_batch("ATTACH ':memory:' AS a1; ATTACH ':memory:' AS a2;"))));

            c.set_limit(Limit::SQLITE_LIMIT_LIKE_PATTERN_LENGTH, 4)?;
            out.push(format!("like={}", val(int(&c, "SELECT 'abcde' LIKE 'abcde'"))));
            c.set_limit(Limit::SQLITE_LIMIT_LIKE_PATTERN_LENGTH, 50_000)?;

            c.set_limit(Limit::SQLITE_LIMIT_VARIABLE_NUMBER, 2)?;
            out.push(format!("var={}", val(c.prepare("SELECT ?1, ?2, ?3").map(|_| ()))));
            c.set_limit(Limit::SQLITE_LIMIT_VARIABLE_NUMBER, 1000)?;

            c.set_limit(Limit::SQLITE_LIMIT_TRIGGER_DEPTH, 2)?;
            c.pragma_update(None, "recursive_triggers", 1)?;
            c.execute_batch("CREATE TABLE r(x INTEGER); CREATE TRIGGER rt AFTER INSERT ON r WHEN NEW.x < 5 BEGIN INSERT INTO r VALUES (NEW.x + 1); END;")?;
            out.push(format!("tdepth={}", val(c.execute("INSERT INTO r VALUES (1)", []))));

            c.set_limit(Limit::SQLITE_LIMIT_TRIGGER_STEPS, 2)?;
            let st_ddl = val(c.execute_batch("CREATE TABLE s(x INTEGER); CREATE TRIGGER st AFTER INSERT ON s BEGIN INSERT INTO r VALUES (99); INSERT INTO r VALUES (99); INSERT INTO r VALUES (99); END;"));
            out.push(format!("tsteps={st_ddl}"));
            out.join(" ; ")
        }
        "tx_drop_rollback_commit" => {
            c.execute_batch("CREATE TABLE t(x INTEGER);")?;
            c.set_transaction_behavior(TransactionBehavior::Immediate);
            {
                let tx = c.transaction()?;
                tx.execute("INSERT INTO t VALUES (1)", [])?;
            }
            let after_rb = int(&c, "SELECT count(*) FROM t")?;
            {
                let mut tx = c.transaction_with_behavior(TransactionBehavior::Exclusive)?;
                tx.set_drop_behavior(DropBehavior::Commit);
                tx.execute("INSERT INTO t VALUES (2)", [])?;
            }
            let after_commit = int(&c, "SELECT count(*) FROM t")?;
            format!("rb={after_rb} cm={after_commit}")
        }
        "tx_drop_ignore_and_states" => {
            c.execute_batch("CREATE TABLE t(x INTEGER);")?;
            let st0 = format!("{:?}/{}", c.transaction_state::<&str>(None)?, c.is_autocommit());
            let st_in;
            {
                let mut tx = c.transaction()?;
                tx.set_drop_behavior(DropBehavior::Ignore);
                let s1 = format!("{:?}/{}", tx.transaction_state::<&str>(None)?, tx.is_autocommit());
                tx.execute("INSERT INTO t VALUES (3)", [])?;
                let s2 = format!("{:?}", tx.transaction_state::<&str>(None)?);
                st_in = format!("{s1}->{s2}");
            }
            let after_ignore = format!("{}/{}/{}", c.is_autocommit(), int(&c, "SELECT count(*) FROM t")?, val(c.execute_batch("ROLLBACK")));
            format!("{st0} {st_in} ign={after_ignore}")
        }
        "tx_unchecked_and_commit_fail" => {
            c.execute_batch(
                "CREATE TABLE p(id INTEGER PRIMARY KEY);
                 CREATE TABLE ch(pid INTEGER REFERENCES p(id) DEFERRABLE INITIALLY DEFERRED);",
            )?;
            let tx = c.unchecked_transaction()?;
            let nested = val(c.unchecked_transaction().map(|_| ()));
            tx.execute("INSERT INTO ch VALUES (999)", [])?;
            drop(tx);
            let mut tx2 = c.transaction()?;
            tx2.set_drop_behavior(DropBehavior::Commit);
            tx2.execute("INSERT INTO ch VALUES (999)", [])?;
            let fin = val(tx2.finish());
            format!("nested={nested} fin={fin} auto={} cnt={}", c.is_autocommit(), int(&c, "SELECT count(*) FROM ch")?)
        }
        "tx_savepoint_nested_commit" => {
            c.execute_batch("CREATE TABLE t(x INTEGER);")?;
            let mut tx = c.transaction()?;
            tx.execute("INSERT INTO t VALUES (1)", [])?;
            {
                let mut sp1 = tx.savepoint()?;
                sp1.execute("INSERT INTO t VALUES (2)", [])?;
                {
                    let mut sp2 = sp1.savepoint_with_name("inner sp")?;
                    sp2.execute("INSERT INTO t VALUES (3)", [])?;
                    sp2.rollback()?;
                    sp2.execute("INSERT INTO t VALUES (4)", [])?;
                    sp2.commit()?;
                }
                sp1.commit()?;
            }
            tx.commit()?;
            let rows: Vec<i64> = c.prepare("SELECT x FROM t ORDER BY x")?.query_map([], |r| r.get(0))?.collect::<Result<_>>()?;
            format!("rows={rows:?} auto={}", c.is_autocommit())
        }
        "tx_savepoint_drop_behaviors" => {
            c.execute_batch("CREATE TABLE t(x INTEGER);")?;
            let mut tx = c.transaction()?;
            {
                let sp = tx.savepoint()?;
                sp.execute("INSERT INTO t VALUES (1)", [])?;
            }
            {
                let mut sp = tx.savepoint()?;
                sp.set_drop_behavior(DropBehavior::Commit);
                sp.execute("INSERT INTO t VALUES (2)", [])?;
            }
            {
                let mut sp = tx.savepoint()?;
                sp.set_drop_behavior(DropBehavior::Ignore);
                sp.execute("INSERT INTO t VALUES (3)", [])?;
            }
            tx.commit()?;
            let rows: Vec<i64> = c.prepare("SELECT x FROM t ORDER BY x")?.query_map([], |r| r.get(0))?.collect::<Result<_>>()?;
            format!("rows={rows:?} auto={}", c.is_autocommit())
        }
        "tx_savepoint_commit_fail" => {
            c.execute_batch(
                "CREATE TABLE p(id INTEGER PRIMARY KEY);
                 CREATE TABLE ch(pid INTEGER REFERENCES p(id) DEFERRABLE INITIALLY DEFERRED);",
            )?;
            let mut tx = c.transaction()?;
            let mut sp = tx.savepoint()?;
            sp.set_drop_behavior(DropBehavior::Commit);
            sp.execute("INSERT INTO ch VALUES (999)", [])?;
            let fin = val(sp.finish());
            let cnt = int(&tx, "SELECT count(*) FROM ch")?;
            let cm = val(tx.commit());
            format!("fin={fin} cnt={cnt} cm={cm} auto={}", c.is_autocommit())
        }
        "tx_drop_behavior_panic" => {
            c.execute_batch("CREATE TABLE t(x INTEGER);")?;
            let p1 = caught(|| {
                let mut tx = c.transaction().unwrap();
                tx.set_drop_behavior(DropBehavior::Panic);
                tx.execute("INSERT INTO t VALUES (1)", []).unwrap();
                "ok".to_string()
            });
            let auto1 = c.is_autocommit();
            if !auto1 {
                c.execute_batch("ROLLBACK")?;
            }
            let p2 = caught(|| {
                let mut tx = c.transaction().unwrap();
                let mut sp = tx.savepoint().unwrap();
                sp.set_drop_behavior(DropBehavior::Panic);
                sp.execute("INSERT INTO t VALUES (2)", []).unwrap();
                "ok".to_string()
            });
            if !c.is_autocommit() {
                c.execute_batch("ROLLBACK")?;
            }
            let cnt = int(&c, "SELECT count(*) FROM t")?;
            format!("p1={p1} auto1={auto1} p2={p2} auto2={} cnt={cnt}", c.is_autocommit())
        }
        _ => return Ok(None),
    }))
}
