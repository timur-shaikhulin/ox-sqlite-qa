-- R-Tree of thousands of boxes: rtree_i32 with coordinates over the whole
-- 32-bit range, a float twin of it, more than 97 nodes, depth 3 and more,
-- window queries checked against a plain table, bulk deletes that shrink the
-- tree, refilling, and small limits on the page cache.
.headers off
.nullvalue NULL
PRAGMA page_size=512;
PRAGMA cache_size=200;

-- 1. boxes over the whole range, positive and negative, some of zero area
CREATE TABLE p(id INTEGER PRIMARY KEY,x0 INT,x1 INT,y0 INT,y1 INT);
WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<5000)
INSERT INTO p SELECT i,(i*1000000007)%4294967296-2147483648,0,(i*998244353)%4294967296-2147483648,0 FROM n;
UPDATE p SET x1=min(2147483647,x0+(id%50)*1000000),y1=min(2147483647,y0+(id%37)*2000000);
SELECT count(*),min(x0),max(x1),min(y0),max(y1),sum(x0),sum(y1) FROM p;
CREATE VIRTUAL TABLE t USING rtree_i32(id,x0,x1,y0,y1);
INSERT INTO t SELECT * FROM p ORDER BY id;
SELECT count(*),sum(id),sum(x0),sum(x1),sum(y0),sum(y1) FROM t;
SELECT count(*) FROM p JOIN t USING(id) WHERE p.x0=t.x0 AND p.x1=t.x1 AND p.y0=t.y0 AND p.y1=t.y1;
SELECT rtreedepth(data),hex(substr(data,1,76)) FROM t_node WHERE nodeno=1;
SELECT count(*),max(nodeno) FROM t_node;
SELECT hex(substr(data,3,2)) AS c,count(*) FROM t_node GROUP BY c ORDER BY c;
SELECT sum(nodeno*rowid%1000003) FROM t_rowid;
SELECT sum(parentnode*nodeno%1000003),count(DISTINCT parentnode) FROM t_parent;
SELECT rtreecheck('t');

-- 2. windows of many sizes, through the index and through the plain table
CREATE TABLE w(k INTEGER PRIMARY KEY,a INT,b INT,c INT,d INT);
INSERT INTO w VALUES(1,-2147483648,2147483647,-2147483648,2147483647),(2,-2147483648,-2147483648,-2147483648,2147483647),(3,2147483647,2147483647,-2147483648,2147483647),(4,0,0,0,0),(5,-1,1,-2147483648,2147483647);
WITH RECURSIVE n(i) AS (SELECT 6 UNION ALL SELECT i+1 FROM n WHERE i<45)
INSERT INTO w SELECT i,(i*715827883)%4000000000-2000000000,(i*715827883)%4000000000-2000000000+i*9000000,(i*536870909)%4000000000-2000000000,(i*536870909)%4000000000-2000000000+i*7000000 FROM n;
SELECT k,(SELECT count(*)||'/'||total(id) FROM t WHERE x0<=b AND x1>=a AND y0<=d AND y1>=c),(SELECT count(*)||'/'||total(id) FROM p WHERE x0<=b AND x1>=a AND y0<=d AND y1>=c) FROM w ORDER BY k;
SELECT k,(SELECT count(*)||'/'||total(id) FROM t WHERE x0>=a AND x1<=b AND y0>=c AND y1<=d),(SELECT count(*)||'/'||total(id) FROM p WHERE x0>=a AND x1<=b AND y0>=c AND y1<=d) FROM w ORDER BY k;
SELECT k,(SELECT count(*) FROM t WHERE x0<a),(SELECT count(*) FROM t WHERE x1>b),(SELECT count(*) FROM t WHERE y0<c),(SELECT count(*) FROM t WHERE y1>d) FROM w ORDER BY k;
SELECT k,(SELECT count(*) FROM p WHERE x0<a),(SELECT count(*) FROM p WHERE x1>b),(SELECT count(*) FROM p WHERE y0<c),(SELECT count(*) FROM p WHERE y1>d) FROM w ORDER BY k;
SELECT count(*) FROM p WHERE NOT EXISTS(SELECT 1 FROM t WHERE t.x0=p.x0 AND t.x1=p.x1 AND t.y0=p.y0 AND t.y1=p.y1 AND t.id=p.id);
SELECT count(*) FROM p WHERE (SELECT t.id FROM t WHERE t.y0=p.y0 AND t.x0=p.x0) IS NOT p.id;
SELECT id,x0,x1,y0,y1 FROM t WHERE x0<=0 AND x1>=0 ORDER BY id;
SELECT id,x0,x1 FROM t WHERE x1=2147483647 ORDER BY id;
SELECT id,x0 FROM t WHERE x0>=2147483000 OR x0<=-2147483000 ORDER BY id;
SELECT id,y0 FROM t WHERE y0<-2146000000 ORDER BY y0;
SELECT id FROM t WHERE x0>2147483647;
SELECT id FROM t WHERE x0<-2147483648;
SELECT count(*) FROM t WHERE x0<=4294967296 AND y1>=-4294967296;

