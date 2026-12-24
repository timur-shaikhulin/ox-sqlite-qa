**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 2 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed (it compared the quoted lines with the CI output, looked for mistakes in the probe, asked whether SQLite defines this behaviour, looked for a documented limit and an older issue for the same thing, and read the code; it did not run anything again. The bug stood)

## Minimal reproduction

The calls of the `session` module treat an interrupt the wrong way round:

1. `interrupt()` comes while the connection does nothing. SQLite forgets it when the next statement starts. In ox-rusqlite the next `apply`, `changeset`, `patchset` or `diff` fails with `OperationInterrupted`, if it has enough work to do (3000 changes in the cases).
2. `interrupt()` comes while `changeset`, `patchset` or `diff` waits for a lock. SQLite ends the call with `OperationInterrupted`. In ox-rusqlite the call goes on and succeeds.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one.

```rust
// idle_interrupt_apply. `cs` is a changeset of 3000 inserts into t
let c = Connection::open("a.db")?; // t(id INTEGER PRIMARY KEY, x) with 3 rows
let handle = c.get_interrupt_handle();
handle.interrupt();                // nothing runs
c.apply(&cs, None::<fn(&str) -> bool>, |_, _| ConflictAction::SQLITE_CHANGESET_ABORT)?;

// interrupt_changeset. `s` is a session on `w` with 3 changes,
// another connection of the file is in BEGIN EXCLUSIVE
w.busy_handler(Some(move |n: i32| {
    if n == 0 {
        handle.interrupt();
        holder.execute_batch("ROLLBACK").unwrap(); // the lock is free now
    }
    n < 9
}))?;
s.changeset()?; // OperationInterrupted?
```

This is a short form of the check's probe and was not run by itself. The outputs below are from the probe.

The cases `idle_interrupt_changeset`, `idle_interrupt_patchset` and `idle_interrupt_diff` do the same as the first with 3000 changes, `interrupt_patchset` and `interrupt_diff` the same as the second (for `diff` there are 2 changes, not 3).

Kept as `checks/6-variant-hunt-5/repro/session-calls-interrupt.sh`; it runs the case `idle_interrupt_apply` and the six others named here of the check's probe.

## Expected (original SQLite)

`idle_interrupt_`: the result of the call (a number is the count of changes; `diff` shows its own result and then that of `changeset`). `next` is a query made afterwards; it gives two for each row of `t`.

```
idle_interrupt_apply	ok next=6006
idle_interrupt_changeset	3000 next=6006
idle_interrupt_patchset	3000 next=6006
idle_interrupt_diff	ok 3000 next=6
```

`interrupt_`: the result of the call, in brackets the call of the busy handler, and `then` is the same call made again. For `diff` the value is `Session::is_empty` after it.

```
interrupt_changeset	err(OperationInterrupted,9) [0 released=ok] then=err(OperationInterrupted,9) autocommit=true rows=(4, 5) ok
interrupt_patchset	err(OperationInterrupted,9) [0 released=ok] then=err(OperationInterrupted,9) autocommit=true rows=(4, 5) ok
interrupt_diff	err(OperationInterrupted,9) [0 released=ok] then=false autocommit=true rows=(3, 3) ok
```

## Actual (ox-sqlite)

```
idle_interrupt_apply	err(OperationInterrupted,9) next=6
idle_interrupt_changeset	err(OperationInterrupted,9) next=6006
idle_interrupt_patchset	err(OperationInterrupted,9) next=6006
idle_interrupt_diff	err(OperationInterrupted,9) err(OperationInterrupted,9) next=6
```

```
interrupt_changeset	3 [0 released=ok] then=3 autocommit=true rows=(4, 5) ok
interrupt_patchset	3 [0 released=ok] then=3 autocommit=true rows=(4, 5) ok
interrupt_diff	false [0 released=ok] then=false autocommit=true rows=(3, 3) ok
```

In `idle_interrupt_apply` nothing is applied: `t` still has its 3 rows. In `idle_interrupt_diff` the second error is that of `changeset` on the session whose `diff` has just failed; it may only be a consequence of the first and is not counted as a separate fault.

The second part contradicts `docs/ox-rusqlite.md`, "Differences from rusqlite", on calls that wait for a lock: "Its result is the same". The documentation of `get_interrupt_handle` in the crate says "one that starts when no other runs is not stopped", of statements; the first part breaks that for the statements of these calls.

## Why a user would hit this

A program that synchronizes databases with changesets has a Cancel button or a timer that calls `interrupt()`. It comes a little late, when the query it was meant for has ended. The next changeset is then refused, although nobody cancelled it. In the other direction, a cancel during a wait has no effect.

## Suspected area

By the code, not run: `crates/ox-rusqlite/src/lib.rs`. An interrupt handle only sets the flag `Interrupt::raised`. `Interrupt::give` hands it to the library, which drops it if nothing runs. `Statement::step_in`, `step_write` and `prepare_part` call `give` before they start. `Connection::reading` (used by `changeset`, `patchset` and `diff`) and `Connection::apply` do not.

- Idle: the flag is still set when the call runs. The progress handler (`sync_progress`, every 500 steps) then finds it and stops the statement. So it takes a call with enough steps; the cases have 3000 changes. `reading` and `apply` hold the interrupt back while a transaction of their own is open, so `give` does not clear the flag there. It can then stop a second session call too, which would explain the second error of `idle_interrupt_diff`.
- Waiting: `reading` waits with a statement of its own, for which the progress handler does not look at the flag. The session's call after it is not told. With the 2 or 3 changes of the cases it ends before the progress handler is called. A longer one may be stopped; that was not tested.

`apply` interrupted while it waits (`interrupt_apply`), and `Backup` and `restore` after an idle interrupt (`idle_interrupt_backup`, `idle_interrupt_restore`), are not among the cases that differ.

Related, but not the same:

- #58 (closed) was the first part for queries. Its fix does not cover the session calls.
- #141 (closed) made these calls wait for a lock at all; the interrupt during that wait was not part of it.
- #57, #90, #91 and #123 (closed) are other places where an interrupt was lost or came too late, none in the session module.
