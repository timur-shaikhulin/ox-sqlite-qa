-- killed in a transaction whose changed pages are partly in the database file already: the journal has to be rolled back
PRAGMA cache_size=5;
CREATE TABLE t(id INTEGER PRIMARY KEY, b TEXT);
CREATE INDEX i ON t(b);
WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n<200) INSERT INTO t SELECT n, printf('%.900c','a') || n FROM c;
BEGIN;
UPDATE t SET b=printf('%.900c','b') || id;
DELETE FROM t WHERE id>150;
