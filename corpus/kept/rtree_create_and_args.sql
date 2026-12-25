-- R-Tree: module arguments, column counts at each limit, shadow tables, node
-- sizes per page size, rename, drop, temp and attached databases, reconnect,
-- and the scalar functions rtreenode, rtreedepth and rtreecheck with odd input.
.headers off
.nullvalue NULL
PRAGMA page_size=4096;

-- 1. number of columns, both modules
CREATE VIRTUAL TABLE e0 USING rtree;
CREATE VIRTUAL TABLE e0 USING rtree();
CREATE VIRTUAL TABLE e1 USING rtree(id);
CREATE VIRTUAL TABLE e2 USING rtree(id,a);
CREATE VIRTUAL TABLE e3 USING rtree(id,a,+b);
CREATE VIRTUAL TABLE e3 USING rtree(id,+a,+b);
CREATE VIRTUAL TABLE e4 USING rtree(id,a,b,c);
CREATE VIRTUAL TABLE e4 USING rtree(id,a,b,c,+d);
CREATE VIRTUAL TABLE e6 USING rtree(id,a,b,c,d,e);
CREATE VIRTUAL TABLE e10 USING rtree(id,a0,a1,b0,b1,c0,c1,d0,d1,e0);
CREATE VIRTUAL TABLE e12 USING rtree(id,a0,a1,b0,b1,c0,c1,d0,d1,e0,e1,f0);
CREATE VIRTUAL TABLE e13 USING rtree(id,a0,a1,b0,b1,c0,c1,d0,d1,e0,e1,f0,f1);
CREATE VIRTUAL TABLE e13 USING rtree_i32(id,a0,a1,b0,b1,c0,c1,d0,d1,e0,e1,f0,f1);
CREATE VIRTUAL TABLE e2 USING rtree_i32(id,a);
CREATE VIRTUAL TABLE e4 USING rtree_i32(id,a,b,c);
CREATE VIRTUAL TABLE e5 USING rtree(id,a,b,+x,c,d);
CREATE VIRTUAL TABLE e5 USING rtree(id,a,b,+x,c);
CREATE VIRTUAL TABLE e5 USING rtree_i32(id,a,b,+x,c,d);
CREATE VIRTUAL TABLE e6 USING rtree(id,a,a);
CREATE VIRTUAL TABLE e7 USING rtree(id,a,b,+a);
CREATE VIRTUAL TABLE g USING geopoly(a,b);
SELECT geopoly_area('[[0,0],[1,0],[1,1],[0,0]]');
SELECT count(*) FROM sqlite_schema;

