use crate::util::*;
use rusqlite::hooks::{Action, PreUpdateCase};
use rusqlite::types::{Value, ValueRef};
use rusqlite::{params, Connection, Result};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::rc::Rc;

pub const CASES: &[&str] = &[
    "preupdate_all_types_lazy_and_repeated",
    "preupdate_non_utf8_and_nul_text",
    "preupdate_alter_table_add_column_default",
    "preupdate_without_rowid_table",
    "preupdate_generated_columns_virtual_and_stored",
    "preupdate_trigger_depth_and_nested",
    "preupdate_blob_write_hook",
    "preupdate_hold_multiple_valuerefs_simultaneously",
    "preupdate_upsert_and_replace",
    "preupdate_delete_all_and_drop_table",
    "preupdate_clear_hook_and_reregister",
    "or_fail_commit_hook_with_busy_handler_all_constraints",
    "or_fail_commit_busy_with_busy_handler",
    "or_fail_deferred_fk_and_rollback_hook_with_busy_handler",
    "or_fail_in_explicit_tx_vs_autocommit",
    "or_fail_trigger_raise_fail_and_abort_with_busy_handler",
    "stmt_step_row_small_large_mixed_types",
    "stmt_step_row_query_reset_restep",
    "stmt_step_row_with_returning_and_busy_handler",
    "stmt_step_row_zeroblob_and_empty_text_blob",
    "blob_incremental_write_with_busy_handler_and_reopen",
    "carray_mixed_and_empty_and_reuse",
    "session_changeset_iter_drop_midway_and_large",
    "session_invert_and_concat_streams",
];

fn fmt_vref(r: Result<ValueRef<'_>>) -> String {
    match r {
        Ok(ValueRef::Null) => "Null".into(),
        Ok(ValueRef::Integer(i)) => format!("Int({i})"),
        Ok(ValueRef::Real(f)) => format!("Real({f})"),
        Ok(ValueRef::Text(b)) => format!("Text({})", hex(b)),
        Ok(ValueRef::Blob(b)) => format!("Blob(len={},h={})", b.len(), hex(&b[..b.len().min(8)])),
        Err(e) => full(&e),
    }
}

