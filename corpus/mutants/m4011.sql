-- mutant 4011: a number with a bare trailing exponent marker is accepted as a whole number by column affinity
CREATE TABLE t(x NUMERIC);
INSERT INTO t VALUES('1e'),('1e+'),('2E-'),('1.5e'),('7e '),('3.e+');
SELECT typeof(x), quote(x) FROM t ORDER BY rowid;
CREATE TABLE i(k INTEGER);
INSERT INTO i VALUES(1);
SELECT count(*), '1e'+0, typeof('1e'+0) FROM i WHERE k='1e';
