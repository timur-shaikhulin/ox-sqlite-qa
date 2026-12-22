-- mutant 2011: checkpoint never copies the last database page
CREATE TABLE a(x);
CREATE TABLE b(y);
INSERT INTO b VALUES('before');
PRAGMA journal_mode=WAL;
UPDATE b SET y='after';
PRAGMA wal_checkpoint;
ATTACH 'test.db' AS two;
SELECT y FROM two.b;
SELECT y FROM main.b;
