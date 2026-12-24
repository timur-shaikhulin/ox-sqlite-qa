//! Connections, statements, blobs, pragmas, functions, hooks: the edges of
//! each function's arguments, the messages of its errors, panics and drops.
#[path = "../util.rs"]
mod util;

use rusqlite::backup::{Backup, Progress};
use rusqlite::blob::ZeroBlob;
use rusqlite::functions::{Context, FunctionFlags};
use rusqlite::hooks::{Action, AuthContext, Authorization, Wal};
use rusqlite::limits::Limit;
use rusqlite::trace::{TraceEvent, TraceEventCodes};
use rusqlite::types::{Null, Value};
use rusqlite::{ffi, Connection, DropBehavior, Error, OpenFlags, Result, MAIN_DB};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering::SeqCst};
use std::sync::Arc;
use std::time::Duration;
use util::*;

const UTF8: FunctionFlags = FunctionFlags::SQLITE_UTF8;

fn arguments(case: &str) -> Result<Option<String>> {
    let c = memory()?;
    Ok(Some(match case {
        "parameter_name_with_nul" => {
            let mut s = c.prepare("SELECT :a")?;
            let one = val(s.parameter_index(":a\0b"));
            let two = val(s.query_row(&[(":a\0b", &1)], |r| r.get::<_, i64>(0)));
            format!("{one} {two} {}", val(s.parameter_index(":b")))
        }
        "index_over_32_bits" => {
            let wide = 1usize << 32;
            let mut s = c.prepare("SELECT ?1")?;
            let bound = val(s.raw_bind_parameter(wide + 1, 5));
            let name = caught(|| format!("{:?}", s.parameter_name(wide + 1)));
            let db = val(c.db_name(wide));
            format!("{bound} {name} {db} {}", val(c.db_name(7)))
        }
        "busy_timeout_over_24_days" => {
            let a = caught(|| val(c.busy_timeout(Duration::from_millis(1 << 31))));
            let b = caught(|| val(c.busy_timeout(Duration::MAX)));
            let ok = val(c.busy_timeout(Duration::from_millis((1 << 31) - 1)));
            format!(
                "{a} {b} {ok} {}",
                val(int(&c, "SELECT timeout FROM pragma_busy_timeout"))
            )
        }
        "names_not_found" => {
            let mut v = Vec::new();
            for n in ["nope", "", "MAIN"] {
                v.push(val(c.transaction_state(Some(n))));
                v.push(val(c.is_readonly(n)));
                v.push(val(c.table_exists(Some(n), "t")));
                v.push(val(c.column_metadata(Some(n), "t", "x")));
            }
            v.join(" ; ")
        }
        "names_not_found_not_ascii" => {
            let n = "\u{e9}";
            format!(
                "{} ; {} ; {}",
                val(c.transaction_state(Some(n))),
                val(c.is_readonly(n)),
                val(c.table_exists(Some(n), "t"))
            )
        }
        "names_with_nul" => {
            let v = [
                val(c.transaction_state(Some("ma\0in"))),
                val(c.table_exists(None, "a\0b")),
                val(c.create_scalar_function("f\0g", 0, UTF8, |_| Ok(1))),
                val(c.create_collation("f\0g", |a, b| a.cmp(b))),
                val(c.prepare("SELECT 1\0, 2").map(|s| s.column_count())),
                val(c.execute("SELECT\0", [])),
            ];
            v.join(" ; ")
        }
        "limits_out_of_range" => {
            let mut v = Vec::new();
            for l in [
                Limit::SQLITE_LIMIT_LENGTH,
                Limit::SQLITE_LIMIT_ATTACHED,
                Limit::SQLITE_LIMIT_VARIABLE_NUMBER,
                Limit::SQLITE_LIMIT_WORKER_THREADS,
                Limit::SQLITE_LIMIT_PARSER_DEPTH,
                Limit::SQLITE_LIMIT_SCHEMA,
                Limit::SQLITE_LIMIT_TRIGGER_STEPS,
            ] {
                v.push(val(c.limit(l)));
                v.push(val(c.set_limit(l, i32::MAX)));
                v.push(val(c.set_limit(l, -1)));
                v.push(val(c.set_limit(l, 0)));
                v.push(val(c.limit(l)));
            }
            v.join(" ")
        }
        "pragma_values_not_supported" => {
            let mut v = Vec::new();
            v.push(val(c.pragma_update(None, "user_version", Null)));
            v.push(val(c.pragma_update(None, "user_version", vec![1u8, 2])));
            v.push(val(c.pragma_update(None, "user_version", ZeroBlob(5))));
            v.push(val(c.pragma_update(None, "user_version", None::<i64>)));
            v.join(" ; ")
        }
        "pragma_values" => {
            let mut v = Vec::new();
            v.push(val(c.pragma_update(None, "user_version", "7")));
            v.push(val(c.pragma_update(None, "user_version", -3.7)));
            v.push(val(c.pragma_update(None, "user_version", i64::MIN)));
            v.push(val(c.pragma_update(None, "user_version", "a'b")));
            let one = |r: &rusqlite::Row<'_>| r.get::<_, i64>(0);
            v.push(val(c.pragma_query_value(None, "user_version", one)));
            v.push(val(c.pragma_update_and_check(None, "user_version", 5, one)));
            v.join(" ; ")
        }
        "pragma_names" => {
            let one = |r: &rusqlite::Row<'_>| r.get::<_, i64>(0);
            let mut v = Vec::new();
            for s in [None, Some("main"), Some("ma\"in"), Some("")] {
                for p in ["user_version", "user_version;", "", "1a", "\u{e9}"] {
                    v.push(val(c.pragma_query_value(s, p, one)));
                }
            }
            v.join(" ; ")
        }
        "pragma_with_nul" => {
            let one = |r: &rusqlite::Row<'_>| r.get::<_, i64>(0);
            let v = [
                val(c.pragma_query_value(Some("ma\0in"), "user_version", one)),
                val(c.pragma_query_value(None, "user\0_version", one)),
                val(c.pragma_update(None, "user_version", "a\0b")),
            ];
            v.join(" ; ")
        }
        "column_errors" => {
            let mut s = c.prepare("SELECT 1 AS a, 'x', x'ff', CAST(x'61ff' AS TEXT), 300, 1.5")?;
            let head = [
                val(s.column_index("A")),
                val(s.column_index("nope")),
                val(s.column_name(6)),
            ]
            .join(" ");
            s.query_row([], |r| {
                let v = [
                    val(r.get::<_, i64>("nope")),
                    val(r.get::<_, i64>(6)),
                    val(r.get::<_, String>(0)),
                    val(r.get::<_, i64>(1)),
                    val(r.get::<_, String>(3)),
                    val(r.get::<_, u8>(4)),
                    val(r.get::<_, i8>(4)),
                    val(r.get::<_, i64>(5)),
                    val(r.get::<_, f64>(0)),
                    val(r.get::<_, bool>(4)),
                    val(r.get::<_, [u8; 2]>(2)),
                    val(r.get::<_, Value>(3)),
                    val(r.get::<_, Option<String>>(0)),
                    val(r.get_ref(9).map(|v| v.data_type())),
                    caught(|| format!("{:?}", r.get_unwrap::<_, i64>(1))),
                    format!("{r:?}"),
                ];
                Ok(format!("{head} {}", v.join(" ; ")))
            })?
        }
        "error_of_code_zero" => caught(|| {
            let e = ffi::Error::new(0);
            format!("{:?} {}", e.code, e.extended_code)
        }),
        "error_texts" => {
            let from = |n: i32, m: Option<&str>| {
                let e = Error::SqliteFailure(ffi::Error::new(n), m.map(str::to_owned));
                format!("{} {:?}", full(&e), e.sqlite_error_code())
            };
            let mut v = Vec::new();
            for n in [1, 5, 14, 19, 100, 101, 517, 787, 2067, 9999, -1] {
                v.push(from(n, None));
            }
            v.push(from(1, Some("")));
            for e in [
                Error::InvalidQuery,
                Error::ExecuteReturnedResults,
                Error::QueryReturnedNoRows,
                Error::QueryReturnedMoreThanOneRow,
                Error::InvalidColumnIndex(usize::MAX),
                Error::InvalidPath("a\u{e9}b".into()),
                Error::InvalidParameterName("x".into()),
                Error::InvalidParameterCount(1, 2),
                Error::IntegralValueOutOfRange(1, -5),
                Error::IntegralValueOutOfRange(usize::MAX, -5),
                Error::StatementChangedRows(2),
                Error::MultipleStatement,
                Error::BlobSizeError,
                Error::UnwindingPanic,
                Error::InvalidDatabaseIndex(3),
                Error::UserFunctionError("boom".into()),
                Error::ToSqlConversionFailure("boom".into()),
            ] {
                v.push(full(&e));
                v.push(format!("{}", std::error::Error::source(&e).is_some()));
            }
            v.join(" ; ")
        }
        _ => return Ok(None),
    }))
}

