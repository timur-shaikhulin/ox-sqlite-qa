-- R-Tree queries: every operator on every coordinate with bounds equal to,
-- just below and just above stored values, the same query through the index
-- and as a plain scan, odd operands, rowid lookups, many constraints, query
-- plans before and after ANALYZE, and joins of two trees.
.headers off
.nullvalue NULL
PRAGMA page_size=512;

-- 1. a grid of boxes, deep enough for interior nodes, in both types
CREATE VIRTUAL TABLE f USING rtree(id,a0,a1,b0,b1,c0,c1,+tag);
CREATE VIRTUAL TABLE g USING rtree_i32(id,a0,a1,b0,b1,c0,c1,+tag);
WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<1500)
INSERT INTO g SELECT i,(i*7919)%201-100,(i*7919)%201-100+i%5,(i*104729)%401-200,(i*104729)%401-200+i%7,i%31,i%31+i%3,'t'||(i%10) FROM n;
INSERT INTO f SELECT id,a0*0.5,a1*0.5,b0*0.25,b1*0.25,c0+0.1,c1+0.1,tag FROM g ORDER BY id;
SELECT rtreecheck('f'),rtreecheck('g');
SELECT rtreedepth(data) FROM f_node WHERE nodeno=1;
SELECT rtreedepth(data) FROM g_node WHERE nodeno=1;
SELECT count(*) FROM f_node;
SELECT count(*) FROM g_node;

