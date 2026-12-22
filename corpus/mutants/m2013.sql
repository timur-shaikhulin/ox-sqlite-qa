-- mutant 2013: TRUNCATE checkpoint leaves mxFrame pointing into the emptied WAL
PRAGMA journal_mode=WAL;
CREATE TABLE t(x);
INSERT INTO t VALUES(1),(2);
PRAGMA wal_checkpoint(TRUNCATE);
ATTACH 'test.db' AS two;
SELECT x FROM two.t ORDER BY x;
INSERT INTO main.t VALUES(3);
SELECT x FROM two.t ORDER BY x;
PRAGMA wal_checkpoint;
SELECT x FROM main.t ORDER BY x;
PRAGMA integrity_check;
