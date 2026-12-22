-- mutant 3024: a scalar subquery written with LIMIT 2 must still return the first row
.mode quote
CREATE TABLE t(x INTEGER);
INSERT INTO t VALUES(30),(10),(20);
SELECT (SELECT x FROM t LIMIT 2);
SELECT (SELECT x FROM t ORDER BY x LIMIT 2);
SELECT (SELECT x FROM t ORDER BY x DESC LIMIT 2 OFFSET 1);
SELECT x, (SELECT x FROM t AS u WHERE u.x>=t.x ORDER BY u.x LIMIT 2) FROM t ORDER BY x;
