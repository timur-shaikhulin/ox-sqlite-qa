// One case of the table modules, over the original (rusqlite) or ox-rusqlite:
// tables-probe CASE DIRECTORY [SEED]. A time_ case prints milliseconds, any
// other what the program was told; with a SEED a random_ case prints all of
// that program and not its hash.
mod own;

use rusqlite::types::Value;
use rusqlite::{vtab, Connection, Error, Result, ToSql};
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Write as _;
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

/// A seeded generator, the same on both sides.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n
    }
    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.below(from.len())]
    }
}

fn error(e: &Error) -> String {
    match e.sqlite_error() {
        Some(x) => format!("error {} {e}", x.extended_code),
        None => format!("error {e}"),
    }
}

const NONE: Option<&i64> = None;

/// The columns' names and up to 60 rows of a statement, or its error.
fn query<P: ToSql + Clone>(c: &Connection, sql: &str, param: Option<&P>) -> String {
    let run = || -> Result<String> {
        let mut s = c.prepare(sql)?;
        let n = s.column_count();
        let mut out = s.column_names().into_iter().map(String::from).collect::<Vec<_>>().join(",");
        if let Some(p) = param {
            s.raw_bind_parameter(1, p.clone())?;
        }
        let mut rows = s.raw_query();
        let mut seen = 0;
        loop {
            match rows.next() {
                Ok(Some(r)) => {
                    seen += 1;
                    if seen <= 60 {
                        out += " |";
                        for i in 0..n {
                            write!(out, " {:?}", r.get_ref(i)?).unwrap();
                        }
                    }
                }
                Ok(None) => return Ok(format!("{out} ({seen} rows)")),
                Err(e) => return Ok(format!("{out} ({seen} rows) {}", error(&e))),
            }
        }
    };
    run().unwrap_or_else(|e| error(&e))
}

fn memory() -> Result<Connection> {
    let mut c = Connection::open_in_memory()?;
    vtab::csvtab::load_module(&c)?;
    vtab::series::load_module(&c)?;
    vtab::array::load_module(&c)?;
    c.execute_batch("CREATE TABLE t(a, b); INSERT INTO t VALUES (1,'x'),(2,'y'),(3,NULL),(5,'5')")?;
    // (a generated query may ask for a series without an end)
    let mut left = 3000;
    c.progress_handler(
        1000,
        Some(move || {
            left -= 1;
            left < 0
        }),
    )?;
    Ok(c)
}

