SELECT length(zeroblob(900000000)||x'00');
ATTACH ':memory:' AS m;
CREATE TABLE m.t(x);
WITH RECURSIVE c(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM c WHERE i<25) INSERT INTO m.t SELECT zeroblob(100000000) FROM c;
SELECT count(*), sum(length(x)) FROM m.t;
DETACH m;
SELECT length(zeroblob(900000000)||x'00');
SELECT 'still here';
