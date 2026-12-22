-- mutant 2002: second pager in WAL mode never learns the database changed and keeps stale pages
PRAGMA journal_mode=WAL;
CREATE TABLE t(x);
INSERT INTO t VALUES(1);
ATTACH 'test.db' AS two;
SELECT x FROM two.t ORDER BY x;
INSERT INTO main.t VALUES(2);
SELECT x FROM two.t ORDER BY x;
INSERT INTO two.t VALUES(3);
SELECT x FROM main.t ORDER BY x;
INSERT INTO main.t VALUES(4);
SELECT x FROM two.t ORDER BY x;
PRAGMA integrity_check;
