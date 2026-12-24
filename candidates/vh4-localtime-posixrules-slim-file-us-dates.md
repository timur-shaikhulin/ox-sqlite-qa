**Bug hunter:** OxHunter

**Likelihood:** Feature 1 × Data 1 × Defaults 1 = 1 (`likelihood:low`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916`
**ox-sqlite commit:** `65e28de150e5a37d24a1af91caa39c2d3428aa66`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed. Tried: (1) Quotes: compared both quoted lines with core.tsv by script; they are identical. Exactly 3 of the 20 moments differ, as the table says. (2) Harness: part.sh copies slim/Europe/Berlin to posixrules and gives both engines the same TZ and TZDIR. The controls tz_moments_posixrules_fat_Europe_Berlin, tz_moments_posixrules_fat_UTC and tz_moments_posixrules_none are SAME. No sign of nondeterminism. (3) Explanation: Zone::rule ends with `rule: Some(rule)`, the rule read from TZ with the default dates M3.2.0 and M11.1.0. file.rule is never used. This matches the CI differences. (4) Undefined behaviour: the dates come from glibc, not from SQLite, and the draft says so. The head comment of zone.rs promises 'this does what glibc does', and #53, #84, #87 and #95 were fixed on that basis. (5) Duplicates: searched all issues (open and closed) for localtime, posixrules, TZif, glibc and leap seconds.

## Minimal reproduction

When `TZ` names a summer time without its dates (`CET-1CEST`), glibc takes the dates from the zone file `posixrules`, if there is one. ox-sqlite reads this file too, but uses only the changes that are listed in it. For later times it ignores the rule at the end of the file and takes the dates of the United States.

A file in the slim form (`zic -b slim`) lists changes only up to the year from which the rule at its end is enough. For Europe/Berlin that is in the 1990s, so all dates of today come from the rule. Run this once with the original's shell and once with ox-sqlite's (`SHELL_BIN` is the path of the shell). It needs `zic` and `/usr/share/zoneinfo/tzdata.zi` (Ubuntu: the packages `libc-bin` and `tzdata`).

```sh
DIR=$(mktemp -d)
zic -b slim -d "$DIR/slim" /usr/share/zoneinfo/tzdata.zi
mkdir "$DIR/rules"
cp "$DIR/slim/Europe/Berlin" "$DIR/rules/posixrules"
TZ=CET-1CEST TZDIR="$DIR/rules" "$SHELL_BIN" -batch :memory: "SELECT datetime('2024-03-28 22:30:00','localtime'), datetime('2024-03-28 22:30:00','utc');"
```

These steps are a short form of the check's probe and were not run by themselves. The outputs below are from the probe, which asks for 20 moments in one connection. Each pair of brackets is one moment: `localtime`, then `utc`.

Kept as `checks/6-variant-hunt-4/repro/localtime-posixrules-slim-file-us-dates.sh`; it runs the case `tz_moments_posixrules_slim_Europe_Berlin` of the check's probe.

## Expected (original SQLite)

```
tz_moments_posixrules_slim_Europe_Berlin	[1950-07-01 14:00:00|07-01 10:00:00] [1965-01-01 01:00:00|12-31 23:00:00] [1970-01-01 01:00:00|12-31 23:00:00] [1972-07-01 01:00:00|06-30 23:00:00] [1999-07-03 11:46:40|07-03 07:46:40] [2000-01-01 01:00:00|12-31 23:00:00] [2017-01-01 00:59:59|12-31 22:59:59] [2017-01-01 01:00:00|12-31 23:00:00] [2020-01-01 13:00:00|01-01 11:00:00] [2024-01-15 13:00:00|01-15 11:00:00] [2024-03-28 23:30:00|03-28 21:30:00] [2024-03-31 03:30:00|03-31 00:30:00] [2024-07-03 11:46:40|07-03 07:46:40] [2024-10-27 01:30:00|10-26 21:30:00] [2024-10-27 02:30:00|10-26 23:30:00] [2030-07-01 02:00:00|06-30 22:00:00] [2037-07-01 14:00:00|07-01 10:00:00] [2037-12-01 13:00:00|12-01 11:00:00] [2038-01-01 00:59:59|12-31 22:59:59] [2050-07-01 14:00:00|07-01 10:00:00]
```

## Actual (ox-sqlite)

```
tz_moments_posixrules_slim_Europe_Berlin	[1950-07-01 14:00:00|07-01 10:00:00] [1965-01-01 01:00:00|12-31 23:00:00] [1970-01-01 01:00:00|12-31 23:00:00] [1972-07-01 01:00:00|06-30 23:00:00] [1999-07-03 11:46:40|07-03 07:46:40] [2000-01-01 01:00:00|12-31 23:00:00] [2017-01-01 00:59:59|12-31 22:59:59] [2017-01-01 01:00:00|12-31 23:00:00] [2020-01-01 13:00:00|01-01 11:00:00] [2024-01-15 13:00:00|01-15 11:00:00] [2024-03-29 00:30:00|03-28 20:30:00] [2024-03-31 03:30:00|03-30 23:30:00] [2024-07-03 11:46:40|07-03 07:46:40] [2024-10-27 01:30:00|10-26 21:30:00] [2024-10-27 03:30:00|10-26 23:30:00] [2030-07-01 02:00:00|06-30 22:00:00] [2037-07-01 14:00:00|07-01 10:00:00] [2037-12-01 13:00:00|12-01 11:00:00] [2038-01-01 00:59:59|12-31 22:59:59] [2050-07-01 14:00:00|07-01 10:00:00]
```

Three of the 20 moments differ:

| Moment | SQLite (`localtime`, `utc`) | ox-sqlite (`localtime`, `utc`) |
| --- | --- | --- |
| 2024-03-28 22:30:00 | `2024-03-28 23:30:00`, `03-28 21:30:00` | `2024-03-29 00:30:00`, `03-28 20:30:00` |
| 2024-03-31 01:30:00 | `2024-03-31 03:30:00`, `03-31 00:30:00` | `2024-03-31 03:30:00`, `03-30 23:30:00` |
| 2024-10-27 01:30:00 | `2024-10-27 02:30:00`, `10-26 23:30:00` | `2024-10-27 03:30:00`, `10-26 23:30:00` |

ox-sqlite is one hour off in the weeks in which the United States have summer time and Europe does not: about three weeks in March and one from the end of October. With the fat form of the same file (`tz_moments_posixrules_fat_Europe_Berlin`), which lists the changes up to 2037, both engines give the same result. Without a file `posixrules` (`tz_moments_posixrules_none`) they agree too.

The dates come from the C library, not from SQLite. "Expected" is what the original does with glibc (Ubuntu 24.04).

## Why a user would hit this

Rarely. `TZ` must have the old short form, and the administrator must have set `posixrules` to a zone with other dates than the United States (`zic -p Europe/Berlin` is made for this) in the slim form. Then the local times are silently wrong by an hour for about four weeks a year.

## Suspected area

By the code, not run: `Zone::rule` in `crates/ox-sqlite/src/crt/zone.rs`. It keeps the changes and the leap seconds of the file, but as the rule for later times it sets the one read from `TZ`, which has the default dates of the United States. The rule of the file (`file.rule`) is not used.

A comment there names one behaviour of glibc that is left out on purpose: "its one fault not taken over: after the file's last change, in 2037, it has the offsets of the United States". It is the same step of glibc and the same place in ox-sqlite. The comment gives only the offsets as the reason. It does not mention that the dates then come from the United States although `posixrules` is another zone, so the authors have to decide whether this case is meant too. Here the file and `TZ` have the same offsets (one and two hours).

Related, but not the same: #53 (`CET-1CEST` was taken for UTC) is fixed, and its default dates are right when there is no `posixrules`.
