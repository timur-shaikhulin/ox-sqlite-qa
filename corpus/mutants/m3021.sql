.mode quote
-- mutant 3021: case-insensitive LIKE after % must accept a lower case second literal
SELECT 'abc' LIKE '%bc', 'xxabyy' LIKE '%ab%', 'ABC' LIKE '%bc', 'aBc' LIKE '%BC';
SELECT 'hello world' LIKE '%wor%', 'Hello' LIKE '%ELL_';
CREATE TABLE t(w TEXT);
INSERT INTO t VALUES('banana'),('BANANA'),('bAnAnA'),('cab');
SELECT w FROM t WHERE w LIKE '%an%' ORDER BY rowid;
