-- mutant 4006: a built string whose buffer request equals SQLITE_LIMIT_LENGTH (10^9) exactly fails with 'string or blob too big'
SELECT octet_length(printf('%-999999999.999000000c','x'));