/// A program's own table, read, written, joined, committed and rolled back.
fn random_own(r: &mut Rng, _: &Path) -> Result<String> {
    let c = memory()?;
    let store = own::load(&c)?;
    let mut out = String::new();
    let mut sql = vec![format!("CREATE VIRTUAL TABLE {}v USING own({})", r.pick(&["", "", "temp."]), r.pick(&["", "one, two", " 'a b' , c=d", "bad"]))];
    sql.push("CREATE VIRTUAL TABLE IF NOT EXISTS v USING own".into());
    for _ in 0..r.below(25) + 5 {
        let value = |r: &mut Rng| r.pick(&["1", "2", "3", "4", "10", "NULL", "2.5", "'x'", "x'01ff'", "-7", "'refused'", "'stop here'", "'no sync'", "''", "9223372036854775807", "'5'"]).to_string();
        let filter = |r: &mut Rng| {
            let mut w = String::new();
            for k in 0..r.below(3) {
                w += if k == 0 { " WHERE " } else { r.pick(&[" AND ", " OR "]) };
                w += r.pick(&["rowid", "rowid", "a", "b", "c", "typeof(a)"]);
                w += r.pick(&["=", ">", "<", ">=", " IS ", "<>"]);
                w += &value(r);
            }
            w
        };
        let or = r.pick(&["", "", "OR REPLACE ", "OR IGNORE ", "OR FAIL ", "OR ROLLBACK "]);
        sql.push(match r.below(16) {
            0..=2 => format!("INSERT {or}INTO v(a, b) VALUES ({}, {}), ({}, {})", value(r), value(r), value(r), value(r)),
            3 => format!("INSERT {or}INTO v(rowid, a) VALUES ({}, {})", value(r), value(r)),
            4 => format!("INSERT INTO v(a, c) SELECT a, {} FROM t{}", r.pick(&["NULL", "b"]), r.pick(&["", " WHERE a > 2"])),
            5 => format!("UPDATE {or}v SET {}={}{}", r.pick(&["a", "b", "rowid", "c"]), value(r), filter(r)),
            6 => format!("UPDATE v SET a=b, b=a{}", filter(r)),
            7 => format!("DELETE FROM v{}", filter(r)),
            8 => "BEGIN".into(),
            9 => r.pick(&["COMMIT", "COMMIT", "ROLLBACK"]).into(),
            10 => r.pick(&["SAVEPOINT s", "RELEASE s", "ROLLBACK TO s"]).into(),
            11 => format!("SELECT t.a, v.b, v.rowid FROM t {} v ON v.rowid = t.a", r.pick(&["JOIN", "LEFT JOIN"])),
            12 => r.pick(&["DROP TABLE v", "ALTER TABLE v RENAME TO w", "ALTER TABLE w RENAME TO v", "CREATE VIRTUAL TABLE v USING own", "SELECT * FROM own", "PRAGMA table_xinfo(v)"]).into(),
            _ => format!(
                "SELECT {} FROM v{}{}{}",
                r.pick(&["*", "a", "rowid, a, b, c", "count(*)", "max(a), min(b)", "b"]),
                filter(r),
                r.pick(&["", "", " ORDER BY rowid", " ORDER BY rowid DESC", " ORDER BY a, rowid"]),
                r.pick(&["", "", " LIMIT 2", " LIMIT 2 OFFSET 1"])
            ),
        });
    }
    for s in &sql {
        let got = query(&c, s, NONE);
        let told = std::mem::take(&mut store.lock().unwrap().told);
        writeln!(out, "{s}\n  {got}\n  {} {} {told:?}", c.is_autocommit(), c.total_changes()).unwrap();
    }
    c.close().map_err(|(_, e)| e)?;
    writeln!(out, "closed {:?}, {} holders", store.lock().unwrap().told, std::sync::Arc::strong_count(&store)).unwrap();
    Ok(out)
}

fn random_csv(r: &mut Rng, dir: &Path) -> Result<String> {
    let c = memory()?;
    let columns = r.below(4) + 1;
    let between = r.pick(&[",", ",", ";", "\t", "|", "a"]);
    let end = r.pick(&["\n", "\n", "\r\n", "\r"]);
    let mut f = String::new();
    for _ in 0..r.below(6) {
        let k = if r.below(8) == 0 { r.below(6) } else { columns };
        let row: Vec<&str> = (0..k)
            .map(|_| r.pick(&["1", "a", "", "\"q\"", "\"a,b\"", "\"a\"\"b\"", "\"line\nfeed\"", " sp ", "\u{e9}", "2.5", "\"open", "x\"y", "'s'", "colA", "[k]", "\"\"", "0x10", "NULL"]))
            .collect();
        f += &row.join(between);
        f += end;
    }
    if r.below(3) == 0 {
        f.pop();
    }
    std::fs::write(dir.join("f.csv"), &f).expect("the file");
    let file = |name: &str| format!("filename='{}'", dir.join(name).display());
    let mut args = vec![if r.below(10) == 0 { file("none.csv") } else { file("f.csv") }];
    for _ in 0..r.below(4) {
        args.push(
            r.pick(&[
                "header=yes", "header=no", "header=1", "header='yes'", "header=maybe", "header", "columns=2", "columns=0", "columns=3", "columns=x",
                "delimiter=','", "delimiter=';'", "delimiter='\t'", "delimiter=|", "delimiter=ab", "quote='\"'", "quote=0", "quote=q",
                "schema='CREATE TABLE x(p, q TEXT, z INT)'", "schema='nonsense'", "other=1", "",
            ])
            .into(),
        );
    }
    let mut out = format!("{f:?}\n");
    for sql in [
        &*format!("CREATE VIRTUAL TABLE v USING csv({})", args.join(", ")),
        "SELECT rowid, * FROM v",
        "SELECT count(*) FROM v WHERE rowid > 1",
        "SELECT * FROM v ORDER BY 1 DESC LIMIT 3",
        "SELECT * FROM v x JOIN v y ON x.rowid = y.rowid + 1",
        "DELETE FROM v",
        "PRAGMA table_info(v)",
        "DROP TABLE v",
    ] {
        writeln!(out, "{sql}\n  {}", query(&c, sql, NONE)).unwrap();
    }
    Ok(out.replace(&dir.display().to_string(), "DIR"))
}

