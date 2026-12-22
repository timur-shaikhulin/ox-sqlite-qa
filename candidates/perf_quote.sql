WITH RECURSIVE c(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM c WHERE i < 4000) SELECT sum(octet_length(quote(printf('%.*c', 40000, 'a') || i))) FROM c;