fn blobs(case: &str) -> Result<Option<String>> {
    let mut c = memory()?;
    c.execute_batch("CREATE TABLE b(x); INSERT INTO b VALUES(x'0102030405')")?;
    let io = |r: std::io::Result<u64>| match r {
        Ok(n) => n.to_string(),
        Err(e) => format!("{:?}: {e}", e.kind()),
    };
    Ok(Some(match case {
        "blob_seek_overflow" => {
            let mut b = c.blob_open(MAIN_DB, c"b", c"x", 1, true)?;
            let mut v = Vec::new();
            for p in [
                SeekFrom::Start(u64::MAX),
                SeekFrom::Start(1 << 63),
                SeekFrom::Start(6),
                SeekFrom::Start(5),
                SeekFrom::Current(i64::MAX),
                SeekFrom::Current(i64::MIN),
                SeekFrom::End(i64::MAX),
                SeekFrom::End(i64::MIN),
                SeekFrom::End(-6),
                SeekFrom::End(1),
                SeekFrom::End(-5),
                SeekFrom::Current(-1),
            ] {
                v.push(io(b.seek(p)));
                v.push(io(b.stream_position()));
            }
            v.join(" ; ")
        }
        "blob_at_the_end" => {
            let mut b = c.blob_open(MAIN_DB, c"b", c"x", 1, false)?;
            b.seek(SeekFrom::End(-2)).unwrap();
            let w = io(b.write(&[7, 8, 9]).map(|n| n as u64));
            let w2 = io(b.write(&[7]).map(|n| n as u64));
            let mut buf = [0u8; 4];
            let r = io(b.read(&mut buf).map(|n| n as u64));
            let mut v = vec![w, w2, r];
            v.push(val(b.read_at_exact(&mut buf, 2)));
            v.push(val(b.read_at(&mut buf, 9)));
            v.push(val(b.read_at(&mut buf, 3)));
            v.push(val(b.write_at(&buf, 2)));
            v.push(val(b.write_at(&buf, usize::MAX)));
            v.push(val(b.reopen(5)));
            v.push(val(b.reopen(1)));
            v.push(val(b.close()));
            v.push(val(text(&c, "SELECT hex(x) FROM b")));
            v.join(" ; ")
        }
        "zeroblob_too_big" => {
            c.create_scalar_function("z", 0, UTF8, |_| Ok(ZeroBlob(2_000_000_000)))?;
            c.create_scalar_function("w", 0, UTF8, |_| Ok(ZeroBlob(1 << 33)))?;
            let len = |r: &rusqlite::Row<'_>| r.get::<_, i64>(0);
            let v = [
                val(int(&c, "SELECT length(z())")),
                val(int(&c, "SELECT length(w())")),
                val(c.query_row("SELECT length(?1)", [ZeroBlob(2_000_000_000)], len)),
                val(c.query_row("SELECT length(?1)", [ZeroBlob(1 << 33)], len)),
                val(c.query_row("SELECT length(?1)", [ZeroBlob(1 << 63)], len)),
            ];
            v.join(" ; ")
        }
        "deserialize_empty_reader" => {
            let a = val(c.deserialize_read_exact(MAIN_DB, std::io::empty(), 0, false));
            let b = val(int(&c, "SELECT count(*) FROM sqlite_schema"));
            format!("{a} {b}")
        }
        "deserialize_size_not_allocatable" => {
            let r = c.deserialize_read_exact(MAIN_DB, std::io::empty(), 3 << 30, false);
            format!("{} {}", val(r), val(int(&c, "SELECT count(*) FROM b")))
        }
        "deserialize_reader_too_short" => {
            let short = std::io::Cursor::new(vec![1u8; 10]);
            let r = c.deserialize_read_exact(MAIN_DB, short, 4096, false);
            format!("{} {}", val(r), val(int(&c, "SELECT count(*) FROM b")))
        }
        "serialize_unknown_schema" => {
            let a = caught(|| val(c.serialize("nosuch").map(|d| d.len())));
            let bad = val(c.execute_batch("SELECT nosuch"));
            let b = caught(|| val(c.serialize("nosuch").map(|d| d.len())));
            format!("{a} ; {bad} ; {b}")
        }
        _ => return Ok(None),
    }))
}

