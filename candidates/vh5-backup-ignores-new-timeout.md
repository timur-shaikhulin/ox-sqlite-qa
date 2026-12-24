**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 3 × Defaults 2 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: a second reviewer compared every line below with the CI results, checked in SQLite's and ox-rusqlite's code when the busy handler is asked again, ruled out timing noise (both runs agree), and compared the case with #30 and #137. The bug stood.

## Minimal reproduction

A backup step is refused because the database is locked. The program then sets a longer busy timeout and tries again. SQLite waits for the new timeout. ox-rusqlite does not wait for it: the next step is refused too early, by the code at once. The database uses the default rollback journal.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
// a.db and s.db have the table t; holder reads a.db in a transaction all the time
let mut c = Connection::open("a.db")?;
let src = Connection::open("s.db")?;
// (the probe has a busy handler here, which says no at its fourth call)
Backup::new(&src, &mut c)?.step(-1)?;             // Busy
c.busy_timeout(Duration::ZERO)?;
Backup::new(&src, &mut c)?.step(-1)?;             // Busy, at once

c.busy_timeout(Duration::from_millis(300))?;
let start = Instant::now();
Backup::new(&src, &mut c)?.step(-1)?;             // Busy, after 300 ms?
println!("{:?}", start.elapsed());
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

The other cases:

| Case | What it runs |
| --- | --- |
| `refused_restore` | `c.restore("main", "s.db", None)` in place of the backup |
| `refused_backup_source` | a backup from `a.db` to a database in memory; the holder is in `BEGIN EXCLUSIVE` |
| `..._attached` | the same, the holder has `a.db` attached |

Kept as `checks/6-variant-hunt-5/repro/backup-ignores-new-timeout.sh`; it runs the case `refused_backup_destination` and the five others of the check's probe.

## Expected (original SQLite)

Each line is a case and its value: the first result, the calls of the busy handler, the result with a timeout of 0 (`at_once`) and of 300 ms (`timed`). `waited=true` means that the call with 300 ms took between 250 ms and 6 s. `then` is the result once the lock is free.

```
refused_backup_destination	Busy [0 1 2 3] at_once=Busy timed=Busy waited=true then=Done autocommit=true rows=(5, 5) ok
refused_backup_destination_attached	Busy [0 1 2 3] at_once=Busy timed=Busy waited=true then=Done autocommit=true rows=(5, 5) ok
refused_restore	err(DatabaseBusy,5) [0 1 2 3] at_once=err(DatabaseBusy,5) timed=err(DatabaseBusy,5) waited=true then=ok autocommit=true rows=(5, 5) ok
refused_restore_attached	err(DatabaseBusy,5) [0 1 2 3] at_once=err(DatabaseBusy,5) timed=err(DatabaseBusy,5) waited=true then=ok autocommit=true rows=(5, 5) ok
refused_backup_source	Busy [0 1 2 3] at_once=Busy timed=Busy waited=true then=Done autocommit=true rows=(3, 3) ok
refused_backup_source_attached	Busy [0 1 2 3] at_once=Busy timed=Busy waited=true then=Done autocommit=true rows=(3, 3) ok
```

## Actual (ox-sqlite)

```
refused_backup_destination	Busy [0 1 2 3] at_once=Busy timed=Busy waited=false then=Done autocommit=true rows=(5, 5) ok
refused_backup_destination_attached	Busy [0 1 2 3] at_once=Busy timed=Busy waited=false then=Done autocommit=true rows=(5, 5) ok
refused_restore	err(DatabaseBusy,5) [0 1 2 3] at_once=err(DatabaseBusy,5) timed=err(DatabaseBusy,5) waited=false then=ok autocommit=true rows=(5, 5) ok
refused_restore_attached	err(DatabaseBusy,5) [0 1 2 3] at_once=err(DatabaseBusy,5) timed=err(DatabaseBusy,5) waited=false then=ok autocommit=true rows=(5, 5) ok
refused_backup_source	Busy [0 1 2 3] at_once=Busy timed=Busy waited=false then=Done autocommit=true rows=(3, 3) ok
refused_backup_source_attached	Busy [0 1 2 3] at_once=Busy timed=Busy waited=false then=Done autocommit=true rows=(3, 3) ok
```

CI shows `waited=false` for the call with the new timeout of 300 ms: it did not take between 250 ms and 6 s, and SQLite's did. The results show only true or false, not the time. By the code it does not wait for the timeout at all (`restore` pauses for 100 ms between its tries, as in rusqlite).

Without a new timeout both sides are the same (`backup_source_calls`, `backup_destination_calls`): after a refusal the next steps are refused at once, in SQLite too. It is the call of `busy_timeout` that makes SQLite wait again. Other calls with the same steps, such as `cache_flush`, `BEGIN EXCLUSIVE` and `VACUUM INTO`, gave the same result on both sides.

## Why a user would hit this

A program makes a backup with a short timeout, so that it does not block. If the database is busy, it sets a long timeout and tries once more. With ox-rusqlite the second try does not wait for the new timeout, and there is no backup.

## Suspected area

By the code, not run: `Connection::busy_timeout` and `Connection::attempt` in `crates/ox-rusqlite/src/lib.rs`. After the library's busy handler has said no, SQLite does not ask it again (`nBusy` is -1, `sqlite3InvokeBusyHandler` in `src/main.c`) until a statement is prepared or run, or a handler or timeout is set. `sqlite3_backup_step` does neither. In ox-rusqlite `busy_timeout` only stores the new value and does not tell the library, so the library does not ask at the next step, and the connection takes that for a refusal without a wait. For the destination this is in `Connection::attempt`; for the source it is `Backup::count_pages` (a `backup_step` of 0 pages), called through `Connection::retrying`. `busy_handler` is written in the same way; the probe does not test it. `cache_flush` sets the library's handler anew before each try, with a comment that gives this reason; the backup does not.

Related, but not the same: #30 (closed) was that a backup never waited, and #137 (closed) the same for `cache_flush`.
