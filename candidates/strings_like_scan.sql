CREATE TABLE docs(id INTEGER PRIMARY KEY, body TEXT);
CREATE TABLE n(i INTEGER PRIMARY KEY);
INSERT INTO docs(body) WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM c WHERE i<200) SELECT printf('%06d ', i) || substr(replace(hex(zeroblob(500)), '00', 'Please ship the order to the main office before noon and send the invoice by mail. '), 1, 38800) FROM c;
INSERT INTO n WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM c WHERE i<300) SELECT i FROM c;
SELECT count(*) FROM n CROSS JOIN docs WHERE body LIKE '%zebra%';
