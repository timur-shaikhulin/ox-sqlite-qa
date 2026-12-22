-- mutant 3025: indexed GLOB/LIKE of form prefix, wildcard, one char is not a pure prefix match
.mode quote
CREATE TABLE t(x TEXT);
CREATE INDEX i ON t(x);
INSERT INTO t VALUES('abc'),('abcd'),('abcxd'),('abcz'),('abd'),('abcde');
SELECT x FROM t WHERE x GLOB 'abc*d' ORDER BY x;
CREATE TABLE u(y TEXT COLLATE NOCASE);
CREATE INDEX j ON u(y);
INSERT INTO u VALUES('abc'),('ABCD'),('abcxd'),('abcz'),('abd'),('abcde');
SELECT y FROM u WHERE y LIKE 'abc%d' ORDER BY y;
SELECT count(*) FROM t WHERE x GLOB 'ab*e';
