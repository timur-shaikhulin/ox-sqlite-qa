//! A generic function around `create_aggregate_function`, as sqlite-hashes has
//! it, with the bounds rusqlite asks for. It is only compiled.
use rusqlite::functions::{Aggregate, FunctionFlags};
use rusqlite::{Connection, Result};
use std::panic::{RefUnwindSafe, UnwindSafe};

pub fn register<A, D>(c: &Connection, name: &str, d: D) -> Result<()>
where
    A: RefUnwindSafe + UnwindSafe + Send,
    D: Aggregate<A, i64> + Send + 'static,
{
    c.create_aggregate_function(name, 1, FunctionFlags::SQLITE_UTF8, d)
}

fn main() {}
