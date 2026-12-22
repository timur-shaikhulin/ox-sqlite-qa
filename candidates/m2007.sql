-- mutant 2007: a commit leaves the last page of the database out of the WAL
CREATE TABLE a(x);
PRAGMA journal_mode=WAL;
CREATE TABLE b(y);
ATTACH 'test.db' AS two;
SELECT count(*) FROM two.b;
PRAGMA wal_checkpoint;
SELECT count(*) FROM two.b;
INSERT INTO main.b VALUES('hello');
SELECT y FROM two.b;
PRAGMA integrity_check;
