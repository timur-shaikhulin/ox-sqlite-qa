WITH RECURSIVE c(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM c WHERE i < 4000), t(i, x) AS (SELECT i, printf('%.*c', 40000, 'a') || i FROM c) SELECT i FROM t ORDER BY x;
