**Likelihood:** Feature 2 × Data 3 × Defaults 1 = 6, raised to medium: a wrong result on ordinary dates (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985`
**ox-sqlite commit:** `3678198d6f95468d56f765f6e82b975b8bd65e99`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: C-library-defined dates as the only cause, a posixrules file, flaky runs, and duplicate of the file-path report: the lost winter offset stands in every reading
**Bug hunter:** OxHunter

## Minimal reproduction

When `TZ` names a summer time but gives no dates for it (`CET-1CEST`), `localtime` and `utc` change nothing: the zone is taken for UTC, with no error. Even the winter offset is lost. Run this once with the original's shell and once with ox-sqlite's (`SHELL_BIN` is the path of the shell):

```sh
SQL="SELECT datetime('2024-01-15 12:00:00','localtime'), datetime('2024-07-03 09:46:40','localtime'), datetime('2024-01-15 12:00:00','utc'), datetime('2024-07-03 09:46:40','utc'), datetime('2024-03-20 12:00:00','localtime'), datetime('2024-10-29 12:00:00','localtime');"
TZ=CET-1CEST   "$SHELL_BIN" -batch :memory: "$SQL"  # tz_posix_no_rule_cet
TZ=NZST-12NZDT "$SHELL_BIN" -batch :memory: "$SQL"  # tz_posix_no_rule_nz
TZ=GMT0BST     "$SHELL_BIN" -batch :memory: "$SQL"  # tz_posix_no_rule_gb
TZ=AEST-10AEDT "$SHELL_BIN" -batch :memory: "$SQL"  # tz_posix_no_rule_au
```

With the dates (`CET-1CEST,M3.5.0,M10.5.0/3`) or without a summer time (`CET-1`), both engines give the same result.

When `TZ` does not give the dates of the summer time, they come from the C library. The original ran on Ubuntu 24.04, and its results fit the United States dates (second Sunday of March to first Sunday of November). Another C library may choose other dates, but the offset outside summer time is written in `TZ` itself: `CET-1CEST` in January is one hour ahead of UTC, and ox-sqlite gives zero.

Kept as `checks/6-variant-hunt-2/repro/localtime-tz-summer-time-without-dates-is-utc.sh`.

## Expected (original SQLite)

```
tz_posix_no_rule_cet	rc=0 2024-01-15 13:00:00|2024-07-03 11:46:40|2024-01-15 11:00:00|2024-07-03 07:46:40|2024-03-20 14:00:00|2024-10-29 14:00:00
tz_posix_no_rule_nz	rc=0 2024-01-16 00:00:00|2024-07-03 22:46:40|2024-01-15 00:00:00|2024-07-02 20:46:40|2024-03-21 01:00:00|2024-10-30 01:00:00
tz_posix_no_rule_gb	rc=0 2024-01-15 12:00:00|2024-07-03 10:46:40|2024-01-15 12:00:00|2024-07-03 08:46:40|2024-03-20 13:00:00|2024-10-29 13:00:00
tz_posix_no_rule_au	rc=0 2024-01-15 22:00:00|2024-07-03 20:46:40|2024-01-15 02:00:00|2024-07-02 22:46:40|2024-03-20 23:00:00|2024-10-29 23:00:00
```

## Actual (ox-sqlite)

```
tz_posix_no_rule_cet	rc=0 2024-01-15 12:00:00|2024-07-03 09:46:40|2024-01-15 12:00:00|2024-07-03 09:46:40|2024-03-20 12:00:00|2024-10-29 12:00:00
tz_posix_no_rule_nz	rc=0 2024-01-15 12:00:00|2024-07-03 09:46:40|2024-01-15 12:00:00|2024-07-03 09:46:40|2024-03-20 12:00:00|2024-10-29 12:00:00
tz_posix_no_rule_gb	rc=0 2024-01-15 12:00:00|2024-07-03 09:46:40|2024-01-15 12:00:00|2024-07-03 09:46:40|2024-03-20 12:00:00|2024-10-29 12:00:00
tz_posix_no_rule_au	rc=0 2024-01-15 12:00:00|2024-07-03 09:46:40|2024-01-15 12:00:00|2024-07-03 09:46:40|2024-03-20 12:00:00|2024-10-29 12:00:00
```

## Why a user would hit this

This short form is old, but it can still be found in the settings of servers and embedded systems. There, every local time that ox-sqlite computes or stores is silently wrong, by up to 13 hours for New Zealand.

## Suspected area

`time_zone` in `crates/ox-sqlite/src/crt/posix.rs`. `TimeZone::posix` of the jiff crate refuses a summer time without dates (`FoundDstNoRule` in jiff-core's `parse_posix_dst`), and `time_zone` then uses `TimeZone::UTC`.