fn functions(case: &str) -> Result<Option<String>> {
    let c = memory()?;
    let calls = Arc::new(AtomicI64::new(0));
    let n = calls.clone();
    Ok(Some(match case {
        "aux_index_negative" => {
            c.create_scalar_function("g", 1, UTF8, |x: &mut Context<'_>| {
                Ok(x.get_aux::<i64>(-1)?.is_some())
            })?;
            c.create_scalar_function(
                "s",
                1,
                UTF8,
                |x: &mut Context<'_>| Ok(*x.set_aux(-1, 5i64)?),
            )?;
            c.create_scalar_function("o", 1, UTF8, |x: &mut Context<'_>| {
                Ok(x.get_aux::<i64>(1)?.is_some())
            })?;
            let v = ["SELECT g(1)", "SELECT s(1)", "SELECT o(1)"].map(|q| val(int(&c, q)));
            v.join(" ; ")
        }
        "function_error_variants" => {
            c.create_scalar_function("e", 1, UTF8, |x: &mut Context<'_>| -> Result<i64> {
                let sql =
                    |n: i32, m: &str| Error::SqliteFailure(ffi::Error::new(n), Some(m.to_string()));
                Err(match x.get::<i64>(0)? {
                    0 => Error::SqliteFailure(ffi::Error::new(19), None),
                    1 => sql(19, "mine"),
                    2 => sql(19, ""),
                    3 => sql(19, "a\0b"),
                    4 => sql(787, "extended"),
                    5 => Error::UserFunctionError("a\0b".into()),
                    6 => Error::UserFunctionError("".into()),
                    7 => Error::InvalidQuery,
                    8 => Error::QueryReturnedNoRows,
                    9 => sql(7, "memory"),
                    10 => sql(18, "too big"),
                    11 => sql(9, "interrupted"),
                    12 => sql(100, "a row"),
                    13 => sql(101, "done"),
                    14 => sql(9999, "unknown"),
                    15 => sql(6, "locked"),
                    _ => sql(1, "\u{e9}"),
                })
            })?;
            let mut v = Vec::new();
            for i in 0..17 {
                v.push(val(c.query_row("SELECT e(?1)", [i], |r| r.get::<_, i64>(0))));
            }
            v.push(val(c.query_row("SELECT e('x')", [], |r| r.get::<_, i64>(0))));
            v.push(val(
                c.query_row("SELECT e(NULL)", [], |r| r.get::<_, i64>(0))
            ));
            v.join(" ; ")
        }
        "function_returns_busy" => {
            c.busy_timeout(Duration::from_millis(200))?;
            c.create_scalar_function("e", 0, UTF8, move |_| -> Result<i64> {
                n.fetch_add(1, SeqCst);
                Err(Error::SqliteFailure(
                    ffi::Error::new(5),
                    Some("mine".into()),
                ))
            })?;
            let r = val(int(&c, "SELECT e()"));
            format!("{r} calls={}", calls.load(SeqCst))
        }
        "function_returns_schema_error" => {
            c.create_scalar_function("e", 0, UTF8, move |_| -> Result<i64> {
                n.fetch_add(1, SeqCst);
                Err(Error::SqliteFailure(
                    ffi::Error::new(17),
                    Some("mine".into()),
                ))
            })?;
            let r = val(int(&c, "SELECT e()"));
            format!("{r} calls={}", calls.load(SeqCst))
        }
        "function_not_created" => {
            let long = "f".repeat(256);
            let mut v = vec![
                val(c.create_scalar_function(long.as_str(), 0, UTF8, |_| Ok(1))),
                val(c.create_scalar_function("f", -2, UTF8, |_| Ok(1))),
                val(c.create_scalar_function("f", 1001, UTF8, |_| Ok(1))),
                val(c.create_scalar_function("f", 1000, UTF8, |_| Ok(1))),
                val(c.create_scalar_function("", 0, UTF8, |_| Ok(1))),
                val(c.remove_function("nosuch", 0)),
                val(c.remove_function("nosuch", 1001)),
            ];
            c.create_scalar_function("f", 0, UTF8, |_| Ok(1))?;
            let mut s = c.prepare("SELECT f() UNION ALL SELECT f()")?;
            let mut rows = s.query([])?;
            v.push(val(rows.next().map(|r| r.is_some())));
            v.push(val(c.create_scalar_function("f", 0, UTF8, |_| Ok(2))));
            v.push(val(c.remove_function("f", 0)));
            v.push(val(rows.next().map(|r| r.is_some())));
            drop(rows);
            v.push(val(int(&c, "SELECT f()")));
            v.join(" ; ")
        }
        "collation_errors" => {
            c.collation_needed(|_, _| Err(Error::InvalidQuery))?;
            let mut v = vec![val(int(&c, "SELECT 'a' < 'b' COLLATE nosuch"))];
            c.collation_needed(|_, _| panic!("in the callback"))?;
            v.push(val(int(&c, "SELECT 'a' < 'b' COLLATE nosuch")));
            c.create_collation("co", |a, b| b.cmp(a))?;
            v.push(val(int(&c, "SELECT 'a' < 'b' COLLATE co")));
            v.push(val(c.create_collation("", |a, b| a.cmp(b))));
            v.push(val(c.remove_collation("nosuch")));
            v.push(val(c.remove_collation("co")));
            v.push(val(int(&c, "SELECT 'a' < 'b' COLLATE co")));
            v.join(" ; ")
        }
        "collation_of_invalid_text" => {
            c.create_collation("len", |a, b| {
                a.chars().count().cmp(&b.chars().count()).then(a.cmp(b))
            })?;
            let sql = "WITH v(x) AS (VALUES(CAST(x'6162' AS TEXT)),(CAST(x'ff' AS TEXT)),
                 (CAST(x'c3a9ff' AS TEXT)),('zzz'),(''))
                 SELECT group_concat(hex(x)) FROM (SELECT x FROM v ORDER BY x COLLATE len)";
            val(text(&c, sql))
        }
        _ => return Ok(None),
    }))
}

