-- mutant 3023: TEXT/BLOB-affinity value compared with a TEXT column must not get numeric affinity (result columns and WHERE filter)
CREATE TABLE t(a TEXT, b TEXT, c);
INSERT INTO t VALUES('1.0','1',1),('10','9',9),('2','2.0',2),(' 3','3',3),('0x1','1','1.0'),('abc','ABC','abc'),('1e1','10',x'3130');
SELECT rowid, a=b, a<>b, a<b, a<=b, a>b, a>=b, a IS b, a IS NOT b FROM t ORDER BY rowid;
SELECT rowid, quote(c), quote(b), c=b, c<>b, c<b, c>b, c IS b FROM t ORDER BY rowid;
SELECT rowid, quote(a), quote(b) FROM t WHERE a=b ORDER BY rowid;
SELECT rowid, quote(a), quote(b) FROM t WHERE a<b ORDER BY rowid;
SELECT rowid, quote(c), quote(b) FROM t WHERE c=b ORDER BY rowid;
SELECT rowid, quote(c), quote(b) FROM t WHERE c<b ORDER BY rowid;
