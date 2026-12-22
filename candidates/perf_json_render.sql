WITH RECURSIVE c(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM c WHERE i < 4000), d(b) AS MATERIALIZED (SELECT jsonb_group_object('t' || (i % 7), i) FROM c) SELECT sum(octet_length(json(b))) FROM d, c;
