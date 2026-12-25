use crate::util::*;
use rusqlite::blob::ZeroBlob;
use rusqlite::config::DbConfig;
use rusqlite::hooks::Wal;
use rusqlite::limits::Limit;
use rusqlite::serialize::Data;
use rusqlite::wal::CheckpointMode;
use rusqlite::{Connection, DropBehavior, Error, OpenFlags, Result, Savepoint, Transaction, TransactionBehavior, TransactionState};
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::mem::MaybeUninit;
use std::path::Path;

pub const CASES: &[&str] = &[
    "tx_unchecked_and_behavior",
    "tx_savepoint_with_name_behaviors",
    "db_config_get_and_set",
    "limits_and_release_memory",
    "wal_hook_and_checkpoint_v2",
    "wal_hook_none_and_non_wal",
    "serialize_deserialize_owned_and_readonly",
    "serialize_deserialize_bytes_and_read_exact",
    "serialize_deserialize_errors",
    "blob_at_methods_and_raw_read",
    "blob_std_read_write_seek",
    "conn_state_busy_readonly_names",
    "conn_close_clean_and_reopen",
    "error_sql_input_offset_and_codes",
    "interrupt_handle_and_is_interrupted",
];

static STATIC_EMPTY: &[u8] = b"";

pub fn run(case: &str, dir: &Path) -> Result<Option<String>> {
    let out = match case {
        "tx_unchecked_and_behavior" => {
            let mut c = memory()?;
            c.execute_batch("CREATE TABLE t(x INT);")?;
            c.set_transaction_behavior(TransactionBehavior::Immediate);
            let mut tx = c.unchecked_transaction()?;
            let b0 = tx.drop_behavior();
            tx.execute("INSERT INTO t VALUES(1)", [])?;
            tx.set_drop_behavior(DropBehavior::Commit);
            let b1 = tx.drop_behavior();
            drop(tx);
            let c1 = int(&c, "SELECT count(*) FROM t")?;

            let mut tx2 = Transaction::new_unchecked(&c, TransactionBehavior::Exclusive)?;
            tx2.execute("INSERT INTO t VALUES(2)", [])?;
            tx2.set_drop_behavior(DropBehavior::Rollback);
            drop(tx2);
            let c2 = int(&c, "SELECT count(*) FROM t")?;
            format!("b=({b0:?},{b1:?}) c1={c1} c2={c2}")
        }
        "tx_savepoint_with_name_behaviors" => {
            let mut c = memory()?;
            c.execute_batch("CREATE TABLE t(x INT);")?;
            let mut sp1 = c.savepoint_with_name("outer_sp")?;
            let db0 = sp1.drop_behavior();
            sp1.execute("INSERT INTO t VALUES(1)", [])?;
            {
                let mut sp2 = sp1.savepoint_with_name("inner_sp")?;
                sp2.execute("INSERT INTO t VALUES(2)", [])?;
                sp2.set_drop_behavior(DropBehavior::Rollback);
            }
            sp1.set_drop_behavior(DropBehavior::Commit);
            drop(sp1);
            {
                let mut sp3 = Savepoint::with_name(&mut c, "sp_commit")?;
                sp3.execute("INSERT INTO t VALUES(3)", [])?;
                sp3.set_drop_behavior(DropBehavior::Commit);
            }
            let rows = c.query_row("SELECT group_concat(x, ',') FROM (SELECT x FROM t ORDER BY x)", [], |r| r.get::<_, String>(0))?;
            format!("db0={db0:?} rows={rows}")
        }
        "db_config_get_and_set" => {
            let c = memory()?;
            let fk0 = c.db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_FKEY)?;
            let fk1 = c.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_FKEY, true)?;
            let trig0 = c.db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER)?;
            let trig1 = c.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, false)?;
            let def0 = c.db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE)?;
            let def1 = c.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
            let dqs0 = c.set_db_config(DbConfig::SQLITE_DBCONFIG_DQS_DDL, false)?;
            let dqs1 = c.set_db_config(DbConfig::SQLITE_DBCONFIG_DQS_DML, false)?;
            let ts0 = c.db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA)?;

            c.execute_batch("CREATE TABLE p(id INTEGER PRIMARY KEY); CREATE TABLE ch(pid INT REFERENCES p(id));")?;
            let fk_err = val(c.execute("INSERT INTO ch VALUES(99)", []));
            let wr_def = val(c.execute("PRAGMA writable_schema=ON", []));
            let dqs_err = val(c.execute("SELECT \"not_a_col\" FROM p", []));
            format!(
                "fk=({fk0},{fk1}) trig=({trig0},{trig1}) def=({def0},{def1}) dqs=({dqs0},{dqs1}) ts={ts0} fk_err={fk_err} wr_def={wr_def} dqs_err={dqs_err}"
            )
        }
        "limits_and_release_memory" => {
            let c = memory()?;
            let old_len = c.limit(Limit::SQLITE_LIMIT_LENGTH)?;
            let prev = c.set_limit(Limit::SQLITE_LIMIT_LENGTH, 100)?;
            let now = c.limit(Limit::SQLITE_LIMIT_LENGTH)?;
            let err_neg = val(c.set_limit(Limit::SQLITE_LIMIT_LENGTH, -1));
            let err_ins = val(c.execute("SELECT zeroblob(200)", []));
            let _ = c.set_limit(Limit::SQLITE_LIMIT_LENGTH, old_len)?;
            let rel = val(c.release_memory());
            format!("old={old_len} prev={prev} now={now} neg={err_neg} ins={err_ins} rel={rel}")
        }
        "wal_hook_and_checkpoint_v2" => {
            let path = dir.join("wal.db");
            let mut c = Connection::open(&path)?;
            c.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB);")?;
            let l = log();
            let lcb = l.clone();
            c.wal_hook(Some(move |w: &mut Wal, pages: i32| {
                let name = w.name().to_string_lossy().into_owned();
                let ck = if pages >= 3 {
                    w.checkpoint_v2(CheckpointMode::PASSIVE).map(|(a, b)| format!("({},{})", a > 0, b >= 0))
                } else {
                    w.checkpoint().map(|_| "ok".to_string())
                };
                push(&lcb, format!("{name}:{pages}:{:?}", ck.map_err(|e| full(&e))));
                Ok(())
            }))?;
            c.execute("INSERT INTO t VALUES(1, zeroblob(3000))", [])?;
            c.execute("INSERT INTO t VALUES(2, zeroblob(3000))", [])?;
            let (l1, c1) = c.wal_checkpoint_v2(Some("main"), CheckpointMode::FULL)?;
            c.execute("INSERT INTO t VALUES(3, zeroblob(3000))", [])?;
            let (l2, c2) = c.wal_checkpoint_v2(Some("main"), CheckpointMode::TRUNCATE)?;
            let (l3, c3) = c.wal_checkpoint_v2(Some("main"), CheckpointMode::RESTART)?;
            format!("logs_nonempty={} full=({},{}) trunc=({l2},{c2}) noop=({},{})", !take(&l).is_empty(), l1 >= 0, c1 == l1, l3 >= 0, c3 >= 0)
        }
        "wal_hook_none_and_non_wal" => {
            let path = dir.join("nowal.db");
            let mut c = Connection::open(&path)?;
            c.execute_batch("CREATE TABLE t(x INT); INSERT INTO t VALUES(1);")?;
            let l = log();
            let lcb = l.clone();
            c.wal_hook(Some(move |_: &mut Wal, pages: i32| {
                push(&lcb, format!("p={pages}"));
                Ok(())
            }))?;
            c.wal_hook(if false {
                Some(|w: &mut Wal, _: i32| {
                    w.checkpoint()?;
                    Ok(())
                })
            } else {
                None
            })?;
            c.execute("INSERT INTO t VALUES(2)", [])?;
            let nonwal = val(c.wal_checkpoint_v2(Some("main"), CheckpointMode::PASSIVE));
            let baddb = val(c.wal_checkpoint_v2(Some("nope"), CheckpointMode::PASSIVE));
            format!("logs={} nonwal={nonwal} baddb={baddb}", take(&l))
        }
        "serialize_deserialize_owned_and_readonly" => {
            let mut c1 = memory()?;
            c1.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, s TEXT); INSERT INTO t VALUES(1,'hello');")?;
            let data = c1.serialize("main")?;
            let bytes = data.to_vec();
            drop(data);

            let mut c_ro = memory()?;
            c_ro.deserialize_read_exact("main", &mut Cursor::new(bytes.clone()), bytes.len(), true)?;
            let q_ro = text(&c_ro, "SELECT s FROM t WHERE id=1")?;
            let w_ro = val(c_ro.execute("INSERT INTO t VALUES(2,'x')", []));

            let mut c_rw = memory()?;
            match c1.serialize("main")? {
                Data::Owned(d) => c_rw.deserialize("main", d, false)?,
                Data::Shared(d) => c_rw.deserialize_read_exact("main", &mut Cursor::new(d.to_vec()), d.len(), false)?,
                _ => unreachable!(),
            }
            c_rw.execute("INSERT INTO t VALUES(2,'world')", [])?;
            let cnt_rw = int(&c_rw, "SELECT count(*) FROM t")?;
            format!("q_ro={q_ro} w_ro={w_ro} cnt_rw={cnt_rw}")
        }
        "serialize_deserialize_bytes_and_read_exact" => {
            let mut c1 = memory()?;
            c1.execute_batch("CREATE TABLE t(x INT); INSERT INTO t VALUES(10),(20);")?;
            let bytes = c1.serialize("main")?.to_vec();

            let mut c2 = memory()?;
            let mut cur = Cursor::new(bytes.clone());
            c2.deserialize_read_exact("main", &mut cur, bytes.len(), false)?;
            c2.execute("INSERT INTO t VALUES(30)", [])?;
            let sum2 = int(&c2, "SELECT sum(x) FROM t")?;

            let leaked: &'static [u8] = Box::leak(bytes.into_boxed_slice());
            let mut c3 = memory()?;
            c3.deserialize_bytes("main", leaked)?;
            let sum3 = int(&c3, "SELECT sum(x) FROM t")?;
            let w3 = val(c3.execute("INSERT INTO t VALUES(40)", []));
            format!("sum2={sum2} sum3={sum3} w3={w3}")
        }
        "serialize_deserialize_errors" => {
            let mut c = memory()?;
            let r_ser_bad = val(c.serialize("nope").map(|d| d.len()));
            let r_des_empty = val(c.deserialize_bytes("main", STATIC_EMPTY));
            let r_des_bad_schema = val(c.deserialize_bytes("nope", STATIC_EMPTY));
            let mut short_cur = Cursor::new(vec![1u8, 2, 3]);
            let r_read_short = val(c.deserialize_read_exact("main", &mut short_cur, 100, false));
            let r_read_zero = val(c.deserialize_read_exact("main", &mut Cursor::new(Vec::<u8>::new()), 0, false));
            format!("ser_bad={r_ser_bad} empty={r_des_empty} bad_sch={r_des_bad_schema} short={r_read_short} zero={r_read_zero}")
        }
        "blob_at_methods_and_raw_read" => {
            let c = memory()?;
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB);")?;
            c.execute("INSERT INTO t VALUES(1, ?1)", [ZeroBlob(10)])?;
            let mut blob = c.blob_open(rusqlite::MAIN_DB, "t", "b", 1, false)?;
            let sz = blob.size();
            let emp = blob.is_empty();
            blob.write_all_at(b"ABCD", 2)?;
            let mut raw = [MaybeUninit::<u8>::uninit(); 6];
            let s1 = blob.raw_read_at(&mut raw, 1)?.to_vec();
            let mut raw_ex = [MaybeUninit::<u8>::uninit(); 4];
            let s2 = blob.raw_read_at_exact(&mut raw_ex, 2)?.to_vec();
            let mut exact = [0u8; 4];
            blob.read_at_exact(&mut exact, 2)?;
            let r_oob = val(blob.read_at_exact(&mut exact, 8));
            let r_woob = val(blob.write_all_at(b"XYZ", 9));
            blob.close()?;
            format!("sz={sz} emp={emp} s1={} s2={} ex={} roob={r_oob} woob={r_woob}", hex(&s1), hex(&s2), hex(&exact))
        }
        "blob_std_read_write_seek" => {
            let c = memory()?;
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB); INSERT INTO t VALUES(1, zeroblob(8));")?;
            let mut blob = c.blob_open(rusqlite::MAIN_DB, "t", "b", 1, false)?;
            let ioe = |e: std::io::Error| Error::ToSqlConversionFailure(Box::new(e));
            let w1 = blob.write(b"hello").map_err(ioe)?;
            let p1 = blob.seek(SeekFrom::Current(-2)).map_err(ioe)?;
            let w2 = blob.write(b"XYZ").map_err(ioe)?;
            let p_end = blob.seek(SeekFrom::End(-3)).map_err(ioe)?;
            let mut tail = [0u8; 5];
            let n_read = blob.read(&mut tail).map_err(ioe)?;
            let r_neg = blob.seek(SeekFrom::Start(0)).and_then(|_| blob.seek(SeekFrom::Current(-1)));
            blob.seek(SeekFrom::Start(0)).map_err(ioe)?;
            let mut all = [0u8; 8];
            blob.read_exact(&mut all).map_err(ioe)?;
            blob.close()?;
            format!("w=({w1},{w2}) p=({p1},{p_end}) n={n_read}:{} neg={} all={}", hex(&tail[..n_read]), r_neg.is_err(), hex(&all))
        }
        "conn_state_busy_readonly_names" => {
            let path = dir.join("ro.db");
            {
                let cw = Connection::open(&path)?;
                cw.execute_batch("CREATE TABLE t(x INT); INSERT INTO t VALUES(1),(2);")?;
            }
            let c_rw = Connection::open(&path)?;
            c_rw.execute("ATTACH ':memory:' AS aux", [])?;
            let ts0 = c_rw.transaction_state(None::<&str>)?;
            assert_eq!(ts0, TransactionState::None);
            c_rw.execute("BEGIN", [])?;
            let ts_r = {
                let _ = int(&c_rw, "SELECT count(*) FROM t")?;
                c_rw.transaction_state(Some("main"))?
            };
            c_rw.execute("INSERT INTO t VALUES(3)", [])?;
            let ts_w = c_rw.transaction_state(Some("main"))?;
            let ch = c_rw.changes();
            let tot = c_rw.total_changes();
            let lrid = c_rw.last_insert_rowid();

            let mut st = c_rw.prepare("SELECT x FROM t")?;
            let busy0 = c_rw.is_busy();
            let mut rows = st.query([])?;
            let _ = rows.next()?;
            let busy1 = c_rw.is_busy();
            drop(rows);
            let busy2 = c_rw.is_busy();

            let ro_m = val(c_rw.is_readonly("main"));
            let ro_bad = val(c_rw.is_readonly("nope"));
            let n0 = val(c_rw.db_name(0));
            let n1 = val(c_rw.db_name(1));
            let n2 = val(c_rw.db_name(2));
            let n99 = val(c_rw.db_name(99));

            let c_ro = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            let ro_ro = val(c_ro.is_readonly("main"));
            format!(
                "ts=({ts0:?},{ts_r:?},{ts_w:?}) ch={ch} tot={tot} lrid={lrid} busy=({busy0},{busy1},{busy2}) ro=({ro_m},{ro_bad},{ro_ro}) names=({n0},{n1},{n2},{n99})"
            )
        }
        "conn_close_clean_and_reopen" => {
            let path = dir.join("close.db");
            let c = Connection::open(&path)?;
            c.execute_batch("CREATE TABLE t(x INT); INSERT INTO t VALUES(42);")?;
            c.close().map_err(|(_, e)| e)?;
            let c2 = Connection::open(&path)?;
            let x = int(&c2, "SELECT x FROM t")?;
            c2.close().map_err(|(_, e)| e)?;
            format!("x={x}")
        }
        "error_sql_input_offset_and_codes" => {
            let c = memory()?;
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY); INSERT INTO t VALUES(1);")?;
            let mut out = Vec::new();
            for sql in [
                "SELECT * FROM",
                "SELECT 'αβγ', FROM t",
                "SELECT 1;\n  SELECT * FROM missing_tbl",
                "SELECT 1 + * 2",
            ] {
                let r = c.prepare(sql);
                let desc = match r {
                    Ok(_) => "ok".to_string(),
                    Err(Error::SqlInputError { error, sql: esql, offset, .. }) => {
                        format!("input({:?},{},off={},len={})", error.code, error.extended_code, offset, esql.len())
                    }
                    Err(e) => full(&e),
                };
                out.push(desc);
            }
            let ce = c.execute("INSERT INTO t VALUES(1)", []).unwrap_err();
            let c_code = ce.sqlite_error().map(|e| format!("{:?}:{}", e.code, e.extended_code));
            let c_ext = ce.sqlite_extended_error_code();
            format!("inputs={out:?} pk=({c_code:?},{c_ext:?})")
        }
        "interrupt_handle_and_is_interrupted" => {
            let c = memory()?;
            let h = c.get_interrupt_handle();
            let i0 = c.is_interrupted();
            h.interrupt();
            let i1 = c.is_interrupted();
            let q = val(c.query_row(
                "WITH RECURSIVE r(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM r WHERE i<100000) SELECT sum(i) FROM r",
                [],
                |r| r.get::<_, i64>(0),
            ));
            let i2 = c.is_interrupted();
            let q2 = val(c.query_row("SELECT 123", [], |r| r.get::<_, i64>(0)));
            let i3 = c.is_interrupted();
            format!("i=({i0},{i1},{i2},{i3}) q={q} q2={q2}")
        }
        _ => return Ok(None),
    };
    Ok(Some(out))
}
