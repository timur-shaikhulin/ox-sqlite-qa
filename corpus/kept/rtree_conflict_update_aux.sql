-- R-Tree: duplicate ids under every conflict action, updates of the id, of
-- coordinates and of auxiliary columns, transactions and savepoints,
-- triggers, RETURNING, upsert, and the rowid of the last insert.
.headers off
.nullvalue NULL
CREATE VIRTUAL TABLE t USING rtree(id,x0,x1,y0,y1,+tag,+val);
INSERT INTO t VALUES(1,0,10,0,10,'one',1),(2,5,15,5,15,'two',2.5),(3,20,30,20,30,'three',x'0033'),(4,-5,-1,-5,-1,NULL,NULL);
CREATE VIEW tv AS SELECT id,x0,x1,y0,y1,quote(tag) AS tag,quote(val) AS val,typeof(val) AS ty FROM t;
SELECT * FROM tv ORDER BY id;

-- 1. duplicate id with each action, one row and several rows
INSERT INTO t VALUES(1,100,101,100,101,'dup',0);
INSERT OR ABORT INTO t VALUES(1,100,101,100,101,'dup',0);
INSERT OR FAIL INTO t VALUES(1,100,101,100,101,'dup',0);
INSERT OR IGNORE INTO t VALUES(1,100,101,100,101,'dup',0);
INSERT OR ROLLBACK INTO t VALUES(1,100,101,100,101,'dup',0);
SELECT * FROM tv ORDER BY id;
INSERT OR REPLACE INTO t VALUES(1,100,101,100,101,'replaced',11);
SELECT changes(),total_changes(),last_insert_rowid();
REPLACE INTO t(id,x0,x1,y0,y1) VALUES(2,200,201,200,201);
SELECT * FROM tv ORDER BY id;
SELECT rowid,nodeno,a0,a1 FROM t_rowid ORDER BY rowid;
SELECT nodeno,rtreenode(2,data) FROM t_node ORDER BY nodeno;
INSERT INTO t VALUES(10,1,2,1,2,'a',1),(1,1,2,1,2,'b',2),(11,1,2,1,2,'c',3);
SELECT group_concat(id,',' ORDER BY id) FROM t;
INSERT OR FAIL INTO t VALUES(10,1,2,1,2,'a',1),(1,1,2,1,2,'b',2),(11,1,2,1,2,'c',3);
SELECT group_concat(id,',' ORDER BY id) FROM t;
INSERT OR IGNORE INTO t VALUES(12,1,2,1,2,'a',1),(1,1,2,1,2,'b',2),(13,1,2,1,2,'c',3);
SELECT group_concat(id,',' ORDER BY id) FROM t;
INSERT OR REPLACE INTO t VALUES(14,1,2,1,2,'a',1),(1,3,4,3,4,'b',2),(14,5,6,5,6,'c',3);
SELECT * FROM tv ORDER BY id;
SELECT rtreecheck('t');

-- 2. a wrong box together with a duplicate id, for each action
INSERT INTO t VALUES(1,9,8,0,1,'bad',0);
INSERT OR IGNORE INTO t VALUES(1,9,8,0,1,'bad',0);
INSERT OR IGNORE INTO t VALUES(50,9,8,0,1,'bad',0);
INSERT OR IGNORE INTO t VALUES(50,8,9,1,0,'bad',0);
INSERT OR REPLACE INTO t VALUES(1,9,8,0,1,'bad',0);
INSERT OR REPLACE INTO t VALUES(1,8,9,1,0,'bad',0);
INSERT OR FAIL INTO t VALUES(51,8,9,0,1,'ok',0),(52,8,9,1,0,'bad',0),(53,8,9,0,1,'ok',0);
INSERT OR ABORT INTO t VALUES(54,8,9,0,1,'ok',0),(55,8,9,1,0,'bad',0),(56,8,9,0,1,'ok',0);
INSERT OR IGNORE INTO t VALUES(57,8,9,0,1,'ok',0),(58,8,9,1,0,'bad',0),(59,8,9,0,1,'ok',0);
SELECT * FROM tv ORDER BY id;
BEGIN;
INSERT INTO t VALUES(60,8,9,0,1,'in transaction',0);
INSERT OR ROLLBACK INTO t VALUES(61,8,9,1,0,'bad',0);
COMMIT;
SELECT count(*) FROM t WHERE id>=60;
BEGIN;
INSERT INTO t VALUES(60,8,9,0,1,'in transaction',0);
INSERT OR ROLLBACK INTO t VALUES(1,8,9,0,1,'dup',0);
COMMIT;
SELECT count(*) FROM t WHERE id>=60;
BEGIN;
INSERT INTO t VALUES(60,8,9,0,1,'in transaction',0);
INSERT INTO t VALUES(1,8,9,0,1,'dup',0);
COMMIT;
SELECT * FROM tv WHERE id>=60;
SELECT rtreecheck('t');

