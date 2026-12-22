.mode quote
-- mutant 3009: max() must keep the first of equal maxima (bare columns and value type come from that row)
CREATE TABLE t(id INTEGER PRIMARY KEY, x, y TEXT);
INSERT INTO t VALUES(1, 5, 'first'),(2, 3, 'low'),(3, 5.0, 'second'),(4, 1, 'last');
SELECT max(x), typeof(max(x)) FROM t;
SELECT max(x), y, id FROM t;
SELECT min(x), y, id FROM t;
CREATE TABLE s(id INTEGER PRIMARY KEY, g, w TEXT COLLATE NOCASE);
INSERT INTO s VALUES(1,1,'abc'),(2,1,'ABC'),(3,2,'Q'),(4,2,'q');
SELECT g, max(w), id FROM s GROUP BY g ORDER BY g;
