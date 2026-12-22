-- mutant 3012: percent_rank() of a one-row partition must be 0.0, not NULL
.mode quote
CREATE TABLE t(g INTEGER, x INTEGER);
INSERT INTO t VALUES(1,10),(2,20),(2,30),(3,40);
SELECT g, x, percent_rank() OVER (PARTITION BY g ORDER BY x) FROM t ORDER BY g, x;
SELECT percent_rank() OVER (ORDER BY 1);
SELECT typeof(percent_rank() OVER ()) FROM t WHERE x=40;
