-- mutant 3024: row-value subqueries with LIMIT 2 (comparison, IN, BETWEEN, SET (p,q), index bound)
CREATE TABLE t(a INTEGER, b TEXT);
INSERT INTO t VALUES(3,'c'),(1,'a'),(2,'b');
SELECT (SELECT a, b FROM t LIMIT 2)=(3,'c');
SELECT (1,'a')=(SELECT a, b FROM t LIMIT 2);
SELECT (SELECT a, b FROM t LIMIT 2) IN (SELECT 3,'c');
SELECT (SELECT a, b FROM t LIMIT 2) BETWEEN (3,'a') AND (3,'z');
CREATE TABLE u(p, q);
INSERT INTO u VALUES(0,0);
UPDATE u SET (p,q)=(SELECT a, b FROM t LIMIT 2);
SELECT p, q FROM u;
CREATE TABLE ix(a INTEGER, b TEXT);
CREATE INDEX ixab ON ix(a,b);
INSERT INTO ix VALUES(1,'a'),(2,'b'),(3,'c'),(4,'d');
SELECT a, b FROM ix WHERE (a,b)>=(SELECT a, b FROM t LIMIT 2) ORDER BY a, b;
SELECT a, b FROM ix WHERE (a,b)=(SELECT a, b FROM t LIMIT 2);
