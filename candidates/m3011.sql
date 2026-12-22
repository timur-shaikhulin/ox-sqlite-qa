-- mutant 3011: ntile(N) with N larger than the partition must number buckets from 1
CREATE TABLE t(g INTEGER, x INTEGER);
INSERT INTO t VALUES(1,1),(1,2),(1,3),(2,4),(3,5),(3,6);
SELECT g, x, ntile(10) OVER (PARTITION BY g ORDER BY x) FROM t ORDER BY g, x;
SELECT x, ntile(100) OVER (ORDER BY x) FROM t ORDER BY x;
