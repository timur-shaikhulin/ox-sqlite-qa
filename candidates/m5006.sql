-- mutant 5006: json_patch must skip new null members and keep new true members
SELECT json_patch('{}','{"a":null}');
SELECT json_patch('{}','{"a":true}');
SELECT json_patch('{"x":1}','{"a":null,"b":true,"c":false,"d":2}');
SELECT json_patch('{"x":{"y":1}}','{"x":{"n":null,"t":true}}');
SELECT json_patch('[1]','{"n":null,"t":true,"o":{"m":null,"u":true}}');
CREATE TABLE t(j BLOB);
INSERT INTO t VALUES(jsonb_patch('{"k":0}','{"n":null,"t":true}'));
SELECT hex(j), json(j) FROM t;
