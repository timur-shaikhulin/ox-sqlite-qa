**Bug hunter:** OxHunter

**Likelihood:** Feature 2 × Data 1 × Defaults 1 = 2 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `912a632cc47c3c379fe92952572aba822dbad1af`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: it is a duplicate of #53 or #55, or left to the C library, or the files are broken; normal, version 1 and empty-footer files are the same on both sides.

## Minimal reproduction

A time zone file ends with a footer, a `TZ` rule for the times after the last change in the file. When ox-sqlite does not like the footer, it drops the whole file and uses UTC, with no error. SQLite (through glibc) uses the file. Run this in bash, once with the original's shell and once with ox-sqlite's (`SHELL_BIN` is the path of the shell). It needs `zic` and `/usr/share/zoneinfo/tzdata.zi` (Ubuntu: the packages `libc-bin` and `tzdata`).

```bash
SQL="SELECT "
for t in '2024-01-15 12:00:00' '2024-07-03 09:46:40' '2024-03-20 12:00:00' '2024-10-29 12:00:00' \
  '2024-03-31 00:59:59' '2024-03-31 01:00:00' '2024-10-27 00:59:59' '2024-10-27 01:00:00' \
  '2024-12-31 23:30:00' '2023-12-31 23:30:00' '1950-07-01 12:00:00' '2100-07-01 12:00:00'; do
  SQL+="strftime('%m-%d %H:%M:%S','$t','localtime'), "
done
SQL+="strftime('%m-%d %H:%M:%S','2024-01-15 12:00:00','utc'), strftime('%m-%d %H:%M:%S','2024-07-03 09:46:40','utc');"

DIR=$(mktemp -d)
ZI=/usr/share/zoneinfo/tzdata.zi
# only the times since November 2023
zic -b slim -r @1700000000 -d "$DIR/cut" "$ZI"
# a normal file, then the same file with another footer (its own has 28 bytes)
zic -b fat -d "$DIR/fat" "$ZI"
F="$DIR/fat/Europe/Berlin"
head -c -1 "$F" >"$DIR/no_newline"
{ head -c -28 "$F"; printf '\nCET-1CEST,M3.5.0\n'; } >"$DIR/one_date"
{ head -c -28 "$F"; printf '\nMSK-3\n'; } >"$DIR/other_zone"

TZ=":$DIR/cut/Europe/Berlin" "$SHELL_BIN" -batch :memory: "$SQL"  # tz_file_range_from_2023
TZ=":$DIR/no_newline"        "$SHELL_BIN" -batch :memory: "$SQL"  # tz_file_footer_without_newline
TZ=":$DIR/one_date"          "$SHELL_BIN" -batch :memory: "$SQL"  # tz_file_footer_one_date
TZ=":$DIR/other_zone"        "$SHELL_BIN" -batch :memory: "$SQL"  # tz_file_footer_of_another_zone
```

Kept as `checks/6-variant-hunt-3/repro/localtime-zone-file-footer-refused-is-utc.sh`; it runs the cases `tz_file_range_from_2023`, `tz_file_footer_without_newline`, `tz_file_footer_one_date`, `tz_file_footer_of_another_zone` of the check's probe.

## Expected (original SQLite)

```
tz_file_range_from_2023	rc=0 01-15 13:00:00|07-03 11:46:40|03-20 13:00:00|10-29 13:00:00|03-31 01:59:59|03-31 03:00:00|10-27 02:59:59|10-27 02:00:00|01-01 00:30:00|01-01 00:30:00|07-01 14:00:00|07-01 14:00:00|01-15 11:00:00|07-03 07:46:40
tz_file_footer_without_newline	rc=0 01-15 13:00:00|07-03 11:46:40|03-20 13:00:00|10-29 13:00:00|03-31 01:59:59|03-31 03:00:00|10-27 02:59:59|10-27 02:00:00|01-01 00:30:00|01-01 00:30:00|07-01 14:00:00|07-01 14:00:00|01-15 11:00:00|07-03 07:46:40
tz_file_footer_one_date	rc=0 01-15 13:00:00|07-03 11:46:40|03-20 13:00:00|10-29 13:00:00|03-31 01:59:59|03-31 03:00:00|10-27 02:59:59|10-27 02:00:00|01-01 00:30:00|01-01 00:30:00|07-01 14:00:00|07-01 14:00:00|01-15 11:00:00|07-03 07:46:40
tz_file_footer_of_another_zone	rc=0 01-15 13:00:00|07-03 11:46:40|03-20 13:00:00|10-29 13:00:00|03-31 01:59:59|03-31 03:00:00|10-27 02:59:59|10-27 02:00:00|01-01 00:30:00|01-01 00:30:00|07-01 14:00:00|07-01 14:00:00|01-15 11:00:00|07-03 07:46:40
```

## Actual (ox-sqlite)

```
tz_file_range_from_2023	rc=0 01-15 12:00:00|07-03 09:46:40|03-20 12:00:00|10-29 12:00:00|03-31 00:59:59|03-31 01:00:00|10-27 00:59:59|10-27 01:00:00|12-31 23:30:00|12-31 23:30:00|07-01 12:00:00|07-01 12:00:00|01-15 12:00:00|07-03 09:46:40
tz_file_footer_without_newline	rc=0 01-15 12:00:00|07-03 09:46:40|03-20 12:00:00|10-29 12:00:00|03-31 00:59:59|03-31 01:00:00|10-27 00:59:59|10-27 01:00:00|12-31 23:30:00|12-31 23:30:00|07-01 12:00:00|07-01 12:00:00|01-15 12:00:00|07-03 09:46:40
tz_file_footer_one_date	rc=0 01-15 12:00:00|07-03 09:46:40|03-20 12:00:00|10-29 12:00:00|03-31 00:59:59|03-31 01:00:00|10-27 00:59:59|10-27 01:00:00|12-31 23:30:00|12-31 23:30:00|07-01 12:00:00|07-01 12:00:00|01-15 12:00:00|07-03 09:46:40
tz_file_footer_of_another_zone	rc=0 01-15 12:00:00|07-03 09:46:40|03-20 12:00:00|10-29 12:00:00|03-31 00:59:59|03-31 01:00:00|10-27 00:59:59|10-27 01:00:00|12-31 23:30:00|12-31 23:30:00|07-01 12:00:00|07-01 12:00:00|01-15 12:00:00|07-03 09:46:40
```

Files that are the same on both sides: the normal file, the same file with an empty footer or with bytes after the footer, a file of version 1 (no footer), and all 447 zone files of the CI machine (`tz_every_zone`). A file that is cut in the middle is UTC on both.

## Why a user would hit this

Only with a zone file that is not the one of the distribution. The first case is the realistic one: `zic -r` is an option of the standard tool for making small zone files, for example for a device or a small container image. The other three files were changed by hand, to find the cause.

## Suspected area

By the code, not run: `zone_file` in `crates/ox-sqlite/src/crt/posix.rs` takes any error of jiff's `TimeZone::tzif` as "no such file", and `read_zone` then ends at `TimeZone::UTC`. In jiff-core's `tz/tzif/parser.rs`:

- `parse_footer` refuses a footer without the last newline, or with a rule that jiff does not accept.
- `verify_posix_time_zone_consistency` refuses a file whose footer does not fit its last change. In a file made with the same `zic -r` command, the only change is on 2023-11-14 and has summer time (CEST), while the footer gives winter time (CET) for that day.

Related, but not the same: #55 (a path in `TZ` was not read at all; fixed, and the normal file is read by its path here).
