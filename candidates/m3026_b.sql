-- mutant 3026: same through a flattened view, a join, a materialized CTE and an OR term
CREATE TABLE t(id INTEGER PRIMARY KEY, b BLOB);
INSERT INTO t VALUES(1,5.0),(2,5),(3,7.0);
CREATE TABLE u(k INTEGER PRIMARY KEY, tag TEXT);
INSERT INTO u VALUES(1,'one'),(2,'two'),(3,'three');
CREATE VIEW v AS SELECT id, b AS c FROM t;
.mode quote
SELECT id, hex(c) FROM v WHERE c=5 AND hex(c)='352E30' ORDER BY id;
SELECT t.id, u.tag FROM t JOIN u ON u.k=t.id WHERE t.b=5 AND t.b/2=2.5 ORDER BY t.id;
WITH m AS MATERIALIZED (SELECT id, b FROM t) SELECT id FROM m WHERE b=5 AND CAST(b AS TEXT)='5.0' ORDER BY id;
SELECT id FROM t WHERE b=5 AND (typeof(b)='real' OR id=3) ORDER BY id;
SELECT count(*) FROM t WHERE b=5 AND length(b)=3;
