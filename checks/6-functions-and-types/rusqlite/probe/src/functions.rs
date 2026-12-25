use crate::util::*;
use rusqlite::blob::ZeroBlob;
use rusqlite::functions::{Aggregate, Context, FunctionFlags, WindowAggregate};
use rusqlite::types::{Value, ValueRef};
use rusqlite::{Connection, Error, Result};
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

const UTF8: FunctionFlags = FunctionFlags::SQLITE_UTF8;
const DET: FunctionFlags = FunctionFlags::SQLITE_UTF8.union(FunctionFlags::SQLITE_DETERMINISTIC);
const INNOC: FunctionFlags = FunctionFlags::SQLITE_UTF8.union(FunctionFlags::SQLITE_INNOCUOUS);
const DIRECT: FunctionFlags = FunctionFlags::SQLITE_UTF8.union(FunctionFlags::SQLITE_DIRECTONLY);
const SUB: FunctionFlags = FunctionFlags::SQLITE_UTF8
    .union(FunctionFlags::SQLITE_SUBTYPE)
    .union(FunctionFlags::SQLITE_RESULT_SUBTYPE);

#[derive(Clone, Copy, PartialEq, Eq)]
enum FailAt {
    None,
    Init,
    StepOn(i64),
    ValueOn(i64),
    InverseOn(i64),
    Finalize,
}

struct TraceAcc {
    sum: i64,
    count: i64,
    _drop: Track,
}

struct TraceAgg {
    log: Log,
    fail: FailAt,
    next_id: AtomicI64,
    steps: AtomicI64,
    values: AtomicI64,
    inverses: AtomicI64,
    subtype: Option<u32>,
}

impl TraceAgg {
    fn new(log: &Log, fail: FailAt) -> Self {
        Self {
            log: log.clone(),
            fail,
            next_id: AtomicI64::new(1),
            steps: AtomicI64::new(0),
            values: AtomicI64::new(0),
            inverses: AtomicI64::new(0),
            subtype: None,
        }
    }
}

impl Aggregate<TraceAcc, (Value, Option<u32>)> for TraceAgg {
    fn init(&self, _: &mut Context<'_>) -> Result<TraceAcc> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        push(&self.log, format!("init:{id}"));
        if self.fail == FailAt::Init {
            return Err(Error::UserFunctionError("init_err".into()));
        }
        Ok(TraceAcc {
            sum: 0,
            count: 0,
            _drop: Track::new(format!("acc{id}"), &self.log),
        })
    }

    fn step(&self, ctx: &mut Context<'_>, acc: &mut TraceAcc) -> Result<()> {
        let n = self.steps.fetch_add(1, Ordering::SeqCst) + 1;
        let mut vals = Vec::new();
        for i in 0..ctx.len() {
            vals.push(format!("{:?}", ctx.get_raw(i)));
        }
        push(&self.log, format!("step#{n}({})", vals.join(",")));
        if self.fail == FailAt::StepOn(n) {
            return Err(Error::UserFunctionError(format!("step_err#{n}").into()));
        }
        for i in 0..ctx.len() {
            if let Ok(Some(v)) = ctx.get::<Option<i64>>(i) {
                acc.sum += v;
                acc.count += 1;
            }
        }
        Ok(())
    }

    fn finalize(&self, _: &mut Context<'_>, acc: Option<TraceAcc>) -> Result<(Value, Option<u32>)> {
        let summary = match &acc {
            Some(a) => format!("Some({}/{})", a.sum, a.count),
            None => "None".to_string(),
        };
        push(&self.log, format!("fin:{summary}"));
        if self.fail == FailAt::Finalize {
            return Err(Error::UserFunctionError("fin_err".into()));
        }
        let v = match acc {
            Some(a) => Value::Integer(a.sum),
            None => Value::Null,
        };
        Ok((v, self.subtype))
    }
}

impl WindowAggregate<TraceAcc, (Value, Option<u32>)> for TraceAgg {
    fn value(&self, acc: Option<&mut TraceAcc>) -> Result<(Value, Option<u32>)> {
        let n = self.values.fetch_add(1, Ordering::SeqCst) + 1;
        let summary = match &acc {
            Some(a) => format!("Some({}/{})", a.sum, a.count),
            None => "None".to_string(),
        };
        push(&self.log, format!("val#{n}:{summary}"));
        if self.fail == FailAt::ValueOn(n) {
            return Err(Error::UserFunctionError(format!("val_err#{n}").into()));
        }
        let out = match acc {
            Some(a) if a.count > 0 => Value::Integer(a.sum),
            _ => Value::Null,
        };
        Ok((out, self.subtype))
    }

    fn inverse(&self, ctx: &mut Context<'_>, acc: &mut TraceAcc) -> Result<()> {
        let n = self.inverses.fetch_add(1, Ordering::SeqCst) + 1;
        let mut vals = Vec::new();
        for i in 0..ctx.len() {
            vals.push(format!("{:?}", ctx.get_raw(i)));
        }
        push(&self.log, format!("inv#{n}({})", vals.join(",")));
        if self.fail == FailAt::InverseOn(n) {
            return Err(Error::UserFunctionError(format!("inv_err#{n}").into()));
        }
        for i in 0..ctx.len() {
            if let Ok(Some(v)) = ctx.get::<Option<i64>>(i) {
                acc.sum -= v;
                acc.count -= 1;
            }
        }
        Ok(())
    }
}

struct WinAgg(TraceAgg);

impl Aggregate<TraceAcc, (Value, Option<u32>)> for WinAgg {
    fn init(&self, ctx: &mut Context<'_>) -> Result<TraceAcc> {
        self.0.init(ctx)
    }
    fn step(&self, ctx: &mut Context<'_>, acc: &mut TraceAcc) -> Result<()> {
        self.0.step(ctx, acc)
    }
    fn finalize(&self, ctx: &mut Context<'_>, acc: Option<TraceAcc>) -> Result<(Value, Option<u32>)> {
        self.0.finalize(ctx, acc)
    }
}

impl WindowAggregate<TraceAcc, (Value, Option<u32>)> for WinAgg {
    fn value(&self, acc: Option<&mut TraceAcc>) -> Result<(Value, Option<u32>)> {
        self.0.value(acc)
    }
    fn inverse(&self, ctx: &mut Context<'_>, acc: &mut TraceAcc) -> Result<()> {
        self.0.inverse(ctx, acc)
    }
}

struct ZeroBlobAgg(u64);

impl Aggregate<i64, ZeroBlob> for ZeroBlobAgg {
    fn init(&self, _: &mut Context<'_>) -> Result<i64> {
        Ok(0)
    }
    fn step(&self, _: &mut Context<'_>, _: &mut i64) -> Result<()> {
        Ok(())
    }
    fn finalize(&self, _: &mut Context<'_>, _: Option<i64>) -> Result<ZeroBlob> {
        Ok(ZeroBlob(self.0))
    }
}

