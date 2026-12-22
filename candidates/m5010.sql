-- mutant 5010: indexed "x<=A OR x=A" must not be merged into x>=A
CREATE TABLE t(x INT);
CREATE INDEX tx ON t(x);
INSERT INTO t VALUES(1),(2),(3),(4),(5),(6),(7),(8);
EXPLAIN QUERY PLAN SELECT x FROM t WHERE x<=5 OR x=5 ORDER BY x;
SELECT x FROM t WHERE x<=5 OR x=5 ORDER BY x;
SELECT x FROM t WHERE x=4 OR x<=4 ORDER BY x DESC;
SELECT count(*), sum(x) FROM t WHERE x<=6 OR x=6;
SELECT x FROM t INDEXED BY tx WHERE x<=3 OR x<=3 ORDER BY x;
DELETE FROM t WHERE x<=3 OR x=3;
SELECT x FROM t ORDER BY x;
