-- mutant 2003: WAL frame lookups in the second hash block are off by one (more than 4062 frames)
PRAGMA page_size=512;
PRAGMA journal_mode=WAL;
PRAGMA wal_autocheckpoint=0;
PRAGMA cache_size=10000;
CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB);
WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n<4500) INSERT INTO t SELECT n, zeroblob(400) FROM c;
ATTACH 'test.db' AS two;
SELECT count(*), sum(id), min(id), max(id), sum(length(b)) FROM two.t;
SELECT id, length(b) FROM two.t WHERE id IN (100,4100,4300,4450,4500) ORDER BY id;
PRAGMA two.integrity_check;
