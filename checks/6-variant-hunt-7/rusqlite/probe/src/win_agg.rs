use crate::util::{self, full, memory, push, take, Log};
use rusqlite::functions::{Aggregate, Context, FunctionFlags, WindowAggregate};
use rusqlite::{Connection, Error, Result};
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

pub const CASES: &[&str] = &[
    "win_empty_and_sliding_lifecycle",
    "win_consecutive_empty_partitions",
    "win_range_groups_exclude_empty",
    "win_value_mutates_acc",
    "win_multiple_calls_same_select",
    "win_variadic_and_plain_agg",
    "win_error_init_step_value_inv",
    "win_panic_init_step_value_inv",
    "agg_error_init_finalize",
];

#[derive(Clone)]
struct WinAcc {
    id: i64,
    sum: i64,
    cnt: i64,
    log: Log,
}

impl Drop for WinAcc {
    fn drop(&mut self) {
        push(&self.log, format!("drop#{}", self.id));
    }
}

#[derive(Clone)]
struct WinProbe {
    log: Log,
    next_id: Arc<AtomicI64>,
    mutate_in_value: bool,
    err_at: &'static str,
    panic_at: &'static str,
}

impl WinProbe {
    fn new(log: Log) -> Self {
        Self {
            log,
            next_id: Arc::new(AtomicI64::new(1)),
            mutate_in_value: false,
            err_at: "",
            panic_at: "",
        }
    }
    fn maybe_fail(&self, stage: &str) -> Result<()> {
        if self.panic_at == stage {
            panic!("boom_{stage}");
        }
        if self.err_at == stage {
            return Err(Error::ModuleError(format!("err_{stage}")));
        }
        Ok(())
    }
}

impl Aggregate<WinAcc, Option<i64>> for WinProbe {
    fn init(&self, _ctx: &mut Context<'_>) -> Result<WinAcc> {
        push(&self.log, "init");
        self.maybe_fail("init")?;
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        push(&self.log, format!("init_ok#{id}"));
        Ok(WinAcc {
            id,
            sum: 0,
            cnt: 0,
            log: self.log.clone(),
        })
    }

    fn step(&self, ctx: &mut Context<'_>, acc: &mut WinAcc) -> Result<()> {
        let mut s = 0i64;
        for i in 0..ctx.len() {
            s += ctx.get::<Option<i64>>(i)?.unwrap_or(0);
        }
        push(&self.log, format!("step#{}({s})", acc.id));
        self.maybe_fail("step")?;
        if self.err_at == "step2" && acc.cnt >= 1 {
            return Err(Error::ModuleError("err_step2".into()));
        }
        acc.sum += s;
        acc.cnt += 1;
        Ok(())
    }

    fn finalize(&self, _ctx: &mut Context<'_>, acc: Option<WinAcc>) -> Result<Option<i64>> {
        match acc {
            None => {
                push(&self.log, "fin(None)");
                self.maybe_fail("fin")?;
                Ok(None)
            }
            Some(a) => {
                push(&self.log, format!("fin#{}({}/{})", a.id, a.sum, a.cnt));
                self.maybe_fail("fin")?;
                Ok(Some(a.sum * 100 + a.cnt))
            }
        }
    }
}

impl WindowAggregate<WinAcc, Option<i64>> for WinProbe {
    fn value(&self, acc: Option<&mut WinAcc>) -> Result<Option<i64>> {
        match acc {
            None => {
                push(&self.log, "val(None)");
                self.maybe_fail("val_none")?;
                Ok(None)
            }
            Some(a) => {
                push(&self.log, format!("val#{}({}/{})", a.id, a.sum, a.cnt));
                self.maybe_fail("val")?;
                if self.mutate_in_value {
                    a.sum += 1000;
                }
                Ok(Some(a.sum * 100 + a.cnt))
            }
        }
    }

    fn inverse(&self, ctx: &mut Context<'_>, acc: &mut WinAcc) -> Result<()> {
        let mut s = 0i64;
        for i in 0..ctx.len() {
            s += ctx.get::<Option<i64>>(i)?.unwrap_or(0);
        }
        push(&self.log, format!("inv#{}({s})", acc.id));
        self.maybe_fail("inv")?;
        acc.sum -= s;
        acc.cnt -= 1;
        Ok(())
    }
}

