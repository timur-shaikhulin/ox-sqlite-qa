-- mutant 3004: applyAffinity must turn text like 3.0e5 into INTEGER (not REAL) in NUMERIC and INTEGER columns
CREATE TABLE t(id INTEGER PRIMARY KEY, n NUMERIC, i INTEGER);
INSERT INTO t VALUES(1, '3.0e5', '3.0e5');
INSERT INTO t VALUES(2, '2.5e1', '1.0');
INSERT INTO t VALUES(3, ' 7.0 ', '-4.000');
INSERT INTO t VALUES(4, '1e3', '12.5');
.mode quote
SELECT id, typeof(n), n, typeof(i), i FROM t ORDER BY id;
