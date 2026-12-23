**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 3 = 9 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `912a632cc47c3c379fe92952572aba822dbad1af`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Probe bodies for backup, blob and busy_timeout, code of with_own and the paths that do not use it, controls pragma_busy_timeout_denied and own_transaction_hidden (SAME), duplicates #27, #30, #32, #40.

## Minimal reproduction

A program sets an authorizer or a trace on its connection, and then makes a backup, closes a blob it has written, or uses `PRAGMA busy_timeout`. ox-rusqlite runs extra SQL of its own on that connection, and the callbacks get it too. `rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
// 1. backup_source_denies_pragma: the source's authorizer denies every PRAGMA
from.authorizer(Some(|a: AuthContext<'_>| {
    if format!("{:?}", a.action).starts_with("Pragma") { Authorization::Deny } else { Authorization::Allow }
}))?;
let b = Backup::new(&from, &mut to)?;
b.step(1);
b.step(-1);

// 2. backup_trace: the same steps, with trace_v2 (STMT and PROFILE) on both connections

// 3. blob_trace_second_connection, blob_authorizer_second_connection:
//    b has a trace or an authorizer; a second connection of the file is open
let mut blob = b.blob_open("main", "t", "x", 1, false)?;
blob.write_at(b"Z", 0)?;
blob.close()?;

// 4. pragma_busy_timeout_trace, pragma_busy_timeout_authorizer: one connection
c.execute_batch("PRAGMA busy_timeout=1234")?;
c.query_row("PRAGMA busy_timeout", [], |r| r.get::<_, i64>(0))?;
```

Kept as `checks/6-variant-hunt-3/repro/own-statements-reach-callbacks.sh`; it runs the six cases below of the check's probe.

## Expected (original SQLite)

The value of the original in each CI row (case, value). In case 1, each step shows its result and `remaining/pagecount`, then what the authorizer was asked, then the rows of the copy:

```
backup_source_denies_pragma	More:1/2 Done:0/2 source_asked=[] "1a,2b,3c"
backup_trace	source=[] destination=[]
blob_trace_second_connection	open=[] write=() [] close=() [] "1Z,2b,3c"
blob_authorizer_second_connection	open=[] write=() [] close=() [] "1Z,2b,3c"
pragma_busy_timeout_trace	() [stmt PRAGMA busy_timeout=1234 | profile] 1234 [stmt PRAGMA busy_timeout | profile]
pragma_busy_timeout_authorizer	() [Pragma { pragma_name: "busy_timeout", pragma_value: Some("1234") }] 1234 [Pragma { pragma_name: "busy_timeout", pragma_value: None }]
```

## Actual (ox-sqlite)

```
backup_source_denies_pragma	err(AuthorizationForStatementDenied,23):0/0 err(AuthorizationForStatementDenied,23):0/0 source_asked=[Pragma { pragma_name: "page_count", pragma_value: None }] err(Unknown,1)
backup_trace	source=[stmt PRAGMA "main".page_count | stmt PRAGMA "main".data_version | profile | stmt PRAGMA "main".page_count | profile | profile | stmt PRAGMA "main".page_count | stmt PRAGMA "main".data_version | profile | profile] destination=[]
blob_trace_second_connection	open=[] write=() [] close=() [stmt BEGIN DEFERRED | profile | stmt COMMIT | profile] "1Z,2b,3c"
blob_authorizer_second_connection	open=[] write=() [] close=() [Transaction { operation: Unknown } | Transaction { operation: Begin }] "1Z,2b,3c"
pragma_busy_timeout_trace	() [stmt PRAGMA busy_timeout | profile | stmt PRAGMA busy_timeout=1234 | profile | stmt PRAGMA busy_timeout=1234 | stmt PRAGMA busy_timeout | profile | profile] 1234 [stmt PRAGMA busy_timeout | profile | stmt PRAGMA busy_timeout | profile | stmt PRAGMA busy_timeout | stmt PRAGMA busy_timeout | profile | profile]
pragma_busy_timeout_authorizer	() [Pragma { pragma_name: "busy_timeout", pragma_value: Some("1234") } | Pragma { pragma_name: "busy_timeout", pragma_value: Some("1234") } | Pragma { pragma_name: "busy_timeout", pragma_value: None } | Pragma { pragma_name: "busy_timeout", pragma_value: Some("1234") } | Pragma { pragma_name: "busy_timeout", pragma_value: None }] 1234 [Pragma { pragma_name: "busy_timeout", pragma_value: None } | Pragma { pragma_name: "busy_timeout", pragma_value: None } | Pragma { pragma_name: "busy_timeout", pragma_value: None } | Pragma { pragma_name: "busy_timeout", pragma_value: None } | Pragma { pragma_name: "busy_timeout", pragma_value: None }]
```

- Case 1: the backup fails and copies nothing.
- The other cases: the operation itself gives the same result; only the trace and the authorizer get more calls, for SQL that the program never wrote.

## Why a user would hit this

An authorizer that denies PRAGMAs is a way to limit SQL from other people. If the program makes its backup from the same connection, the backup fails here and works in rusqlite. A program that logs its SQL with `trace_v2`, or counts it, sees statements that are not its own.

## Suspected area

By the code: `crates/ox-rusqlite/src/lib.rs` has a mark for its own statements (`Connection::with_own`), and the trace and authorizer callbacks skip what runs under it. These places do not use it:

- `Backup::look` and `look_reading`: they run `PRAGMA page_count` and `PRAGMA data_version` on the source in each step. SQLite's `sqlite3_backup_step` runs no SQL.
- `Blob::close_`: with a second connection in the instance, it runs `BEGIN DEFERRED` and `COMMIT` around the close. rusqlite only calls `sqlite3_blob_close`.
- `Connection::showing_timeout` and `library_timeout`: they run `PRAGMA busy_timeout` to read the timeout, and the program's own PRAGMA is prepared and run again.
