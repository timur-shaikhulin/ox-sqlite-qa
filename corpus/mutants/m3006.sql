.mode quote
-- mutant 3006: arithmetic on text with an integer prefix (12abc) must stay INTEGER
SELECT '12abc'+1, typeof('12abc'+1);
SELECT '7 x'*3, '5q'-9, -'8z', '100_'/7, '17apples' % 5;
CREATE TABLE t(a TEXT);
INSERT INTO t VALUES('12abc'),('3 4'),('9,5'),('42');
SELECT a, a+0, typeof(a+0), a*2 FROM t ORDER BY rowid;
CREATE TABLE u(v);
INSERT INTO u SELECT a+1 FROM t;
SELECT v, typeof(v) FROM u ORDER BY rowid;
