PRAGMA locking_mode=EXCLUSIVE;
ATTACH 'file:aux1.db?vfs=unix-excl' AS a;
PRAGMA a.journal_mode=WAL;
CREATE TABLE a.t(x);
INSERT INTO a.t VALUES(1),(2);
DETACH a;
ATTACH 'file:aux1.db?mode=ro&vfs=unix-excl' AS r;
SELECT count(*), sum(x) FROM r.t;
