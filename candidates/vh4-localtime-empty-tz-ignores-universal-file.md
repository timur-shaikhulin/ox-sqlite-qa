**Bug hunter:** OxHunter

**Likelihood:** Feature 2 × Data 1 × Defaults 1 = 2 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `65e28de150e5a37d24a1af91caa39c2d3428aa66`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: (1) Quotes: compared all four quoted lines with core.tsv by script; they are identical. (2) Harness: part.sh sets TZ to the empty string (not unset) and the same TZDIR for both engines. env_var returns Some(empty) for it, so read_zone gets an empty name, not None. The control tz_moments_colon_alone_file_Universal_is_india (TZ=:) is SAME, and so are tz_dense_leap_seconds_slim_UTC and tz_dense_leap_seconds_slim_Berlin, as the draft says. The India case shows that SQLite really reads the file Universal. (3) Explanation: in read_zone the empty name makes zone_file open the directory itself, which gives no file, and then `(None, None | Some(b"")) => zone::Zone::utc()`. Nothing maps the empty value to 'Universal'. From my knowledge of glibc, tzset_internal does exactly this mapping, and the CI output fits.

## Minimal reproduction

When `TZ` is set but empty, glibc reads the zone file `Universal`. ox-sqlite does not look for it and uses plain UTC. With the usual file there is no difference. With zone files that count leap seconds (the "right" files) ox-sqlite is 27 seconds away from SQLite. Run this once with the original's shell and once with ox-sqlite's (`SHELL_BIN` is the path of the shell). It needs `zic` and the files `tzdata.zi` and `leapseconds` in `/usr/share/zoneinfo` (Ubuntu: the packages `libc-bin` and `tzdata`).

```sh
DIR=$(mktemp -d)
zic -b slim -L /usr/share/zoneinfo/leapseconds -d "$DIR/right" /usr/share/zoneinfo/tzdata.zi
TZ= TZDIR="$DIR/right" "$SHELL_BIN" -batch :memory: "SELECT datetime('2024-01-15 12:00:00','localtime'), datetime('2024-01-15 12:00:00','utc');"
```

These steps are a short form of the check's probe and were not run by themselves. The outputs below are from the probe, which asks for 20 moments in one connection. Each pair of brackets is one moment: `localtime`, then `utc`.

Kept as `checks/6-variant-hunt-4/repro/localtime-empty-tz-ignores-universal-file.sh`; it runs the cases `tz_moments_empty_tz_file_Universal_has_leap_seconds` and `tz_moments_empty_tz_file_Universal_is_india` of the check's probe.

## Expected (original SQLite)

```
tz_moments_empty_tz_file_Universal_has_leap_seconds	[1950-07-01 11:59:38|07-01 12:00:22] [1964-12-31 23:59:38|01-01 00:00:22] [1970-01-01 00:00:00|01-01 00:00:00] [1972-07-01 23:59:60|07-01 00:00:00] [1999-07-03 09:46:18|07-03 09:47:02] [1999-12-31 23:59:38|01-01 00:00:22] [2016-12-31 23:59:33|01-01 00:00:25] [2016-12-31 23:59:34|01-01 00:00:26] [2020-01-01 11:59:33|01-01 12:00:27] [2024-01-15 11:59:33|01-15 12:00:27] [2024-03-28 22:29:33|03-28 22:30:27] [2024-03-31 01:29:33|03-31 01:30:27] [2024-07-03 09:46:13|07-03 09:47:07] [2024-10-26 23:29:33|10-26 23:30:27] [2024-10-27 01:29:33|10-27 01:30:27] [2030-06-30 23:59:33|07-01 00:00:27] [2037-07-01 11:59:33|07-01 12:00:27] [2037-12-01 11:59:33|12-01 12:00:27] [2037-12-31 23:59:32|01-01 00:00:26] [2050-07-01 11:59:38|07-01 12:00:22]
tz_moments_empty_tz_file_Universal_is_india	[1950-07-01 17:30:00|07-01 06:30:00] [1965-01-01 05:30:00|12-31 18:30:00] [1970-01-01 05:30:00|12-31 18:30:00] [1972-07-01 05:30:00|06-30 18:30:00] [1999-07-03 15:16:40|07-03 04:16:40] [2000-01-01 05:30:00|12-31 18:30:00] [2017-01-01 05:29:59|12-31 18:29:59] [2017-01-01 05:30:00|12-31 18:30:00] [2020-01-01 17:30:00|01-01 06:30:00] [2024-01-15 17:30:00|01-15 06:30:00] [2024-03-29 04:00:00|03-28 17:00:00] [2024-03-31 07:00:00|03-30 20:00:00] [2024-07-03 15:16:40|07-03 04:16:40] [2024-10-27 05:00:00|10-26 18:00:00] [2024-10-27 07:00:00|10-26 20:00:00] [2030-07-01 05:30:00|06-30 18:30:00] [2037-07-01 17:30:00|07-01 06:30:00] [2037-12-01 17:30:00|12-01 06:30:00] [2038-01-01 05:29:59|12-31 18:29:59] [2050-07-01 17:30:00|07-01 06:30:00]
```

