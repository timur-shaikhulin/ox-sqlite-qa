ATTACH 'os_ro.db' AS w;
PRAGMA w.journal_mode=WAL;
CREATE TABLE w.t(x);
INSERT INTO w.t VALUES(1),(2);
DETACH w;
ATTACH 'file:os_ro.db?mode=ro' AS r;
SELECT count(*), sum(x) FROM r.t;
