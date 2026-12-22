-- mutant 3026: an index on typeof(column) must still serve the WHERE term
CREATE TABLE t(id INTEGER PRIMARY KEY, a BLOB, c);
CREATE INDEX ix ON t(typeof(a));
INSERT INTO t VALUES(1,5.0,'x'),(2,5,'y'),(3,'5','z'),(4,6.0,'w');
.mode quote
EXPLAIN QUERY PLAN SELECT c FROM t WHERE a=5 AND typeof(a)='real';
SELECT c FROM t WHERE a=5 AND typeof(a)='real';
SELECT c FROM t WHERE a=5 AND typeof(a)='integer';
SELECT c FROM t NOT INDEXED WHERE a=5 AND typeof(a)='real';
