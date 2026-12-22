-- mutant 3023: comparing two TEXT (or BLOB-affinity and TEXT) columns must not use numeric affinity
.mode quote
CREATE TABLE t(a TEXT, b TEXT, c);
INSERT INTO t VALUES('1.0','1','1.0'),('10','9','10'),('2','2.0','2'),(' 3','3','3 ');
SELECT a, b, a=b, a<b, a>b, a IS b, a<>b FROM t ORDER BY rowid;
SELECT c, b, c=b, c<b FROM t ORDER BY rowid;
SELECT rowid FROM t WHERE a=b ORDER BY rowid;
SELECT rowid FROM t WHERE a<b ORDER BY rowid;