-- 2. one to five dimensions, both modules
CREATE VIRTUAL TABLE f1 USING rtree(id,a0,a1);
CREATE VIRTUAL TABLE f2 USING rtree(id,a0,a1,b0,b1);
CREATE VIRTUAL TABLE f3 USING rtree(id,a0,a1,b0,b1,c0,c1);
CREATE VIRTUAL TABLE f4 USING rtree(id,a0,a1,b0,b1,c0,c1,d0,d1);
CREATE VIRTUAL TABLE f5 USING rtree(id,a0,a1,b0,b1,c0,c1,d0,d1,e0,e1);
CREATE VIRTUAL TABLE i1 USING rtree_i32(id,a0,a1);
CREATE VIRTUAL TABLE i2 USING rtree_i32(id,a0,a1,b0,b1);
CREATE VIRTUAL TABLE i3 USING rtree_i32(id,a0,a1,b0,b1,c0,c1);
CREATE VIRTUAL TABLE i4 USING rtree_i32(id,a0,a1,b0,b1,c0,c1,d0,d1);
CREATE VIRTUAL TABLE i5 USING rtree_i32(id,a0,a1,b0,b1,c0,c1,d0,d1,e0,e1,+note);
SELECT type,name,tbl_name,sql FROM sqlite_schema ORDER BY name;
SELECT 'f1',nodeno,length(data),hex(substr(data,1,8)) FROM f1_node;
SELECT 'f2',nodeno,length(data) FROM f2_node;
SELECT 'f3',nodeno,length(data) FROM f3_node;
SELECT 'f4',nodeno,length(data) FROM f4_node;
SELECT 'f5',nodeno,length(data) FROM f5_node;
SELECT 'i1',nodeno,length(data) FROM i1_node;
SELECT 'i2',nodeno,length(data) FROM i2_node;
SELECT 'i3',nodeno,length(data) FROM i3_node;
SELECT 'i4',nodeno,length(data) FROM i4_node;
SELECT 'i5',nodeno,length(data) FROM i5_node;
INSERT INTO f1 VALUES(1,-1.5,2.25);
INSERT INTO f2 VALUES(2,-1.5,2.25,3,4);
INSERT INTO f3 VALUES(3,-1.5,2.25,3,4,-5,5);
INSERT INTO f4 VALUES(4,-1.5,2.25,3,4,-5,5,7,7);
INSERT INTO f5 VALUES(5,-1.5,2.25,3,4,-5,5,7,7,-9,-8);
INSERT INTO i1 VALUES(-1,-15,22);
INSERT INTO i2 VALUES(-2,-15,22,3,4);
INSERT INTO i3 VALUES(-3,-15,22,3,4,-5,5);
INSERT INTO i4 VALUES(-4,-15,22,3,4,-5,5,7,7);
INSERT INTO i5 VALUES(-5,-15,22,3,4,-5,5,7,7,-9,-8,'five');
.mode quote
SELECT * FROM f1;
SELECT * FROM f2;
SELECT * FROM f3;
SELECT * FROM f4;
SELECT * FROM f5;
SELECT * FROM i1;
SELECT * FROM i2;
SELECT * FROM i3;
SELECT * FROM i4;
SELECT * FROM i5;
.mode list
SELECT hex(substr(data,1,4+16)) FROM f1_node;
SELECT hex(substr(data,1,4+48)) FROM f5_node;
SELECT hex(substr(data,1,4+16)) FROM i1_node;
SELECT hex(substr(data,1,4+48)) FROM i5_node;
SELECT rtreenode(1,data) FROM f1_node;
SELECT rtreenode(2,data) FROM f2_node;
SELECT rtreenode(3,data) FROM f3_node;
SELECT rtreenode(4,data) FROM f4_node;
SELECT rtreenode(5,data) FROM f5_node;
SELECT rtreecheck('f1'),rtreecheck('f2'),rtreecheck('f3'),rtreecheck('f4'),rtreecheck('f5');
SELECT rtreecheck('i1'),rtreecheck('i2'),rtreecheck('i3'),rtreecheck('i4'),rtreecheck('i5');
SELECT cid,name,type,"notnull",dflt_value,pk FROM pragma_table_info('f5') ORDER BY cid;
SELECT cid,name,type,"notnull",dflt_value,pk FROM pragma_table_info('i5') ORDER BY cid;
SELECT cid,name,type,pk FROM pragma_table_info('i5_rowid') ORDER BY cid;
SELECT name,type,ncol,wr,strict FROM pragma_table_list WHERE name LIKE 'f1%' ORDER BY name;

-- 3. argument spelling: quoted names, type words, spaces, comments, keywords
CREATE VIRTUAL TABLE s1 USING rtree("the id" , "min x" , [max x] , + "the note" , +kind INTEGER, + plain);
INSERT INTO s1 VALUES(7,1,2,'n','12','p');
.headers on
SELECT * FROM s1;
SELECT rowid,"the id","min x","max x","the note",kind,typeof(kind) AS t FROM s1;
.headers off
CREATE VIRTUAL TABLE s2 USING RTREE(id INTEGER,x0 REAL,x1 REAL,+a TEXT NOT NULL DEFAULT 'q');
INSERT INTO s2(id,x0,x1) VALUES(1,2,3);
INSERT INTO s2 VALUES(2,2,3,NULL);
SELECT *,typeof(a) FROM s2 ORDER BY id;
CREATE VIRTUAL TABLE "odd 'name" USING rtree(id,x0,x1);
INSERT INTO "odd 'name" VALUES(1,2,3);
SELECT rtreecheck('odd ''name');
SELECT name FROM sqlite_schema WHERE name LIKE 'odd%' ORDER BY name;
DROP TABLE "odd 'name";
SELECT count(*) FROM sqlite_schema WHERE name LIKE 'odd%';

