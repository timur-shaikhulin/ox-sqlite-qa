-- mutant 2005: database grown only inside the WAL must not look truncated after recovery
SELECT count(*), sum(id), sum(length(b)) FROM t;
PRAGMA page_count;
PRAGMA integrity_check;
