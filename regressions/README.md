One file per bug issue: ISSUE_NUMBER.sql (and ISSUE_NUMBER.db if it needs a seed). CI runs them all on every push; the merge gate fails if one still differs while its issue is closed, unless the issue has the label `known-limitation`.

ISSUE_NUMBER is the issue's number in the ox-sqlite repository, where the product's bugs are issues (an issue of before 2026-12-21 that is still here is found here).

A file leaves this folder only when the owner has closed its issue as no fault of ox-sqlite. Taken out so far:

- `ox-sqlite#243` (2026-12-25): `PRAGMA integrity_check` of a damaged file on which SQLite's own code reads past the end of a page. Index lookups in this file gave 3 different answers in 108 runs of the original, by what was in memory before (run 51782971819). `integrity_check` itself gave the original's same 100 lines in 861 runs, while ox-sqlite stops with "database disk image is malformed" (run 51784210629). The files are in the commit before this one.
