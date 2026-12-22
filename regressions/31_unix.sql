ATTACH 'file:os_unix.db?vfs=unix' AS u;
PRAGMA u.journal_mode=WAL;
CREATE TABLE u.t(x);
INSERT INTO u.t VALUES(1),(2);
SELECT count(*), sum(x) FROM u.t;
