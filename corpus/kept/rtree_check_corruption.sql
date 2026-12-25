-- R-Tree shadow tables that were damaged by hand: every message of rtreecheck
-- and of PRAGMA integrity_check, limits of the depth and of the message count,
-- and reads and writes on the damaged tree. Each case runs in a savepoint that
-- is rolled back, so the tree is sound again at the start of the next one.
-- The ids start at 1001, so that no id is also the number of a node.
.headers off
.nullvalue NULL
PRAGMA page_size=512;
CREATE VIRTUAL TABLE c USING rtree(id,x0,x1,y0,y1,+note);
WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<60)
INSERT INTO c SELECT 1000+i,(i*37)%61,(i*37)%61+i%3,(i*23)%67,(i*23)%67+1,'n'||i FROM n;
CREATE VIRTUAL TABLE j USING rtree_i32(id,x0,x1);
INSERT INTO j VALUES(1001,-5,5),(1002,0,1),(1003,7,7);
SELECT nodeno,rtreedepth(data),rtreenode(2,data) FROM c_node ORDER BY nodeno;
SELECT group_concat(rowid||'>'||nodeno,' ' ORDER BY rowid) FROM c_rowid;
SELECT nodeno,parentnode FROM c_parent ORDER BY nodeno;
SELECT rtreecheck('c'),rtreecheck('main','j');

