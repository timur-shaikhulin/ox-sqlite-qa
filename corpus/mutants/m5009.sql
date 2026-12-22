-- mutant 5009: indexed LIKE/GLOB with text after the first wildcard must not be treated as a pure prefix
CREATE TABLE t(x TEXT COLLATE NOCASE);
CREATE INDEX tx ON t(x);
INSERT INTO t VALUES('ab'),('abc'),('abXc'),('abXd'),('ABzz'),('abzzC'),('ac'),('b');
SELECT x FROM t WHERE x LIKE 'ab%c' ORDER BY x;
SELECT x FROM t WHERE x LIKE 'ab_c' ORDER BY x;
SELECT x FROM t WHERE x LIKE 'ab%%d' ORDER BY x;
SELECT count(*) FROM t WHERE x LIKE 'a%c';
EXPLAIN QUERY PLAN SELECT x FROM t WHERE x LIKE 'ab%c';
CREATE TABLE g(y TEXT);
CREATE INDEX gy ON g(y);
INSERT INTO g VALUES('ab'),('abc'),('abXc'),('abXd'),('abzz'),('ac'),('b');
SELECT y FROM g WHERE y GLOB 'ab*c' ORDER BY y;
SELECT y FROM g WHERE y GLOB 'ab?d' ORDER BY y;
SELECT y FROM g WHERE y GLOB 'ab[X]c' ORDER BY y;