-- 2. each operator on each column. The index answer is printed next to the
-- answer of a scan (+col), as count and as sum of ids.
CREATE TABLE q(v);
INSERT INTO q VALUES(-101),(-100),(-99.9999),(-100.0001),(-50),(-50.5),(-49.5),(-1),(-0.5),(0),(0.1),(0.5),(1),(2),(24.75),(25),(30),(30.1),(31.1),(32.1),(32.2),(49.99),(50),(50.5),(51),(51.75),(52),(100),(100.5),(104),(105),(206),(207);
CREATE TABLE a(k INTEGER PRIMARY KEY,id INT,a0,a1,b0,b1,c0,c1);
INSERT INTO a SELECT id,id,a0,a1,b0,b1,c0,c1 FROM f;
SELECT 'fa0=',v,(SELECT count(*)||'/'||total(id) FROM f WHERE a0=v),(SELECT count(*)||'/'||total(id) FROM a WHERE a0=v) FROM q ORDER BY v;
SELECT 'fa0<',v,(SELECT count(*)||'/'||total(id) FROM f WHERE a0<v),(SELECT count(*)||'/'||total(id) FROM a WHERE a0<v) FROM q ORDER BY v;
SELECT 'fa0<=',v,(SELECT count(*)||'/'||total(id) FROM f WHERE a0<=v),(SELECT count(*)||'/'||total(id) FROM a WHERE a0<=v) FROM q ORDER BY v;
SELECT 'fa0>',v,(SELECT count(*)||'/'||total(id) FROM f WHERE a0>v),(SELECT count(*)||'/'||total(id) FROM a WHERE a0>v) FROM q ORDER BY v;
SELECT 'fa0>=',v,(SELECT count(*)||'/'||total(id) FROM f WHERE a0>=v),(SELECT count(*)||'/'||total(id) FROM a WHERE a0>=v) FROM q ORDER BY v;
SELECT 'fa1=',v,(SELECT count(*)||'/'||total(id) FROM f WHERE a1=v),(SELECT count(*)||'/'||total(id) FROM a WHERE a1=v) FROM q ORDER BY v;
SELECT 'fa1<',v,(SELECT count(*)||'/'||total(id) FROM f WHERE a1<v),(SELECT count(*)||'/'||total(id) FROM a WHERE a1<v) FROM q ORDER BY v;
SELECT 'fa1<=',v,(SELECT count(*)||'/'||total(id) FROM f WHERE a1<=v),(SELECT count(*)||'/'||total(id) FROM a WHERE a1<=v) FROM q ORDER BY v;
SELECT 'fa1>',v,(SELECT count(*)||'/'||total(id) FROM f WHERE a1>v),(SELECT count(*)||'/'||total(id) FROM a WHERE a1>v) FROM q ORDER BY v;
SELECT 'fa1>=',v,(SELECT count(*)||'/'||total(id) FROM f WHERE a1>=v),(SELECT count(*)||'/'||total(id) FROM a WHERE a1>=v) FROM q ORDER BY v;
SELECT 'fb0',v,(SELECT total(id) FROM f WHERE b0=v),(SELECT total(id) FROM f WHERE b0<v),(SELECT total(id) FROM f WHERE b0<=v),(SELECT total(id) FROM f WHERE b0>v),(SELECT total(id) FROM f WHERE b0>=v) FROM q ORDER BY v;
SELECT 'ab0',v,(SELECT total(id) FROM a WHERE b0=v),(SELECT total(id) FROM a WHERE b0<v),(SELECT total(id) FROM a WHERE b0<=v),(SELECT total(id) FROM a WHERE b0>v),(SELECT total(id) FROM a WHERE b0>=v) FROM q ORDER BY v;
SELECT 'fb1',v,(SELECT total(id) FROM f WHERE b1=v),(SELECT total(id) FROM f WHERE b1<v),(SELECT total(id) FROM f WHERE b1<=v),(SELECT total(id) FROM f WHERE b1>v),(SELECT total(id) FROM f WHERE b1>=v) FROM q ORDER BY v;
SELECT 'fc0',v,(SELECT total(id) FROM f WHERE c0=v),(SELECT total(id) FROM f WHERE c0<v),(SELECT total(id) FROM f WHERE c0<=v),(SELECT total(id) FROM f WHERE c0>v),(SELECT total(id) FROM f WHERE c0>=v) FROM q ORDER BY v;
SELECT 'fc1',v,(SELECT total(id) FROM f WHERE c1=v),(SELECT total(id) FROM f WHERE c1<v),(SELECT total(id) FROM f WHERE c1<=v),(SELECT total(id) FROM f WHERE c1>v),(SELECT total(id) FROM f WHERE c1>=v) FROM q ORDER BY v;
SELECT 'ga0',v,(SELECT total(id) FROM g WHERE a0=v),(SELECT total(id) FROM g WHERE a0<v),(SELECT total(id) FROM g WHERE a0<=v),(SELECT total(id) FROM g WHERE a0>v),(SELECT total(id) FROM g WHERE a0>=v) FROM q ORDER BY v;
SELECT 'ga1',v,(SELECT total(id) FROM g WHERE a1=v),(SELECT total(id) FROM g WHERE a1<v),(SELECT total(id) FROM g WHERE a1<=v),(SELECT total(id) FROM g WHERE a1>v),(SELECT total(id) FROM g WHERE a1>=v) FROM q ORDER BY v;
SELECT 'gb0',v,(SELECT total(id) FROM g WHERE b0=v),(SELECT total(id) FROM g WHERE b0<v),(SELECT total(id) FROM g WHERE b0<=v),(SELECT total(id) FROM g WHERE b0>v),(SELECT total(id) FROM g WHERE b0>=v) FROM q ORDER BY v;
SELECT 'gb1',v,(SELECT total(id) FROM g WHERE b1=v),(SELECT total(id) FROM g WHERE b1<v),(SELECT total(id) FROM g WHERE b1<=v),(SELECT total(id) FROM g WHERE b1>v),(SELECT total(id) FROM g WHERE b1>=v) FROM q ORDER BY v;
SELECT 'gc0',v,(SELECT total(id) FROM g WHERE c0=v),(SELECT total(id) FROM g WHERE c0<v),(SELECT total(id) FROM g WHERE c0<=v),(SELECT total(id) FROM g WHERE c0>v),(SELECT total(id) FROM g WHERE c0>=v) FROM q ORDER BY v;
SELECT 'gc1',v,(SELECT total(id) FROM g WHERE c1=v),(SELECT total(id) FROM g WHERE c1<v),(SELECT total(id) FROM g WHERE c1<=v),(SELECT total(id) FROM g WHERE c1>v),(SELECT total(id) FROM g WHERE c1>=v) FROM q ORDER BY v;

