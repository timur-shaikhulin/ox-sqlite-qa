**Likelihood:** Feature 2 × Data 3 × Defaults 2 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985`
**ox-sqlite commit:** `3678198d6f95468d56f765f6e82b975b8bd65e99`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: zone file missing or unreadable, flaky runs, documented limit, duplicate, and wrong cause (read time_zone and jiff 0.2.46): none holds
**Bug hunter:** OxHunter

## Minimal reproduction

When `TZ` holds the path of a time zone file, `localtime` and `utc` change nothing: the zone is taken for UTC, with no error. Run this once with the original's shell and once with ox-sqlite's (`SHELL_BIN` is the path of the shell; needs `/usr/share/zoneinfo`):

```sh
SQL="SELECT datetime('2024-01-15 12:00:00','localtime'), datetime('2024-07-03 09:46:40','localtime'), datetime('2024-01-15 12:00:00','utc'), datetime('2024-07-03 09:46:40','utc'), datetime('2024-03-20 12:00:00','localtime'), datetime('2024-10-29 12:00:00','localtime');"
DIR=$(mktemp -d)
cp -L /usr/share/zoneinfo/Europe/Berlin "$DIR/localtime"
TZ=/usr/share/zoneinfo/Europe/Berlin  "$SHELL_BIN" -batch :memory: "$SQL"  # tz_path
TZ=:/usr/share/zoneinfo/Europe/Berlin "$SHELL_BIN" -batch :memory: "$SQL"  # tz_colon_path
TZ=":$DIR/localtime"                  "$SHELL_BIN" -batch :memory: "$SQL"  # tz_colon_path_outside_zoneinfo
```

With the name instead of the path (`TZ=Europe/Berlin` or `TZ=:Europe/Berlin`), both engines give the same, correct result.

Kept as `checks/6-variant-hunt-2/repro/localtime-tz-file-path-is-utc.sh`.

## Expected (original SQLite)

```
tz_path	rc=0 2024-01-15 13:00:00|2024-07-03 11:46:40|2024-01-15 11:00:00|2024-07-03 07:46:40|2024-03-20 13:00:00|2024-10-29 13:00:00
tz_colon_path	rc=0 2024-01-15 13:00:00|2024-07-03 11:46:40|2024-01-15 11:00:00|2024-07-03 07:46:40|2024-03-20 13:00:00|2024-10-29 13:00:00
tz_colon_path_outside_zoneinfo	rc=0 2024-01-15 13:00:00|2024-07-03 11:46:40|2024-01-15 11:00:00|2024-07-03 07:46:40|2024-03-20 13:00:00|2024-10-29 13:00:00
```

## Actual (ox-sqlite)

```
tz_path	rc=0 2024-01-15 12:00:00|2024-07-03 09:46:40|2024-01-15 12:00:00|2024-07-03 09:46:40|2024-03-20 12:00:00|2024-10-29 12:00:00
tz_colon_path	rc=0 2024-01-15 12:00:00|2024-07-03 09:46:40|2024-01-15 12:00:00|2024-07-03 09:46:40|2024-03-20 12:00:00|2024-10-29 12:00:00
tz_colon_path_outside_zoneinfo	rc=0 2024-01-15 12:00:00|2024-07-03 09:46:40|2024-01-15 12:00:00|2024-07-03 09:46:40|2024-03-20 12:00:00|2024-10-29 12:00:00
```

## Why a user would hit this

The C library accepts a file path in `TZ`, with or without the colon, and some servers and containers set it that way (`TZ=:/etc/localtime` has the same form as the third case). There, every local time that ox-sqlite computes or stores is silently wrong by the zone's offset.

## Suspected area

`time_zone` in `crates/ox-sqlite/src/crt/posix.rs`. It removes the colon, then tries the value as a zone name (`TimeZone::get`) and as a POSIX rule (`TimeZone::posix`). It never tries it as a file, and when both fail it uses `TimeZone::UTC`.
