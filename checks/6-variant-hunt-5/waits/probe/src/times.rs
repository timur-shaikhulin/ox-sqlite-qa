//! Long scripts in one `execute_batch`: us=N, the best of three runs.
use crate::util::*;
use rusqlite::Result;
use std::time::Instant;

const STATEMENTS: usize = 20_000;

pub fn case(name: &str, dir: &str) -> Result<Option<String>> {
    let one = match name {
        "time_script_plain" => "INSERT INTO log VALUES('abcdefg');",
        "time_script_trigger_in_name" => "INSERT INTO trigger_log VALUES('a');",
        "time_script_virtual_in_text" => "INSERT INTO log VALUES('virtual');",
        "time_script_signs_in_text" => "INSERT INTO log VALUES('a:b @c $d #e');",
        "time_script_comments" => "INSERT INTO log VALUES('a'); -- it's a comment\n",
        "time_script_pragma_word" => "INSERT INTO log VALUES('pragma busy_timeout');",
        _ => return Ok(None),
    };
    let c = open(&format!("{dir}/a.db"))?;
    c.execute_batch("CREATE TABLE log(x); CREATE TABLE trigger_log(x)")?;
    let script = format!("BEGIN;{}COMMIT;", one.repeat(STATEMENTS));
    let mut best = u128::MAX;
    for _ in 0..3 {
        let start = Instant::now();
        c.execute_batch(&script)?;
        best = best.min(start.elapsed().as_micros());
    }
    let rows = int(
        &c,
        "SELECT (SELECT count(*) FROM log) + (SELECT count(*) FROM trigger_log)",
    )?;
    if rows != 3 * STATEMENTS as i64 {
        return Ok(Some(format!("rows={rows}")));
    }
    Ok(Some(format!("us={best}")))
}