-- 3. a float twin in three dimensions: values above 2^24 are rounded outwards
CREATE VIRTUAL TABLE f USING rtree(id,x0,x1,y0,y1,z0,z1,+src);
INSERT INTO f SELECT id,x0,x1,y0,y1,id%100,id%100+0.3,'s'||id%9 FROM p WHERE id<=3000 ORDER BY id;
SELECT count(*),sum(x0),sum(x1),sum(y0),sum(y1),sum(z0),total(z1) FROM f;
SELECT count(*) FROM f JOIN p USING(id) WHERE f.x0<=p.x0 AND f.x1>=p.x1 AND f.y0<=p.y0 AND f.y1>=p.y1;
SELECT count(*) FROM f JOIN p USING(id) WHERE f.x0<p.x0;
SELECT count(*) FROM f JOIN p USING(id) WHERE f.x1>p.x1;
SELECT max(p.x0-f.x0),max(f.x1-p.x1),max(p.y0-f.y0),max(f.y1-p.y1) FROM f JOIN p USING(id);
SELECT rtreedepth(data),rtreenode(3,data) FROM f_node WHERE nodeno=1;
SELECT count(*),max(nodeno),rtreecheck('f') FROM f_node;
SELECT k,(SELECT count(*)||'/'||total(id) FROM f WHERE x0<=b AND x1>=a AND y0<=d AND y1>=c AND z0<=k AND z1>=k-10) FROM w ORDER BY k;
SELECT id,x0,z0,z1,src FROM f WHERE z0<=99.3 AND z1>=99.3 AND x0>0 AND y0>0 ORDER BY id;
SELECT count(*),total(f.id) FROM f JOIN t ON f.x0<=t.x0 AND f.x1>=t.x1 AND f.y0<=t.y0 AND f.y1>=t.y1 AND f.id=t.id;

-- 4. updates of a part, then the same windows again
UPDATE t SET x0=-x1,x1=-x0 WHERE id%5=0 AND x0>-2147483648;
UPDATE t SET y0=0,y1=0 WHERE id BETWEEN 1000 AND 1100;
UPDATE t SET id=id+100000 WHERE id>4900;
SELECT count(*),sum(id),sum(x0),sum(x1),sum(y0),sum(y1) FROM t;
SELECT rtreecheck('t');
SELECT k,(SELECT count(*)||'/'||total(id) FROM t WHERE x0<=b AND x1>=a AND y0<=d AND y1>=c) FROM w ORDER BY k;
SELECT count(*),max(nodeno) FROM t_node;
SELECT id,x0,x1 FROM t WHERE y0=0 AND y1=0 AND x0>0 ORDER BY id;

-- 5. deletes in waves: by region, by id, all but a few
DELETE FROM t WHERE x0>=0 AND y0>=0;
SELECT changes(),count(*),sum(id),(SELECT count(*) FROM t_node),(SELECT rtreedepth(data) FROM t_node WHERE nodeno=1),rtreecheck('t') FROM t;
DELETE FROM t WHERE id%4<>0;
SELECT changes(),count(*),sum(id),(SELECT count(*) FROM t_node),(SELECT rtreedepth(data) FROM t_node WHERE nodeno=1),rtreecheck('t') FROM t;
SELECT k,(SELECT count(*)||'/'||total(id) FROM t WHERE x0<=b AND x1>=a AND y0<=d AND y1>=c) FROM w ORDER BY k;
DELETE FROM t WHERE id>1200;
SELECT changes(),count(*),sum(id),(SELECT count(*) FROM t_node),(SELECT rtreedepth(data) FROM t_node WHERE nodeno=1),rtreecheck('t') FROM t;
DELETE FROM t WHERE id>200;
SELECT changes(),count(*),sum(id),(SELECT count(*) FROM t_node),(SELECT rtreedepth(data) FROM t_node WHERE nodeno=1),rtreecheck('t') FROM t;
SELECT nodeno,rtreedepth(data),hex(data) FROM t_node ORDER BY nodeno;
SELECT rowid,nodeno FROM t_rowid ORDER BY rowid;
SELECT nodeno,parentnode FROM t_parent ORDER BY nodeno;
DELETE FROM t WHERE id>60;
SELECT id,x0,x1,y0,y1,(SELECT count(*) FROM t_node) FROM t ORDER BY id;
DELETE FROM t;
SELECT count(*),(SELECT count(*) FROM t_node),(SELECT rtreedepth(data) FROM t_node),rtreecheck('t') FROM t;