-- 3. rows themselves, at both ends of the range
SELECT * FROM f WHERE a0<=-49.5 ORDER BY id;
SELECT * FROM f WHERE a0<-49.5 ORDER BY id;
SELECT * FROM f WHERE a1>=51.5 ORDER BY id;
SELECT * FROM f WHERE a1>51.5 ORDER BY id;
SELECT * FROM g WHERE a0=-100 ORDER BY id;
SELECT * FROM g WHERE b1>=205 ORDER BY id;
SELECT * FROM g WHERE b1>205 ORDER BY id;
SELECT id,a0,a1 FROM f WHERE a0 BETWEEN 10 AND 10.5 ORDER BY id;
SELECT id,a0,a1 FROM f WHERE a0 BETWEEN 10.5 AND 10 ORDER BY id;
SELECT id,a0,a1,b0,b1 FROM f WHERE a0<=3 AND a1>=3 AND b0<=-7 AND b1>=-7 ORDER BY id;
SELECT id,a0,a1,b0,b1,c0,c1 FROM g WHERE a0 BETWEEN 0 AND 20 AND b0 BETWEEN 0 AND 40 AND c0 BETWEEN 3 AND 12 ORDER BY id;
SELECT id,c0,c1 FROM f WHERE c0=0.1 ORDER BY id LIMIT 5;
SELECT id,c0,c1 FROM f WHERE c0<=0.1 ORDER BY id LIMIT 5;
SELECT id,c0,c1 FROM f WHERE c1>=32.1 AND b0>0 ORDER BY id LIMIT 5;
SELECT id,c0,c1 FROM f WHERE c1>32.1 AND b0>0 ORDER BY id LIMIT 5;
SELECT id FROM g WHERE a0<>-100 AND a0<-97 ORDER BY id;
SELECT id FROM g WHERE a0 IN(-100,100) ORDER BY id;
SELECT id FROM g WHERE a0=-100 OR b1>=206 ORDER BY id;
SELECT id FROM g WHERE a0 IS -100 ORDER BY id;
SELECT count(*) FROM g WHERE a0 IS NOT NULL;
SELECT count(*) FROM g WHERE a0 IS NULL;
SELECT count(*) FROM g WHERE a0<=a1;
SELECT count(*) FROM g WHERE a0=a1 AND b0=b1 AND c0=c1;
SELECT tag,count(*),sum(a0),min(b0),max(b1) FROM g WHERE a0>0 GROUP BY tag ORDER BY tag;
SELECT id,tag FROM g WHERE tag='t3' AND a0>=95 ORDER BY id;
SELECT id FROM g WHERE a0>=90 ORDER BY a0 DESC,b0,id LIMIT 12 OFFSET 3;
SELECT total(id) FROM g WHERE a0>=-100 AND a0<=100 AND a1>=-100 AND a1<=104;

-- 4. operands which are not numbers
SELECT 'null',(SELECT count(*) FROM f WHERE a0=NULL),(SELECT count(*) FROM f WHERE a0<NULL),(SELECT count(*) FROM f WHERE a0<=NULL),(SELECT count(*) FROM f WHERE a0>NULL),(SELECT count(*) FROM f WHERE a0>=NULL);
SELECT 'text',(SELECT count(*) FROM f WHERE a0='abc'),(SELECT count(*) FROM f WHERE a0<'abc'),(SELECT count(*) FROM f WHERE a0<='abc'),(SELECT count(*) FROM f WHERE a0>'abc'),(SELECT count(*) FROM f WHERE a0>='abc');
SELECT 'number text',(SELECT count(*) FROM f WHERE a0='10'),(SELECT count(*) FROM f WHERE a0<'10'),(SELECT count(*) FROM f WHERE a0<='10'),(SELECT count(*) FROM f WHERE a0>'10'),(SELECT count(*) FROM f WHERE a0>='10');
SELECT 'cast text',(SELECT count(*) FROM g WHERE a0=CAST('10' AS TEXT)),(SELECT count(*) FROM g WHERE a0<CAST('10' AS TEXT)),(SELECT count(*) FROM g WHERE a0>=CAST('10.0' AS TEXT));
SELECT 'empty text',(SELECT count(*) FROM f WHERE a0=''),(SELECT count(*) FROM f WHERE a0<''),(SELECT count(*) FROM f WHERE a0>'');
SELECT 'blob',(SELECT count(*) FROM f WHERE a0=x'31'),(SELECT count(*) FROM f WHERE a0<x'31'),(SELECT count(*) FROM f WHERE a0<=x'31'),(SELECT count(*) FROM f WHERE a0>x'31'),(SELECT count(*) FROM f WHERE a0>=x'31');
SELECT 'inf',(SELECT count(*) FROM f WHERE a0<9e999),(SELECT count(*) FROM f WHERE a0>=9e999),(SELECT count(*) FROM f WHERE a0>-9e999),(SELECT count(*) FROM f WHERE a0<=-9e999);
CREATE TABLE odd(k INTEGER PRIMARY KEY,v);
INSERT INTO odd VALUES(1,NULL),(2,'abc'),(3,'10'),(4,x'3130'),(5,10),(6,10.0),(7,''),(8,9223372036854775807),(9,-9223372036854775808),(10,'1e1');
SELECT k,quote(v),(SELECT count(*) FROM g WHERE a0=v),(SELECT count(*) FROM g WHERE a0<v),(SELECT count(*) FROM g WHERE a0<=v),(SELECT count(*) FROM g WHERE a0>v),(SELECT count(*) FROM g WHERE a0>=v) FROM odd ORDER BY k;
SELECT k,(SELECT count(*) FROM g WHERE a0>=v AND a1<9e999 AND b0<=v) FROM odd ORDER BY k;
SELECT id FROM f WHERE a0 MATCH 5;
SELECT id FROM f WHERE a0 MATCH NULL;
SELECT id FROM f WHERE id MATCH 'x';
SELECT id FROM f WHERE id MATCH x'00112233445566778899';
SELECT id FROM f WHERE tag MATCH 'x';

