**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 2 × Defaults 3 = 6 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `91e53cd63e171252e3e6eca67a18c431f4cf43b2`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed (it asked whether the times are only noise, compared the quoted lines with the CI output, checked the size of the script, looked for a documented limit, compared with #131 and read the code; it did not run anything again. The bug stood)

## Minimal reproduction

One call of `execute_batch` with a script of 20,000 short INSERTs in one transaction. The table's name contains the word "trigger". This is what is left of #131.

`rusqlite` is rusqlite 0.44.0 over SQLite 3.55.0 for the expected output and `ox-rusqlite` (under the same name) for the actual one. This is an excerpt of the probe:

```rust
c.execute_batch("CREATE TABLE log(x); CREATE TABLE trigger_log(x)")?;
let one = "INSERT INTO trigger_log VALUES('a');";
let script = format!("BEGIN;{}COMMIT;", one.repeat(20_000));
// timed, the best of three runs:
c.execute_batch(&script)?;
```

The script has 0.72 MB. The database is a new file.

Kept as `checks/6-variant-hunt-5/repro/script-trigger-in-name-slow.sh`; it runs the case `time_script_trigger_in_name` of the check's probe.

## Expected (original SQLite)

CI prints one line for the case; here it is split into the time of the original and that of ox-sqlite. Each time is the least of three processes, each with the best of three runs:

```
time_script_trigger_in_name	163267 us
```

## Actual (ox-sqlite)

```
time_script_trigger_in_name	600606 us (36 tenths of the original)
```

A second CI run of the same case (first the original, then ox-sqlite):

```
time_script_trigger_in_name	196670 us	1510963 us (76 tenths of the original)
```

The check calls it a difference when ox-sqlite takes more than three times as long as the original and at least 20 ms more. The ratio changes much from run to run: about 3.7 in the first, about 7.7 in the second. In #131 the ratio of the same code was between 3.5 and 7.8, depending on the runner. So a single run below 3 does not mean that it is fixed.

The same script with the table `log` (`time_script_plain`) is not among the cases that differ. Neither are scripts with "virtual", "pragma" or the signs `: @ $ #` inside a quoted text, or with a comment after each statement.

## Why a user would hit this

A program loads a dump or a large migration by giving the whole file to `execute_batch`, and a table is called `trigger_log`, `triggers` or the like. Scripts of a few hundred statements are not affected in a way anyone would notice.

The README says only that the engine is slower than SQLite's C. #131 was treated as a bug and fixed, so this is not taken as part of that.

## Suspected area

By the code, not measured separately: `statement_end` in `crates/ox-rusqlite/src/lib.rs`. Since the fix of #131, `Connection::first_part` gives the library only the first statement of a long script, so that the rest is not copied for each statement. `statement_end` finds where that statement ends. It gives up (`None`) at the letters "trigger" or "virtual" outside quotes, wherever they are, also inside a longer name, and at `$`, `@`, `#` or `:` outside quotes. Then the whole rest of the script is given to the library and copied, as before the fix. The time of that grows with the square of the script's length. CI measured only a name with "trigger"; the word "virtual" and the signs outside quotes are read in the code.

Related: #131 (closed) is the same slowdown for every script. It was fixed in 0.2.19 for statements without these words and signs.