-- 3. wrong number of values and unknown columns
INSERT INTO t VALUES(70,1,2,1,2);
INSERT INTO t(id,x0) VALUES(70,5);
INSERT INTO t(id,x1) VALUES(71,5);
INSERT INTO t(id) VALUES(72);
INSERT INTO t(id,zz) VALUES(73,5);
INSERT INTO t DEFAULT VALUES;
SELECT last_insert_rowid();
SELECT * FROM tv WHERE id>=60 ORDER BY id;
DELETE FROM t WHERE id>=5;
SELECT changes();
SELECT * FROM tv ORDER BY id;

-- 4. update of coordinates, of the id and of both
UPDATE t SET x0=0,x1=1 WHERE id=1;
SELECT changes();
UPDATE t SET y1=y1+0.5;
SELECT changes();
SELECT * FROM tv ORDER BY id;
UPDATE t SET id=id WHERE id=1;
UPDATE t SET id=100 WHERE id=1;
SELECT * FROM tv ORDER BY id;
UPDATE t SET id=2 WHERE id=100;
UPDATE OR IGNORE t SET id=2 WHERE id=100;
UPDATE OR FAIL t SET id=2 WHERE id=100;
SELECT * FROM tv ORDER BY id;
UPDATE OR REPLACE t SET id=2 WHERE id=100;
SELECT changes();
SELECT * FROM tv ORDER BY id;
SELECT rowid,nodeno,quote(a0),quote(a1) FROM t_rowid ORDER BY rowid;
UPDATE t SET id=NULL WHERE id=3;
SELECT * FROM tv ORDER BY id;
UPDATE t SET id='77' WHERE id=2;
UPDATE t SET id=78.0 WHERE id=77;
UPDATE t SET id=79.5 WHERE id=78;
UPDATE t SET id='abc' WHERE id=79;
SELECT * FROM tv ORDER BY id;
UPDATE t SET rowid=5 WHERE id=4;
SELECT rowid,id,x0 FROM t ORDER BY rowid;
UPDATE t SET id=id+1000;
SELECT * FROM tv ORDER BY id;
UPDATE t SET id=-id,x0=x0-1,tag='negative '||id;
SELECT * FROM tv ORDER BY id;
UPDATE t SET x0=1e6;
UPDATE OR IGNORE t SET x0=1e6;
UPDATE OR REPLACE t SET x0=1e6 WHERE id<0;
SELECT * FROM tv ORDER BY id;
UPDATE t SET x0=0 WHERE id=12345;
SELECT changes();
SELECT rtreecheck('t');

-- 5. update that shifts ids over one another
DELETE FROM t;
WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<8)
INSERT INTO t SELECT i,i,i+1,-i,-i+1,'t'||i,i*i FROM n;
UPDATE t SET id=id+100 WHERE id<=4;
SELECT group_concat(id||':'||tag,',' ORDER BY id) FROM t;
UPDATE t SET id=id-1 WHERE id=6;
UPDATE OR REPLACE t SET id=id-1 WHERE id=6;
SELECT group_concat(id||':'||tag||':'||x0,',' ORDER BY id) FROM t;
SELECT rtreecheck('t');

