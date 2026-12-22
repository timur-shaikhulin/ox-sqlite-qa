CREATE TABLE b(body TEXT);
INSERT INTO b VALUES(replace(hex(zeroblob(2000)), '00', 'true,false,null,'));
SELECT length(body) FROM b;
WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM c WHERE i<2000) SELECT sum(json_array_length('[' || body || i || ']')) FROM c, b;
