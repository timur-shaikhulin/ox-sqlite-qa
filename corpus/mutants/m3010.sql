-- mutant 3010: group_concat over a sliding frame must remove the separator together with the removed value
CREATE TABLE t(id INTEGER PRIMARY KEY, x TEXT);
INSERT INTO t VALUES(1,'a'),(2,'bb'),(3,'c'),(4,'ddd'),(5,'e'),(6,'f');
SELECT id, group_concat(x) OVER (ORDER BY id ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) FROM t ORDER BY id;
SELECT id, group_concat(x, ';') OVER (ORDER BY id ROWS BETWEEN 2 PRECEDING AND CURRENT ROW) FROM t ORDER BY id;
SELECT id, string_agg(x, '+') OVER (ORDER BY id ROWS BETWEEN CURRENT ROW AND 2 FOLLOWING) FROM t ORDER BY id;