-- 5. integers which a double cannot hold, on both sides of 2^48 and 2^53
CREATE VIRTUAL TABLE big USING rtree(id,x0,x1);
INSERT INTO big VALUES(1,281474976710655,281474976710655),(2,281474976710656,281474976710656),(3,-281474976710656,-281474976710656),(4,9007199254740992,9007199254740992);
INSERT INTO big VALUES(5,-9007199254740992,-9007199254740992),(6,9223372036854775807,9223372036854775807),(7,-9223372036854775808,-9223372036854775808),(8,0,0);
SELECT id,printf('%.17g',x0),printf('%.17g',x1) FROM big ORDER BY id;
CREATE TABLE bv(v INTEGER);
INSERT INTO bv VALUES(281474976710654),(281474976710655),(281474976710656),(281474976710657),(-281474976710655),(-281474976710656),(-281474976710657);
INSERT INTO bv VALUES(9007199254740991),(9007199254740992),(9007199254740993),(-9007199254740991),(-9007199254740992),(-9007199254740993),(9223372036854775807),(-9223372036854775808);
SELECT v,'x0<',(SELECT group_concat(id,',' ORDER BY id) FROM big WHERE x0<v),'<=',(SELECT group_concat(id,',' ORDER BY id) FROM big WHERE x0<=v) FROM bv ORDER BY v;
SELECT v,'x0>',(SELECT group_concat(id,',' ORDER BY id) FROM big WHERE x0>v),'>=',(SELECT group_concat(id,',' ORDER BY id) FROM big WHERE x0>=v) FROM bv ORDER BY v;
SELECT v,'x1=',(SELECT group_concat(id,',' ORDER BY id) FROM big WHERE x1=v),'x0=',(SELECT group_concat(id,',' ORDER BY id) FROM big WHERE x0=v) FROM bv ORDER BY v;
SELECT id FROM big WHERE x0<9007199254740993 AND x1>-9007199254740993 ORDER BY id;

-- 6. lookup by id
SELECT * FROM f WHERE id=1;
SELECT * FROM f WHERE rowid=1500;
SELECT * FROM f WHERE id=0;
SELECT * FROM f WHERE id=1501;
SELECT k,(SELECT id FROM g WHERE id=v),(SELECT a0 FROM g WHERE rowid=v) FROM odd ORDER BY k;
SELECT id FROM f WHERE id=7.0;
SELECT id FROM f WHERE id=7.5;
SELECT id FROM f WHERE id='7';
SELECT id FROM f WHERE id='7.0';
SELECT id FROM f WHERE id='seven';
SELECT id FROM f WHERE id=x'37';
SELECT id FROM f WHERE id=NULL;
SELECT id FROM f WHERE id IS NULL;
SELECT id FROM f WHERE id=9.3e18;
SELECT id FROM f WHERE id=-9.3e18;
SELECT id FROM f WHERE id=9223372036854775807;
SELECT id FROM f WHERE id IN(3,1,2,5000,'4',NULL) ORDER BY id;
SELECT id FROM f WHERE id BETWEEN 1498 AND 1600 ORDER BY id;
SELECT id FROM f WHERE id<4 ORDER BY id;
SELECT id FROM f WHERE id=77 AND a0<=(SELECT a0 FROM f WHERE id=77);
SELECT id FROM f WHERE id=77 AND a0<(SELECT a0 FROM f WHERE id=77);
SELECT id FROM f WHERE id=77 AND id=78;
SELECT count(*),min(id),max(id),sum(id) FROM f;