-- 6. auxiliary columns only: the tree is not touched
CREATE TABLE before AS SELECT nodeno,data FROM t_node;
UPDATE t SET tag='only tag' WHERE id=7;
UPDATE t SET val=NULL WHERE id=8;
UPDATE t SET val=9223372036854775807,tag='big' WHERE id=101;
UPDATE t SET val=-1.5e-10,tag=12 WHERE id=102;
UPDATE t SET val=zeroblob(5),tag='' WHERE id=103;
UPDATE t SET val=tag,tag=val WHERE id=104;
SELECT * FROM tv ORDER BY id;
SELECT count(*) FROM before b JOIN t_node n USING(nodeno) WHERE b.data=n.data;
SELECT rowid,nodeno,quote(a0),typeof(a0),quote(a1),typeof(a1) FROM t_rowid ORDER BY rowid;
UPDATE t SET tag='moved',x1=x1+1 WHERE id=7;
UPDATE t SET tag='new id',id=9 WHERE id=8;
UPDATE t SET id=10 WHERE id=9;
SELECT * FROM tv ORDER BY id;
SELECT id FROM t WHERE tag='moved';
SELECT id FROM t WHERE val IS NULL ORDER BY id;
SELECT tag,count(*),min(x0),max(y1) FROM t GROUP BY tag ORDER BY quote(tag);
SELECT id,length(tag),length(val) FROM t ORDER BY id;
SELECT typeof(id),typeof(x0),typeof(tag),typeof(val) FROM t WHERE id=101;
UPDATE t SET tag=printf('%.*c',9000,'z') WHERE id=10;
SELECT id,length(tag),substr(tag,8999) FROM t WHERE id=10;

-- 7. RETURNING and upsert
INSERT INTO t VALUES(200,0.1,0.2,0.3,0.4,'ret',1) RETURNING id,x0,x1,tag;
UPDATE t SET x1=5,tag='ret2' WHERE id=200 RETURNING *;
DELETE FROM t WHERE id=200 RETURNING id,tag;
INSERT INTO t VALUES(10,0,1,0,1,'u',1) ON CONFLICT DO NOTHING;
INSERT INTO t VALUES(10,0,1,0,1,'u',1) ON CONFLICT(id) DO UPDATE SET tag='upsert';
SELECT rtreecheck('t');

-- 8. the generated id is one more than the largest
DELETE FROM t;
SELECT count(*) FROM t_rowid;
INSERT INTO t(x0,x1,y0,y1,tag) VALUES(1,2,3,4,'first');
SELECT id,last_insert_rowid() FROM t;
INSERT INTO t VALUES(-10,1,2,3,4,'neg',0);
INSERT INTO t VALUES(NULL,1,2,3,4,'auto',0);
SELECT last_insert_rowid();
INSERT INTO t VALUES(500,1,2,3,4,'500',0);
INSERT INTO t VALUES(NULL,1,2,3,4,'auto',0),(NULL,1,2,3,4,'auto',0);
SELECT last_insert_rowid();
DELETE FROM t WHERE id>=500;
INSERT INTO t VALUES(NULL,1,2,3,4,'again',0);
SELECT group_concat(id||':'||tag,',' ORDER BY id) FROM t;
INSERT INTO t VALUES(NULL,2,1,3,4,'bad auto',0);
INSERT INTO t VALUES(NULL,1,2,3,4,'after bad',0);
SELECT group_concat(id||':'||tag,',' ORDER BY id) FROM t;

