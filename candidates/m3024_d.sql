-- mutant 3024: the second row of a LIMIT 2 scalar subquery must never be evaluated (it would raise an error)
CREATE TABLE e(v INTEGER);
INSERT INTO e VALUES(5),(-9223372036854775808);
SELECT (SELECT abs(v) FROM e LIMIT 2);
CREATE TABLE j(s TEXT);
INSERT INTO j VALUES('[1]'),('[oops');
SELECT (SELECT json(s) FROM j LIMIT 2);
CREATE TABLE r(n INTEGER);
INSERT INTO r SELECT (SELECT abs(v) FROM e LIMIT 2);
SELECT count(*), max(n) FROM r;