-- 7. plans: which constraints reach the index
EXPLAIN QUERY PLAN SELECT * FROM f;
EXPLAIN QUERY PLAN SELECT * FROM f WHERE id=5;
EXPLAIN QUERY PLAN SELECT * FROM f WHERE rowid=5 AND a0>3;
EXPLAIN QUERY PLAN SELECT * FROM f WHERE id>5;
EXPLAIN QUERY PLAN SELECT * FROM f WHERE a0=1;
EXPLAIN QUERY PLAN SELECT * FROM f WHERE a0<1 AND a1<=2 AND b0>3 AND b1>=4 AND c0=5 AND c1<6;
EXPLAIN QUERY PLAN SELECT * FROM f WHERE a0 BETWEEN 1 AND 2;
EXPLAIN QUERY PLAN SELECT * FROM f WHERE tag='x';
EXPLAIN QUERY PLAN SELECT * FROM f WHERE tag='x' AND c1>1;
EXPLAIN QUERY PLAN SELECT * FROM f WHERE a0 MATCH 1;
EXPLAIN QUERY PLAN SELECT * FROM f WHERE id=1 AND a0 MATCH 1;
EXPLAIN QUERY PLAN SELECT * FROM f WHERE +a0=1;
EXPLAIN QUERY PLAN SELECT * FROM f WHERE a0>1 ORDER BY id;
EXPLAIN QUERY PLAN SELECT * FROM f,g WHERE f.id=g.id AND f.a0>1;
EXPLAIN QUERY PLAN SELECT * FROM f,a WHERE f.id=a.k AND f.a0>1 AND f.a1<9 AND f.b0>2;

-- 8. more constraints than the index takes (20)
EXPLAIN QUERY PLAN SELECT id FROM g WHERE a0>-90 AND a0>-89 AND a0>-88 AND a0>-87 AND a0>-86 AND a0>-85 AND a0>-84 AND a0>-83 AND a0>-82 AND a0>-81 AND a0<90 AND a0<89 AND a0<88 AND a0<87 AND a0<86 AND a0<85 AND a0<84 AND a0<83 AND a0<82;
EXPLAIN QUERY PLAN SELECT id FROM g WHERE a0>-90 AND a0>-89 AND a0>-88 AND a0>-87 AND a0>-86 AND a0>-85 AND a0>-84 AND a0>-83 AND a0>-82 AND a0>-81 AND a0<90 AND a0<89 AND a0<88 AND a0<87 AND a0<86 AND a0<85 AND a0<84 AND a0<83 AND a0<82 AND b0<9;
EXPLAIN QUERY PLAN SELECT id FROM g WHERE a0>-90 AND a0>-89 AND a0>-88 AND a0>-87 AND a0>-86 AND a0>-85 AND a0>-84 AND a0>-83 AND a0>-82 AND a0>-81 AND a0<90 AND a0<89 AND a0<88 AND a0<87 AND a0<86 AND a0<85 AND a0<84 AND a0<83 AND a0<82 AND b0<9 AND b1<8 AND c0=3;
SELECT count(*),total(id) FROM g WHERE a0>-90 AND a0>-89 AND a0>-88 AND a0>-87 AND a0>-86 AND a0>-85 AND a0>-84 AND a0>-83 AND a0>-82 AND a0>-81 AND a0<90 AND a0<89 AND a0<88 AND a0<87 AND a0<86 AND a0<85 AND a0<84 AND a0<83 AND a0<82 AND b0<9;
SELECT count(*),total(id) FROM g WHERE a0>-90 AND a0>-89 AND a0>-88 AND a0>-87 AND a0>-86 AND a0>-85 AND a0>-84 AND a0>-83 AND a0>-82 AND a0>-81 AND a0<90 AND a0<89 AND a0<88 AND a0<87 AND a0<86 AND a0<85 AND a0<84 AND a0<83 AND a0<82 AND b0<9 AND b1<8 AND c0=3;

