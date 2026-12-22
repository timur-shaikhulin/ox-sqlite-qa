-- mutant 1026: VACUUM and VACUUM INTO must keep application_id (and the other copied meta values)
PRAGMA application_id=305419896;
PRAGMA user_version=4242;
CREATE TABLE t(x);
INSERT INTO t VALUES(1);
VACUUM;
PRAGMA application_id;
PRAGMA user_version;
PRAGMA application_id=77;
VACUUM INTO 'v.db';
ATTACH 'v.db' AS v;
PRAGMA v.application_id;
PRAGMA v.user_version;
