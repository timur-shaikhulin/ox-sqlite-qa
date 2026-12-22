ATTACH 'aux1.db' AS a;
PRAGMA a.journal_mode=WAL;
ATTACH 'file:aux1.db?mode=ro' AS r;
SELECT count(*) FROM r.sqlite_schema;
