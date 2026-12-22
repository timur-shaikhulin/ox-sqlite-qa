-- mutant 5001: JSONB container whose payload becomes exactly 256 bytes gets a 1-byte size header (size 0)
SELECT hex(substr(jsonb(json_array(printf('%.*c',254,'x'))),1,6)), length(jsonb(json_array(printf('%.*c',254,'x'))));
SELECT json(json_array(json(json_array(printf('%.*c',254,'x')))));
SELECT json('["' || printf('%.*c',254,'y') || '"]');
SELECT json('{"a":"' || printf('%.*c',252,'z') || '"}');
CREATE TABLE t(id INTEGER PRIMARY KEY, j BLOB);
INSERT INTO t VALUES(1, jsonb('["' || printf('%.*c',254,'p') || '"]'));
INSERT INTO t VALUES(2, jsonb('{"a":"' || printf('%.*c',252,'q') || '"}'));
INSERT INTO t VALUES(3, jsonb_insert(jsonb('["' || printf('%.*c',250,'r') || '"]'), '$[#]', 'abc'));
INSERT INTO t VALUES(4, jsonb_set(jsonb('["' || printf('%.*c',260,'s') || '"]'), '$[0]', printf('%.*c',254,'s')));
SELECT id, length(j), hex(substr(j,1,4)), json_valid(j,8) FROM t ORDER BY id;
SELECT id, json(j) FROM t ORDER BY id;
