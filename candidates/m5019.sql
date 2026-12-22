-- mutant 5019: old.col used only by an AFTER UPDATE trigger must be loaded
CREATE TABLE t(a,b,c);
CREATE TABLE log(x,y,z);
CREATE TRIGGER tr AFTER UPDATE ON t BEGIN INSERT INTO log VALUES(old.a, old.b, old.c); END;
INSERT INTO t VALUES(1,'bee','sea');
INSERT INTO t VALUES(2,3.5,x'0102');
UPDATE t SET a=a+10;
SELECT quote(x),quote(y),quote(z) FROM log ORDER BY rowid;
CREATE TABLE u(k,v,w);
CREATE TRIGGER tu AFTER UPDATE OF k ON u WHEN old.w>0 BEGIN INSERT INTO log VALUES('u', old.v, old.w); END;
INSERT INTO u VALUES(1,'vv',9);
UPDATE u SET k=2;
SELECT quote(x),quote(y),quote(z) FROM log ORDER BY rowid;