fn random_series(r: &mut Rng, _: &Path) -> Result<String> {
    let c = memory()?;
    let mut out = String::new();
    for _ in 0..10 {
        let value = |r: &mut Rng| r.pick(&["0", "1", "5", "10", "-3", "NULL", "2.5", "'7'", "'x'", "9223372036854775807", "-9223372036854775808", "100", "(SELECT max(a) FROM t)", "4"]).to_string();
        let args: Vec<String> = (0..r.below(3) + 2).map(|_| value(r)).collect();
        let mut filter = String::new();
        for k in 0..r.below(3) {
            filter += if k == 0 { " WHERE " } else { " AND " };
            filter += r.pick(&["value", "start", "stop", "step", "rowid", "value"]);
            filter += r.pick(&["=", ">", "<", ">=", "<=", " IS ", "<>"]);
            filter += &value(r);
        }
        let sql = format!(
            "SELECT {} FROM generate_series({}){filter}{} LIMIT {}",
            r.pick(&["*", "value", "rowid, value", "value, start, stop, step"]),
            args.join(","),
            r.pick(&["", "", " ORDER BY value", " ORDER BY value DESC"]),
            r.pick(&["5", "3 OFFSET 2", "0", "50", "4 OFFSET -1"])
        );
        writeln!(out, "{sql}\n  {}", query(&c, &sql, NONE)).unwrap();
        writeln!(out, "  {}", query(&c, &format!("EXPLAIN QUERY PLAN {sql}"), NONE)).unwrap();
    }
    Ok(out)
}

fn random_array(r: &mut Rng, _: &Path) -> Result<String> {
    let c = memory()?;
    let values: Vec<Value> = (0..r.below(7))
        .map(|_| match r.below(5) {
            0 => Value::Null,
            1 | 2 => Value::Integer(r.below(6) as i64),
            3 => Value::Text(r.pick(&["1", "x", "5", "", "\u{e9}"]).into()),
            _ => Value::Real(r.below(6) as f64),
        })
        .collect();
    let mut out = format!("{values:?}\n");
    let array = Rc::new(values);
    for sql in [
        "SELECT rowid, value, typeof(value) FROM rarray(?1)",
        "SELECT * FROM t WHERE a IN rarray(?1)",
        "SELECT * FROM t WHERE b IN (SELECT value FROM rarray(?1))",
        "SELECT count(*), sum(value), max(value) FROM rarray(?1)",
        "SELECT x.value, y.value FROM rarray(?1) x, rarray(?1) y WHERE x.rowid < y.rowid",
        "SELECT value, pointer FROM rarray(?1) ORDER BY value DESC LIMIT 2",
        "SELECT * FROM t LEFT JOIN rarray(?1) r ON r.value = t.a",
        "SELECT typeof(?1), ?1 IS NULL",
    ] {
        writeln!(out, "{sql}\n  {}", query(&c, sql, Some(&array))).unwrap();
    }
    Ok(out)
}

