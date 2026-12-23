**Bug hunter:** OxHunter

**Likelihood:** Feature 2 × Data 2 × Defaults 1 = 4 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `912a632cc47c3c379fe92952572aba822dbad1af`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Undefined behaviour (it comes from glibc and a leap-second zone file, stated in the draft), CI rows (27 s in 2024, 22 s in 1950 and 2100), zone_file code using jiff's TZif reader, duplicates.

## Minimal reproduction

A time zone file can hold a table of leap seconds (the "right" zones). SQLite (through glibc) applies it, ox-sqlite does not. Run this in bash, once with the original's shell and once with ox-sqlite's (`SHELL_BIN` is the path of the shell). It needs `zic` and the files `tzdata.zi` and `leapseconds` in `/usr/share/zoneinfo` (Ubuntu: the packages `libc-bin` and `tzdata`).

```bash
SQL="SELECT "
for t in '2024-01-15 12:00:00' '2024-07-03 09:46:40' '2024-03-20 12:00:00' '2024-10-29 12:00:00' \
  '2024-03-31 00:59:59' '2024-03-31 01:00:00' '2024-10-27 00:59:59' '2024-10-27 01:00:00' \
  '2024-12-31 23:30:00' '2023-12-31 23:30:00' '1950-07-01 12:00:00' '2100-07-01 12:00:00'; do
  SQL+="strftime('%m-%d %H:%M:%S','$t','localtime'), "
done
SQL+="strftime('%m-%d %H:%M:%S','2024-01-15 12:00:00','utc'), strftime('%m-%d %H:%M:%S','2024-07-03 09:46:40','utc');"

DIR=$(mktemp -d)
zic -L /usr/share/zoneinfo/leapseconds -d "$DIR/right" /usr/share/zoneinfo/tzdata.zi

TZ=":$DIR/right/Europe/Berlin" "$SHELL_BIN" -batch :memory: "$SQL"  # tz_file_leap_seconds
TZ=":$DIR/right/UTC"           "$SHELL_BIN" -batch :memory: "$SQL"  # tz_file_leap_seconds_utc
```

Kept as `checks/6-variant-hunt-3/repro/localtime-ignores-leap-seconds-of-zone-file.sh`; it runs the cases `tz_file_leap_seconds`, `tz_file_leap_seconds_utc` of the check's probe.

## Expected (original SQLite)

```
tz_file_leap_seconds	rc=0 01-15 12:59:33|07-03 11:46:13|03-20 12:59:33|10-29 12:59:33|03-31 01:59:32|03-31 01:59:33|10-27 02:59:32|10-27 02:59:33|01-01 00:29:33|01-01 00:29:33|07-01 13:59:38|07-01 13:59:38|01-15 11:00:27|07-03 07:47:07
tz_file_leap_seconds_utc	rc=0 01-15 11:59:33|07-03 09:46:13|03-20 11:59:33|10-29 11:59:33|03-31 00:59:32|03-31 00:59:33|10-27 00:59:32|10-27 00:59:33|12-31 23:29:33|12-31 23:29:33|07-01 11:59:38|07-01 11:59:38|01-15 12:00:27|07-03 09:47:07
```

## Actual (ox-sqlite)

```
tz_file_leap_seconds	rc=0 01-15 13:00:00|07-03 11:46:40|03-20 13:00:00|10-29 13:00:00|03-31 01:59:59|03-31 02:00:00|10-27 02:59:59|10-27 03:00:00|01-01 00:30:00|01-01 00:30:00|07-01 14:00:00|07-01 14:00:00|01-15 11:00:00|07-03 07:46:40
tz_file_leap_seconds_utc	rc=0 01-15 12:00:00|07-03 09:46:40|03-20 12:00:00|10-29 12:00:00|03-31 00:59:59|03-31 01:00:00|10-27 00:59:59|10-27 01:00:00|12-31 23:30:00|12-31 23:30:00|07-01 12:00:00|07-01 12:00:00|01-15 12:00:00|07-03 09:46:40
```

In 2024 the difference is 27 seconds, in both directions (`localtime` and `utc`).

These files are meant for a system clock that counts leap seconds. On such a system SQLite's `localtime` is the right local time, and ox-sqlite's is 27 seconds ahead. On a normal clock, SQLite's result is 27 seconds behind the wall clock. ox-sqlite does not give the plain Berlin time either: the changes in the file are counted with leap seconds too, so at `2024-03-31 01:00:00`, when summer time starts, it still gives winter time (`03-31 02:00:00`; with the normal zone file both engines give `03-31 03:00:00`).

## Why a user would hit this

Rarely: `TZ=right/Europe/Berlin`, or an `/etc/localtime` that points to such a file. Some Linux distributions ship these files in `/usr/share/zoneinfo/right/`. A program that moves from SQLite to ox-sqlite there gets times that do not fit the ones it stored before.

## Suspected area

By the code, not run: `zone_file` in `crates/ox-sqlite/src/crt/posix.rs` reads the file with jiff's `TimeZone::tzif`. `parse_leap_seconds` in jiff-core's `tz/tzif/parser.rs` says that "Jiff ignores leap seconds" and only checks that the bytes are there.
