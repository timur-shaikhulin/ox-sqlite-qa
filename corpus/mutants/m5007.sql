-- mutant 5007: reverse rowid range scan must include the row equal to the inclusive lower bound
CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT);
INSERT INTO t VALUES(1,'a'),(2,'b'),(3,'c'),(4,'d'),(5,'e'),(6,'f');
SELECT id, v FROM t WHERE id>=3 ORDER BY id DESC;
SELECT id FROM t WHERE id>=2 AND id<=5 ORDER BY id DESC;
SELECT id FROM t WHERE id BETWEEN 4 AND 4 ORDER BY id DESC;
SELECT id FROM t WHERE id>2.0 AND id<6 ORDER BY id DESC;
SELECT id FROM t WHERE id>='3' AND id<5 ORDER BY id DESC;
SELECT max(id) FROM t WHERE id>=6;
EXPLAIN SELECT id FROM t WHERE id>=2 AND id<=5 ORDER BY id DESC;
