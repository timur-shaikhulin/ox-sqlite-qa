-- mutant 1003: a forward rowid seek on a cursor that holds a cached overflow list must not treat it as "at last row"
CREATE TABLE t(id INTEGER PRIMARY KEY, a TEXT);
INSERT INTO t VALUES(1, printf('%.5000c','a')),(2, printf('%.5000c','b')),(3, printf('%.5000c','c')),(5, printf('%.5000c','e')),(9, printf('%.5000c','i'));
CREATE TABLE k(x INTEGER);
INSERT INTO k VALUES(1),(3),(5),(9);
SELECT k.x, substr(t.a,1,3), length(t.a) FROM k CROSS JOIN t ON t.id=k.x;
SELECT id, substr(a,1,3) FROM t WHERE id IN (1,3,5,9);
UPDATE t SET a = a || 'z' WHERE id IN (1,3,5,9);
SELECT id, length(a), substr(a,-2) FROM t ORDER BY id;
PRAGMA integrity_check;
