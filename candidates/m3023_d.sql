-- mutant 3023: stored effects of TEXT comparisons (CHECK error, generated columns, partial and expression index, UPDATE, DELETE, file bytes)
CREATE TABLE k(a TEXT, b TEXT, CHECK(a<>b));
INSERT INTO k VALUES('1.0','1');
SELECT quote(a), quote(b) FROM k ORDER BY rowid;
CREATE TABLE g(a TEXT, b TEXT, eq AS (a=b) STORED, lt AS (a<b) STORED);
INSERT INTO g VALUES('1.0','1'),('10','9'),('x','x');
SELECT quote(a), quote(b), eq, lt FROM g ORDER BY rowid;
CREATE TABLE p(a TEXT, b TEXT);
CREATE INDEX p_part ON p(a) WHERE a=b;
CREATE INDEX p_expr ON p((a<b));
INSERT INTO p VALUES('1.0','1'),('10','9'),('x','x'),(' 3','3');
SELECT count(*) FROM p INDEXED BY p_part WHERE a=b;
UPDATE p SET b=b||'!' WHERE a<b;
SELECT quote(a), quote(b) FROM p ORDER BY rowid;
DELETE FROM p WHERE a=b;
SELECT changes();
SELECT quote(a), quote(b) FROM p ORDER BY rowid;
PRAGMA integrity_check;