-- 6. refill in another order: sorted, reversed, spiral-like, then compare
INSERT INTO t SELECT * FROM p WHERE id<=1500 ORDER BY x0,id;
SELECT count(*),sum(id),(SELECT count(*) FROM t_node),(SELECT rtreedepth(data) FROM t_node WHERE nodeno=1),rtreecheck('t') FROM t;
SELECT hex(substr(data,1,148)) FROM t_node WHERE nodeno=1;
SELECT sum(nodeno*rowid%1000003) FROM t_rowid;
INSERT OR REPLACE INTO t SELECT * FROM p WHERE id<=1500 ORDER BY y1 DESC,id;
SELECT count(*),sum(id),(SELECT count(*) FROM t_node),(SELECT rtreedepth(data) FROM t_node WHERE nodeno=1),rtreecheck('t') FROM t;
SELECT sum(nodeno*rowid%1000003) FROM t_rowid;
INSERT OR IGNORE INTO t SELECT * FROM p WHERE id BETWEEN 1400 AND 1800 ORDER BY abs(x0)+abs(y0),id;
SELECT changes(),count(*),sum(id),(SELECT count(*) FROM t_node),rtreecheck('t') FROM t;
SELECT count(*) FROM (SELECT id,x0,x1,y0,y1 FROM t EXCEPT SELECT * FROM p);
SELECT count(*) FROM (SELECT * FROM p WHERE id<=1800 EXCEPT SELECT id,x0,x1,y0,y1 FROM t);
SELECT k,(SELECT count(*)||'/'||total(id) FROM t WHERE x0<=b AND x1>=a AND y0<=d AND y1>=c) FROM w ORDER BY k;

-- 7. one dimension: long run of sorted keys at each end, and the largest boxes
CREATE VIRTUAL TABLE o USING rtree_i32(id,lo,hi);
WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i+1 FROM n WHERE i<1999)
INSERT INTO o SELECT i+1,2147483647-i,2147483647-(i/2) FROM n;
WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i+1 FROM n WHERE i<1999)
INSERT INTO o SELECT -i-1,-2147483648+i/2,-2147483648+i FROM n;
INSERT INTO o VALUES(9001,-2147483648,2147483647),(9002,-2147483648,-2147483648),(9003,2147483647,2147483647),(9004,-1,0);
SELECT count(*),sum(id),sum(lo),sum(hi),(SELECT count(*) FROM o_node),rtreecheck('o') FROM o;
SELECT rtreedepth(data),hex(data) FROM o_node WHERE nodeno=1;
SELECT id,lo,hi FROM o WHERE hi>=2147483645 ORDER BY id;
SELECT id,lo,hi FROM o WHERE lo<=-2147483646 ORDER BY id;
SELECT id,lo,hi FROM o WHERE lo<=0 AND hi>=0 ORDER BY id;
SELECT count(*),sum(id) FROM o WHERE lo<=2147483000 AND hi>=2147483000;
SELECT count(*),sum(id) FROM o WHERE lo<=-2147483000 AND hi>=-2147483000;
DELETE FROM o WHERE lo>0;
SELECT count(*),sum(id),(SELECT count(*) FROM o_node),(SELECT rtreedepth(data) FROM o_node WHERE nodeno=1),rtreecheck('o') FROM o;
DELETE FROM o WHERE id<0 AND id>-1950;
SELECT id,lo,hi FROM o ORDER BY id;
SELECT rtreecheck('o');

-- 8. five dimensions of full-width boxes: areas and margins near the limits
CREATE VIRTUAL TABLE h USING rtree_i32(id,a0,a1,b0,b1,c0,c1,d0,d1,e0,e1);
INSERT INTO h SELECT id,-2147483648,max(x0,-2147483648),y0,2147483647,-2147483648+id,2147483647-id,x0,x0,y0,y1 FROM p WHERE id<=400 ORDER BY id;
SELECT count(*),sum(a1),sum(b0),sum(c0),sum(d1),sum(e1),(SELECT count(*) FROM h_node),rtreecheck('h') FROM h;
SELECT hex(data) FROM h_node WHERE nodeno=1;
SELECT group_concat(rowid||'>'||nodeno,' ' ORDER BY rowid) FROM h_rowid WHERE rowid<=120;
SELECT id,a1,b0,c0,d0,e0 FROM h WHERE a1<-1500000000 AND b0<0 AND c1>=2147483400 ORDER BY id;
CREATE VIRTUAL TABLE hf USING rtree(id,a0,a1,b0,b1,c0,c1,d0,d1,e0,e1);
INSERT INTO hf SELECT id,-3e38,id*1e36-2e38,-1e30*id,1e30*id,-1e-30*id,1e-30*id,id,id,0,id*id FROM p WHERE id<=300 ORDER BY id;
SELECT count(*),(SELECT count(*) FROM hf_node),rtreecheck('hf') FROM hf;
SELECT rtreenode(5,data) FROM hf_node WHERE nodeno=1;
SELECT group_concat(rowid||'>'||nodeno,' ' ORDER BY rowid) FROM hf_rowid WHERE rowid<=120;
SELECT id,a1,b1,c1,e1 FROM hf WHERE a1<0 AND c1>1.9e-28 ORDER BY id;
DELETE FROM hf WHERE a1<0;
SELECT count(*),sum(id),(SELECT count(*) FROM hf_node),rtreecheck('hf') FROM hf;
PRAGMA integrity_check;
