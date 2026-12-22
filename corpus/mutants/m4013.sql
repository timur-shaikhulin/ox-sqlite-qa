-- mutant 4013: integer search key compared with an equal stored REAL reports 'smaller', so index seeks and unique checks miss it
CREATE TABLE t(x, y);
CREATE INDEX tx ON t(x);
INSERT INTO t VALUES(4,'a'),(5.0,'b'),(6.5,'c'),(7,'d');
SELECT y FROM t WHERE x=5;
SELECT count(*) FROM t WHERE x>=5;
SELECT count(*) FROM t WHERE x>5;
SELECT y FROM t WHERE x<=5 ORDER BY x;
SELECT y FROM t WHERE x<5 ORDER BY x;
CREATE TABLE u(k UNIQUE);
INSERT INTO u VALUES(5.0);
INSERT INTO u VALUES(5);
SELECT quote(k) FROM u;
PRAGMA integrity_check;
