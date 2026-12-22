-- mutant 2008: spill overwrites the last committed frame in place, so ROLLBACK keeps uncommitted data
PRAGMA journal_mode=WAL;
CREATE TABLE big(id INTEGER PRIMARY KEY, b TEXT);
CREATE TABLE s(x TEXT);
WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n<40) INSERT INTO big SELECT n, printf('%.3000c','a') FROM c;
INSERT INTO s VALUES('committed');
PRAGMA cache_size=10;
BEGIN;
UPDATE big SET b=printf('%.3000c','b');
UPDATE s SET x='uncommitted';
UPDATE big SET b=printf('%.3000c','c');
ROLLBACK;
SELECT x FROM s;
SELECT substr(b,1,1) AS c, count(*) FROM big GROUP BY c ORDER BY c;
PRAGMA integrity_check;