struct SubAgg(Option<u32>);

impl Aggregate<i64, (i64, Option<u32>)> for SubAgg {
    fn init(&self, _: &mut Context<'_>) -> Result<i64> {
        Ok(0)
    }
    fn step(&self, ctx: &mut Context<'_>, acc: &mut i64) -> Result<()> {
        *acc += ctx.get::<i64>(0)?;
        Ok(())
    }
    fn finalize(&self, _: &mut Context<'_>, acc: Option<i64>) -> Result<(i64, Option<u32>)> {
        Ok((acc.unwrap_or(-1), self.0))
    }
}

struct AuxAgg {
    log: Log,
}

impl Aggregate<i64, String> for AuxAgg {
    fn init(&self, _: &mut Context<'_>) -> Result<i64> {
        Ok(0)
    }
    fn step(&self, ctx: &mut Context<'_>, acc: &mut i64) -> Result<()> {
        let l = self.log.clone();
        let cached = ctx.get_or_create_aux(0, |vr| -> Result<Track> {
            let s = format!("{vr:?}");
            push(&l, format!("aux_make:{s}"));
            Ok(Track::new(s, &l))
        })?;
        *acc += ctx.get::<i64>(1)? + (cached.tag.len() as i64);
        Ok(())
    }
    fn finalize(&self, _: &mut Context<'_>, acc: Option<i64>) -> Result<String> {
        Ok(format!("{}:{}", acc.unwrap_or(-1), take(&self.log)))
    }
}

fn on_coll_needed(c: &Connection, name: &str) -> Result<()> {
    match name {
        "d1" => c.create_collation("d1", |a, b| a.cmp(b)),
        "d2" => c.create_collation("d2", |a, b| b.cmp(a)),
        "d3" => c.create_collation("d3", |a, b| a.len().cmp(&b.len()).then(a.cmp(b))),
        "d_query" => {
            let n: i64 = c.query_row("SELECT 42", [], |r| r.get(0))?;
            c.create_collation("d_query", move |a, b| {
                let _ = n;
                b.cmp(a)
            })
        }
        "d_wrong" => c.create_collation("other_name", |a, b| a.cmp(b)),
        "d_err" => Err(Error::InvalidQuery),
        _ => Ok(()),
    }
}

fn on_coll_needed_2(c: &Connection, name: &str) -> Result<()> {
    if name == "d2" {
        c.create_collation("d2", |a, b| a.cmp(b))
    } else {
        Ok(())
    }
}

fn query_all(c: &Connection, sql: &str) -> String {
    let run = || -> Result<String> {
        let mut s = c.prepare(sql)?;
        let n = s.column_count();
        let mut rows = s.query([])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            let mut cols = Vec::new();
            for i in 0..n {
                cols.push(format!("{:?}", r.get_ref(i)?));
            }
            out.push(cols.join(","));
        }
        Ok(out.join(" ; "))
    };
    run().unwrap_or_else(|e| full(&e))
}

