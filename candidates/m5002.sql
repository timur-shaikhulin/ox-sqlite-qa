-- mutant 5002: path $[#-N] with N equal to the array length must address the first element
SELECT quote(json_extract('[10,20,30]','$[#-3]'));
SELECT quote(json_extract('[7]','$[#-1]'));
SELECT quote(json_extract('{"a":[1,2]}','$.a[#-2]'));
SELECT quote('[[5,6],[8]]' -> '$[#-2][#-2]');
SELECT json_remove('[10,20,30]','$[#-3]');
SELECT json_set('[10,20,30]','$[#-3]',99);
SELECT json_replace('[10,20,30]','$[#-3]','z');
SELECT json_insert('[10,20,30]','$[#-3]',99);
SELECT quote(json_type('[true,false]','$[#-2]'));
SELECT quote(json_extract('[10,20,30]','$[#-4]')), quote(json_extract('[]','$[#-0]')), quote(json_extract('[10]','$[#-2]'));