-- 4. the auxiliary column limit: 100 arguments are taken, 101 are refused
CREATE VIRTUAL TABLE w100 USING rtree(id,x0,x1,
+a01,+a02,+a03,+a04,+a05,+a06,+a07,+a08,+a09,+a10,+a11,+a12,+a13,+a14,+a15,+a16,+a17,+a18,+a19,+a20,
+a21,+a22,+a23,+a24,+a25,+a26,+a27,+a28,+a29,+a30,+a31,+a32,+a33,+a34,+a35,+a36,+a37,+a38,+a39,+a40,
+a41,+a42,+a43,+a44,+a45,+a46,+a47,+a48,+a49,+a50,+a51,+a52,+a53,+a54,+a55,+a56,+a57,+a58,+a59,+a60,
+a61,+a62,+a63,+a64,+a65,+a66,+a67,+a68,+a69,+a70,+a71,+a72,+a73,+a74,+a75,+a76,+a77,+a78,+a79,+a80,
+a81,+a82,+a83,+a84,+a85,+a86,+a87,+a88,+a89,+a90,+a91,+a92,+a93,+a94,+a95,+a96,+a97);
CREATE VIRTUAL TABLE w101 USING rtree(id,x0,x1,
+a01,+a02,+a03,+a04,+a05,+a06,+a07,+a08,+a09,+a10,+a11,+a12,+a13,+a14,+a15,+a16,+a17,+a18,+a19,+a20,
+a21,+a22,+a23,+a24,+a25,+a26,+a27,+a28,+a29,+a30,+a31,+a32,+a33,+a34,+a35,+a36,+a37,+a38,+a39,+a40,
+a41,+a42,+a43,+a44,+a45,+a46,+a47,+a48,+a49,+a50,+a51,+a52,+a53,+a54,+a55,+a56,+a57,+a58,+a59,+a60,
+a61,+a62,+a63,+a64,+a65,+a66,+a67,+a68,+a69,+a70,+a71,+a72,+a73,+a74,+a75,+a76,+a77,+a78,+a79,+a80,
+a81,+a82,+a83,+a84,+a85,+a86,+a87,+a88,+a89,+a90,+a91,+a92,+a93,+a94,+a95,+a96,+a97,+a98);
INSERT INTO w100(id,x0,x1,a01,a02,a50,a96,a97) VALUES(1,0,1,'first',2,50.5,x'96','last');
INSERT INTO w100(id,x0,x1,a97) VALUES(2,1,2,97);
SELECT id,x0,x1,a01,a02,a03,a49,a50,a51,hex(a96),a97 FROM w100 ORDER BY id;
UPDATE w100 SET a97='changed',a49=49 WHERE id=1;
SELECT id,a01,a49,a50,a97 FROM w100 ORDER BY id;
SELECT count(*) FROM pragma_table_info('w100');
SELECT cid,name FROM pragma_table_info('w100_rowid') WHERE cid IN(0,1,2,50,98) ORDER BY cid;
SELECT rtreecheck('w100');

