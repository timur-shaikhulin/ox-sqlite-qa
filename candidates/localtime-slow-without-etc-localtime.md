**Likelihood:** Feature 2 × Data 2 × Defaults 3 = 12 (`likelihood:medium`)
**SQLite version:** `2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985`
**ox-sqlite commit:** `3678198d6f95468d56f765f6e82b975b8bd65e99`
**Found by check:** 6 variant hunt
**Refuted by a fresh agent:** attempted and failed: side effects of the empty /etc, timing noise, a ratio shared with the control (2.8x), documented slowness, and wrong cause (read jiff's cache code): none holds
**Bug hunter:** OxHunter

## Minimal reproduction

`TZ` is not set and `/etc/localtime` does not exist. Run this once with the original's shell and once with ox-sqlite's (`SHELL_BIN` is the absolute path of the shell, outside `/etc`). It hides `/etc` behind an empty folder in a private mount namespace, so the machine's own `/etc` does not change:

```sh
cat >inside.sh <<'EOF'
mount -t tmpfs none /etc || exit 1
unset TZ
time "$1" -batch :memory: "WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM c WHERE i<800000) SELECT count(*), sum(unixepoch(1600000000+(i%400000)*600,'unixepoch','localtime')) FROM c;"
EOF
sudo unshare --mount --propagation private bash inside.sh "$SHELL_BIN"
```

The control is the same query with `ln -s /usr/share/zoneinfo/Europe/Berlin /etc/localtime` after the `mount`. There ox-sqlite is only 2.8 times slower (original 147.9 ms, ox-sqlite 416.9 ms), under the limit of 3.

Kept as `checks/6-variant-hunt-2/repro/localtime-slow-without-etc-localtime.sh`.

## Expected (original SQLite)

```
no_etc_localtime_speed	rc=0 800000|1375999760000000; rows=800000; 131.1 ms (best of 5), 131.3 ms (best of 5)
```

## Actual (ox-sqlite)

```
no_etc_localtime_speed	rc=0 800000|1375999760000000; rows=800000; 3626.8 ms (best of 5), 3618.0 ms (best of 5); ratio 27.66x, 27.55x
```

## Why a user would hit this

Small container images often have no `/etc/localtime` and no `TZ`; the zone is then UTC. A query that uses `'localtime'` on many rows, such as a report grouped by local day, takes about 28 times as long as with SQLite. The results are the same.

## Suspected area

`time_zone` in `crates/ox-sqlite/src/crt/posix.rs`, which runs for every `localtime` call. It calls `TimeZone::try_system()` of the jiff crate. jiff caches a zone that it found, but not a failure, so without the file each row probably looks for `/etc/localtime` again (`read_link`, then `read`) before `time_zone` uses UTC. Found by reading the source, not by profiling.
