-- mutant 2005: recovery loses the database size of the last commit frame
PRAGMA journal_mode=WAL;
CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB);
WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n<8) INSERT INTO t SELECT n, zeroblob(3000) FROM c;
