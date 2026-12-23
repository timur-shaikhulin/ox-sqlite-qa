**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 2 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `912a632cc47c3c379fe92952572aba822dbad1af`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Timing nondeterminism (the probe reports only one_stmt/one_profile/one_run booleans, no FLAKY), the retrying code, no-wait and reader controls (SAME), duplicates #40 and #56.

## Minimal reproduction

One connection holds a lock for 300 ms. Another connection of the same process runs one statement, which waits for the lock and then succeeds. `rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
// a and b are connections of one file with the table t
b.busy_timeout(Duration::from_millis(10_000))?;
b.trace_v2(
    TraceEventCodes::SQLITE_TRACE_STMT | TraceEventCodes::SQLITE_TRACE_PROFILE,
    Some(log_the_event),
)?;
a.execute_batch("BEGIN IMMEDIATE")?;
// (a thread runs COMMIT on a after 300 ms)
b.execute_batch("INSERT INTO t(x) VALUES('n')")?;
// is there exactly one STMT event, and exactly one PROFILE event?

// status_run_waiting_insert: the same wait, without a trace
let mut s = b.prepare("INSERT INTO t(x) VALUES('n')")?;
s.execute([])?;
s.get_status(StatementStatus::Run) == 1
```

The case `trace_waiting_select` runs `SELECT count(*) FROM t` while the other connection is in `BEGIN EXCLUSIVE`; `trace_waiting_begin_immediate` runs `BEGIN IMMEDIATE`.

Kept as `checks/6-variant-hunt-3/repro/waiting-statement-traced-again.sh`; it runs the four cases below of the check's probe.

## Expected (original SQLite)

The value of the original in each CI row (case, value):

```
trace_waiting_select	() one_stmt=true one_profile=true
trace_waiting_begin_immediate	() one_stmt=true one_profile=true
trace_waiting_insert	() one_stmt=true one_profile=true
status_run_waiting_insert	1 one_run=true
```

## Actual (ox-sqlite)

```
trace_waiting_select	() one_stmt=false one_profile=false
trace_waiting_begin_immediate	() one_stmt=false one_profile=false
trace_waiting_insert	() one_stmt=false one_profile=false
status_run_waiting_insert	1 one_run=false
```

The probe does not print the number of events, because it depends on the timing. The statement itself gives the same result on both sides. A control case, where the insert has to wait at its commit for a reader (`trace_waiting_insert_for_reader`), is the same on both sides: one event of each kind.

## Why a user would hit this

A program with several connections logs its SQL, or measures it with the PROFILE event to find slow statements. When a statement has to wait for a lock, SQLite reports it once. Here the log and the counts depend on how long it waited.

## Suspected area

By the code: `Connection::retrying` in `crates/ox-rusqlite/src/lib.rs`. The library's busy handler there never waits: the step ends with `SQLITE_BUSY`, and after a pause `sqlite3_step` is called again. Each such call starts the statement from its beginning, and `OP_Init` (`src/vdbe.c`) then gives the STMT event and adds one to `SQLITE_STMTSTATUS_RUN`; `sqlite3Step` (`src/vdbeapi.c`) gives the PROFILE event at the end of each. In SQLite the busy handler waits inside one step.

Related, but not the same: #56 (closed) was about a write that waits for a reader at its commit and was run again with its functions and hooks. That case now gives the same on both sides (the control above). What is left is the wait at the start of a statement, where no row has been changed yet.