pub fn run(case: &str, dir: &Path) -> Result<Option<String>> {
    let out = match case {
        "preupdate_all_types_lazy_and_repeated" => {
            let mut db = Connection::open_in_memory()?;
            db.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, a, b, c, d);")?;
            let l = log();
            let lcb = l.clone();
            db.preupdate_hook(Some(move |act: Action, dbn: &str, tbl: &str, case: &PreUpdateCase| {
                let s = match case {
                    PreUpdateCase::Insert(n) => {
                        let cnt = n.get_column_count();
                        let v4 = fmt_vref(n.get_new_column_value(4));
                        let v1 = fmt_vref(n.get_new_column_value(1));
                        let v4b = fmt_vref(n.get_new_column_value(4));
                        format!("{act:?}:{dbn}.{tbl}:cnt={cnt},rid={},4={v4},1={v1},4b={v4b}", n.get_new_row_id())
                    }
                    PreUpdateCase::Delete(o) => {
                        let cnt = o.get_column_count();
                        let v2 = fmt_vref(o.get_old_column_value(2));
                        let v0 = fmt_vref(o.get_old_column_value(0));
                        format!("{act:?}:{dbn}.{tbl}:cnt={cnt},rid={},2={v2},0={v0}", o.get_old_row_id())
                    }
                    PreUpdateCase::Update { old_value_accessor: o, new_value_accessor: n } => {
                        let ov3 = fmt_vref(o.get_old_column_value(3));
                        let nv3 = fmt_vref(n.get_new_column_value(3));
                        let ov1 = fmt_vref(o.get_old_column_value(1));
                        let nv1 = fmt_vref(n.get_new_column_value(1));
                        format!("{act:?}:({},{}) o1={ov1},n1={nv1},o3={ov3},n3={nv3}", o.get_old_row_id(), n.get_new_row_id())
                    }
                    PreUpdateCase::Unknown => "Unknown".into(),
                };
                push(&lcb, s);
            }))?;
            db.execute(
                "INSERT INTO t VALUES(?1, ?2, ?3, ?4, ?5)",
                params![i64::MIN, i64::MAX, -0.0_f64, "", vec![0u8; 5000]],
            )?;
            db.execute(
                "UPDATE t SET a=?1, c=?2 WHERE id=?3",
                params![Value::Null, "αβγ", i64::MIN],
            )?;
            db.execute("DELETE FROM t WHERE id=?1", [i64::MIN])?;
            take(&l)
        }
        "preupdate_non_utf8_and_nul_text" => {
            let mut db = Connection::open_in_memory()?;
            db.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, s TEXT);")?;
            let l = log();
            let lcb = l.clone();
            db.preupdate_hook(Some(move |act: Action, _: &str, _: &str, case: &PreUpdateCase| {
                if let PreUpdateCase::Insert(n) = case {
                    push(&lcb, format!("{act:?}:{}", fmt_vref(n.get_new_column_value(1))));
                } else if let PreUpdateCase::Update { old_value_accessor: o, new_value_accessor: n } = case {
                    push(&lcb, format!("{act:?}:o={},n={}", fmt_vref(o.get_old_column_value(1)), fmt_vref(n.get_new_column_value(1))));
                }
            }))?;
            db.execute("INSERT INTO t VALUES(1, 'a' || char(0) || 'b')", [])?;
            db.execute("UPDATE t SET s = CAST(x'610062fffe' AS TEXT) WHERE id=1", [])?;
            take(&l)
        }
        "preupdate_alter_table_add_column_default" => {
            let mut db = Connection::open_in_memory()?;
            db.execute_batch(
                "CREATE TABLE t(id INTEGER PRIMARY KEY, a INT);
                 INSERT INTO t VALUES(1, 10);
                 ALTER TABLE t ADD COLUMN b TEXT DEFAULT 'def_txt';
                 ALTER TABLE t ADD COLUMN c REAL DEFAULT 3.25;",
            )?;
            let l = log();
            let lcb = l.clone();
            db.preupdate_hook(Some(move |act: Action, _: &str, _: &str, case: &PreUpdateCase| {
                if let PreUpdateCase::Update { old_value_accessor: o, new_value_accessor: n } = case {
                    let old_vals: Vec<_> = (0..o.get_column_count()).map(|i| fmt_vref(o.get_old_column_value(i))).collect();
                    let new_vals: Vec<_> = (0..n.get_column_count()).map(|i| fmt_vref(n.get_new_column_value(i))).collect();
                    push(&lcb, format!("{act:?}:old={old_vals:?},new={new_vals:?}"));
                } else if let PreUpdateCase::Delete(o) = case {
                    let old_vals: Vec<_> = (0..o.get_column_count()).map(|i| fmt_vref(o.get_old_column_value(i))).collect();
                    push(&lcb, format!("{act:?}:old={old_vals:?}"));
                }
            }))?;
            db.execute("UPDATE t SET a = 20 WHERE id = 1", [])?;
            db.execute("DELETE FROM t WHERE id = 1", [])?;
            take(&l)
        }
        "preupdate_without_rowid_table" => {
            let mut db = Connection::open_in_memory()?;
            db.execute_batch("CREATE TABLE t(k TEXT PRIMARY KEY, v INT) WITHOUT ROWID;")?;
            let l = log();
            let lcb = l.clone();
            db.preupdate_hook(Some(move |act: Action, _: &str, _: &str, case: &PreUpdateCase| {
                let msg = match case {
                    PreUpdateCase::Insert(n) => format!("{act:?}:rid={}:{},{}", n.get_new_row_id(), fmt_vref(n.get_new_column_value(0)), fmt_vref(n.get_new_column_value(1))),
                    PreUpdateCase::Update { old_value_accessor: o, new_value_accessor: n } => format!(
                        "{act:?}:orid={},nrid={}:{}/{},{}/{}",
                        o.get_old_row_id(),
                        n.get_new_row_id(),
                        fmt_vref(o.get_old_column_value(0)),
                        fmt_vref(n.get_new_column_value(0)),
                        fmt_vref(o.get_old_column_value(1)),
                        fmt_vref(n.get_new_column_value(1)),
                    ),
                    PreUpdateCase::Delete(o) => format!("{act:?}:rid={}:{},{}", o.get_old_row_id(), fmt_vref(o.get_old_column_value(0)), fmt_vref(o.get_old_column_value(1))),
                    PreUpdateCase::Unknown => "Unknown".into(),
                };
                push(&lcb, msg);
            }))?;
            db.execute_batch("INSERT INTO t VALUES('k1', 1); UPDATE t SET v = 2 WHERE k = 'k1'; DELETE FROM t WHERE k = 'k1';")?;
            take(&l)
        }
        "preupdate_generated_columns_virtual_and_stored" => {
            let mut db = Connection::open_in_memory()?;
            db.execute_batch(
                "CREATE TABLE t(a INT, b INT GENERATED ALWAYS AS (a*2) VIRTUAL, c INT GENERATED ALWAYS AS (a*3) STORED);",
            )?;
            let l = log();
            let lcb = l.clone();
            db.preupdate_hook(Some(move |act: Action, _: &str, _: &str, case: &PreUpdateCase| {
                let msg = match case {
                    PreUpdateCase::Insert(n) => {
                        let vs: Vec<_> = (0..n.get_column_count()).map(|i| fmt_vref(n.get_new_column_value(i))).collect();
                        format!("{act:?}:cnt={}:{vs:?}", n.get_column_count())
                    }
                    PreUpdateCase::Update { old_value_accessor: o, new_value_accessor: n } => {
                        let os: Vec<_> = (0..o.get_column_count()).map(|i| fmt_vref(o.get_old_column_value(i))).collect();
                        let ns: Vec<_> = (0..n.get_column_count()).map(|i| fmt_vref(n.get_new_column_value(i))).collect();
                        format!("{act:?}:o={os:?}:n={ns:?}")
                    }
                    PreUpdateCase::Delete(o) => {
                        let os: Vec<_> = (0..o.get_column_count()).map(|i| fmt_vref(o.get_old_column_value(i))).collect();
                        format!("{act:?}:{os:?}")
                    }
                    PreUpdateCase::Unknown => "Unknown".into(),
                };
                push(&lcb, msg);
            }))?;
            db.execute_batch("INSERT INTO t(a) VALUES(5); UPDATE t SET a=7; DELETE FROM t;")?;
            take(&l)
        }
        "preupdate_trigger_depth_and_nested" => {
            let mut db = Connection::open_in_memory()?;
            db.execute_batch(
                "CREATE TABLE t1(x INT);
                 CREATE TABLE t2(x INT);
                 CREATE TABLE t3(x INT);
                 CREATE TRIGGER tr1 AFTER INSERT ON t1 BEGIN INSERT INTO t2 VALUES(NEW.x + 1); END;
                 CREATE TRIGGER tr2 AFTER INSERT ON t2 BEGIN INSERT INTO t3 VALUES(NEW.x + 1); UPDATE t3 SET x = x * 10; END;",
            )?;
            let l = log();
            let lcb = l.clone();
            db.preupdate_hook(Some(move |act: Action, _: &str, tbl: &str, case: &PreUpdateCase| {
                let d = match case {
                    PreUpdateCase::Insert(n) => format!("d={},v={}", n.get_query_depth(), fmt_vref(n.get_new_column_value(0))),
                    PreUpdateCase::Update { old_value_accessor: o, new_value_accessor: n } => {
                        format!("d=({},{}),o={},n={}", o.get_query_depth(), n.get_query_depth(), fmt_vref(o.get_old_column_value(0)), fmt_vref(n.get_new_column_value(0)))
                    }
                    PreUpdateCase::Delete(o) => format!("d={}", o.get_query_depth()),
                    PreUpdateCase::Unknown => "u".into(),
                };
                push(&lcb, format!("{act:?}:{tbl}:{d}"));
            }))?;
            db.execute("INSERT INTO t1 VALUES(10)", [])?;
            take(&l)
        }
        "preupdate_blob_write_hook" => {
            let mut db = Connection::open_in_memory()?;
            db.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB); INSERT INTO t VALUES(1, x'001122334455');")?;
            let l = log();
            let lcb = l.clone();
            db.preupdate_hook(Some(move |act: Action, _: &str, tbl: &str, case: &PreUpdateCase| {
                let msg = match case {
                    PreUpdateCase::Update { old_value_accessor: o, new_value_accessor: n } => format!(
                        "{act:?}:{tbl}:orid={},nrid={}:o={},n={}",
                        o.get_old_row_id(),
                        n.get_new_row_id(),
                        fmt_vref(o.get_old_column_value(1)),
                        fmt_vref(n.get_new_column_value(1))
                    ),
                    _ => format!("{act:?}:{tbl}:other"),
                };
                push(&lcb, msg);
            }))?;
            {
                let mut blob = db.blob_open(rusqlite::MAIN_DB, "t", "b", 1, false)?;
                blob.seek(SeekFrom::Start(2)).unwrap();
                blob.write_all(&[0xaa, 0xbb]).unwrap();
            }
            let mut blob2 = db.blob_open(rusqlite::MAIN_DB, "t", "b", 1, true)?;
            let mut buf = [0u8; 6];
            blob2.read_exact(&mut buf).unwrap();
            format!("{} final={}", take(&l), hex(&buf))
        }
        "preupdate_hold_multiple_valuerefs_simultaneously" => {
            let mut db = Connection::open_in_memory()?;
            db.execute_batch("CREATE TABLE t(a TEXT, b BLOB, c INT); INSERT INTO t VALUES('one', x'cafe', 9);")?;
            let l = log();
            let lcb = l.clone();
            db.preupdate_hook(Some(move |_: Action, _: &str, _: &str, case: &PreUpdateCase| {
                if let PreUpdateCase::Update { old_value_accessor: o, new_value_accessor: n } = case {
                    let o0 = o.get_old_column_value(0).unwrap();
                    let o1 = o.get_old_column_value(1).unwrap();
                    let o2 = o.get_old_column_value(2).unwrap();
                    let n0 = n.get_new_column_value(0).unwrap();
                    let n1 = n.get_new_column_value(1).unwrap();
                    push(&lcb, format!("{o0:?}|{o1:?}|{o2:?}|{n0:?}|{n1:?}"));
                }
            }))?;
            db.execute("UPDATE t SET a='two', b=x'beef'", [])?;
            take(&l)
        }
        "preupdate_upsert_and_replace" => {
            let mut db = Connection::open_in_memory()?;
            db.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT); INSERT INTO t VALUES(1, 'init');")?;
            let l = log();
            let lcb = l.clone();
            db.preupdate_hook(Some(move |act: Action, _: &str, _: &str, case: &PreUpdateCase| {
                let s = match case {
                    PreUpdateCase::Insert(n) => format!("I({},{})", n.get_new_row_id(), fmt_vref(n.get_new_column_value(1))),
                    PreUpdateCase::Delete(o) => format!("D({},{})", o.get_old_row_id(), fmt_vref(o.get_old_column_value(1))),
                    PreUpdateCase::Update { old_value_accessor: o, new_value_accessor: n } => {
                        format!("U({}:{}->{})", o.get_old_row_id(), fmt_vref(o.get_old_column_value(1)), fmt_vref(n.get_new_column_value(1)))
                    }
                    PreUpdateCase::Unknown => "?".into(),
                };
                push(&lcb, format!("{act:?}:{s}"));
            }))?;
            db.execute("INSERT INTO t VALUES(1, 'up') ON CONFLICT(id) DO UPDATE SET v = excluded.v || '!'", [])?;
            db.execute("INSERT OR REPLACE INTO t VALUES(1, 'rep')", [])?;
            take(&l)
        }
        "preupdate_delete_all_and_drop_table" => {
            let mut db = Connection::open_in_memory()?;
            db.execute_batch("CREATE TABLE t(x INT); INSERT INTO t VALUES(1),(2),(3);")?;
            let l = log();
            let lcb = l.clone();
            db.preupdate_hook(Some(move |act: Action, _: &str, tbl: &str, case: &PreUpdateCase| {
                let rid = match case {
                    PreUpdateCase::Delete(o) => o.get_old_row_id(),
                    _ => -99,
                };
                push(&lcb, format!("{act:?}:{tbl}:{rid}"));
            }))?;
            db.execute("DELETE FROM t", [])?;
            db.execute("DROP TABLE t", [])?;
            take(&l)
        }
        "preupdate_clear_hook_and_reregister" => {
            let mut db = Connection::open_in_memory()?;
            db.execute_batch("CREATE TABLE t(x INT);")?;
            let l = log();
            let l1 = l.clone();
            db.preupdate_hook(Some(move |act: Action, _: &str, _: &str, _: &PreUpdateCase| {
                push(&l1, format!("1:{act:?}"));
            }))?;
            db.execute("INSERT INTO t VALUES(1)", [])?;
            db.preupdate_hook(None::<fn(Action, &str, &str, &PreUpdateCase)>)?;
            db.execute("INSERT INTO t VALUES(2)", [])?;
            let l2 = l.clone();
            db.preupdate_hook(Some(move |act: Action, _: &str, _: &str, _: &PreUpdateCase| {
                push(&l2, format!("2:{act:?}"));
            }))?;
            db.execute("INSERT INTO t VALUES(3)", [])?;
            take(&l)
        }
        "or_fail_commit_hook_with_busy_handler_all_constraints" => {
            let mut c = Connection::open(dir.join("a.db"))?;
            c.busy_handler(Some(|_| false))?;
            c.execute_batch(
                "PRAGMA foreign_keys = 1;
                 CREATE TABLE p(id INT PRIMARY KEY);
                 INSERT INTO p VALUES(1);
                 CREATE TABLE u(a INT UNIQUE, b INT NOT NULL, c INT CHECK(c > 0), d INT REFERENCES p(id));
                 INSERT INTO u VALUES(1, 1, 1, 1);",
            )?;
            let mut out = Vec::new();
            for hook in [false, true] {
                if hook {
                    c.commit_hook(Some(|| true))?;
                } else {
                    c.commit_hook(None::<fn() -> bool>)?;
                }
                for (name, sql) in [
                    ("uniq", "INSERT OR FAIL INTO u VALUES(2, 1, 1, 1), (1, 1, 1, 1)"),
                    ("notnull", "INSERT OR FAIL INTO u VALUES(3, 1, 1, 1), (4, NULL, 1, 1)"),
                    ("check", "INSERT OR FAIL INTO u VALUES(5, 1, 1, 1), (6, 1, -1, 1)"),
                    ("fk", "INSERT OR FAIL INTO u VALUES(7, 1, 1, 1), (8, 1, 1, 99)"),
                ] {
                    let e = c.execute(sql, []).unwrap_err();
                    let cnt = int(&c, "SELECT count(*) FROM u")?;
                    out.push(format!("h={hook}/{name}:{}:cnt={cnt}", full(&e)));
                }
            }
            out.join(" ")
        }
        "or_fail_commit_busy_with_busy_handler" => {
            let p = dir.join("busy.db");
            let mut c1 = Connection::open(&p)?;
            c1.execute_batch("CREATE TABLE t(a INT UNIQUE); INSERT INTO t VALUES(1);")?;
            c1.busy_handler(Some(|_| false))?;
            let c2 = Connection::open(&p)?;
            c2.execute_batch("BEGIN; SELECT count(*) FROM t;")?;
            let r1 = c1.execute("INSERT OR FAIL INTO t VALUES(2), (1)", []);
            let r2 = c1.prepare("INSERT OR FAIL INTO t VALUES(2), (1)")?.execute([]);
            c2.execute_batch("COMMIT")?;
            let cnt = int(&c1, "SELECT count(*) FROM t")?;
            format!("r1={} r2={} cnt={cnt}", val(r1), val(r2))
        }
        "or_fail_deferred_fk_and_rollback_hook_with_busy_handler" => {
            let mut c = Connection::open(dir.join("fk.db"))?;
            c.busy_handler(Some(|_| false))?;
            let rb = log();
            let rbc = rb.clone();
            c.rollback_hook(Some(move || push(&rbc, "rb")))?;
            c.execute_batch(
                "PRAGMA foreign_keys = 1;
                 CREATE TABLE p(a PRIMARY KEY);
                 CREATE TABLE u(a UNIQUE, b REFERENCES p DEFERRABLE INITIALLY DEFERRED);
                 INSERT INTO u VALUES(1, NULL);",
            )?;
            let r1 = c.execute("INSERT OR FAIL INTO u VALUES(2, 99), (1, NULL)", []);
            let r2 = c.prepare("INSERT OR FAIL INTO u VALUES(3, 99), (1, NULL)")?.execute([]);
            c.commit_hook(Some(|| true))?;
            let r3 = c.execute("INSERT OR FAIL INTO u VALUES(4, 99), (1, NULL)", []);
            let r4 = c.execute("INSERT OR FAIL INTO u VALUES(5, NULL), (1, NULL)", []);
            c.commit_hook(None::<fn() -> bool>)?;
            let cnt = int(&c, "SELECT count(*) FROM u")?;
            format!("r1={} r2={} r3={} r4={} rb={} cnt={cnt}", val(r1), val(r2), val(r3), val(r4), take(&rb))
        }
        "or_fail_in_explicit_tx_vs_autocommit" => {
            let mut c = Connection::open(dir.join("tx.db"))?;
            c.busy_handler(Some(|_| false))?;
            c.execute_batch("CREATE TABLE t(a UNIQUE); INSERT INTO t VALUES(1);")?;
            c.commit_hook(Some(|| true))?;
            let r_auto = c.execute("INSERT OR FAIL INTO t VALUES(2), (1)", []);
            c.execute_batch("BEGIN")?;
            let r_tx = c.execute("INSERT OR FAIL INTO t VALUES(3), (1)", []);
            let r_commit = c.execute_batch("COMMIT");
            c.commit_hook(None::<fn() -> bool>)?;
            let cnt = int(&c, "SELECT count(*) FROM t")?;
            format!("auto={} tx={} commit={} cnt={cnt}", val(r_auto), val(r_tx), val(r_commit))
        }
        "or_fail_trigger_raise_fail_and_abort_with_busy_handler" => {
            let mut c = Connection::open(dir.join("trig.db"))?;
            c.busy_handler(Some(|_| false))?;
            c.execute_batch(
                "CREATE TABLE t(a INT UNIQUE);
                 INSERT INTO t VALUES(1);
                 CREATE TRIGGER tr_ins BEFORE INSERT ON t WHEN NEW.a = 10 BEGIN SELECT RAISE(FAIL, 'trig fail'); END;
                 CREATE TRIGGER tr_ab BEFORE INSERT ON t WHEN NEW.a = 20 BEGIN SELECT RAISE(ABORT, 'trig abort'); END;",
            )?;
            let r_fail = c.execute("INSERT OR FAIL INTO t VALUES(2), (10)", []);
            let cnt1 = int(&c, "SELECT count(*) FROM t")?;
            c.commit_hook(Some(|| true))?;
            let r_fail_hook = c.execute("INSERT OR FAIL INTO t VALUES(3), (10)", []);
            let r_ab_hook = c.execute("INSERT OR FAIL INTO t VALUES(4), (20)", []);
            c.commit_hook(None::<fn() -> bool>)?;
            let cnt2 = int(&c, "SELECT count(*) FROM t")?;
            format!("fail={} cnt1={cnt1} fail_hook={} ab_hook={} cnt2={cnt2}", val(r_fail), val(r_fail_hook), val(r_ab_hook))
        }
        "stmt_step_row_small_large_mixed_types" => {
            let c = memory()?;
            c.execute_batch("CREATE TABLE t(i INT, a, b);")?;
            let mut st = c.prepare("INSERT INTO t VALUES(?1, ?2, ?3)")?;
            for i in 0..12_i64 {
                let v1: Value = match i % 4 {
                    0 => Value::Text("small".into()),
                    1 => Value::Blob(vec![0xaa; 4096]),
                    2 => Value::Blob(vec![0xbb; 4097]),
                    _ => Value::Null,
                };
                let v2: Value = match i % 3 {
                    0 => Value::Text(format!("row-{i}-{}", "x".repeat(5000))),
                    1 => Value::Integer(i * 100),
                    _ => Value::Real(i as f64 * 0.5),
                };
                st.execute(params![i, v1, v2])?;
            }
            drop(st);
            let mut q = c.prepare("SELECT i, a, b FROM t ORDER BY i")?;
            let mut rows = q.query([])?;
            let mut out = Vec::new();
            while let Some(r) = rows.next()? {
                let i: i64 = r.get(0)?;
                let a = r.get_ref(1)?;
                let b_len = if i % 2 == 0 {
                    format!("{:?}", r.get_ref(2)?.data_type())
                } else {
                    "skip".into()
                };
                let a_desc = match a {
                    ValueRef::Null => "N".into(),
                    ValueRef::Blob(x) => format!("B({},{:02x})", x.len(), x.first().copied().unwrap_or(0)),
                    ValueRef::Text(x) => format!("T({})", x.len()),
                    _ => "O".into(),
                };
                out.push(format!("{i}:{a_desc}:{b_len}"));
            }
            out.join(" ")
        }
        "stmt_step_row_query_reset_restep" => {
            let c = memory()?;
            c.execute_batch("CREATE TABLE t(k INT, v TEXT); INSERT INTO t VALUES(1,'a'),(1,'b'),(2,'c'),(2,'d');")?;
            let mut st = c.prepare("SELECT v FROM t WHERE k=?1 ORDER BY v")?;
            st.raw_bind_parameter(1, 1)?;
            let mut rows = st.raw_query();
            let first = rows.next()?.map(|r| r.get::<_, String>(0)).transpose()?;
            drop(rows);
            st.clear_bindings();
            let again: Vec<String> = st.query_map([2], |r| r.get(0))?.collect::<Result<_>>()?;
            format!("first={first:?} again={again:?}")
        }
        "stmt_step_row_with_returning_and_busy_handler" => {
            let mut c = Connection::open(dir.join("ret.db"))?;
            c.busy_handler(Some(|_| false))?;
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB);")?;
            let mut st = c.prepare("INSERT INTO t VALUES(?1, ?2), (?3, ?4) RETURNING id, length(b), substr(hex(b),1,4)")?;
            let rows: Vec<(i64, i64, String)> = st
                .query_map(
                    params![1, vec![1u8; 100], 2, vec![2u8; 8000]],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )?
                .collect::<Result<_>>()?;
            format!("{rows:?}")
        }
        "stmt_step_row_zeroblob_and_empty_text_blob" => {
            let c = memory()?;
            c.execute_batch(
                "CREATE TABLE t(id INT, v);
                 INSERT INTO t VALUES(1, zeroblob(0)), (2, zeroblob(4096)), (3, zeroblob(4097)), (4, ''), (5, x''), (6, 'a'||char(0)||'b');",
            )?;
            let mut st = c.prepare("SELECT id, v FROM t ORDER BY id")?;
            let mut rows = st.query([])?;
            let mut out = Vec::new();
            while let Some(r) = rows.next()? {
                let id: i64 = r.get(0)?;
                let d = match r.get_ref(1)? {
                    ValueRef::Blob(b) => format!("B({})", b.len()),
                    ValueRef::Text(t) => format!("T({}:{})", t.len(), hex(t)),
                    other => format!("{other:?}"),
                };
                out.push(format!("{id}:{d}"));
            }
            out.join(" ")
        }
        "blob_incremental_write_with_busy_handler_and_reopen" => {
            let mut c = Connection::open(dir.join("blob.db"))?;
            c.busy_handler(Some(|_| false))?;
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB); INSERT INTO t VALUES(1, zeroblob(16)), (2, zeroblob(16));")?;
            let mut blob = c.blob_open(rusqlite::MAIN_DB, "t", "b", 1, false)?;
            blob.write_all(b"abcd").unwrap();
            c.execute("CREATE TABLE u(x)", [])?; // advances writes_begun
            blob.write_all(b"efgh").unwrap();
            blob.reopen(2)?;
            blob.write_all(b"ijkl").unwrap();
            drop(blob);
            let h1: String = c.query_row("SELECT hex(b) FROM t WHERE id=1", [], |r| r.get(0))?;
            let h2: String = c.query_row("SELECT hex(b) FROM t WHERE id=2", [], |r| r.get(0))?;
            format!("h1={h1} h2={h2}")
        }
        "carray_mixed_and_empty_and_reuse" => {
            let c = memory()?;
            rusqlite::vtab::array::load_module(&c)?;
            let a1: rusqlite::vtab::array::Array = Rc::new(vec![Value::Integer(1), Value::Text("two".into()), Value::Null, Value::Blob(vec![9, 8])]);
            let a2: rusqlite::vtab::array::Array = Rc::new(Vec::new());
            let mut st = c.prepare("SELECT count(*), coalesce(group_concat(typeof(value), ','), '') FROM rarray(?1)")?;
            let r1: (i64, String) = st.query_row([a1.clone()], |r| Ok((r.get(0)?, r.get(1)?)))?;
            let r2: (i64, String) = st.query_row([a2.clone()], |r| Ok((r.get(0)?, r.get(1)?)))?;
            let r3: (i64, String) = st.query_row([a1], |r| Ok((r.get(0)?, r.get(1)?)))?;
            format!("r1={r1:?} r2={r2:?} r3={r3:?}")
        }
        "session_changeset_iter_drop_midway_and_large" => {
            let c = memory()?;
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB);")?;
            let mut sess = rusqlite::session::Session::new(&c)?;
            sess.attach(None::<&str>)?;
            c.execute_batch(
                "BEGIN;
                 WITH RECURSIVE r(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM r WHERE i<=400)
                 INSERT INTO t SELECT i, zeroblob(3000) FROM r;
                 COMMIT;",
            )?;
            let cs = sess.changeset()?;
            let mut it = cs.iter()?;
            let mut seen = 0;
            while let Some(item) = fallible_streaming_iterator::FallibleStreamingIterator::next(&mut it)? {
                let _ = item.op()?;
                seen += 1;
                if seen == 3 {
                    break;
                }
            }
            drop(it);
            let mut total = 0;
            let mut it2 = cs.iter()?;
            while let Some(_) = fallible_streaming_iterator::FallibleStreamingIterator::next(&mut it2)? {
                total += 1;
            }
            format!("seen={seen} total={total}")
        }
        "session_invert_and_concat_streams" => {
            let c = memory()?;
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT);")?;
            let mut s1 = rusqlite::session::Session::new(&c)?;
            s1.attach(None::<&str>)?;
            c.execute("INSERT INTO t VALUES(1, 'a')", [])?;
            let cs1 = s1.changeset()?;
            let mut s2 = rusqlite::session::Session::new(&c)?;
            s2.attach(None::<&str>)?;
            c.execute("UPDATE t SET v='b' WHERE id=1", [])?;
            let cs2 = s2.changeset()?;
            let mut buf1 = Vec::new();
            let mut buf2 = Vec::new();
            let mut it1 = cs1.iter()?;
            while let Some(_) = fallible_streaming_iterator::FallibleStreamingIterator::next(&mut it1)? {}
            let inv = cs1.invert()?;
            let cat = rusqlite::session::Changeset::concat(&cs1, &cs2)?;
            let mut cat_buf = Vec::new();
            rusqlite::session::invert_strm(&mut std::io::Cursor::new(Vec::<u8>::new()), &mut buf1)?;
            rusqlite::session::concat_strm(&mut std::io::Cursor::new(Vec::<u8>::new()), &mut std::io::Cursor::new(Vec::<u8>::new()), &mut buf2)?;
            let mut it_cat = cat.iter()?;
            let mut ops = Vec::new();
            while let Some(item) = fallible_streaming_iterator::FallibleStreamingIterator::next(&mut it_cat)? {
                ops.push(format!("{:?}", item.op()?.code()));
            }
            let _ = inv;
            cat_buf.push(buf1.len());
            cat_buf.push(buf2.len());
            format!("ops={ops:?} empty_lens={cat_buf:?}")
        }
        _ => return Ok(None),
    };
    Ok(Some(out))
}
