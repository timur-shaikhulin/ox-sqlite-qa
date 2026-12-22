-- mutant 4002: %g switches to exponent form one decade late (1e-05 rendered as 0.00001)
SELECT printf('%g',1e-05), printf('%g',-1e-05), printf('%!g',9.5e-05), printf('%g',1e-04), printf('%g',1e-06);
SELECT printf('%.3g',1.25e-05), printf('%#g',1e-05), printf('%G',1e-05);
SELECT 1e-05, -5.5e-05, 0.0001, CAST(1e-05 AS TEXT), quote(1e-05);
CREATE TABLE t(a TEXT);
INSERT INTO t VALUES(1e-05),(2.5e-05),(0.0001);
SELECT a, length(a) FROM t ORDER BY rowid;