-- 5. name clashes and rename
CREATE TABLE busy_node(x);
CREATE VIRTUAL TABLE busy USING rtree(id,x0,x1);
SELECT name FROM sqlite_schema WHERE name LIKE 'busy%' ORDER BY name;
CREATE VIRTUAL TABLE f1 USING rtree(id,x0,x1);
CREATE VIRTUAL TABLE IF NOT EXISTS f1 USING rtree(id,x0,x1);
CREATE VIRTUAL TABLE IF NOT EXISTS n1 USING rtree(id,x0,x1,+t);
INSERT INTO n1 VALUES(1,10,20,'a'),(2,15,25,'b');
ALTER TABLE n1 RENAME TO n2;
SELECT name,sql FROM sqlite_schema WHERE name LIKE 'n_' OR name LIKE 'n__%' ORDER BY name;
SELECT * FROM n2 ORDER BY id;
INSERT INTO n2 VALUES(3,0,1,'c');
UPDATE n2 SET x1=99 WHERE id=1;
DELETE FROM n2 WHERE id=2;
SELECT * FROM n2 ORDER BY id;
SELECT rtreecheck('n2');
SELECT * FROM n1;
ALTER TABLE n2 RENAME TO "n 3's";
SELECT * FROM "n 3's" ORDER BY id;
INSERT INTO "n 3's" VALUES(4,5,6,'d');
SELECT name FROM sqlite_schema WHERE name LIKE 'n 3%' ORDER BY name;
ALTER TABLE "n 3's" ADD COLUMN zz;
ALTER TABLE "n 3's" DROP COLUMN t;
ALTER TABLE "n 3's" RENAME COLUMN t TO u;
CREATE INDEX nope ON f1(a0);
CREATE TABLE f1_extra(a);
CREATE TABLE f1_parent(a);
DROP TABLE "n 3's";
SELECT count(*) FROM sqlite_schema WHERE name LIKE 'n 3%';

-- 6. rename and drop inside a transaction
BEGIN;
ALTER TABLE f3 RENAME TO f3b;
INSERT INTO f3b VALUES(33,1,2,3,4,5,6);
SELECT * FROM f3b ORDER BY id;
ROLLBACK;
SELECT * FROM f3 ORDER BY id;
BEGIN;
DROP TABLE f3;
SELECT count(*) FROM sqlite_schema WHERE name LIKE 'f3%';
ROLLBACK;
SELECT * FROM f3 ORDER BY id;
SELECT rtreecheck('f3');

-- 7. temp and attached trees, and node sizes for other page sizes
CREATE VIRTUAL TABLE temp.tt USING rtree(id,x0,x1);
INSERT INTO tt VALUES(1,2,3);
SELECT * FROM temp.tt;
SELECT rtreecheck('temp','tt'),rtreecheck('main','f1');
SELECT rtreecheck('tt');
ATTACH ':memory:' AS p512;
PRAGMA p512.page_size=512;
CREATE VIRTUAL TABLE p512.r1 USING rtree(id,a0,a1);
CREATE VIRTUAL TABLE p512.r5 USING rtree(id,a0,a1,b0,b1,c0,c1,d0,d1,e0,e1);
ATTACH ':memory:' AS p1024;
PRAGMA p1024.page_size=1024;
CREATE VIRTUAL TABLE p1024.r1 USING rtree(id,a0,a1);
CREATE VIRTUAL TABLE p1024.r2 USING rtree_i32(id,a0,a1,b0,b1);
ATTACH ':memory:' AS p64k;
PRAGMA p64k.page_size=65536;
CREATE VIRTUAL TABLE p64k.r5 USING rtree(id,a0,a1,b0,b1,c0,c1,d0,d1,e0,e1);
SELECT length(data) FROM p512.r1_node;
SELECT length(data) FROM p512.r5_node;
SELECT length(data) FROM p1024.r1_node;
SELECT length(data) FROM p1024.r2_node;
SELECT length(data) FROM p64k.r5_node;
INSERT INTO p512.r5 VALUES(1,0,1,2,3,4,5,6,7,8,9);
SELECT * FROM p512.r5;
SELECT rtreecheck('p512','r5');
SELECT rtreecheck('main','r5');
DETACH p64k;