## Actual (ox-sqlite)

```
tz_moments_empty_tz_file_Universal_has_leap_seconds	[1950-07-01 12:00:00|07-01 12:00:00] [1965-01-01 00:00:00|01-01 00:00:00] [1970-01-01 00:00:00|01-01 00:00:00] [1972-07-01 00:00:00|07-01 00:00:00] [1999-07-03 09:46:40|07-03 09:46:40] [2000-01-01 00:00:00|01-01 00:00:00] [2016-12-31 23:59:59|12-31 23:59:59] [2017-01-01 00:00:00|01-01 00:00:00] [2020-01-01 12:00:00|01-01 12:00:00] [2024-01-15 12:00:00|01-15 12:00:00] [2024-03-28 22:30:00|03-28 22:30:00] [2024-03-31 01:30:00|03-31 01:30:00] [2024-07-03 09:46:40|07-03 09:46:40] [2024-10-26 23:30:00|10-26 23:30:00] [2024-10-27 01:30:00|10-27 01:30:00] [2030-07-01 00:00:00|07-01 00:00:00] [2037-07-01 12:00:00|07-01 12:00:00] [2037-12-01 12:00:00|12-01 12:00:00] [2037-12-31 23:59:59|12-31 23:59:59] [2050-07-01 12:00:00|07-01 12:00:00]
tz_moments_empty_tz_file_Universal_is_india	[1950-07-01 12:00:00|07-01 12:00:00] [1965-01-01 00:00:00|01-01 00:00:00] [1970-01-01 00:00:00|01-01 00:00:00] [1972-07-01 00:00:00|07-01 00:00:00] [1999-07-03 09:46:40|07-03 09:46:40] [2000-01-01 00:00:00|01-01 00:00:00] [2016-12-31 23:59:59|12-31 23:59:59] [2017-01-01 00:00:00|01-01 00:00:00] [2020-01-01 12:00:00|01-01 12:00:00] [2024-01-15 12:00:00|01-15 12:00:00] [2024-03-28 22:30:00|03-28 22:30:00] [2024-03-31 01:30:00|03-31 01:30:00] [2024-07-03 09:46:40|07-03 09:46:40] [2024-10-26 23:30:00|10-26 23:30:00] [2024-10-27 01:30:00|10-27 01:30:00] [2030-07-01 00:00:00|07-01 00:00:00] [2037-07-01 12:00:00|07-01 12:00:00] [2037-12-01 12:00:00|12-01 12:00:00] [2037-12-31 23:59:59|12-31 23:59:59] [2050-07-01 12:00:00|07-01 12:00:00]
```

The second case is made by hand to show the cause: the file `Universal` is a copy of Asia/Kolkata there. SQLite gives the time of India, ox-sqlite gives UTC.

With the same leap-second files and `TZ=UTC` or `TZ=Europe/Berlin` (`tz_dense_leap_seconds_slim_UTC`, `tz_dense_leap_seconds_slim_Berlin`), both engines give the same result. They also agree with `TZ=:` (only a colon), where neither reads the file.

This rule comes from the C library, not from SQLite. "Expected" is what the original does with glibc (Ubuntu 24.04).

## Why a user would hit this

Very rarely. An empty `TZ` is a known way to ask for UTC, but it matters only on a system whose zone files count leap seconds (`TZDIR` points to them, or they are the system's normal files). There ox-sqlite gives another result for `TZ=` than for `TZ=UTC`, and another one than SQLite.

## Suspected area

By the code, not run: `read_zone` in `crates/ox-sqlite/src/crt/posix.rs`. It looks for a file with the empty name, finds none, and uses `zone::Zone::utc()`. It has no step from an empty `TZ` to the name `Universal`.

Related, but not the same: #87 (the leap seconds of a zone file were ignored) is fixed. Here the file itself is not read.
