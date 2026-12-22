-- mutant 2012: checkpoint merge keeps the older of two frames of the same page
CREATE TABLE a(x);
CREATE TABLE b(y);
CREATE TABLE t(x);
INSERT INTO t VALUES('old');
PRAGMA journal_mode=WAL;
UPDATE t SET x='aaa';
UPDATE t SET x='bbb';
PRAGMA wal_checkpoint;
ATTACH 'test.db' AS two;
SELECT x FROM two.t;
SELECT x FROM main.t;