-- 9. transactions and savepoints, with node cache reset
CREATE VIRTUAL TABLE s USING rtree_i32(id,a,b,+n);
BEGIN;
WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<60)
INSERT INTO s SELECT i,i*3%50,i*3%50+i%4,'n'||i FROM n;
SELECT count(*),sum(a),sum(b) FROM s;
SAVEPOINT one;
DELETE FROM s WHERE id%2=0;
SELECT count(*),sum(a),sum(b) FROM s;
SAVEPOINT two;
UPDATE s SET a=a-100;
INSERT INTO s VALUES(1000,1,1,'k');
SELECT count(*),sum(a),sum(b) FROM s;
ROLLBACK TO two;
SELECT count(*),sum(a),sum(b) FROM s;
SELECT rtreecheck('s');
ROLLBACK TO one;
SELECT count(*),sum(a),sum(b) FROM s;
RELEASE one;
COMMIT;
SELECT count(*),sum(a),sum(b),(SELECT count(*) FROM s_node) FROM s;
BEGIN;
DELETE FROM s;
SELECT count(*),(SELECT count(*) FROM s_node),(SELECT count(*) FROM s_parent) FROM s;
ROLLBACK;
SELECT count(*),sum(a),sum(b),(SELECT count(*) FROM s_node) FROM s;
SELECT id,a,b,n FROM s WHERE a BETWEEN 10 AND 14 ORDER BY id;
SELECT rtreecheck('s');
BEGIN;
CREATE VIRTUAL TABLE gone USING rtree(id,a,b);
INSERT INTO gone VALUES(1,2,3);
ROLLBACK;
SELECT * FROM gone;
VACUUM;
SELECT count(*),sum(a),sum(b) FROM s;
SELECT rtreecheck('s'),rtreecheck('t');

-- 10. a tree kept in step with a table by triggers
CREATE TABLE city(cid INTEGER PRIMARY KEY,name TEXT,x REAL,y REAL,r REAL);
CREATE VIRTUAL TABLE city_ix USING rtree(cid,x0,x1,y0,y1);
CREATE TRIGGER city_ai AFTER INSERT ON city BEGIN
  INSERT INTO city_ix VALUES(new.cid,new.x-new.r,new.x+new.r,new.y-new.r,new.y+new.r);
END;
CREATE TRIGGER city_ad AFTER DELETE ON city BEGIN
  DELETE FROM city_ix WHERE cid=old.cid;
END;
CREATE TRIGGER city_au AFTER UPDATE ON city BEGIN
  UPDATE city_ix SET cid=new.cid,x0=new.x-new.r,x1=new.x+new.r,y0=new.y-new.r,y1=new.y+new.r WHERE cid=old.cid;
END;
INSERT INTO city VALUES(1,'A',0,0,1),(2,'B',10.1,10.1,0.1),(3,'C',-7,3,2.5),(4,'D',5,5,5);
SELECT * FROM city_ix ORDER BY cid;
INSERT INTO city VALUES(5,'bad radius',0,0,-1);
SELECT count(*) FROM city;
UPDATE city SET x=x+1,cid=cid+10 WHERE cid IN(1,3);
UPDATE city SET r=-r WHERE cid=2;
DELETE FROM city WHERE cid=4;
SELECT * FROM city_ix ORDER BY cid;
SELECT c.name,i.* FROM city_ix i JOIN city c USING(cid) WHERE i.x0<=2 AND i.x1>=2 ORDER BY c.cid;
SELECT rtreecheck('city_ix');
CREATE TRIGGER bad AFTER INSERT ON t BEGIN SELECT 1; END;

-- 11. insert and delete driven by a scan of the same tree
CREATE VIRTUAL TABLE z USING rtree(id,a,b);
WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<40)
INSERT INTO z SELECT i,i,i+0.5 FROM n;
INSERT INTO z SELECT id+100,a+0.25,b+0.25 FROM z ORDER BY id;
SELECT count(*),min(id),max(id),sum(a),sum(b) FROM z;
DELETE FROM z WHERE id IN(SELECT id-100 FROM z WHERE id>120);
SELECT count(*),min(id),max(id),sum(a),sum(b) FROM z;
UPDATE z SET a=a-1 WHERE b>30;
SELECT id,a,b FROM z WHERE b>28 ORDER BY id;
SELECT rtreecheck('z');