fn query_opts(c: &Connection, sql: &str) -> String {
    let mut s = match c.prepare(sql) {
        Ok(s) => s,
        Err(e) => return full(&e),
    };
    let mut rows = match s.query([]) {
        Ok(r) => r,
        Err(e) => return full(&e),
    };
    let cols = rows.as_ref().map(|st| st.column_count()).unwrap_or(0);
    let mut out = Vec::new();
    loop {
        match rows.next() {
            Ok(Some(r)) => {
                let mut row_s = Vec::new();
                for i in 0..cols {
                    row_s.push(format!("{:?}", r.get::<_, Option<i64>>(i).unwrap()));
                }
                out.push(row_s.join(","));
            }
            Ok(None) => break,
            Err(e) => {
                out.push(full(&e));
                break;
            }
        }
    }
    out.join("; ")
}

fn setup_table(c: &Connection) -> Result<()> {
    c.execute_batch(
        "CREATE TABLE t(p INT, o INT, x INT);
         INSERT INTO t VALUES
           (1, 1, 10), (1, 2, 20),
           (2, 1, 30),
           (3, 1, 40), (3, 2, 50), (3, 3, 60);",
    )
}

pub fn run(case: &str, _dir: &Path) -> Result<Option<String>> {
    let out = match case {
        "win_empty_and_sliding_lifecycle" => {
            let c = memory()?;
            setup_table(&c)?;
            let log = util::log();
            c.create_window_function("w", 1, FunctionFlags::default(), WinProbe::new(log.clone()))?;
            let q1 = query_opts(
                &c,
                "SELECT p, o, w(x) OVER (PARTITION BY p ORDER BY o ROWS BETWEEN 2 FOLLOWING AND 3 FOLLOWING) FROM t ORDER BY p, o",
            );
            let l1 = take(&log);
            let q2 = query_opts(
                &c,
                "SELECT p, o, w(x) OVER (PARTITION BY p ORDER BY o ROWS BETWEEN 10 FOLLOWING AND 11 FOLLOWING) FROM t ORDER BY p, o",
            );
            let l2 = take(&log);
            let q3 = query_opts(
                &c,
                "SELECT p, o, w(x) FILTER (WHERE x > 100) OVER (PARTITION BY p ORDER BY o ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING) FROM t ORDER BY p, o",
            );
            let l3 = take(&log);
            format!("q1={q1} {l1} ; q2={q2} {l2} ; q3={q3} {l3}")
        }
        "win_consecutive_empty_partitions" => {
            let c = memory()?;
            c.execute_batch(
                "CREATE TABLE u(p INT, o INT, x INT);
                 INSERT INTO u VALUES (1,1,1),(1,2,2),(2,1,3),(3,1,4),(3,2,5),(4,1,6);",
            )?;
            let log = util::log();
            c.create_window_function("w", 1, FunctionFlags::default(), WinProbe::new(log.clone()))?;
            let q1 = query_opts(
                &c,
                "SELECT p, o, w(x) FILTER (WHERE p IN (1, 4)) OVER (PARTITION BY p ORDER BY o ROWS BETWEEN 1 FOLLOWING AND 2 FOLLOWING) FROM u ORDER BY p, o",
            );
            let l1 = take(&log);
            let q2 = query_opts(
                &c,
                "SELECT w(x) OVER () FROM u WHERE p = 999",
            );
            let l2 = take(&log);
            format!("q1={q1} {l1} ; q2={q2} {l2}")
        }
        "win_range_groups_exclude_empty" => {
            let c = memory()?;
            setup_table(&c)?;
            let log = util::log();
            c.create_window_function("w", 1, FunctionFlags::default(), WinProbe::new(log.clone()))?;
            let q1 = query_opts(
                &c,
                "SELECT p, o, w(x) OVER (PARTITION BY p ORDER BY o RANGE BETWEEN CURRENT ROW AND CURRENT ROW EXCLUDE CURRENT ROW) FROM t ORDER BY p, o",
            );
            let l1 = take(&log);
            let q2 = query_opts(
                &c,
                "SELECT p, o, w(x) OVER (PARTITION BY p ORDER BY o GROUPS BETWEEN CURRENT ROW AND CURRENT ROW EXCLUDE GROUP) FROM t ORDER BY p, o",
            );
            let l2 = take(&log);
            let q3 = query_opts(
                &c,
                "SELECT p, o, w(x) OVER (PARTITION BY p ORDER BY o RANGE BETWEEN 100 FOLLOWING AND 200 FOLLOWING) FROM t ORDER BY p, o",
            );
            let l3 = take(&log);
            format!("excl_cur={q1} {l1} ; excl_grp={q2} {l2} ; range_empty={q3} {l3}")
        }
        "win_value_mutates_acc" => {
            let c = memory()?;
            setup_table(&c)?;
            let log = util::log();
            let mut probe = WinProbe::new(log.clone());
            probe.mutate_in_value = true;
            c.create_window_function("w", 1, FunctionFlags::default(), probe)?;
            let q1 = query_opts(
                &c,
                "SELECT o, w(x) OVER (ORDER BY o ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) FROM t WHERE p = 3 ORDER BY o",
            );
            let l1 = take(&log);
            format!("{q1} {l1}")
        }
        "win_multiple_calls_same_select" => {
            let c = memory()?;
            setup_table(&c)?;
            let log = util::log();
            c.create_window_function("w", 1, FunctionFlags::default(), WinProbe::new(log.clone()))?;
            let q1 = query_opts(
                &c,
                "SELECT p, o,
                   w(x) OVER (PARTITION BY p ORDER BY o ROWS BETWEEN 1 FOLLOWING AND 1 FOLLOWING),
                   w(x) FILTER (WHERE o = 2) OVER (PARTITION BY p ORDER BY o ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW)
                 FROM t ORDER BY p, o",
            );
            let l1 = take(&log);
            format!("{q1} {l1}")
        }
        "win_variadic_and_plain_agg" => {
            let c = memory()?;
            setup_table(&c)?;
            let log = util::log();
            c.create_window_function("wv", -1, FunctionFlags::default(), WinProbe::new(log.clone()))?;
            let q1 = query_opts(&c, "SELECT wv(x, o) FROM t WHERE p = 999");
            let l1 = take(&log);
            let q2 = query_opts(&c, "SELECT p, wv(x, o) FROM t GROUP BY p ORDER BY p");
            let l2 = take(&log);
            let q3 = query_opts(
                &c,
                "SELECT p, o, wv(x, o) OVER (PARTITION BY p ORDER BY o ROWS BETWEEN 1 FOLLOWING AND 2 FOLLOWING) FROM t ORDER BY p, o",
            );
            let l3 = take(&log);
            format!("empty={q1} {l1} ; grp={q2} {l2} ; win={q3} {l3}")
        }
        "win_error_init_step_value_inv" => {
            let mut parts = Vec::new();
            for stage in ["init", "step", "step2", "val", "val_none", "inv", "fin"] {
                let c = memory()?;
                setup_table(&c)?;
                let log = util::log();
                let mut probe = WinProbe::new(log.clone());
                probe.err_at = stage;
                c.create_window_function("w", 1, FunctionFlags::default(), probe)?;
                let sql = if stage == "val_none" {
                    "SELECT w(x) OVER (ORDER BY o ROWS BETWEEN 5 FOLLOWING AND 6 FOLLOWING) FROM t WHERE p = 3 ORDER BY o"
                } else {
                    "SELECT w(x) OVER (ORDER BY o ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) FROM t WHERE p = 3 ORDER BY o"
                };
                let q = query_opts(&c, sql);
                let l = take(&log);
                parts.push(format!("{stage}=[{q}] {l}"));
            }
            parts.join(" ; ")
        }
        "win_panic_init_step_value_inv" => {
            let mut parts = Vec::new();
            for stage in ["init", "step", "val", "val_none", "inv", "fin"] {
                let c = memory()?;
                setup_table(&c)?;
                let log = util::log();
                let mut probe = WinProbe::new(log.clone());
                probe.panic_at = stage;
                c.create_window_function("w", 1, FunctionFlags::default(), probe)?;
                let sql = if stage == "val_none" {
                    "SELECT w(x) OVER (ORDER BY o ROWS BETWEEN 5 FOLLOWING AND 6 FOLLOWING) FROM t WHERE p = 3 ORDER BY o"
                } else {
                    "SELECT w(x) OVER (ORDER BY o ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) FROM t WHERE p = 3 ORDER BY o"
                };
                let q = query_opts(&c, sql);
                let l = take(&log);
                parts.push(format!("{stage}=[{q}] {l}"));
            }
            parts.join(" ; ")
        }
        "agg_error_init_finalize" => {
            let mut parts = Vec::new();
            for stage in ["init", "step", "step2", "fin"] {
                let c = memory()?;
                setup_table(&c)?;
                let log = util::log();
                let mut probe = WinProbe::new(log.clone());
                probe.err_at = stage;
                c.create_aggregate_function("ag", 1, FunctionFlags::default(), probe)?;
                let q = query_opts(&c, "SELECT p, ag(x) FROM t GROUP BY p ORDER BY p");
                let l = take(&log);
                parts.push(format!("{stage}=[{q}] {l}"));
            }
            parts.join(" ; ")
        }
        _ => return Ok(None),
    };
    Ok(Some(out))
}
