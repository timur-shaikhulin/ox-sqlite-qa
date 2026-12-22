WITH RECURSIVE c(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM c WHERE i < 3000) SELECT sum(octet_length(printf('%*s', 100000, i))) FROM c;
