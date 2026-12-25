#[path = "../util.rs"]
mod util;

use rusqlite::Result;
use std::path::Path;
use util::*;

fn run(case: &str, _: &Path) -> Result<Option<String>> {
    let c = memory()?;
    let one = |r: &rusqlite::Row<'_>| r.get::<_, i64>(0);
    Ok(Some(match case {
        "extra_pragma_uppercase_and_missing" => {
            let v = [
                val(c.pragma_query_value(None, "user_version", one)),
                val(c.pragma_query_value(None, "USER_VERSION", one)),
                val(c.pragma_update(None, "USER_VERSION", 17)),
                val(c.pragma_query_value(None, "user_version", one)),
                val(c.pragma_update_and_check(None, "USER_VERSION", 23, one)),
                val(c.pragma_query_one::<i64>(Some("temp"), "USER_VERSION")),
                val(c.pragma_query_value(None, "nosuch_pragma", one)),
                val(c.pragma_query_value(None, "", one)),
                val(c.pragma_query_value(None, "user_version;", one)),
                val(c.pragma_update(Some(""), "user_version", 1)),
            ];
            v.join(" ; ")
        }
        "extra_returning_and_dml_counts" => {
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x INT); INSERT INTO t VALUES(1,10),(2,20);")?;
            let q = [
                "INSERT INTO t VALUES(3,30)",
                "INSERT INTO t VALUES(4,40) RETURNING id",
                "UPDATE t SET x = x + 1 RETURNING x",
                "DELETE FROM t WHERE id = 999 RETURNING id",
                "SELECT 1 WHERE 0",
                "PRAGMA user_version = 5",
                "PRAGMA user_version",
            ];
            let v: Vec<String> = q.iter().map(|s| val(c.execute(s, []))).collect();
            format!("{} ; sum={}", v.join(" ; "), val(int(&c, "SELECT sum(x) FROM t")))
        }
        _ => return Ok(None),
    }))
}

fn main() {
    main_with(run);
}
