//! vtab::IndexConstraintOp is not marked non_exhaustive.
use rusqlite::vtab::IndexConstraintOp::{self, *};

fn name(op: &IndexConstraintOp) -> &'static str {
    match op {
        SQLITE_INDEX_CONSTRAINT_EQ | SQLITE_INDEX_CONSTRAINT_IS => "equal",
        SQLITE_INDEX_CONSTRAINT_GT | SQLITE_INDEX_CONSTRAINT_GE => "greater",
        SQLITE_INDEX_CONSTRAINT_LT | SQLITE_INDEX_CONSTRAINT_LE => "less",
        SQLITE_INDEX_CONSTRAINT_NE | SQLITE_INDEX_CONSTRAINT_ISNOT => "not",
        SQLITE_INDEX_CONSTRAINT_ISNULL | SQLITE_INDEX_CONSTRAINT_ISNOTNULL => "null",
        SQLITE_INDEX_CONSTRAINT_MATCH
        | SQLITE_INDEX_CONSTRAINT_LIKE
        | SQLITE_INDEX_CONSTRAINT_GLOB
        | SQLITE_INDEX_CONSTRAINT_REGEXP => "pattern",
        SQLITE_INDEX_CONSTRAINT_LIMIT | SQLITE_INDEX_CONSTRAINT_OFFSET => "limit",
        SQLITE_INDEX_CONSTRAINT_FUNCTION(_) => "function",
    }
}

fn main() {
    println!("{}", name(&SQLITE_INDEX_CONSTRAINT_GE));
}
