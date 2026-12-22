-- mutant 2009: ROLLBACK TO after a spill restores the wrong second checksum word
PRAGMA journal_mode=WAL;
PRAGMA cache_size=10;
CREATE TABLE t(id INTEGER PRIMARY KEY, b TEXT);
WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n<40) INSERT INTO t SELECT n, printf('%.3000c','a') FROM c;
BEGIN;
SAVEPOINT s1;
UPDATE t SET b=printf('%.3000c','b');
ROLLBACK TO s1;
RELEASE s1;
PRAGMA cache_size=2000;
INSERT INTO t VALUES(1000,'after');
COMMIT;
