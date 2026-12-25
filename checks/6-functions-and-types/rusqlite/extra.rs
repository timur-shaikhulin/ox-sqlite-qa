#[path = "../util.rs"]
mod util;

use rusqlite::Result;
use std::path::Path;
use util::*;

fn run(case: &str, _: &Path) -> Result<Option<String>> {
    let c = memory()?;
    let one = |r: &rusqlite::Row<'_>| r.get::<_, i64>(0);
    Ok(Some(match case {
        "extra_execute_returning_and_dml" => {
            c.execute_batch("CREATE TABLE t(x INTEGER); INSERT INTO t VALUES (10), (20);")?;
            let q = [
                "SELECT 1 WHERE 0",
                "SELECT 1",
                "WITH cte AS (SELECT 30) INSERT INTO t SELECT * FROM cte RETURNING x",
                "WITH cte AS (SELECT 30 WHERE 0) INSERT INTO t SELECT * FROM cte RETURNING x",
                "UPDATE t SET x = x + 1 WHERE x = 10 RETURNING x",
                "UPDATE t SET x = x + 1 WHERE x = 999 RETURNING x",
                "DELETE FROM t WHERE x = 20 RETURNING x",
                "DELETE FROM t WHERE x = 999 RETURNING x",
                "PRAGMA table_info(t)",
                "PRAGMA integrity_check",
                "PRAGMA quick_check",
                "PRAGMA user_version",
                "PRAGMA user_version = 7",
                "EXPLAIN SELECT 1",
            ];
            let v: Vec<String> = q.iter().map(|s| val(c.execute(s, []))).collect();
            format!(
                "{} ; count={} uv={}",
                v.join(" ; "),
                val(int(&c, "SELECT count(*) FROM t")),
                val(int(&c, "PRAGMA user_version"))
            )
        }
        "extra_pragma_names_and_errors" => {
            let v = [
                val(c.pragma_query_value(None, "user_version", one)),
                val(c.pragma_update(None, "user_version", 9)),
                val(c.pragma_query_value(None, "user_version", one)),
                val(c.pragma_query_value(None, "nosuch_pragma", one)),
                val(c.pragma_query_value(None, "", one)),
                val(c.pragma_query_value(None, "user_version;", one)),
                val(c.pragma_query_value(None, "user\0version", one)),
                val(c.pragma_update(None, "nosuch_pragma", 1)),
            ];
            v.join(" ; ")
        }
        _ => return Ok(None),
    }))
}

fn main() {
    main_with(run);
}
