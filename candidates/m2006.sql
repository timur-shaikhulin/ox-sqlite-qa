-- mutant 2006: after a recovery the first running checksum word is stale, so later commits fail the next recovery
PRAGMA journal_mode=WAL;
CREATE TABLE t(x);
INSERT INTO t VALUES(1);
ATTACH 'file:test.db?mode=ro' AS r;
SELECT count(*) FROM r.t;
.open :memory:
.open test.db
SELECT count(*) FROM t;
INSERT INTO t VALUES(2);
INSERT INTO t VALUES(3);
ATTACH 'file:test.db?mode=ro' AS r;
SELECT count(*) FROM r.t;
.open :memory:
.open test.db
SELECT x FROM t ORDER BY x;
PRAGMA integrity_check;
