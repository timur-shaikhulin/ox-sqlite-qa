WITH RECURSIVE c(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM c WHERE i < 5000) SELECT sum(json_valid('[' || i || replace(printf('%.*c', 2000, 'x'), 'x', ', 1') || ']')) FROM c;
