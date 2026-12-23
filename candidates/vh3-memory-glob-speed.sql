WITH RECURSIVE c(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM c WHERE i<100000) SELECT sum(glob(CASE WHEN i%2 THEN '*~*' ELSE '*|*' END, replace(hex(zeroblob(50000)),'0','a'))) FROM c;
