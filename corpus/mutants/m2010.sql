-- mutant 2010: ROLLBACK does not reload the page in the last spilled frame
PRAGMA journal_mode=WAL;
CREATE TABLE t(id INTEGER PRIMARY KEY, b TEXT);
WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n<40) INSERT INTO t SELECT n, printf('%.3000c','a') FROM c;
PRAGMA cache_size=10;
BEGIN;
UPDATE t SET b=printf('%.3000c','b');
PRAGMA cache_size=1000;
SELECT substr(b,1,1) AS c, count(*) FROM t GROUP BY c ORDER BY c;
ROLLBACK;
SELECT substr(b,1,1) AS c, count(*) FROM t GROUP BY c ORDER BY c;
SELECT id FROM t WHERE substr(b,1,1)<>'a' ORDER BY id;
PRAGMA integrity_check;
