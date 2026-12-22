.mode quote
-- mutant 3020: a GLOB character range includes its upper bound
SELECT 'c' GLOB '[a-c]', 'a' GLOB '[a-c]', 'd' GLOB '[a-c]', '9' GLOB '[0-9]';
SELECT 'z' GLOB '[^a-z]', 'x5' GLOB 'x[1-5]', char(233) GLOB '[a-' || char(233) || ']';
CREATE TABLE t(w TEXT);
INSERT INTO t VALUES('a1'),('b5'),('c9'),('d0');
SELECT w FROM t WHERE w GLOB '[a-c][1-9]' ORDER BY w;