fn noisy_functions(c: &Connection, l: &Log) -> Result<()> {
    for name in ["f1", "f2"] {
        let n = Noisy(name, l.clone());
        c.create_scalar_function(name, 0, UTF8, move |_| {
            n.no();
            Ok(1)
        })?;
    }
    let n = Noisy("collation", l.clone());
    c.create_collation("co", move |a, b| {
        n.no();
        a.cmp(b)
    })
}

fn drops(case: &str, db: &str) -> Result<Option<String>> {
    let l = log();
    let mut c = create(db)?;
    Ok(Some(match case {
        "progress_handler_of_zero_steps" => {
            let n = Noisy("dropped", l.clone());
            let handler = move || {
                n.no();
                true
            };
            c.progress_handler(0, Some(handler))?;
            let a = take(&l);
            let b = val(int(&c, "SELECT count(*) FROM t"));
            c.progress_handler(5, None::<fn() -> bool>)?;
            let second = take(&l);
            drop(c);
            format!("{a} {b} {second} {}", take(&l))
        }
        "drop_order_of_functions_at_close" => {
            noisy_functions(&c, &l)?;
            val(c.close().map_err(|(_, e)| e)) + &take(&l)
        }
        "drop_order_of_replaced_callbacks" => {
            noisy_functions(&c, &l)?;
            c.create_scalar_function("f1", 0, UTF8, |_| Ok(2))?;
            push(&l, "/");
            c.remove_function("f2", 0)?;
            push(&l, "/");
            c.create_collation("co", |a, b| b.cmp(a))?;
            push(&l, "/");
            let n = Noisy("commit", l.clone());
            c.commit_hook(Some(move || n.no()))?;
            c.commit_hook(None::<fn() -> bool>)?;
            push(&l, "/");
            let n = Noisy("busy", l.clone());
            c.busy_handler(Some(move |_: i32| n.no()))?;
            c.busy_timeout(Duration::ZERO)?;
            push(&l, "/");
            drop(c);
            take(&l)
        }
        "all_callbacks_dropped_at_close" => {
            noisy_functions(&c, &l)?;
            let n = |s| Noisy(s, l.clone());
            let x = n("commit");
            c.commit_hook(Some(move || x.no()))?;
            let x = n("rollback");
            c.rollback_hook(Some(move || drop(x.no())))?;
            let x = n("update");
            c.update_hook(Some(move |_: Action, _: &str, _: &str, _: i64| {
                drop(x.no())
            }))?;
            let x = n("progress");
            c.progress_handler(1000, Some(move || x.no()))?;
            let x = n("busy");
            c.busy_handler(Some(move |_: i32| x.no()))?;
            let x = n("authorizer");
            c.authorizer(Some(move |_: AuthContext<'_>| {
                x.no();
                Authorization::Allow
            }))?;
            let x = n("wal");
            c.wal_hook(Some(move |_: &mut Wal, _: i32| {
                x.no();
                Ok(())
            }))?;
            let x = n("trace");
            let mask = TraceEventCodes::SQLITE_TRACE_STMT;
            c.trace_v2(mask, Some(move |_: TraceEvent<'_>| drop(x.no())))?;
            drop(c);
            // (the order among kinds is not promised: only that each is gone)
            let mut v = std::mem::take(&mut *l.lock().unwrap());
            v.sort();
            v.join(" ")
        }
        "cached_statement_swapped" => caught(|| {
            let r = (|| -> Result<String> {
                let mut a = c.prepare_cached("SELECT 1")?;
                let old = std::mem::replace(&mut *a, c.prepare("SELECT 2")?);
                drop(old);
                let x = a.query_row([], |r| r.get::<_, i64>(0))?;
                drop(a);
                let mut a = c.prepare_cached("SELECT 1")?;
                let y = a.query_row([], |r| r.get::<_, i64>(0))?;
                Ok(format!("{x} {y}"))
            })();
            val(r)
        }),
        "drop_behavior_panic_commit_fails" => {
            c.execute_batch(
                "PRAGMA foreign_keys=1;
                 CREATE TABLE k(p REFERENCES t(id) DEFERRABLE INITIALLY DEFERRED)",
            )?;
            let a = caught(|| {
                let mut t = c.transaction().unwrap();
                t.set_drop_behavior(DropBehavior::Panic);
                t.execute("INSERT INTO k VALUES(99)", []).unwrap();
                val(t.commit())
            });
            let open_after = !c.is_autocommit();
            if open_after {
                c.execute_batch("ROLLBACK")?;
            }
            let b = caught(|| {
                let mut t = c.savepoint().unwrap();
                t.set_drop_behavior(DropBehavior::Panic);
                t.execute("INSERT INTO k VALUES(99)", []).unwrap();
                val(t.commit())
            });
            format!("{a} open={open_after} ; {b} open={}", !c.is_autocommit())
        }
        "drop_behavior_commit_commit_fails" => {
            c.execute_batch(
                "PRAGMA foreign_keys=1;
                 CREATE TABLE k(p REFERENCES t(id) DEFERRABLE INITIALLY DEFERRED)",
            )?;
            let mut t = c.transaction()?;
            t.set_drop_behavior(DropBehavior::Commit);
            t.execute("INSERT INTO k VALUES(99)", [])?;
            let a = val(t.finish());
            let open_after = !c.is_autocommit();
            if open_after {
                c.execute_batch("ROLLBACK")?;
            }
            let mut t = c.transaction()?;
            t.set_drop_behavior(DropBehavior::Commit);
            t.execute("INSERT INTO k VALUES(99)", [])?;
            drop(t);
            format!(
                "{a} open={open_after} open={} {}",
                !c.is_autocommit(),
                val(int(&c, "SELECT count(*) FROM k"))
            )
        }
        _ => return Ok(None),
    }))
}

fn files(case: &str, dir: &Path) -> Result<Option<String>> {
    let db = dir.join("a.db").to_string_lossy().into_owned();
    let other = dir.join("b.db");
    let mut c = create(&db)?;
    Ok(Some(match case {
        "restore_missing_source" => {
            let r = val(c.restore(MAIN_DB, &other, None::<fn(Progress)>));
            let left = val(int(&c, "SELECT count(*) FROM sqlite_schema"));
            format!("{r} tables={left} created={}", other.exists())
        }
        "restore_source_not_a_database" => {
            std::fs::write(&other, vec![b'x'; 8192]).unwrap();
            let r = val(c.restore(MAIN_DB, &other, None::<fn(Progress)>));
            format!("{r} {}", val(int(&c, "SELECT count(*) FROM t")))
        }
        "restore_source_locked" => {
            let o = create(&other.to_string_lossy())?;
            o.execute_batch("BEGIN EXCLUSIVE")?;
            let calls = Arc::new(AtomicI64::new(0));
            let n = calls.clone();
            let seen = move |p: Progress| {
                n.fetch_add(1, SeqCst);
                assert!(p.remaining >= 0 && p.pagecount >= 0);
            };
            let r = val(c.restore(MAIN_DB, &other, Some(seen)));
            let left = val(int(&c, "SELECT count(*) FROM t"));
            format!("{r} progress={} {left}", calls.load(SeqCst))
        }
        "restore_unknown_schema" => {
            drop(create(&other.to_string_lossy())?);
            let r = val(c.restore("nosuch", &other, None::<fn(Progress)>));
            format!("{r} {}", val(int(&c, "SELECT count(*) FROM t")))
        }
        "backup_both_names_unknown" => {
            let mut to = memory()?;
            let r = Backup::new_with_names(&c, "from1", &mut to, "to1").map(|_| ());
            let after = val(to.execute_batch("SELECT nosuch"));
            format!("{} ; {after}", val(r))
        }
        "backup_steps" => {
            c.execute_batch("INSERT INTO t(x) SELECT zeroblob(5000) FROM t, t a")?;
            let mut to = memory()?;
            let b = Backup::new(&c, &mut to)?;
            let mut v = vec![format!("{:?}", b.progress())];
            for n in [0, 1, 2, -1, 1] {
                v.push(val(b.step(n)));
                v.push(format!("{:?}", b.progress()));
            }
            v.push(caught(|| val(b.run_to_completion(0, Duration::ZERO, None))));
            drop(b);
            v.push(val(int(&to, "SELECT count(*) FROM t")));
            v.join(" ; ")
        }
        "open_errors" => {
            let d = dir.to_string_lossy().into_owned();
            let ro = OpenFlags::SQLITE_OPEN_READ_ONLY;
            let rw = OpenFlags::SQLITE_OPEN_READ_WRITE;
            let uri = rw | OpenFlags::SQLITE_OPEN_URI;
            let missing = dir.join("none.db");
            let ok = |r: Result<Connection>| val(r.map(|_| ()));
            let v = [
                ok(Connection::open(dir)),
                ok(Connection::open_with_flags(&missing, ro)),
                ok(Connection::open_with_flags(&missing, rw)),
                ok(Connection::open(dir.join("no/such/dir.db"))),
                ok(Connection::open(dir.join("a\0b"))),
                ok(Connection::open_with_flags_and_vfs(&db, rw, "nosuch")),
                ok(Connection::open_with_flags_and_vfs(&db, rw, "a\0b")),
                ok(Connection::open_with_flags(
                    format!("file:{d}/a.db?mode=xx"),
                    uri,
                )),
                ok(Connection::open_with_flags(
                    format!("file:{d}/a.db?vfs=no"),
                    uri,
                )),
                ok(Connection::open_with_flags(
                    format!("file://host{d}/a.db"),
                    uri,
                )),
                caught(|| ok(Connection::open_with_flags(&db, OpenFlags::empty()))),
                caught(|| ok(Connection::open_with_flags(&db, ro | rw))),
                caught(|| {
                    ok(Connection::open_with_flags(
                        &db,
                        OpenFlags::SQLITE_OPEN_CREATE,
                    ))
                }),
            ];
            v.join(" ; ")
        }
        _ => return Ok(None),
    }))
}

fn run(case: &str, dir: &Path) -> Result<Option<String>> {
    let case = case.strip_prefix("control_").unwrap_or(case);
    if case == "version" {
        return text(&memory()?, "SELECT sqlite_version()").map(Some);
    }
    let db = dir.join("a.db").to_string_lossy().into_owned();
    for f in [arguments, blobs, functions] {
        if let Some(s) = f(case)? {
            return Ok(Some(s));
        }
    }
    if let Some(s) = drops(case, &db)? {
        return Ok(Some(s));
    }
    // (that file is not used by the cases below)
    let _ = std::fs::remove_file(&db);
    files(case, dir)
}

fn main() {
    main_with(run);
}
