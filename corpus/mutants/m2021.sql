-- mutant 2021: index seeks on text keys longer than 57 bytes (multi-byte serial type)
CREATE TABLE t(k TEXT PRIMARY KEY, v INTEGER) WITHOUT ROWID;
INSERT INTO t VALUES(printf('%.60c','a'),60),(printf('%.100c','a'),100),(printf('%.200c','a'),200),('b',1),('a',2);
SELECT v FROM t WHERE k=printf('%.60c','a');
SELECT v FROM t WHERE k=printf('%.100c','a');
SELECT v FROM t WHERE k=printf('%.200c','a');
SELECT v FROM t WHERE k='b';
SELECT v FROM t WHERE k>=printf('%.60c','a');
INSERT INTO t VALUES(printf('%.100c','a'),101);
SELECT length(k), v FROM t;
PRAGMA integrity_check;
