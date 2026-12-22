-- mutant 3026: a BLOB-affinity column inside a function or operator must not become the WHERE constant
CREATE TABLE t(id INTEGER PRIMARY KEY, a, b BLOB);
INSERT INTO t VALUES(1,5.0,5.0),(2,5,5),(3,6,6);
.mode quote
SELECT id, a, typeof(a) FROM t WHERE a=5 AND typeof(a)='real' ORDER BY id;
SELECT id, a FROM t WHERE a=5 AND typeof(a)='integer' ORDER BY id;
SELECT id FROM t WHERE b=5 AND quote(b)='5.0' ORDER BY id;
SELECT id FROM t WHERE 5=a AND a||'x'='5.0x' ORDER BY id;