fn random(case: &str, dir: &Path, seed: Option<u64>) -> Result<String> {
    let one = |seed: u64| {
        let mut r = Rng::new(seed);
        match case {
            "random_own" => random_own(&mut r, dir),
            "random_csv" => random_csv(&mut r, dir),
            "random_series" => random_series(&mut r, dir),
            "random_array" => random_array(&mut r, dir),
            _ => panic!("no such case"),
        }
    };
    if let Some(seed) = seed {
        return one(seed);
    }
    let mut out = String::new();
    for seed in 1..=300 {
        let mut h = DefaultHasher::new();
        one(seed)?.hash(&mut h);
        write!(out, "{:04x} ", h.finish() as u16).unwrap();
    }
    Ok(out)
}

/// Milliseconds of one statement over many rows of a virtual table, the least
/// of three runs.
fn time(case: &str, dir: &Path) -> Result<u128> {
    let c = Connection::open_in_memory()?;
    vtab::csvtab::load_module(&c)?;
    vtab::series::load_module(&c)?;
    vtab::array::load_module(&c)?;
    let store = own::load(&c)?;
    let mut array: Option<Rc<Vec<Value>>> = None;
    let sql = match case {
        "time_series_count" => "SELECT count(*) FROM generate_series(1, 16000000)",
        "time_series_sum" => "SELECT sum(value) FROM generate_series(1, 10000000)",
        "time_series_where" => "SELECT count(*) FROM generate_series(1, 10000000) WHERE value % 7 = 3",
        "time_array_sum" => {
            array = Some(Rc::new((0..8_000_000).map(Value::Integer).collect()));
            "SELECT sum(value) FROM rarray(?1)"
        }
        "time_array_lengths" => {
            array = Some(Rc::new((0..4_000_000).map(|i| Value::Text(format!("name {i}"))).collect()));
            "SELECT sum(length(value)) FROM rarray(?1)"
        }
        "time_csv_count" | "time_csv_lengths" => {
            let path = dir.join("many.csv");
            let mut f = std::io::BufWriter::new(std::fs::File::create(&path).expect("the file"));
            (0..1_600_000).for_each(|i| writeln!(f, "{i},name {i},{}.5,\"quoted, {i}\"", i * 7).expect("a row"));
            f.into_inner().expect("the file");
            c.execute_batch(&format!("CREATE VIRTUAL TABLE v USING csv(filename='{}')", path.display()))?;
            if case == "time_csv_count" { "SELECT count(*) FROM v" } else { "SELECT sum(length(c1) + length(c3)) FROM v" }
        }
        "time_own_count" | "time_own_sum" | "time_own_columns" => {
            c.execute_batch("CREATE VIRTUAL TABLE v USING own")?;
            own::fill(&store, 1_000_000);
            match case {
                "time_own_count" => "SELECT count(*) FROM v",
                "time_own_sum" => "SELECT sum(a) FROM v",
                _ => "SELECT sum(a + length(b)) FROM v",
            }
        }
        _ => panic!("no such case"),
    };
    let mut s = c.prepare(sql)?;
    let mut least = u128::MAX;
    for _ in 0..3 {
        if let Some(a) = &array {
            s.raw_bind_parameter(1, a.clone())?;
        }
        let start = Instant::now();
        let mut rows = s.raw_query();
        assert!(rows.next()?.is_some());
        drop(rows);
        least = least.min(start.elapsed().as_millis());
    }
    Ok(least)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (case, dir) = (&*args[1], Path::new(&args[2]));
    let said = match case {
        "control_version" => Ok(rusqlite::version().to_string()),
        _ if case.starts_with("time_") => time(case, dir).map(|t| t.to_string()),
        _ => random(case, dir, args.get(3).map(|s| s.parse().expect("a seed"))),
    };
    match said {
        Ok(s) => println!("{s}"),
        Err(e) => println!("setup: {e:?}"),
    }
}