-- 9. joins
CREATE VIRTUAL TABLE win USING rtree(id,x0,x1,y0,y1);
INSERT INTO win VALUES(1,-50,-45,-50,-45),(2,0,5,0,5),(3,10.25,10.25,10.25,10.25),(4,49,60,49,60),(5,-100,100,30,30.25),(6,200,300,200,300);
SELECT w.id,count(f.id),total(f.id) FROM win w LEFT JOIN f ON f.a0<=w.x1 AND f.a1>=w.x0 AND f.b0<=w.y1 AND f.b1>=w.y0 GROUP BY w.id ORDER BY w.id;
SELECT w.id,count(*),total(a.id) FROM win w JOIN a ON a.a0<=w.x1 AND a.a1>=w.x0 AND a.b0<=w.y1 AND a.b1>=w.y0 GROUP BY w.id ORDER BY w.id;
SELECT w.id,f.id FROM win w JOIN f ON f.a0>=w.x0 AND f.a1<=w.x1 AND f.b0>=w.y0 AND f.b1<=w.y1 WHERE w.id<=4 ORDER BY 1,2;
SELECT count(*),total(x.id*y.id) FROM g x JOIN g y ON x.a0<=y.a1 AND x.a1>=y.a0 AND x.b0<=y.b1 AND x.b1>=y.b0 AND x.c0<=y.c1 AND x.c1>=y.c0 AND x.id<y.id WHERE x.c0<6;
SELECT x.id,y.id FROM g x JOIN g y ON x.a0=y.a1 AND x.b0=y.b1 AND x.id<>y.id ORDER BY 1,2;
SELECT count(*) FROM f JOIN g ON f.id=g.id AND f.a0*2=g.a0 AND f.b1*4=g.b1;
SELECT w.id,(SELECT f.id FROM f WHERE f.a0>=w.x0 AND f.b0>=w.y0 ORDER BY f.a0,f.b0,f.id LIMIT 1) FROM win w ORDER BY w.id;
SELECT count(*) FROM f WHERE EXISTS(SELECT 1 FROM win w WHERE f.a0<=w.x1 AND f.a1>=w.x0);
SELECT count(*) FROM (SELECT * FROM f WHERE a0>10 INTERSECT SELECT * FROM f WHERE b0<10);

-- 10. row estimate: no statistics, few rows, many rows, a missing entry
CREATE VIRTUAL TABLE small USING rtree(id,x0,x1);
INSERT INTO small VALUES(1,1,2),(2,2,3);
EXPLAIN QUERY PLAN SELECT * FROM small s JOIN f ON s.x0<f.a0 AND s.x1>f.a1;
ANALYZE;
SELECT tbl,idx,stat FROM sqlite_stat1 WHERE tbl LIKE 'f%' OR tbl LIKE 'small%' ORDER BY tbl,idx;
PRAGMA writable_schema=RESET;
EXPLAIN QUERY PLAN SELECT * FROM small s JOIN f ON s.x0<f.a0 AND s.x1>f.a1;
EXPLAIN QUERY PLAN SELECT * FROM a JOIN g ON a.k=g.id AND g.a0>3;
EXPLAIN QUERY PLAN SELECT * FROM a JOIN g ON a.a0=g.a0 WHERE a.k<5;
UPDATE sqlite_stat1 SET stat='99' WHERE tbl='f_rowid';
PRAGMA writable_schema=RESET;
EXPLAIN QUERY PLAN SELECT * FROM small s JOIN f ON s.x0<f.a0 AND s.x1>f.a1;
UPDATE sqlite_stat1 SET stat='100000000' WHERE tbl='f_rowid';
PRAGMA writable_schema=RESET;
EXPLAIN QUERY PLAN SELECT * FROM small s JOIN f ON s.x0<f.a0 AND s.x1>f.a1;
EXPLAIN QUERY PLAN SELECT * FROM small s JOIN f ON s.id=f.id;
DELETE FROM sqlite_stat1 WHERE tbl='f_rowid';
PRAGMA writable_schema=RESET;
EXPLAIN QUERY PLAN SELECT * FROM small s JOIN f ON s.x0<f.a0 AND s.x1>f.a1;
SELECT count(*),total(f.id) FROM small s JOIN f ON s.x0<f.a0 AND s.x1>f.a1;

-- 11. a cursor used again, and a write between two reads
SELECT q.v,f.id FROM q JOIN f ON f.a0=q.v AND f.b0 BETWEEN -10 AND 10 ORDER BY 1,2;
DELETE FROM f WHERE a0>=-10 AND a1<=10;
SELECT count(*),total(id) FROM f;
SELECT count(*) FROM f WHERE a0>=-10 AND a1<=10;
UPDATE f SET a0=a0-1000 WHERE b0<=-25;
SELECT count(*),total(id),max(a0) FROM f WHERE a0<-900;
SELECT count(*),total(id) FROM f WHERE a0<=0 AND a1>=0 AND b1<=0;
SELECT rtreecheck('f'),rtreecheck('g');
