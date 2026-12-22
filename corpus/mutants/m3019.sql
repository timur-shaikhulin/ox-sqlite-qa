-- mutant 3019: WHERE x IS TRUE / x IS FALSE must reject a NULL x (scan, constant WHERE, UPDATE, DELETE); no dot commands, the shell would swallow the next statement
CREATE TABLE t(id INTEGER PRIMARY KEY, x);
INSERT INTO t VALUES(1,1),(2,0),(3,NULL),(4,7),(5,NULL),(6,0.0),(7,0.5),(8,'abc'),(9,'1'),(10,x'');
SELECT 'true', id FROM t WHERE x IS TRUE ORDER BY id;
SELECT 'false', id FROM t WHERE x IS FALSE ORDER BY id;
SELECT 'plus', id FROM t WHERE (x+0) IS TRUE ORDER BY id;
SELECT 'const-true' WHERE NULL IS TRUE;
SELECT 'const-false' WHERE NULL IS FALSE;
UPDATE t SET x=100 WHERE x IS FALSE;
SELECT 'updated', changes();
DELETE FROM t WHERE x IS TRUE;
SELECT 'deleted', changes();
SELECT id, quote(x) FROM t ORDER BY id;
