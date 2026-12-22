ATTACH 'file:os_unix.db?vfs=unix' AS u;
PRAGMA u.journal_mode=WAL;
INSERT INTO u.t VALUES(65535),(-2);