-- the root is missing
SAVEPOINT s; DELETE FROM c_node WHERE nodeno=1;
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- a leaf is missing
SAVEPOINT s; DELETE FROM c_node WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c'); DELETE FROM c; SELECT count(*) FROM c_rowid;
ROLLBACK TO s; RELEASE s;
-- depth 40: the last that rtreecheck follows
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,0)||'0028'||substr(hex(data),5)) WHERE nodeno=1;
SELECT rtreedepth(data) FROM c_node WHERE nodeno=1; SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- depth 41
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,0)||'0029'||substr(hex(data),5)) WHERE nodeno=1;
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- depth 39: the last that a query follows
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,0)||'0027'||substr(hex(data),5)) WHERE nodeno=1;
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- depth 65535
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,0)||'FFFF'||substr(hex(data),5)) WHERE nodeno=1;
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- depth 0 on a root with children
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,0)||'0000'||substr(hex(data),5)) WHERE nodeno=1;
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- depth 2 on a root whose children are leaves
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,0)||'0002'||substr(hex(data),5)) WHERE nodeno=1;
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- the root of a one-level tree claims depth 1
SAVEPOINT s; UPDATE j_node SET data=unhex('0001'||substr(hex(data),5));
SELECT rtreecheck('j'); SELECT * FROM j ORDER BY id;
DELETE FROM j WHERE id=1002; INSERT INTO j VALUES(1004,1,1);
ROLLBACK TO s; RELEASE s;
-- cell count: zero in the root
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,4)||'0000'||substr(hex(data),9)) WHERE nodeno=1;
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- cell count: zero in a leaf
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,4)||'0000'||substr(hex(data),9)) WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- cell count: one less in a leaf
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,4)||printf('%04X',(SELECT count(*) FROM c_rowid r WHERE r.nodeno=c_node.nodeno)-1)||substr(hex(data),9)) WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- cell count: 18 is what a node holds
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,4)||'0012'||substr(hex(data),9)) WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id;
ROLLBACK TO s; RELEASE s;
-- cell count: 19 is more than a node holds
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,4)||'0013'||substr(hex(data),9)) WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- cell count: 65535
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,4)||'FFFF'||substr(hex(data),9)) WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- cell count: 19 in the root
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,4)||'0013'||substr(hex(data),9)) WHERE nodeno=1;
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- leaf data: empty
SAVEPOINT s; UPDATE c_node SET data=substr(data,1,0) WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- leaf data: 3 bytes
SAVEPOINT s; UPDATE c_node SET data=substr(data,1,3) WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- leaf data: 4 bytes, with cells claimed
SAVEPOINT s; UPDATE c_node SET data=substr(data,1,4) WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- leaf data: cut at the last whole cell
SAVEPOINT s; UPDATE c_node SET data=substr(data,1,436) WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- leaf data: one byte short
SAVEPOINT s; UPDATE c_node SET data=substr(data,1,447) WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- leaf data: one byte too long
SAVEPOINT s; UPDATE c_node SET data=unhex(hex(data)||'00') WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- leaf data: NULL
SAVEPOINT s; UPDATE c_node SET data=NULL WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- leaf data: text
SAVEPOINT s; UPDATE c_node SET data='abcdefghijkl' WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- leaf data: number
SAVEPOINT s; UPDATE c_node SET data=12345 WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- root data: 3 bytes
SAVEPOINT s; UPDATE c_node SET data=x'000100' WHERE nodeno=1;
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- first cell of a leaf, first dimension: min above max, and outside the parent
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,24)||'447A0000'||substr(hex(data),33)) WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT id,x0,x1,y0,y1 FROM c WHERE x0<=10 ORDER BY id; SELECT count(*) FROM c WHERE x1>=1000; SELECT count(*) FROM c WHERE y0<=-1000;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- first cell of a leaf, first dimension: max below min
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,32)||'C47A0000'||substr(hex(data),41)) WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT id,x0,x1,y0,y1 FROM c WHERE x0<=10 ORDER BY id; SELECT count(*) FROM c WHERE x1>=1000; SELECT count(*) FROM c WHERE y0<=-1000;
ROLLBACK TO s; RELEASE s;
-- first cell of a leaf, second dimension: min below the parent
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,40)||'C47A0000'||substr(hex(data),49)) WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT id,x0,x1,y0,y1 FROM c WHERE x0<=10 ORDER BY id; SELECT count(*) FROM c WHERE x1>=1000; SELECT count(*) FROM c WHERE y0<=-1000;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- first cell of a leaf, second dimension: max above the parent
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,48)||'447A0000'||substr(hex(data),57)) WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT id,x0,x1,y0,y1 FROM c WHERE x0<=10 ORDER BY id; SELECT count(*) FROM c WHERE x1>=1000; SELECT count(*) FROM c WHERE y0<=-1000;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- first cell of the root: both limits of the first dimension moved
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,24)||'4120000041200000'||substr(hex(data),41)) WHERE nodeno=1;
SELECT rtreecheck('c'); SELECT id,x0,x1,y0,y1 FROM c WHERE x0<=10 ORDER BY id; SELECT count(*) FROM c WHERE x1>=1000; SELECT count(*) FROM c WHERE y0<=-1000;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- first cell of the root: min above max
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,24)||'4200000041000000'||substr(hex(data),41)) WHERE nodeno=1;
SELECT rtreecheck('c'); SELECT id,x0,x1,y0,y1 FROM c WHERE x0<=10 ORDER BY id; SELECT count(*) FROM c WHERE x1>=1000; SELECT count(*) FROM c WHERE y0<=-1000;
ROLLBACK TO s; RELEASE s;
-- a coordinate that is not a number
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,24)||'7FC00000'||substr(hex(data),33)) WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT count(*) FROM c; SELECT quote(x0),x1 FROM c WHERE id=(SELECT max(id) FROM c WHERE x0 IS NULL);
ROLLBACK TO s; RELEASE s;
-- rtree_i32: min equal to max is sound, min one above max is not
SAVEPOINT s; UPDATE j_node SET data=unhex(substr(hex(data),1,24)||'0000000500000005'||substr(hex(data),41));
SELECT rtreecheck('j');
UPDATE j_node SET data=unhex(substr(hex(data),1,24)||'0000000600000005'||substr(hex(data),41)); SELECT rtreecheck('j'); SELECT * FROM j ORDER BY id; UPDATE j_node SET data=unhex(substr(hex(data),1,24)||'00000001FFFFFFFF'||substr(hex(data),41)); SELECT rtreecheck('j');
ROLLBACK TO s; RELEASE s;
-- an id in a leaf changed: two mapping faults
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,8)||'0000000000000BB8'||substr(hex(data),25)) WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT id FROM c WHERE id>=1055 ORDER BY id; SELECT id FROM c WHERE id=3000; SELECT id,note FROM c WHERE x0>=0 AND id=3000;
DELETE FROM c WHERE id=3000; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- the root points at a node that does not exist
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,8)||'00000000000003E7'||substr(hex(data),25)) WHERE nodeno=1;
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- the root points at itself
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,8)||'0000000000000001'||substr(hex(data),25)) WHERE nodeno=1;
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- the root points at node 0 and at a negative node
SAVEPOINT s; UPDATE c_node SET data=unhex(substr(hex(data),1,8)||'0000000000000000'||substr(hex(data),25)) WHERE nodeno=1;
SELECT rtreecheck('c');
UPDATE c_node SET data=unhex(substr(hex(data),1,8)||'FFFFFFFFFFFFFFFF'||substr(hex(data),25)) WHERE nodeno=1; SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001; UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new');
INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- an id is not mapped
SAVEPOINT s; DELETE FROM c_rowid WHERE rowid=1001;
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- an id is mapped to another node
SAVEPOINT s; UPDATE c_rowid SET nodeno=(SELECT min(nodeno) FROM c_parent WHERE nodeno<>c_rowid.nodeno) WHERE rowid=1001;
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- an id is mapped to the root
SAVEPOINT s; UPDATE c_rowid SET nodeno=1 WHERE rowid=1001;
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- an id is mapped to a node that does not exist
SAVEPOINT s; UPDATE c_rowid SET nodeno=999 WHERE rowid=1001;
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- an id is mapped to NULL and to text
SAVEPOINT s; UPDATE c_rowid SET nodeno=NULL WHERE rowid=1001; UPDATE c_rowid SET nodeno='abc' WHERE rowid=1002;
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- an extra id
SAVEPOINT s; INSERT INTO c_rowid(rowid,nodeno) VALUES(5000,2);
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT * FROM c WHERE id=5000;
DELETE FROM c WHERE id=5000; INSERT INTO c VALUES(5000,1,2,1,2,'x'); INSERT INTO c VALUES(NULL,1,2,1,2,'next'); SELECT max(id) FROM c;
ROLLBACK TO s; RELEASE s;
-- a leaf has no parent entry
SAVEPOINT s; DELETE FROM c_parent WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c'); DELETE FROM c WHERE id BETWEEN 1003 AND 1030; SELECT count(*) FROM c; DELETE FROM c; SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- a leaf has another parent
SAVEPOINT s; UPDATE c_parent SET parentnode=(SELECT min(nodeno) FROM c_parent p WHERE p.nodeno<>c_parent.nodeno) WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c'); DELETE FROM c WHERE id BETWEEN 1003 AND 1030; SELECT count(*) FROM c; DELETE FROM c; SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- a leaf is its own parent
SAVEPOINT s; UPDATE c_parent SET parentnode=nodeno WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c'); DELETE FROM c WHERE id BETWEEN 1003 AND 1030; SELECT count(*) FROM c; DELETE FROM c; SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- a parent that does not exist
SAVEPOINT s; UPDATE c_parent SET parentnode=999 WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001);
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c'); DELETE FROM c WHERE id BETWEEN 1003 AND 1030; SELECT count(*) FROM c; DELETE FROM c; SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- two leaves are each other's parent
SAVEPOINT s; UPDATE c_parent SET parentnode=CASE nodeno WHEN 2 THEN 3 ELSE 2 END WHERE nodeno IN(2,3);
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c'); DELETE FROM c WHERE id BETWEEN 1003 AND 1030; SELECT count(*) FROM c; DELETE FROM c; SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- the root has a parent entry
SAVEPOINT s; INSERT INTO c_parent VALUES(1,2);
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c; SELECT id,x0,x1 FROM c WHERE x0<=10 ORDER BY id; SELECT id,x0,x1,y0,y1,note FROM c WHERE id=1001;
UPDATE c SET x0=0,x1=70 WHERE id=1001; DELETE FROM c WHERE id=1002; INSERT INTO c VALUES(2000,1,2,1,2,'new'); INSERT OR REPLACE INTO c VALUES(1001,3,4,3,4,'again'); SELECT count(*) FROM c; SELECT rtreecheck('c'); DELETE FROM c WHERE id BETWEEN 1003 AND 1030; SELECT count(*) FROM c; DELETE FROM c; SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- an extra parent entry
SAVEPOINT s; INSERT INTO c_parent VALUES(77,1);
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c;
DELETE FROM c WHERE id BETWEEN 1003 AND 1030; SELECT count(*) FROM c; DELETE FROM c; SELECT count(*) FROM c; SELECT rtreecheck('c');
ROLLBACK TO s; RELEASE s;
-- both mapping tables are empty
SAVEPOINT s; DELETE FROM c_rowid; DELETE FROM c_parent;
SELECT rtreecheck('c'); SELECT count(*) FROM c; SELECT * FROM c WHERE id=1001; SELECT id,note FROM c WHERE x0<3 ORDER BY id;
INSERT INTO c VALUES(NULL,1,2,1,2,'x');
ROLLBACK TO s; RELEASE s;
-- an unused node is not reported
SAVEPOINT s; INSERT INTO c_node VALUES(500,x'0000');
SELECT rtreecheck('c'); SELECT count(*),sum(id) FROM c;
ROLLBACK TO s; RELEASE s;
-- several faults together, and the lines of integrity_check
SAVEPOINT s; DELETE FROM c_rowid WHERE rowid IN(1005,1010); DELETE FROM c_parent WHERE nodeno=2; UPDATE c_node SET data=unhex(substr(hex(data),1,48)||'447A0000'||substr(hex(data),57)) WHERE nodeno=(SELECT nodeno FROM c_rowid WHERE rowid=1001); UPDATE j_node SET data=x'0000';
SELECT rtreecheck('c'); SELECT rtreecheck('j'); PRAGMA integrity_check; PRAGMA integrity_check(2); PRAGMA quick_check; PRAGMA integrity_check(c); PRAGMA integrity_check(j);
ROLLBACK TO s; RELEASE s;

