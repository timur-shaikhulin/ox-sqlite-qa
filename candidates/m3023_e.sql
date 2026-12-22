-- mutant 3023: TEXT comparisons through joins (no automatic index), GROUP BY/HAVING, subqueries, BETWEEN, CASE and row values
PRAGMA automatic_index=OFF;
CREATE TABLE x(a TEXT);
CREATE TABLE y(b TEXT);
INSERT INTO x VALUES('1.0'),('10'),('2'),('abc');
INSERT INTO y VALUES('1'),('9'),('2.0'),('abc');
SELECT quote(a), quote(b) FROM x, y WHERE a=b ORDER BY x.rowid, y.rowid;
SELECT quote(a), quote(b) FROM x, y WHERE a<b ORDER BY x.rowid, y.rowid;
SELECT quote(a), quote(b) FROM x LEFT JOIN y ON a=b ORDER BY x.rowid, y.rowid;
SELECT quote(a) FROM x WHERE a=(SELECT b FROM y WHERE y.rowid=x.rowid) ORDER BY x.rowid;
CREATE TABLE t(a TEXT, b TEXT);
INSERT INTO t VALUES('1.0','1'),('10','9'),('2','2.0'),('abc','abc');
SELECT quote(a), quote(b), count(*) FROM t GROUP BY a, b HAVING a=b ORDER BY a, b;
SELECT rowid, a BETWEEN b AND b, CASE a WHEN b THEN 'eq' ELSE 'ne' END, (a,1)=(b,1), (a,1)<(b,1) FROM t ORDER BY rowid;
SELECT rowid FROM t WHERE a BETWEEN b AND b ORDER BY rowid;
SELECT rowid FROM t WHERE (a,rowid)=(b,rowid) ORDER BY rowid;
