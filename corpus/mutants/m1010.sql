-- mutant 1010: payload whose overflow surplus equals maxLocal must keep maxLocal bytes on the page (table and index, 4096 and 512 byte pages)
CREATE TABLE t(x TEXT);
INSERT INTO t VALUES(printf('%.8150c','a'));
SELECT length(x), substr(x,-5) FROM t;
CREATE TABLE w(k TEXT PRIMARY KEY) WITHOUT ROWID;
INSERT INTO w VALUES(printf('%.5091c','k'));
SELECT length(k), substr(k,-5) FROM w;
ATTACH 'b.db' AS b;
PRAGMA b.page_size=512;
CREATE TABLE b.t(x TEXT);
INSERT INTO b.t VALUES(printf('%.982c','b'));
SELECT length(x), substr(x,-5) FROM b.t;
CREATE TABLE b.w(k TEXT PRIMARY KEY) WITHOUT ROWID;
INSERT INTO b.w VALUES(printf('%.607c','m'));
SELECT length(k), substr(k,-5) FROM b.w;
PRAGMA integrity_check;
