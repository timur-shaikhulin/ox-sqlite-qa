CREATE TABLE t(doc TEXT);
WITH RECURSIVE k(j) AS (VALUES(1) UNION ALL SELECT j+1 FROM k WHERE j < 40), d(p) AS MATERIALIZED (SELECT json_pretty(json_object('x', 1, 'items', json_group_array(json_object('id', j, 'name', 'item' || j, 'ok', 1)))) FROM k), c(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM c WHERE i < 5000) INSERT INTO t SELECT p FROM d, c;
SELECT count(*), sum(json_extract(doc, '$.x')), max(length(doc)) FROM t;
SELECT sum(json_valid(doc)) FROM t;