-- more than 100 faults: the report stops at the limit
CREATE VIRTUAL TABLE big USING rtree(id,x0,x1);
WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<150)
INSERT INTO big SELECT 1000+i,i,i+1 FROM n;
SELECT rtreecheck('big');
SAVEPOINT s;
DELETE FROM big_rowid WHERE rowid<=1098;
SELECT length(rtreecheck('big')),rtreecheck('big');
DELETE FROM big_rowid WHERE rowid<=1099;
SELECT length(rtreecheck('big'));
DELETE FROM big_rowid WHERE rowid<=1100;
SELECT length(rtreecheck('big'));
DELETE FROM big_rowid WHERE rowid<=1101;
SELECT length(rtreecheck('big'));
DELETE FROM big_rowid;
SELECT length(rtreecheck('big')),rtreecheck('big');
ROLLBACK TO s;
RELEASE s;

-- a shadow table is gone
SAVEPOINT s;
DROP TABLE big_parent;
SELECT rtreecheck('big');
SELECT count(*) FROM big;
INSERT INTO big VALUES(5000,1,2);
DELETE FROM big WHERE id=1001;
DROP TABLE big;
ROLLBACK TO s;
RELEASE s;
SAVEPOINT s;
DROP TABLE big_rowid;
SELECT rtreecheck('big');
SELECT count(*) FROM big;
SELECT * FROM big WHERE id=1001;
ROLLBACK TO s;
RELEASE s;
SAVEPOINT s;
DROP TABLE big_node;
SELECT rtreecheck('big');
SELECT count(*) FROM big;
ROLLBACK TO s;
RELEASE s;

-- all damage was rolled back
SELECT rtreecheck('c'),rtreecheck('j'),rtreecheck('big');
SELECT count(*),sum(id),sum(x0),sum(x1),sum(y0),sum(y1) FROM c;
SELECT * FROM j ORDER BY id;
PRAGMA integrity_check;