pub fn run(case: &str, _: &Path) -> Result<Option<String>> {
    let c = memory()?;
    Ok(Some(match case {
        "fn_flags_deterministic_generated" => {
            c.create_scalar_function("det", 1, DET, |ctx| Ok(ctx.get::<i64>(0)? * 2))?;
            c.create_scalar_function("nondet", 1, UTF8, |ctx| Ok(ctx.get::<i64>(0)? * 2))?;
            let stmts = [
                "CREATE TABLE t1(a INTEGER, b INTEGER GENERATED ALWAYS AS (det(a)) VIRTUAL)",
                "CREATE TABLE t2(a INTEGER, b INTEGER GENERATED ALWAYS AS (det(a)) STORED)",
                "CREATE TABLE t3(a INTEGER, b INTEGER GENERATED ALWAYS AS (nondet(a)) VIRTUAL)",
                "CREATE TABLE t4(a INTEGER CHECK (det(a) > 0))",
                "CREATE TABLE t5(a INTEGER CHECK (nondet(a) > 0))",
            ];
            let mut out: Vec<String> = stmts.iter().map(|s| val(c.execute_batch(s))).collect();
            out.push(val(c.execute("INSERT INTO t1(a) VALUES (5)", [])));
            out.push(val(int(&c, "SELECT b FROM t1")));
            out.push(val(c.execute("INSERT INTO t4 VALUES (0)", [])));
            out.join(" ; ")
        }
        "fn_flags_deterministic_index" => {
            c.create_scalar_function("det", 1, DET, |ctx| Ok(ctx.get::<i64>(0)? * 2))?;
            c.create_scalar_function("nondet", 1, UTF8, |ctx| Ok(ctx.get::<i64>(0)? * 2))?;
            c.execute_batch("CREATE TABLE t6(a INTEGER); INSERT INTO t6 VALUES (1),(2),(3);")?;
            let stmts = [
                "CREATE INDEX i1 ON t6(det(a))",
                "CREATE INDEX i2 ON t6(nondet(a))",
                "CREATE INDEX i3 ON t6(a) WHERE det(a) > 1",
                "CREATE INDEX i4 ON t6(a) WHERE nondet(a) > 1",
            ];
            let mut out: Vec<String> = stmts.iter().map(|s| val(c.execute_batch(s))).collect();
            out.push(query_all(&c, "SELECT a FROM t6 WHERE det(a) > 2 ORDER BY a"));
            out.join(" ; ")
        }
        "fn_flags_innocuous_view" => {
            c.execute_batch("CREATE TABLE t(x INTEGER); INSERT INTO t VALUES (10);")?;
            c.create_scalar_function("f_def", 1, UTF8, |x| Ok(x.get::<i64>(0)? + 1))?;
            c.create_scalar_function("f_inn", 1, INNOC, |x| Ok(x.get::<i64>(0)? + 2))?;
            c.create_scalar_function("f_dir", 1, DIRECT, |x| Ok(x.get::<i64>(0)? + 3))?;
            c.create_scalar_function("f_both", 1, INNOC | DIRECT, |x| Ok(x.get::<i64>(0)? + 4))?;
            c.execute_batch(
                "CREATE VIEW v_def AS SELECT f_def(x) FROM t;
                 CREATE VIEW v_inn AS SELECT f_inn(x) FROM t;
                 CREATE VIEW v_dir AS SELECT f_dir(x) FROM t;
                 CREATE VIEW v_both AS SELECT f_both(x) FROM t;",
            )?;
            let mut out = Vec::new();
            for trusted in [1, 0] {
                c.pragma_update(None, "trusted_schema", trusted)?;
                for v in ["v_def", "v_inn", "v_dir", "v_both"] {
                    out.push(format!("{trusted}:{v}={}", val(int(&c, &format!("SELECT * FROM {v}")))));
                }
            }
            out.join(" ; ")
        }
        "fn_flags_innocuous_trigger" => {
            c.execute_batch("CREATE TABLE t(x INTEGER); CREATE TABLE log(y TEXT);")?;
            c.create_scalar_function("f_def", 1, UTF8, |x| Ok(x.get::<i64>(0)? + 1))?;
            c.create_scalar_function("f_inn", 1, INNOC, |x| Ok(x.get::<i64>(0)? + 2))?;
            c.create_scalar_function("f_dir", 1, DIRECT, |x| Ok(x.get::<i64>(0)? + 3))?;
            c.execute_batch(
                "CREATE TRIGGER tr_def AFTER INSERT ON t BEGIN INSERT INTO log VALUES ('def:' || f_def(NEW.x)); END;
                 CREATE TRIGGER tr_inn AFTER INSERT ON t BEGIN INSERT INTO log VALUES ('inn:' || f_inn(NEW.x)); END;
                 CREATE TRIGGER tr_dir AFTER INSERT ON t BEGIN INSERT INTO log VALUES ('dir:' || f_dir(NEW.x)); END;",
            )?;
            let mut out = Vec::new();
            for trusted in [1, 0] {
                c.pragma_update(None, "trusted_schema", trusted)?;
                c.execute_batch("DELETE FROM log;")?;
                out.push(format!("{trusted}:ins={}", val(c.execute("INSERT INTO t VALUES (5)", []))));
                out.push(val(text(&c, "SELECT coalesce(group_concat(y, ','), '') FROM log")));
                c.execute_batch("DROP TRIGGER IF EXISTS tr_dir;")?;
                if trusted == 0 {
                    c.execute_batch("DROP TRIGGER IF EXISTS tr_def;")?;
                    out.push(format!("only_inn={}", val(c.execute("INSERT INTO t VALUES (7)", []))));
                    out.push(val(text(&c, "SELECT coalesce(group_concat(y, ','), '') FROM log")));
                }
            }
            out.join(" ; ")
        }
        "fn_flags_innocuous_check_and_gen" => {
            c.create_scalar_function("f_def", 1, DET, |x| Ok(x.get::<i64>(0)? + 1))?;
            c.create_scalar_function("f_inn", 1, DET | INNOC, |x| Ok(x.get::<i64>(0)? + 2))?;
            c.create_scalar_function("f_dir", 1, DET | DIRECT, |x| Ok(x.get::<i64>(0)? + 3))?;
            let mut out = Vec::new();
            for trusted in [1, 0] {
                c.pragma_update(None, "trusted_schema", trusted)?;
                for (name, f) in [("def", "f_def"), ("inn", "f_inn"), ("dir", "f_dir")] {
                    let sql = format!("CREATE TEMP TABLE chk_{trusted}_{name}(x INTEGER CHECK ({f}(x) > 0))");
                    let r = c.execute_batch(&sql).and_then(|_| c.execute(&format!("INSERT INTO chk_{trusted}_{name} VALUES (1)"), []));
                    out.push(format!("{trusted}:{name}={}", val(r)));
                }
            }
            out.join(" ; ")
        }
        "fn_arity_overload" => {
            c.create_scalar_function("ov", 1, UTF8, |x| Ok(format!("one:{}", x.get::<i64>(0)?)))?;
            c.create_scalar_function("ov", 2, UTF8, |x| Ok(format!("two:{}+{}", x.get::<i64>(0)?, x.get::<i64>(1)?)))?;
            c.create_scalar_function("ov", -1, UTF8, |x| Ok(format!("var:{}", x.len())))?;
            let q = ["SELECT ov()", "SELECT ov(5)", "SELECT ov(5,6)", "SELECT ov(1,2,3)", "SELECT ov(1,2,3,4,5,6,7,8,9,10)"];
            let mut out: Vec<String> = q.iter().map(|s| val(text(&c, s))).collect();
            c.remove_function("ov", 2)?;
            for s in &q[..4] {
                out.push(format!("after_rm2:{}", val(text(&c, s))));
            }
            c.create_scalar_function("ov", 1, UTF8, |x| Ok(format!("rep:{}", x.get::<i64>(0)?)))?;
            out.push(val(text(&c, "SELECT ov(5)")));
            c.remove_function("ov", -1)?;
            out.push(val(text(&c, "SELECT ov()")));
            out.push(val(text(&c, "SELECT ov(5)")));
            out.join(" ; ")
        }
        "fn_context_accessors" => {
            c.create_scalar_function("inspect", -1, UTF8, |ctx| {
                let mut parts = vec![format!("len={},empty={}", ctx.len(), ctx.is_empty())];
                for i in 0..ctx.len() {
                    let dt = ctx[i].data_type();
                    let raw = ctx.get_raw(i);
                    let v = ctx.get::<Value>(i)?;
                    parts.push(format!("{i}:{dt:?}:{raw:?}:{v:?}"));
                }
                let iter_cnt = ctx.iter().count();
                parts.push(format!("iter={iter_cnt}"));
                Ok(parts.join("|"))
            })?;
            c.create_scalar_function("echo_arg", 2, UTF8, |ctx| Ok(ctx.get_arg(1)))?;
            let a = val(text(&c, "SELECT inspect()"));
            let b = val(text(&c, "SELECT inspect(1, 2.5, 'hi', x'00ff', NULL)"));
            let e = query_all(&c, "SELECT typeof(echo_arg(10, 'abc')), echo_arg(10, x'0102'), echo_arg(10, NULL)");
            format!("{a} ; {b} ; {e}")
        }
        "fn_raw_value_numeric_type" => {
            c.create_scalar_function("num_probe", 1, UTF8, |ctx| {
                let before = format!("{:?}", ctx[0].get_raw());
                let nt = ctx[0].numeric_type();
                let after = format!("{:?}", ctx[0].get_raw());
                Ok(format!("{before} -> {nt:?} -> {after}"))
            })?;
            let exprs = ["'42'", "'-3.5'", "'007'", "' 123 '", "'1e5'", "'abc'", "''", "'9999999999999999999999'", "x'3432'", "NULL", "42", "3.5"];
            exprs.iter().map(|e| val(text(&c, &format!("SELECT num_probe({e})")))).collect::<Vec<_>>().join(" ; ")
        }
        "fn_subtype_propagation" => {
            c.create_scalar_function("mk_sub_flag", 1, SUB, |ctx| Ok((ctx.get::<i64>(0)?, Some(42))))?;
            c.create_scalar_function("mk_sub_noflag", 1, UTF8, |ctx| Ok((ctx.get::<i64>(0)?, Some(42))))?;
            c.create_scalar_function("rd_sub_flag", 1, SUB, |ctx| {
                Ok(format!("get={},raw={}", ctx.get_subtype(0), ctx[0].subtype()))
            })?;
            c.create_scalar_function("rd_sub_noflag", 1, UTF8, |ctx| {
                Ok(format!("get={},raw={}", ctx.get_subtype(0), ctx[0].subtype()))
            })?;
            c.create_scalar_function("pass_arg", 1, SUB, |ctx| Ok(ctx.get_arg(0)))?;
            let q = [
                "SELECT rd_sub_flag(mk_sub_flag(1))",
                "SELECT rd_sub_noflag(mk_sub_flag(1))",
                "SELECT rd_sub_flag(mk_sub_noflag(1))",
                "SELECT rd_sub_flag(pass_arg(mk_sub_flag(1)))",
                "SELECT rd_sub_flag(json('{\"a\":1}'))",
                "SELECT rd_sub_flag(pass_arg(json('{\"a\":1}')))",
            ];
            q.iter().map(|s| val(text(&c, s))).collect::<Vec<_>>().join(" ; ")
        }
        "fn_auxdata_constant_vs_column" => {
            let l = log();
            let l1 = l.clone();
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, k TEXT); INSERT INTO t VALUES (1,'a'),(2,'b'),(3,'c'),(4,'d'),(5,'e');")?;
            c.create_scalar_function("use_aux", 2, UTF8, move |ctx| {
                let had0 = ctx.get_aux::<Track>(0)?.is_some();
                let a0 = ctx.get_or_create_aux(0, |vr| -> Result<Track> {
                    let s = format!("c0:{vr:?}");
                    push(&l1, format!("make:{s}"));
                    Ok(Track::new(s, &l1))
                })?;
                let had1 = ctx.get_aux::<Track>(1)?.is_some();
                let a1 = ctx.get_or_create_aux(1, |vr| -> Result<Track> {
                    let s = format!("c1:{vr:?}");
                    push(&l1, format!("make:{s}"));
                    Ok(Track::new(s, &l1))
                })?;
                Ok(format!("{had0}:{}|{had1}:{}", a0.tag, a1.tag))
            })?;
            let r = query_all(&c, "SELECT use_aux('CONST', k) FROM t ORDER BY id");
            let d = take(&l);
            format!("{r} ; {d}")
        }
        "fn_auxdata_param_and_expr" => {
            let l = log();
            let l1 = l.clone();
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY); INSERT INTO t VALUES (1),(2),(3),(4);")?;
            c.create_scalar_function("aux_p", 2, UTF8, move |ctx| {
                let had0 = ctx.get_aux::<Track>(0)?.is_some();
                let _ = ctx.get_or_create_aux(0, |vr| -> Result<Track> {
                    let s = format!("p0:{vr:?}");
                    push(&l1, format!("make:{s}"));
                    Ok(Track::new(s, &l1))
                })?;
                let had1 = ctx.get_aux::<Track>(1)?.is_some();
                let _ = ctx.get_or_create_aux(1, |vr| -> Result<Track> {
                    let s = format!("p1:{vr:?}");
                    push(&l1, format!("make:{s}"));
                    Ok(Track::new(s, &l1))
                })?;
                Ok(format!("{had0}:{had1}"))
            })?;
            let mut s = c.prepare("SELECT aux_p(?1, 1 + 2) FROM t ORDER BY id")?;
            let r1: Vec<String> = s.query_map([42], |r| r.get(0))?.collect::<Result<_>>()?;
            let d1 = take(&l);
            let r2: Vec<String> = s.query_map([99], |r| r.get(0))?.collect::<Result<_>>()?;
            let d2 = take(&l);
            drop(s);
            let d3 = take(&l);
            format!("{r1:?} {d1} ; {r2:?} {d2} ; after_drop={d3}")
        }
        "fn_auxdata_overwrite" => {
            let l = log();
            let l1 = l.clone();
            c.create_scalar_function("aux_ow", 2, UTF8, move |ctx| {
                ctx.set_aux(1, Track::new("first", &l1))?;
                push(&l1, "before_second");
                ctx.set_aux(1, Track::new("second", &l1))?;
                push(&l1, "after_second");
                Ok("ok".to_string())
            })?;
            let a = val(text(&c, "SELECT aux_ow(0, 'x')"));
            format!("{a} {}", take(&l))
        }
        "fn_auxdata_wrong_type_and_err" => {
            c.create_scalar_function("aux_wt", 2, UTF8, |ctx| {
                if ctx.get::<i64>(0)? == 1 {
                    ctx.set_aux(1, 123i64)?;
                    Ok(val(ctx.get_aux::<String>(1)))
                } else {
                    let r: Result<Arc<i64>> = ctx.get_or_create_aux(1, |_| Err(std::io::Error::other("aux_fail")));
                    Ok(val(r))
                }
            })?;
            format!("{} ; {}", val(text(&c, "SELECT aux_wt(1, 'x')")), val(text(&c, "SELECT aux_wt(2, 'x')")))
        }
        "fn_auxdata_multi_arg_drop" => {
            let l = log();
            let l1 = l.clone();
            c.create_scalar_function("aux_ma", 3, UTF8, move |ctx| {
                ctx.set_aux(0, Track::new("a0", &l1))?;
                ctx.set_aux(1, Track::new("a1", &l1))?;
                ctx.set_aux(2, Track::new("a2", &l1))?;
                Ok("ok".to_string())
            })?;
            let mut s = c.prepare("SELECT aux_ma('x', 'y', 'z')")?;
            let r = val(s.query_row([], |r| r.get::<_, String>(0)));
            let d_row = take(&l);
            s.clear_bindings();
            let d_clr = take(&l);
            drop(s);
            let d_fin = take(&l);
            format!("{r} row={d_row} clr={d_clr} fin={d_fin}")
        }
        "fn_return_text_and_blob" => {
            c.create_scalar_function("ret", 1, UTF8, |ctx| -> Result<ValueRef<'static>> {
                Ok(match ctx.get::<i64>(0)? {
                    0 => ValueRef::Text(b"a\0b"),
                    1 => ValueRef::Blob(b"\x00\xff"),
                    2 => ValueRef::Blob(b""),
                    3 => ValueRef::Text(b"hi"),
                    _ => ValueRef::Null,
                })
            })?;
            (0..=4)
                .map(|i| val(text(&c, &format!("SELECT typeof(ret({i})) || ':' || coalesce(hex(ret({i})), 'NULL') || ':' || coalesce(length(ret({i})), -1)"))))
                .collect::<Vec<_>>()
                .join(" ; ")
        }
        "fn_return_floats_and_zeroblob" => {
            c.create_scalar_function("ret_zb", 1, UTF8, |ctx| Ok(ZeroBlob(ctx.get::<i64>(0)? as u64)))?;
            c.create_scalar_function("ret_f", 1, UTF8, |ctx| -> Result<Value> {
                Ok(match ctx.get::<i64>(0)? {
                    0 => Value::Real(f64::NAN),
                    1 => Value::Real(f64::INFINITY),
                    2 => Value::Real(f64::NEG_INFINITY),
                    _ => Value::Real(-0.0),
                })
            })?;
            let mut v = vec![
                val(text(&c, "SELECT typeof(ret_zb(0)) || ':' || length(ret_zb(0))")),
                val(text(&c, "SELECT typeof(ret_zb(12)) || ':' || length(ret_zb(12))")),
            ];
            for i in 0..=3 {
                v.push(val(text(&c, &format!("SELECT typeof(ret_f({i})) || ':' || coalesce(quote(ret_f({i})), 'NULL')"))));
            }
            v.join(" ; ")
        }
        "fn_error_variants" => {
            c.create_scalar_function("errfn", 1, UTF8, |ctx| -> Result<i64> {
                match ctx.get::<i64>(0)? {
                    0 => Err(Error::SqliteFailure(rusqlite::ffi::Error::new(19), Some("msg".into()))),
                    1 => Err(Error::SqliteFailure(rusqlite::ffi::Error::new(787), None)),
                    _ => Err(Error::UserFunctionError("boom_err".into())),
                }
            })?;
            let a = val(int(&c, "SELECT errfn(0)"));
            let b = val(int(&c, "SELECT errfn(1)"));
            let d = val(int(&c, "SELECT errfn(2)"));
            format!("{a} ; {b} ; {d}")
        }
        "fn_panic_caught" => {
            c.create_scalar_function("pfn", 0, UTF8, |_| -> Result<i64> { panic!("scalar_panic") })?;
            let p = val(int(&c, "SELECT pfn()"));
            let ok = val(int(&c, "SELECT 42"));
            format!("{p} ; {ok}")
        }
        "fn_replace_and_remove_mid_query" => {
            let l = log();
            let (l1, l2) = (l.clone(), l.clone());
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY); INSERT INTO t VALUES (1),(2),(3);")?;
            let t1 = Track::new("f_v1", &l1);
            c.create_scalar_function("f", 1, UTF8, move |ctx| {
                let _ = &t1;
                Ok(ctx.get::<i64>(0)? * 10)
            })?;
            let mut s = c.prepare("SELECT f(id) FROM t ORDER BY id")?;
            let mut rows = s.query([])?;
            let r1 = val(rows.next()?.map(|r| r.get::<_, i64>(0)).transpose());
            let t2 = Track::new("f_v2", &l2);
            let rep = val(c.create_scalar_function("f", 1, UTF8, move |ctx| {
                let _ = &t2;
                Ok(ctx.get::<i64>(0)? * 100)
            }));
            let d1 = take(&l);
            let r2 = val(rows.next()?.map(|r| r.get::<_, i64>(0)).transpose());
            let rm = val(c.remove_function("f", 1));
            let d2 = take(&l);
            let r3 = val(rows.next()?.map(|r| r.get::<_, i64>(0)).transpose());
            drop(rows);
            drop(s);
            let d3 = take(&l);
            format!("{r1} rep={rep} {d1} ; {r2} rm={rm} {d2} ; {r3} end={d3}")
        }
        "agg_zero_rows_and_nulls" => {
            let l = log();
            c.execute_batch("CREATE TABLE t(g INTEGER, x INTEGER); INSERT INTO t VALUES (1, NULL), (1, NULL), (2, 10), (2, NULL), (2, 5);")?;
            c.create_aggregate_function("ta", 1, UTF8, TraceAgg::new(&l, FailAt::None))?;
            let a = val(c.query_row("SELECT ta(x) FROM t WHERE g = 99", [], |r| r.get::<_, Option<i64>>(0)));
            let la = take(&l);
            let b = query_all(&c, "SELECT g, ta(x) FROM t GROUP BY g HAVING count(*) > 0 ORDER BY g");
            let lb = take(&l);
            format!("zero={a} {la} ; grp={b} {lb}")
        }
        "agg_group_by_filter_distinct" => {
            let l = log();
            c.execute_batch("CREATE TABLE t(g TEXT, x INTEGER); INSERT INTO t VALUES ('a', 3),('a', 3),('a', 7),('b', 2),('b', 9),('c', 1);")?;
            c.create_aggregate_function("ta", 1, UTF8, TraceAgg::new(&l, FailAt::None))?;
            let a = query_all(&c, "SELECT g, ta(DISTINCT x), ta(x) FILTER (WHERE x > 2) FROM t GROUP BY g ORDER BY ta(x) DESC, g");
            let la = take(&l);
            format!("{a} ; {la}")
        }
        "agg_variadic_and_aux" => {
            let l = log();
            c.execute_batch("CREATE TABLE t(x INTEGER); INSERT INTO t VALUES (1),(2),(3);")?;
            c.create_aggregate_function("tvar", -1, UTF8, TraceAgg::new(&l, FailAt::None))?;
            let a = query_all(&c, "SELECT tvar(), tvar(x), tvar(x, 10), tvar(1, 2, x) FROM t");
            let la = take(&l);
            let l2 = log();
            c.create_aggregate_function("aux_agg", 2, UTF8, AuxAgg { log: l2 })?;
            let b = val(text(&c, "SELECT aux_agg('K', x) FROM t"));
            format!("{a} {la} ; {b}")
        }
        "agg_error_init" => {
            c.execute_batch("CREATE TABLE t(g INTEGER, x INTEGER); INSERT INTO t VALUES (1,10),(1,20),(2,30);")?;
            let l = log();
            c.create_aggregate_function("ea", 1, UTF8, TraceAgg::new(&l, FailAt::Init))?;
            let r = query_all(&c, "SELECT g, ea(x) FROM t GROUP BY g ORDER BY g");
            format!("{r} {}", take(&l))
        }
        "agg_error_step" => {
            c.execute_batch("CREATE TABLE t(g INTEGER, x INTEGER); INSERT INTO t VALUES (1,10),(1,20),(2,30),(2,40);")?;
            let mut out = Vec::new();
            for (name, fail) in [("step1", FailAt::StepOn(1)), ("step3", FailAt::StepOn(3))] {
                let l = log();
                c.create_aggregate_function("ea", 1, UTF8, TraceAgg::new(&l, fail))?;
                let r = query_all(&c, "SELECT g, ea(x) FROM t GROUP BY g ORDER BY g");
                out.push(format!("{name}={r} {}", take(&l)));
            }
            out.join(" ; ")
        }
        "agg_error_finalize" => {
            c.execute_batch("CREATE TABLE t(g INTEGER, x INTEGER); INSERT INTO t VALUES (1,10),(2,20);")?;
            let l = log();
            c.create_aggregate_function("ea", 1, UTF8, TraceAgg::new(&l, FailAt::Finalize))?;
            let r = query_all(&c, "SELECT g, ea(x) FROM t GROUP BY g ORDER BY g");
            format!("{r} {}", take(&l))
        }
        "agg_return_zeroblob_and_subtype" => {
            c.execute_batch("CREATE TABLE t(x INTEGER); INSERT INTO t VALUES (10),(20);")?;
            c.create_aggregate_function("ea_zb", 1, UTF8, ZeroBlobAgg(4))?;
            let zb = val(text(&c, "SELECT typeof(ea_zb(x)) || ':' || length(ea_zb(x)) FROM t"));
            c.create_aggregate_function("sub_agg", 1, SUB, SubAgg(Some(9)))?;
            c.create_scalar_function("get_sub", 1, SUB, |ctx| Ok(ctx.get_subtype(0) as i64))?;
            let sub = val(int(&c, "SELECT get_sub(sub_agg(x)) FROM t"));
            format!("{zb} ; sub={sub}")
        }
        "agg_early_drop_and_reset" => {
            let l = log();
            c.execute_batch("CREATE TABLE t(g INTEGER, x INTEGER); INSERT INTO t VALUES (1,1),(2,2),(3,3),(4,4),(5,5);")?;
            c.create_aggregate_function("ta", 1, UTF8, TraceAgg::new(&l, FailAt::None))?;
            let mut s = c.prepare("SELECT g, ta(x) FROM t GROUP BY g ORDER BY g")?;
            let mut rows = s.query([])?;
            let first = val(rows.next()?.map(|r| r.get::<_, i64>(1)).transpose());
            drop(rows);
            let after_early = take(&l);
            let second = val(s.query_map([], |r| r.get::<_, i64>(1))?.collect::<Result<Vec<_>>>());
            let after_second = take(&l);
            format!("{first} {after_early} ; {second} {after_second}")
        }
        "agg_replace_and_remove" => {
            let l = log();
            let t = Track::new("agg1", &l);
            c.create_aggregate_function("ag", 1, UTF8, TraceAgg::new(&l, FailAt::None))?;
            c.create_scalar_function("ag", 1, UTF8, move |ctx| {
                let _ = &t;
                Ok(ctx.get::<i64>(0)? + 100)
            })?;
            let a = val(int(&c, "SELECT ag(5)"));
            let la = take(&l);
            c.create_aggregate_function("ag", 1, UTF8, TraceAgg::new(&l, FailAt::None))?;
            let b = format!("{} {}", la, take(&l));
            let c_res = val(int(&c, "SELECT ag(x) FROM (SELECT 5 AS x)"));
            let rm = val(c.remove_function("ag", 1));
            let d = val(int(&c, "SELECT ag(5)"));
            format!("{a} {b} {c_res} rm={rm} {d} {}", take(&l))
        }
        "win_running_and_sliding_rows" => {
            let l = log();
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x INTEGER); INSERT INTO t VALUES (1,10),(2,20),(3,30),(4,40),(5,50);")?;
            c.create_window_function("tw", 1, UTF8, WinAgg(TraceAgg::new(&l, FailAt::None)))?;
            let a = query_all(&c, "SELECT id, tw(x) OVER (ORDER BY id) FROM t");
            let la = take(&l);
            let b = query_all(&c, "SELECT id, tw(x) OVER (ORDER BY id ROWS BETWEEN 2 PRECEDING AND 1 FOLLOWING) FROM t");
            let lb = take(&l);
            format!("run={a} {la} ; slide={b} {lb}")
        }
        "win_empty_start_and_end_frames" => {
            let l = log();
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x INTEGER); INSERT INTO t VALUES (1,10),(2,20),(3,30),(4,40);")?;
            c.create_window_function("tw", 1, UTF8, WinAgg(TraceAgg::new(&l, FailAt::None)))?;
            let a = query_all(&c, "SELECT id, tw(x) OVER (ORDER BY id ROWS BETWEEN 2 PRECEDING AND 1 PRECEDING) FROM t");
            let la = take(&l);
            let b = query_all(&c, "SELECT id, tw(x) OVER (ORDER BY id ROWS BETWEEN 1 FOLLOWING AND 2 FOLLOWING) FROM t");
            let lb = take(&l);
            let c_res = query_all(&c, "SELECT id, tw(x) OVER (ORDER BY id ROWS BETWEEN 3 FOLLOWING AND 4 FOLLOWING) FROM t WHERE id <= 2");
            let lc = take(&l);
            format!("pre={a} {la} ; fol={b} {lb} ; all_empty={c_res} {lc}")
        }
        "win_groups_frame" => {
            let l = log();
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, k INTEGER, x INTEGER); INSERT INTO t VALUES (1,1,10),(2,1,20),(3,3,30),(4,10,40),(5,10,50),(6,15,60);")?;
            c.create_window_function("tw", 1, UTF8, WinAgg(TraceAgg::new(&l, FailAt::None)))?;
            let a = query_all(&c, "SELECT id, tw(x) OVER (ORDER BY k GROUPS BETWEEN 1 PRECEDING AND 1 FOLLOWING) FROM t ORDER BY id");
            format!("{a} ; {}", take(&l))
        }
        "win_range_frame" => {
            let l = log();
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, k INTEGER, x INTEGER); INSERT INTO t VALUES (1,1,10),(2,1,20),(3,3,30),(4,10,40),(5,10,50),(6,15,60);")?;
            c.create_window_function("tw", 1, UTF8, WinAgg(TraceAgg::new(&l, FailAt::None)))?;
            let b = query_all(&c, "SELECT id, tw(x) OVER (ORDER BY k RANGE BETWEEN 5 PRECEDING AND 5 FOLLOWING) FROM t ORDER BY id");
            format!("{b} ; {}", take(&l))
        }
        "win_exclude_current_and_group" => {
            let l = log();
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, k INTEGER, x INTEGER); INSERT INTO t VALUES (1,1,10),(2,1,20),(3,2,30),(4,2,40);")?;
            c.create_window_function("tw", 1, UTF8, WinAgg(TraceAgg::new(&l, FailAt::None)))?;
            let a = query_all(&c, "SELECT id, tw(x) OVER (ORDER BY k RANGE BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING EXCLUDE CURRENT ROW) FROM t ORDER BY id");
            let b = query_all(&c, "SELECT id, tw(x) OVER (ORDER BY k RANGE BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING EXCLUDE GROUP) FROM t ORDER BY id");
            format!("cur={a} ; grp={b} ; {}", take(&l))
        }
        "win_exclude_ties_and_no_others" => {
            let l = log();
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, k INTEGER, x INTEGER); INSERT INTO t VALUES (1,1,10),(2,1,20),(3,2,30),(4,2,40);")?;
            c.create_window_function("tw", 1, UTF8, WinAgg(TraceAgg::new(&l, FailAt::None)))?;
            let a = query_all(&c, "SELECT id, tw(x) OVER (ORDER BY k RANGE BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING EXCLUDE TIES) FROM t ORDER BY id");
            let b = query_all(&c, "SELECT id, tw(x) OVER (ORDER BY k RANGE BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING EXCLUDE NO OTHERS) FROM t ORDER BY id");
            format!("ties={a} ; no={b} ; {}", take(&l))
        }
        "win_partitions_filter_empty" => {
            let l = log();
            c.execute_batch("CREATE TABLE t(p TEXT, id INTEGER, x INTEGER); INSERT INTO t VALUES ('a',1,10),('b',1,1),('b',2,2),('b',3,3),('c',1,-5),('c',2,5),('c',3,15),('c',4,25);")?;
            c.create_window_function("tw", 1, UTF8, WinAgg(TraceAgg::new(&l, FailAt::None)))?;
            let a = query_all(&c, "SELECT p, id, tw(x) FILTER (WHERE x > 0) OVER (PARTITION BY p ORDER BY id ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) FROM t ORDER BY p, id");
            let b = query_all(&c, "SELECT tw(x) OVER () FROM t WHERE x > 999");
            format!("parts={a} ; empty={b} ; {}", take(&l))
        }
        "win_empty_partition_and_filter" => {
            let l = log();
            c.execute_batch("CREATE TABLE t(p INTEGER, id INTEGER, x INTEGER); INSERT INTO t VALUES (1,1,10),(2,1,20),(2,2,30);")?;
            c.create_window_function("tw", 1, UTF8, WinAgg(TraceAgg::new(&l, FailAt::None)))?;
            let a = query_all(&c, "SELECT p, id, tw(x) OVER (PARTITION BY p ORDER BY id ROWS BETWEEN 2 PRECEDING AND 1 PRECEDING) FROM t ORDER BY p, id");
            let la = take(&l);
            let b = query_all(&c, "SELECT id, tw(x) FILTER (WHERE x > 100) OVER (ORDER BY id) FROM t WHERE p = 2 ORDER BY id");
            let lb = take(&l);
            let d = query_all(&c, "SELECT tw(x) OVER () FROM t WHERE x > 999");
            let ld = take(&l);
            format!("part={a} {la} ; flt={b} {lb} ; empty={d} {ld}")
        }
        "win_variadic_zero" => {
            let l = log();
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x INTEGER); INSERT INTO t VALUES (1,10),(2,20);")?;
            c.create_window_function("tw", -1, UTF8, WinAgg(TraceAgg::new(&l, FailAt::None)))?;
            let a = query_all(&c, "SELECT id, tw() OVER (ORDER BY id) FROM t");
            format!("{a} ; {}", take(&l))
        }
        "win_variadic_one_two" => {
            let l = log();
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x INTEGER); INSERT INTO t VALUES (1,10),(2,20);")?;
            c.create_window_function("tw", -1, UTF8, WinAgg(TraceAgg::new(&l, FailAt::None)))?;
            let a = query_all(&c, "SELECT id, tw(x) OVER (ORDER BY id), tw(x, 1) OVER (ORDER BY id) FROM t");
            format!("{a} ; {}", take(&l))
        }
        "win_subtype_direct" => {
            let l = log();
            let mut ta = TraceAgg::new(&l, FailAt::None);
            ta.subtype = Some(77);
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x INTEGER); INSERT INTO t VALUES (1,10),(2,20);")?;
            c.create_window_function("tw", 1, SUB, WinAgg(ta))?;
            let a = query_all(&c, "SELECT id, tw(x) OVER (ORDER BY id) FROM t");
            format!("{a} ; {}", take(&l))
        }
        "win_subtype_nested" => {
            let l = log();
            let mut ta = TraceAgg::new(&l, FailAt::None);
            ta.subtype = Some(77);
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x INTEGER); INSERT INTO t VALUES (1,10),(2,20);")?;
            c.create_window_function("tw", 1, SUB, WinAgg(ta))?;
            c.create_scalar_function("gs", 1, SUB, |ctx| Ok(ctx.get_subtype(0) as i64))?;
            let a = query_all(&c, "SELECT id, gs(tw(x) OVER (ORDER BY id)) FROM t");
            format!("{a} ; {}", take(&l))
        }
        "win_error_init_and_step" => {
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x INTEGER); INSERT INTO t VALUES (1,10),(2,20),(3,30);")?;
            let mut out = Vec::new();
            for (name, fail) in [("init", FailAt::Init), ("step2", FailAt::StepOn(2))] {
                let l = log();
                c.create_window_function("ew", 1, UTF8, WinAgg(TraceAgg::new(&l, fail)))?;
                let r = query_all(&c, "SELECT id, ew(x) OVER (ORDER BY id ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) FROM t");
                out.push(format!("{name}={r} {}", take(&l)));
            }
            out.join(" ; ")
        }
        "win_error_value_and_inverse" => {
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x INTEGER); INSERT INTO t VALUES (1,10),(2,20),(3,30);")?;
            let mut out = Vec::new();
            for (name, fail) in [("val2", FailAt::ValueOn(2)), ("inv1", FailAt::InverseOn(1))] {
                let l = log();
                c.create_window_function("ew", 1, UTF8, WinAgg(TraceAgg::new(&l, fail)))?;
                let r = query_all(&c, "SELECT id, ew(x) OVER (ORDER BY id ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) FROM t");
                out.push(format!("{name}={r} {}", take(&l)));
            }
            out.join(" ; ")
        }
        "win_error_finalize" => {
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x INTEGER); INSERT INTO t VALUES (1,10),(2,20),(3,30);")?;
            let l = log();
            c.create_window_function("ew", 1, UTF8, WinAgg(TraceAgg::new(&l, FailAt::Finalize)))?;
            let r = query_all(&c, "SELECT id, ew(x) OVER (ORDER BY id ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) FROM t");
            format!("{r} {}", take(&l))
        }
        "win_early_drop_and_limit" => {
            let l = log();
            c.execute_batch("CREATE TABLE t(p INTEGER, id INTEGER, x INTEGER); INSERT INTO t VALUES (1,1,1),(1,2,2),(1,3,3),(2,1,4),(2,2,5),(2,3,6),(3,1,7);")?;
            c.create_window_function("tw", 1, UTF8, WinAgg(TraceAgg::new(&l, FailAt::None)))?;
            let a = query_all(&c, "SELECT p, id, tw(x) OVER (PARTITION BY p ORDER BY id) FROM t ORDER BY p, id LIMIT 2");
            let la = take(&l);
            let mut s = c.prepare("SELECT p, id, tw(x) OVER (PARTITION BY p ORDER BY id) FROM t ORDER BY p, id")?;
            let mut rows = s.query([])?;
            let first = val(rows.next()?.map(|r| r.get::<_, i64>(2)).transpose());
            drop(rows);
            drop(s);
            let lb = take(&l);
            format!("lim={a} {la} ; early={first} {lb}")
        }
        "coll_basic_and_replace" => {
            let l = log();
            let t1 = Track::new("c1", &l);
            c.execute_batch("CREATE TABLE t(x TEXT UNIQUE COLLATE BINARY); INSERT INTO t VALUES ('b'),('A'),('c'),('a');")?;
            c.create_collation("mycoll", move |a, b| {
                let _ = &t1;
                b.cmp(a)
            })?;
            let r1 = query_all(&c, "SELECT group_concat(x, ','), min(x COLLATE mycoll), max(x COLLATE mycoll) FROM (SELECT x FROM t ORDER BY x COLLATE mycoll)");
            let t2 = Track::new("c2", &l);
            c.create_collation("mycoll", move |a, b| {
                let _ = &t2;
                a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase()).then(a.cmp(b))
            })?;
            let d1 = take(&l);
            let r2 = query_all(&c, "SELECT x FROM t ORDER BY x COLLATE mycoll");
            let eq = val(int(&c, "SELECT 'a' = 'A' COLLATE mycoll"));
            c.execute_batch("CREATE TABLE u(x TEXT COLLATE mycoll UNIQUE); INSERT OR REPLACE INTO u VALUES ('b'),('a'),('C');")?;
            let r3 = query_all(&c, "SELECT x FROM u ORDER BY x");
            c.remove_collation("mycoll")?;
            let d2 = take(&l);
            format!("r1={r1} d1={d1} r2={r2} eq={eq} r3={r3} d2={d2}")
        }
        "coll_utf8_and_nul" => {
            c.create_collation("u_cmp", |a, b| {
                (a.len(), a).cmp(&(b.len(), b))
            })?;
            let mut s = c.prepare("WITH v(k, x) AS (VALUES (1, ?1), (2, ?2), (3, ?3), (4, ?4), (5, ?5)) SELECT group_concat(k, ',') FROM (SELECT k FROM v ORDER BY x COLLATE u_cmp, k)")?;
            let r = s.query_row(
                ["", "a\0b", "a\0c", "é", "🦀"],
                |r| r.get::<_, String>(0),
            );
            let eq_nul = c.query_row("SELECT ?1 = ?2 COLLATE u_cmp", ["a\0b", "a\0c"], |r| r.get::<_, i64>(0));
            let eq_same = c.query_row("SELECT ?1 = ?2 COLLATE u_cmp", ["a\0b", "a\0b"], |r| r.get::<_, i64>(0));
            format!("order={} eq_nul={} eq_same={}", val(r), val(eq_nul), val(eq_same))
        }
        "coll_needed_prepare_and_multi" => {
            c.collation_needed(on_coll_needed)?;
            c.execute_batch("CREATE TABLE t(x TEXT, y TEXT); INSERT INTO t VALUES ('b','1'),('a','2'),('a','1');")?;
            let r1 = query_all(&c, "SELECT x || y FROM t ORDER BY x COLLATE d1, y COLLATE d2");
            let r2 = query_all(&c, "SELECT 'a' = 'b' COLLATE d_skip");
            format!("r1={r1} ; skip={r2}")
        }
        "coll_needed_query_err_wrong" => {
            c.collation_needed(on_coll_needed)?;
            c.execute_batch("CREATE TABLE t(x TEXT); INSERT INTO t VALUES ('b'),('a');")?;
            let r2 = query_all(&c, "SELECT x FROM t ORDER BY x COLLATE d_query");
            let r4 = query_all(&c, "SELECT 'a' = 'b' COLLATE d_err");
            let r5 = query_all(&c, "SELECT 'a' = 'b' COLLATE d_wrong");
            format!("r2={r2} ; err={r4} ; wrong={r5}")
        }
        "coll_needed_ddl_and_reindex" => {
            c.collation_needed(on_coll_needed)?;
            c.execute_batch(
                "CREATE TABLE t(a TEXT COLLATE d1, b TEXT);
                 INSERT INTO t VALUES ('cc','1'),('a','2'),('bb','3');
                 CREATE INDEX i1 ON t(a);
                 CREATE INDEX i2 ON t(b COLLATE d2);
                 CREATE VIEW v AS SELECT a FROM t ORDER BY a COLLATE d3;
                 CREATE TABLE log(x TEXT);
                 CREATE TRIGGER tr AFTER INSERT ON t WHEN NEW.a COLLATE d3 = 'z' BEGIN INSERT INTO log VALUES (NEW.a); END;
                 INSERT INTO t VALUES ('z','4');",
            )?;
            let r1 = query_all(&c, "SELECT * FROM v");
            c.execute_batch("REINDEX")?;
            let r2 = query_all(&c, "SELECT a FROM t ORDER BY a");
            let r3 = query_all(&c, "SELECT b FROM t ORDER BY b COLLATE d2");
            format!("v={r1} ; reindex_a={r2} ; b={r3}")
        }
        "coll_needed_replace_and_remove" => {
            c.collation_needed(on_coll_needed)?;
            c.execute_batch("CREATE TABLE t(x TEXT); INSERT INTO t VALUES ('b'),('a');")?;
            let r1 = query_all(&c, "SELECT x FROM t ORDER BY x COLLATE d1");
            c.collation_needed(on_coll_needed_2)?;
            // d1 already registered; d2 now registered by on_coll_needed_2 (ascending, not descending)
            let r2 = query_all(&c, "SELECT x FROM t ORDER BY x COLLATE d2");
            let r3 = query_all(&c, "SELECT x FROM t ORDER BY x COLLATE d3");
            c.execute_batch("CREATE INDEX idx ON t(x COLLATE d1)")?;
            c.remove_collation("d1")?;
            // after removing d1, d1 is no longer registered, so collation_needed_2 won't provide it
            let r4 = query_all(&c, "REINDEX idx");
            let r5 = query_all(&c, "INSERT INTO t VALUES ('c')");
            format!("r1={r1} ; r2={r2} ; r3={r3} ; reindex={r4} ; ins={r5}")
        }
        _ => return Ok(None),
    }))
}
