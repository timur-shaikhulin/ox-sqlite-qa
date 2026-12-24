**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 2 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `65e28de150e5a37d24a1af91caa39c2d3428aa66`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Timing noise (the original gives exactly one call in both runs; no FLAKY), a VFS mismatch (original on unix), the probe code, a documented limit, and duplicates #98, #56, #94 and #101. In the code, record_busy answers 0, so Connection::retrying repeats the whole call. In the C source, vdbeCommit calls sqlite3VtabSync before sqlite3PagerExclusiveLock, and sqlite3Pragma calls sqlite3AuthCheck before sqlite3ReadSchema.

## Minimal reproduction

One connection holds a lock for 200 ms. Another connection of the same process runs one statement, which waits for the lock and then succeeds. `rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
// a and c are connections of one file with the table t

// 1. vtab_commit_waits_for_reader: v is a virtual table whose module has
//    transactions (Module::update_module_with_tx) and logs each call
c.execute_batch("BEGIN; INSERT INTO v VALUES(5); INSERT INTO t(x) VALUES('n')")?;
a.execute_batch("BEGIN; SELECT count(*) FROM t")?;
// (a thread runs COMMIT on a after 200 ms)
c.execute_batch("COMMIT")?;
// how often was TransactionVTab::sync called?

// 2. authorizer_table_info_waiting: a is in BEGIN EXCLUSIVE, c is new and
//    has an authorizer that logs each call
c.query_row("PRAGMA table_info(t)", [], |r| r.get::<_, i64>(0))?;

// 3. checkpoint_pragma_events_waiting: a WAL file, a reads in a transaction,
//    c has a trace_v2 with STMT, ROW and PROFILE
c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get::<_, i64>(0))?;

// 4. steps_waiting_for_writer: a is in BEGIN IMMEDIATE, c has
//    progress_handler(1, ..) that counts its calls
let mut s = c.prepare("INSERT INTO t(x) VALUES('n')")?;
s.execute([])?;
s.reset_status(StatementStatus::VmStep); // and the handler's calls: as without the wait?
```

`vtab_autocommit_waits_for_reader` and `vtab_returning_waits_for_reader` are case 1 without `BEGIN`: an `INSERT`, with and without `RETURNING`, into a table whose trigger inserts into the virtual table.

Kept as `checks/6-variant-hunt-4/repro/waiting-call-repeats-callbacks.sh`; it runs the six cases below of the check's probe.

## Expected (original SQLite)

The value of the original in each CI row (case, value):

```
checkpoint_pragma_events_waiting	busy=0 stmt=1 row=1 profile=1
steps_waiting_for_writer	1 steps_same=true progress_calls_same=true
authorizer_table_info_waiting	0 [Pragma { pragma_name: "table_info", pragma_value: Some("t") }]
vtab_commit_waits_for_reader	() [begin insert(5) sync commit] t=4 r=0
vtab_autocommit_waits_for_reader	() [begin insert(6) sync commit] t=3 r=1
vtab_returning_waits_for_reader	6 [begin insert(6) sync commit] t=3 r=1
```

## Actual (ox-sqlite)

```
checkpoint_pragma_events_waiting	busy=0 stmt=1 row=12 profile=1
steps_waiting_for_writer	1 steps_same=false progress_calls_same=false
authorizer_table_info_waiting	0 [Pragma { pragma_name: "table_info", pragma_value: Some("t") } | Pragma { pragma_name: "table_info", pragma_value: Some("t") } | Pragma { pragma_name: "table_info", pragma_value: Some("t") } | Pragma { pragma_name: "table_info", pragma_value: Some("t") } | Pragma { pragma_name: "table_info", pragma_value: Some("t") } | Pragma { pragma_name: "table_info", pragma_value: Some("t") } | Pragma { pragma_name: "table_info", pragma_value: Some("t") } | Pragma { pragma_name: "table_info", pragma_value: Some("t") } | Pragma { pragma_name: "table_info", pragma_value: Some("t") } | Pragma { pragma_name: "table_info", pragma_value: Some("t") } | Pragma { pragma_name: "table_info", pragma_value: Some("t") } | Pragma { pragma_name: "table_info", pragma_value: Some("t") }]
vtab_commit_waits_for_reader	() [begin insert(5) sync sync sync sync sync sync sync sync sync sync sync sync commit] t=4 r=0
vtab_autocommit_waits_for_reader	() [begin insert(6) sync sync sync sync sync sync sync sync sync sync sync sync commit] t=3 r=1
vtab_returning_waits_for_reader	6 [begin insert(6) sync sync sync sync sync sync sync sync sync sync sync sync commit] t=3 r=1
```

The statements themselves give the same results on both sides. The number of calls depends on how long the statement waits; here it was 12 for a wait of about 200 ms (for the progress handler the probe prints only that the number differs).

These cases of the probe are the same on both sides: `steps_waiting_for_reader`, `authorizer_select_waiting`, `authorizer_table_info_no_wait`, `checkpoint_pragma_events` (no wait), `vtab_autocommit_waits_for_writer`.

## Why a user would hit this

A program with several connections has a virtual table that writes its data out in `sync`: the work is done again and again while a reader is active. An authorizer or a trace that logs or counts what happens gets entries that depend on the waiting time, and a progress handler that allows a fixed number of calls uses them up faster.

## Suspected area

By the code: `Connection::retrying` in `crates/ox-rusqlite/src/lib.rs`. The library's busy handler never waits there: the call ends with `SQLITE_BUSY`, and after a pause the same call is made again. In SQLite the busy handler waits inside one call. What comes before the lock is therefore repeated:

- `vdbeCommit` (`src/vdbeaux.c`) calls `sqlite3VtabSync` before `sqlite3PagerExclusiveLock`, which waits.
- `sqlite3Pragma` (`src/pragma.c`) asks the authorizer before the schema is read.
- `PRAGMA wal_checkpoint` gives its row, with busy = 1, at each try (`BusyUse::Checkpoint` in `Statement::step_waiting`).
- A statement that is started again runs its first instructions again.

Related: #98 (closed) had the same cause for the STMT and PROFILE events and the counter of runs. Those are now told once (`stmt=1`, `profile=1` above); the calls in this report are not covered. #56 (closed) was about whole writes that ran again.
