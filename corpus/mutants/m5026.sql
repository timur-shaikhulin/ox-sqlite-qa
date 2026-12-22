-- mutant 5026: negative inexact RTREE upper bounds must be rounded up, not down
CREATE VIRTUAL TABLE r USING rtree(id, x0, x1);
INSERT INTO r VALUES(1,-1.0,-0.1);
INSERT INTO r VALUES(2,-2.0,-0.3);
INSERT INTO r VALUES(3,-200000000.0,-99999999.0);
SELECT id, printf('%.17g',x0), printf('%.17g',x1) FROM r ORDER BY id;
SELECT id FROM r WHERE x1>=-0.1 ORDER BY id;
SELECT id FROM r WHERE x1>=-0.3 ORDER BY id;
SELECT id FROM r WHERE x1>=-99999999.0 ORDER BY id;
