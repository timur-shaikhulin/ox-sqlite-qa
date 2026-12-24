//! With the feature extra_check: the names of pragmas are looked up, and
//! `execute` refuses a statement that gives rows.
#[path = "../util.rs"]
mod util;

use rusqlite::Result;
use std::path::Path;
use util::*;

fn run(case: &str, _: &Path) -> Result<Option<String>> {
    let c = memory()?;
    let one = |r: &rusqlite::Row<'_>| r.get::<_, i64>(0);
    Ok(Some(match case {
        "extra_check_pragma_upper_case" => {
            let a = val(c.pragma_query_value(None, "USER_VERSION", one));
            format!("{a} {}", val(c.pragma_update(None, "User_Version", 5)))
        }
        "extra_check_pragma_names" => {
            let v = ["user_version", "nosuch", "", "user_version;"]
                .map(|p| val(c.pragma_query_value(None, p, one)));
            v.join(" ; ")
        }
        "extra_check_execute" => {
            c.execute_batch("CREATE TABLE t(x)")?;
            let v = [
                "SELECT 1 WHERE 0",
                "SELECT 1",
                "PRAGMA user_version = 5",
                "PRAGMA user_version",
                "INSERT INTO t VALUES(1) RETURNING x",
                "INSERT INTO t SELECT 1 WHERE 0 RETURNING x",
                "EXPLAIN SELECT 1",
                "BEGIN",
                "COMMIT",
            ]
            .map(|q| val(c.execute(q, [])));
            format!(
                "{} {}",
                v.join(" ; "),
                val(int(&c, "SELECT count(*) FROM t"))
            )
        }
        _ => return Ok(None),
    }))
}

fn main() {
    main_with(run);
}