-- 8. reconnect with an unchanged and with an undersized root node
CREATE VIRTUAL TABLE u USING rtree(id,a0,a1,b0,b1);
INSERT INTO u VALUES(1,1,2,3,4),(2,5,6,7,8);
PRAGMA writable_schema=RESET;
SELECT * FROM u ORDER BY id;
UPDATE u_node SET data=substr(data,1,448) WHERE nodeno=1;
PRAGMA writable_schema=RESET;
SELECT * FROM u ORDER BY id;
INSERT INTO u VALUES(3,0,1,0,1);
SELECT rtreecheck('u');
SELECT rtreenode(2,data) FROM u_node;
UPDATE u_node SET data=substr(data,1,447) WHERE nodeno=1;
PRAGMA writable_schema=RESET;
SELECT * FROM u ORDER BY id;
UPDATE u_node SET data=NULL WHERE nodeno=1;
PRAGMA writable_schema=RESET;
SELECT * FROM u ORDER BY id;
DELETE FROM u_node;
PRAGMA writable_schema=RESET;
SELECT * FROM u ORDER BY id;

-- 9. rtreenode
SELECT rtreenode(1,x'0000'),rtreenode(1,x'000000'),quote(rtreenode(1,x'00000000'));
SELECT rtreenode(2,x'0000000100000000000000053F80000040000000BF80000000000000');
SELECT rtreenode(2,x'0000000100000000000000053F80000040000000BF800000000000');
SELECT rtreenode(2,x'0000000200000000000000053F80000040000000BF80000000000000');
SELECT rtreenode(1,x'0000000100000000000000053F80000040000000BF80000000000000');
SELECT rtreenode(3,x'0000000100000000000000053F80000040000000BF80000000000000');
SELECT rtreenode(1,x'00000002FFFFFFFFFFFFFFFF3DCCCCCD7F7FFFFF7FFFFFFFFFFFFFFFFF7FFFFF7F800000');
SELECT rtreenode(1,x'0000000180000000000000004B8000014B800000');
SELECT rtreenode(1,x'0000000100000000000000018000000000000001');
SELECT rtreenode(0,data),rtreenode(-1,data),rtreenode(6,data) FROM f1_node;
SELECT rtreenode(5,data) IS NULL,rtreenode('1',data),rtreenode(1.9,data) FROM f1_node;
SELECT rtreenode(NULL,data),rtreenode(1,NULL),rtreenode(1,'abcdefgh') FROM f1_node;
SELECT rtreenode(1);
SELECT rtreenode(1,x'00',2);

-- 10. rtreedepth
SELECT rtreedepth(x'0000'),rtreedepth(x'0001'),rtreedepth(x'0100'),rtreedepth(x'FFFF'),rtreedepth(x'0028FF');
SELECT rtreedepth(data),typeof(rtreedepth(data)) FROM f1_node;
SELECT rtreedepth(x'00');
SELECT rtreedepth(x'');
SELECT rtreedepth(NULL);
SELECT rtreedepth('text');
SELECT rtreedepth(12345);
SELECT rtreedepth();
SELECT rtreedepth(x'0000',1);

-- 11. rtreecheck arguments and tables that are not trees
CREATE TABLE plain(a,b);
CREATE TABLE one_col(a);
CREATE TABLE even_col(a,b,c,d);
SELECT rtreecheck();
SELECT rtreecheck('main','f1','x');
SELECT rtreecheck('missing');
SELECT rtreecheck('nodb','f1');
SELECT rtreecheck('one_col');
SELECT rtreecheck('plain');
SELECT rtreecheck('even_col');
SELECT rtreecheck(NULL);
SELECT rtreecheck('F1'),rtreecheck('MAIN','f1');
CREATE VIEW vw AS SELECT * FROM f1;
SELECT rtreecheck('vw');
PRAGMA integrity_check;
