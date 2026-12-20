One file per bug issue: ISSUE_NUMBER.sql (and ISSUE_NUMBER.db if it needs a seed). CI runs them all on every push; the merge gate fails if one still differs while its issue is closed.
