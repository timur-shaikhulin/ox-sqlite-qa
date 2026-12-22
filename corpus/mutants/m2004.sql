-- mutant 2004: the page whose only WAL version is frame minFrame is read stale from the database file
CREATE TABLE t(x);
INSERT INTO t VALUES('old');
PRAGMA journal_mode=WAL;
UPDATE t SET x='new';
ATTACH 'test.db' AS two;
SELECT x FROM two.t;
SELECT x FROM main.t;
