**Bug hunter:** OxHunter

**Likelihood:** Feature 2 × Data 2 × Defaults 1 = 4 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `912a632cc47c3c379fe92952572aba822dbad1af`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: Behaviour not defined by SQLite or POSIX (it is glibc's, stated in the draft), all 22 table rows against the CI tsv, valid-TZ and both-UTC controls (SAME), read_zone code, duplicates #53 and #55 (other causes, fixed).

## Minimal reproduction

When `TZ` holds a rule with a small flaw, SQLite (through glibc) uses the part it can read. ox-sqlite refuses the whole value: `localtime` and `utc` change nothing, with no error. Run this in bash, once with the original's shell and once with ox-sqlite's (`SHELL_BIN` is the path of the shell).

```bash
SQL="SELECT "
for t in '2024-01-15 12:00:00' '2024-07-03 09:46:40' '2024-03-20 12:00:00' '2024-10-29 12:00:00' \
  '2024-03-31 00:59:59' '2024-03-31 01:00:00' '2024-10-27 00:59:59' '2024-10-27 01:00:00' \
  '2024-12-31 23:30:00' '2023-12-31 23:30:00' '1950-07-01 12:00:00' '2100-07-01 12:00:00'; do
  SQL+="strftime('%m-%d %H:%M:%S','$t','localtime'), "
done
SQL+="strftime('%m-%d %H:%M:%S','2024-01-15 12:00:00','utc'), strftime('%m-%d %H:%M:%S','2024-07-03 09:46:40','utc');"

TZ='CET-1CEST,M3.5.0,M10.5.0/3 ' "$SHELL_BIN" -batch :memory: "$SQL"  # tz_blank_after_rule
TZ='CET-1 '                      "$SHELL_BIN" -batch :memory: "$SQL"  # tz_blank_after_offset
TZ=$'MSK-3\r'                    "$SHELL_BIN" -batch :memory: "$SQL"  # tz_carriage_return_after_offset
TZ='EST5EDT,M3.2.0,M11.1.0,'     "$SHELL_BIN" -batch :memory: "$SQL"  # tz_comma_after_rule
TZ='IST-5.5'                     "$SHELL_BIN" -batch :memory: "$SQL"  # tz_half_hour_as_a_fraction
```

Without the flaw (`CET-1CEST,M3.5.0,M10.5.0/3`), both engines give the same result.

Kept as `checks/6-variant-hunt-3/repro/localtime-tz-string-with-a-flaw-is-utc.sh`; it runs the cases `tz_blank_after_rule`, `tz_blank_after_offset`, `tz_carriage_return_after_offset`, `tz_comma_after_rule`, `tz_half_hour_as_a_fraction` and the variants below of the check's probe.

## Expected (original SQLite)

```
tz_blank_after_rule	rc=0 01-15 13:00:00|07-03 11:46:40|03-20 13:00:00|10-29 13:00:00|03-31 01:59:59|03-31 03:00:00|10-27 02:59:59|10-27 02:00:00|01-01 00:30:00|01-01 00:30:00|07-01 14:00:00|07-01 14:00:00|01-15 11:00:00|07-03 07:46:40
tz_blank_after_offset	rc=0 01-15 13:00:00|07-03 10:46:40|03-20 13:00:00|10-29 13:00:00|03-31 01:59:59|03-31 02:00:00|10-27 01:59:59|10-27 02:00:00|01-01 00:30:00|01-01 00:30:00|07-01 13:00:00|07-01 13:00:00|01-15 11:00:00|07-03 08:46:40
tz_carriage_return_after_offset	rc=0 01-15 15:00:00|07-03 12:46:40|03-20 15:00:00|10-29 15:00:00|03-31 03:59:59|03-31 04:00:00|10-27 03:59:59|10-27 04:00:00|01-01 02:30:00|01-01 02:30:00|07-01 15:00:00|07-01 15:00:00|01-15 09:00:00|07-03 06:46:40
tz_comma_after_rule	rc=0 01-15 07:00:00|07-03 05:46:40|03-20 08:00:00|10-29 08:00:00|03-30 20:59:59|03-30 21:00:00|10-26 20:59:59|10-26 21:00:00|12-31 18:30:00|12-31 18:30:00|07-01 08:00:00|07-01 08:00:00|01-15 17:00:00|07-03 13:46:40
tz_half_hour_as_a_fraction	rc=0 01-15 17:00:00|07-03 14:46:40|03-20 17:00:00|10-29 17:00:00|03-31 05:59:59|03-31 06:00:00|10-27 05:59:59|10-27 06:00:00|01-01 04:30:00|01-01 04:30:00|07-01 17:00:00|07-01 17:00:00|01-15 07:00:00|07-03 04:46:40
```

## Actual (ox-sqlite)

```
tz_blank_after_rule	rc=0 01-15 12:00:00|07-03 09:46:40|03-20 12:00:00|10-29 12:00:00|03-31 00:59:59|03-31 01:00:00|10-27 00:59:59|10-27 01:00:00|12-31 23:30:00|12-31 23:30:00|07-01 12:00:00|07-01 12:00:00|01-15 12:00:00|07-03 09:46:40
tz_blank_after_offset	rc=0 01-15 12:00:00|07-03 09:46:40|03-20 12:00:00|10-29 12:00:00|03-31 00:59:59|03-31 01:00:00|10-27 00:59:59|10-27 01:00:00|12-31 23:30:00|12-31 23:30:00|07-01 12:00:00|07-01 12:00:00|01-15 12:00:00|07-03 09:46:40
tz_carriage_return_after_offset	rc=0 01-15 12:00:00|07-03 09:46:40|03-20 12:00:00|10-29 12:00:00|03-31 00:59:59|03-31 01:00:00|10-27 00:59:59|10-27 01:00:00|12-31 23:30:00|12-31 23:30:00|07-01 12:00:00|07-01 12:00:00|01-15 12:00:00|07-03 09:46:40
tz_comma_after_rule	rc=0 01-15 12:00:00|07-03 09:46:40|03-20 12:00:00|10-29 12:00:00|03-31 00:59:59|03-31 01:00:00|10-27 00:59:59|10-27 01:00:00|12-31 23:30:00|12-31 23:30:00|07-01 12:00:00|07-01 12:00:00|01-15 12:00:00|07-03 09:46:40
tz_half_hour_as_a_fraction	rc=0 01-15 12:00:00|07-03 09:46:40|03-20 12:00:00|10-29 12:00:00|03-31 00:59:59|03-31 01:00:00|10-27 00:59:59|10-27 01:00:00|12-31 23:30:00|12-31 23:30:00|07-01 12:00:00|07-01 12:00:00|01-15 12:00:00|07-03 09:46:40
```

The same cause has more variants. In each of them ox-sqlite gives the same line as above, which is UTC and starts with `01-15 12:00:00|07-03 09:46:40`:

| Case | `TZ` (as written in bash) | First two values, SQLite |
| --- | --- | --- |
| `tz_carriage_return_after_rule` | `$'CET-1CEST,M3.5.0,M10.5.0/3\r'` | `01-15 13:00:00`, `07-03 11:46:40` |
| `tz_blank_after_rule_without_time` | `'CET-1CEST,M3.5.0,M10.5.0 '` | `01-15 13:00:00`, `07-03 11:46:40` |
| `tz_blank_after_summer_name` | `'CET-1CEST '` | `01-15 14:00:00`, `07-03 11:46:40` |
| `tz_offset_blank` | `'CET- 1'` | `01-15 13:00:00`, `07-03 10:46:40` |
| `tz_offset_0530` | `'IST-0530'` | `01-16 12:00:00`, `07-04 09:46:40` |
| `tz_offset_plus_0300` | `'BRT+0300'` | `01-14 12:00:00`, `07-02 09:46:40` |
| `tz_summer_offset_0200` | `'CET-1CEST-0200,M3.5.0,M10.5.0/3'` | `01-15 13:00:00`, `07-04 09:46:40` |
| `tz_offset_005` | `'XXX-005'` | `01-15 17:00:00`, `07-03 14:46:40` |
| `tz_offset_one_digit_minutes` | `'XXX-5:3'` | `01-15 17:03:00`, `07-03 14:49:40` |
| `tz_offset_99_minutes` | `'XXX-5:99'` | `01-15 17:59:00`, `07-03 15:45:40` |
| `tz_offset_25` | `'XXX-25'` | `01-16 12:00:00`, `07-04 09:46:40` |
| `tz_one_date` | `'CET-1CEST,M3.5.0'` | `01-15 13:00:00`, `07-03 11:46:40` |
| `tz_one_date_and_comma` | `'CET-1CEST,M3.5.0/2,'` | `01-15 13:00:00`, `07-03 11:46:40` |
| `tz_one_digit_minutes_in_time` | `'CET-1CEST,M3.5.0,M10.5.0/3:5'` | `01-15 13:00:00`, `07-03 11:46:40` |
| `tz_time_over_24h` | `'EST5EDT,M3.2.0/170,M11.1.0/50'` | `01-15 07:00:00`, `07-03 05:46:40` |
| `tz_semicolons` | `'CET-1CEST;M3.5.0;M10.5.0/3'` | `01-15 14:00:00`, `07-03 11:46:40` |
| `tz_small_letters` | `'cet-1cest,m3.5.0,m10.5.0/3'` | `01-15 14:00:00`, `07-03 11:46:40` |
| `tz_short_summer_name` | `'CET-1CE'` | `01-15 13:00:00`, `07-03 10:46:40` |
| `tz_month_13` | `'CET-1CEST,M13.1.0,M10.5.0/3'` | `01-15 13:00:00`, `07-03 10:46:40` |
| `tz_week_6` | `'CET-1CEST,M3.6.0,M10.5.0/3'` | `01-15 13:00:00`, `07-03 11:46:40` |
| `tz_day_j366` | `'CET-1CEST,J60,J366'` | `01-15 13:00:00`, `07-03 11:46:40` |
| `tz_day_366` | `'CET-1CEST,J60,366'` | `01-15 13:00:00`, `07-03 11:46:40` |

These values break the POSIX format of `TZ`, and POSIX does not say what must happen then. So "expected" here is what the original does with glibc (Ubuntu 24.04), not a rule. It is not always what the user meant (with a blank after the summer name, SQLite gives summer time in January too):

- `IST-0530` and `BRT+0300` move the time by 24 hours in SQLite, `CET-1CEST-0200,...` does so in summer, and `IST-5.5` gives 5 hours, not 5:30.
- With semicolons or small letters, SQLite gives summer time at every time tested, in winter too.
- `EST5` with a trailing blank is UTC in SQLite too, and so is a blank before `CET-1`. Both engines agree there.

For a trailing blank, carriage return or comma after a full rule, SQLite's result is the right local time.

## Why a user would hit this

`TZ` comes from an env file or a service file with a blank at the end of the line or with Windows line ends. Programs that use the C library, SQLite among them, still show the right local time for `CET-1CEST,M3.5.0,M10.5.0/3` or `MSK-3`. ox-sqlite computes and stores UTC, and nothing tells the user.

## Suspected area

By the code, not run: `read_zone` in `crates/ox-sqlite/src/crt/posix.rs`. It gives the value to `TimeZone::posix` of the jiff crate, which accepts only a complete and exact rule (`Parser::parse` in jiff-core's `tz/posix.rs` refuses any bytes that are left over). When that fails, and it fails again with the default dates added, `read_zone` uses `TimeZone::UTC`. glibc keeps what it has read up to the flaw.

Related, but not the same: #53 (a summer time without dates, `CET-1CEST`) and #55 (a path in `TZ`) also ended in UTC. Both are fixed: `CET-1CEST,` and `CET-1CEST-2` are the same on both sides in this run.
