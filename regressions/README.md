One file per bug issue: ISSUE_NUMBER.sql (and ISSUE_NUMBER.db if it needs a seed). CI runs them all on every push; the merge gate fails if one still differs while its issue is closed.

ISSUE_NUMBER is the issue's number in the ox-sqlite repository, where the product's bugs are issues (an issue of before 2026-12-21 that is still here is found here).
