ATTACH ':memory:' AS m;
PRAGMA m.page_size=16384;
CREATE TABLE m.t(id INTEGER PRIMARY KEY, x BLOB);
CREATE INDEX m.i ON t(lower(id), x COLLATE NOCASE);
INSERT INTO m.t VALUES(1, zeroblob(100000000));
INSERT INTO m.t VALUES(2, zeroblob(100000000));
INSERT INTO m.t VALUES(3, zeroblob(100000000));
INSERT INTO m.t VALUES(4, zeroblob(100000000));
INSERT INTO m.t VALUES(5, zeroblob(100000000));
INSERT INTO m.t VALUES(6, zeroblob(100000000));
SELECT count(*), sum(length(x)) FROM m.t;
.stats on
ANALYZE;
