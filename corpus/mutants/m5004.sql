-- mutant 5004: sliding-window json_group_array/object with escaped quotes must remove exactly one element
CREATE TABLE t(id INTEGER PRIMARY KEY, k TEXT, v TEXT);
INSERT INTO t VALUES(1,'a"1','x"'),(2,'b"2','y'),(3,'c3','z"z'),(4,'d\"4','w\'),(5,'e"""5','"'),(6,'f','plain');
SELECT id, json_group_array(v) OVER (ORDER BY id ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) FROM t ORDER BY id;
SELECT id, json_group_array(v) OVER (ORDER BY id ROWS BETWEEN 2 PRECEDING AND CURRENT ROW) FROM t ORDER BY id;
SELECT id, json_group_object(k,v) OVER (ORDER BY id ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) FROM t ORDER BY id;
SELECT id, json(jsonb_group_array(k) OVER (ORDER BY id ROWS BETWEEN 1 PRECEDING AND CURRENT ROW)) FROM t ORDER BY id;
