"""Shard 1: JSONB binary trees, JSON5 extensions, TVFs, expression indexes & window aggregates."""
import random

HEADER = ".nullvalue NULL\n"


def _sql_str(s: str) -> str:
    return "'" + s.replace("'", "''") + "'"


def generate():
    cases = []
    rng = random.Random(2026122501)

    # ------------------------------------------------------------------
    # 1. JSONB scalar encodings & size/nibble boundaries (16 cases)
    # ------------------------------------------------------------------
    scalar_batches = [
        ("jsonb_scalars_null_bool", [
            "null", "true", "false", "0", "-0", "1", "-1", "11", "12", "-12",
            "127", "128", "-128", "-129", "32767", "32768", "-32768", "-32769",
            "2147483647", "2147483648", "-2147483648", "-2147483649",
            "9223372036854775807", "-9223372036854775808",
        ]),
        ("jsonb_scalars_floats", [
            "0.0", "-0.0", "1.5", "-1.5", "1e0", "1e-5", "1e20", "1e100",
            "1e-100", "1e308", "-1e308", "1e-308", "5e-324", "1.7976931348623157e308",
            "9e999", "-9e999", "0.12345678901234567", "12345678901234567890",
            "-12345678901234567890", "9223372036854775808", "-9223372036854775809",
        ]),
        ("jsonb_scalars_strings_escapes", [
            '""', '"a"', '"hello"', r'"a\"b\\c\/d"', r'"\b\f\n\r\t"',
            r'"\u0000\u0001\u001f\u007f"', r'"\u0041\u00e9\u2603"',
            r'"\ud83d\ude00\ud83c\uddfa\ud83c\uddf8"',
            r'"\ud800"', r'"\udc00"', r'"\ud800x\udc00"',
            '"' + ("é" * 50) + '"',
        ]),
    ]
    for name, vals in scalar_batches:
        stmts = [HEADER, "CREATE TABLE t(id INTEGER PRIMARY KEY, raw TEXT, jb BLOB);"]
        for i, v in enumerate(vals, 1):
            stmts.append(f"INSERT INTO t VALUES({i}, {_sql_str(v)}, jsonb({_sql_str(v)}));")
        stmts.append(
            "SELECT id, typeof(jb), length(jb), hex(jb), json(jb), "
            "json_valid(jb, 1), json_valid(jb, 2), json_valid(jb, 4), json_valid(jb, 8), "
            "json_type(jb), json_extract(jb, '$'), jb ->> '$', jb -> '$' "
            "FROM t ORDER BY id;"
        )
        stmts.append("PRAGMA integrity_check;")
        cases.append((name, "\n".join(stmts)))

    # String payload size thresholds in JSONB header: 0, 1, 10, 11, 12, 126, 127, 128, 255, 256, 65535, 65536
    for idx, slen in enumerate([0, 1, 10, 11, 12, 126, 127, 128, 255, 256, 4096, 65535, 65536]):
        stmts = [HEADER]
        if slen <= 256:
            s = "".join(chr(97 + (k % 26)) for k in range(slen))
            lit = _sql_str('"' + s + '"')
            stmts.append(f"SELECT length(jsonb({lit})), substr(hex(jsonb({lit})), 1, 32), json(jsonb({lit})) = {lit}, json_valid(jsonb({lit}), 4), json_valid(jsonb({lit}), 8);")
            stmts.append(f"SELECT length(jsonb_array({lit})), json_array_length(jsonb_array({lit})), json_type(jsonb_array({lit}), '$[0]');")
        else:
            stmts.append(f"WITH s(v) AS (SELECT printf('\"%.*c\"', {slen}, 'x')) SELECT length(jsonb(v)), substr(hex(jsonb(v)), 1, 24), length(json(jsonb(v))), json_valid(jsonb(v), 4), json_valid(jsonb(v), 8), json_type(jsonb(v)) FROM s;")
            stmts.append(f"WITH s(v) AS (SELECT replace(hex(zeroblob({slen // 2})), '00', 'ab')) SELECT length(jsonb_object('k', v)), length(jsonb_extract(jsonb_object('k', v), '$.k')), jsonb_extract(jsonb_object('k', v), '$.k') = v FROM s;")
        cases.append((f"jsonb_strlen_{slen:05d}", "\n".join(stmts)))

    # ------------------------------------------------------------------
    # 2. Deep nesting & max depth boundaries (12 cases)
    # ------------------------------------------------------------------
    for depth in [1, 5, 16, 64, 250, 500, 999, 1000, 1001, 1005]:
        arr_open = "[" * depth
        arr_close = "]" * depth
        obj_open = '{"a":' * depth
        obj_close = "}" * depth
        stmts = [
            HEADER,
            f"SELECT json_valid('{arr_open}1{arr_close}', 1), json_valid('{arr_open}1{arr_close}', 2), json_error_position('{arr_open}1{arr_close}');",
            f"SELECT length(json('{arr_open}1{arr_close}')), length(jsonb('{arr_open}1{arr_close}')), json_valid(jsonb('{arr_open}1{arr_close}'), 8);",
            f"SELECT length(json('{obj_open}42{obj_close}')), length(jsonb('{obj_open}42{obj_close}')), json_error_position('{obj_open}42{obj_close}');",
        ]
        if depth <= 250:
            path = "$" + ".a" * depth
            stmts.append(f"SELECT json_extract('{obj_open}42{obj_close}', '{path}'), jsonb_extract(jsonb('{obj_open}42{obj_close}'), '{path}');")
        cases.append((f"jsonb_depth_{depth:04d}", "\n".join(stmts)))

    # Wide arrays & wide objects (2 cases)
    for width in [100, 1000]:
        arr = "[" + ",".join(str(i) for i in range(width)) + "]"
        obj = "{" + ",".join(f'"k{i}":{i}' for i in range(width)) + "}"
        stmts = [
            HEADER,
            f"SELECT json_array_length('{arr}'), json_array_length(jsonb('{arr}')), jsonb_extract(jsonb('{arr}'), '$[0]'), jsonb_extract(jsonb('{arr}'), '$[{width-1}]'), jsonb_extract(jsonb('{arr}'), '$[#-1]');",
            f"SELECT length(jsonb('{obj}')), jsonb_extract(jsonb('{obj}'), '$.k0'), jsonb_extract(jsonb('{obj}'), '$.k{width-1}'), json_valid(jsonb('{obj}'), 8);",
            f"SELECT count(*), sum(atom) FROM jsonb_each(jsonb('{obj}')) WHERE key LIKE 'k1%';",
        ]
        cases.append((f"jsonb_wide_{width}", "\n".join(stmts)))

    # ------------------------------------------------------------------
    # 3. JSON5 syntax quirks (24 cases)
    # ------------------------------------------------------------------
    json5_samples = [
        ("json5_hex_ints", [
            "{a: 0x0, b: 0xdeadbeef, c: -0x10, d: +0x7fffffffffffffff, e: -0x8000000000000000}",
            "[0X0, 0XCAFEBABE, +0x1, -0x0, 0x0000000000000001]",
            "{bad1: 0x, bad2: 0xg, bad3: 0x10000000000000000, bad4: 0x1.5}",
        ]),
        ("json5_decimals_signs", [
            "{a: .5, b: -.5, c: +.5, d: 5., e: -5., f: +5., g: +42, h: +1e5, i: .5e-2, j: 5.e+2}",
            "[+0, -0, +0.0, -0.0, .0, -.0, +.0, 0., -0., +0.]",
            "[.e5, 1e, 1e+, 1e-, +, -, ., .5.5]",
        ]),
        ("json5_inf_nan", [
            "{a: Infinity, b: -Infinity, c: +Infinity, d: NaN, e: -NaN, f: +NaN}",
            "[Infinity, -Infinity, +Infinity, NaN, -NaN, +NaN, infinity, nan, NAN]",
            "{x: [Infinity, -Infinity], y: NaN}",
        ]),
        ("json5_single_quotes_escapes", [
            "{'a': 'hello', 'b': 'it\\'s \"ok\"', 'c': '\\x41\\x00\\x7f', 'd': '\\v\\0\\a'}",
            "['line1\\\nline2', 'line1\\\r\nline2', 'line1\\\rline2', 'u:\\u0041\\u2603']",
            "{'bad_oct': '\\01', 'bad_hex': '\\x4g', 'unterminated': 'abc}",
        ]),
        ("json5_unquoted_keys", [
            "{_id: 1, $var: 2, a_b$1: 3, \\u0061b: 4, true: 5, false: 6, null: 7, Infinity: 8, NaN: 9}",
            "{αβγ: 'greek', _$: [1, 2], $123: 'dollar'}",
            "{123: 'numkey', -a: 'bad', a-b: 'bad'}",
        ]),
        ("json5_trailing_commas", [
            "[1, 2, 3,]",
            "{a: 1, b: [2, 3,], c: {d: 4,},}",
            "[,]", "[1,,2]", "{,}", "{a:1,,b:2}",
        ]),
        ("json5_comments", [
            "// leading comment\n{ /* inline */ a: 1, // eol\n b: /* multi\nline */ [1, /* mid */ 2] } // trailing",
            "/* comment only */ [1, 2] /* tail */",
            "{a: '//not comment', b: '/*not comment*/'}",
            "{/* unclosed",
            "{a: 1} //",
        ]),
        ("json5_whitespace_unicode", [
            "\ufeff\u00a0\u1680\u2000\u2028\u2029\u202f\u205f\u3000{a:\u000b1,\u000cb:2}",
            "['a\u2028b', 'c\u2029d']",
        ]),
    ]
    for name, inputs in json5_samples:
        stmts = [HEADER, "CREATE TABLE j5(id INTEGER PRIMARY KEY, src TEXT);"]
        for i, s in enumerate(inputs, 1):
            stmts.append(f"INSERT INTO j5 VALUES({i}, {_sql_str(s)});")
        stmts.append(
            "SELECT id, json_valid(src, 1), json_valid(src, 2), json_valid(src, 3), "
            "json_error_position(src) FROM j5 ORDER BY id;"
        )
        stmts.append(
            "SELECT id, json(src), hex(jsonb(src)), json(jsonb(src)), json_pretty(src, '  ') "
            "FROM j5 WHERE json_valid(src, 2) ORDER BY id;"
        )
        for bad_stmt_idx in range(len(inputs)):
            stmts.append(f"SELECT json(src) FROM j5 WHERE id={bad_stmt_idx+1};")
            stmts.append(f"SELECT hex(jsonb(src)) FROM j5 WHERE id={bad_stmt_idx+1};")
        cases.append((name, "\n".join(stmts)))

    # 16 more focused JSON5 + JSONB interaction cases
    for i in range(16):
        k1 = rng.choice(["$k", "_k", "k_1", r"\u0078", "true", "Infinity"])
        v1 = rng.choice(["0x1a", "-0x2f", ".25", "7.", "+99", "+1.5e2", "Infinity", "-Infinity", "NaN", r"'\x41\nB'"])
        v2 = rng.choice(["[1, 2,]", "{x: .5, y: 3.,}", "'single'", "0xdead"])
        doc = f"/* c{i} */ {{{k1}: {v1}, sub: {v2},}} // end"
        stmts = [
            HEADER,
            f"CREATE TABLE t(id INT PRIMARY KEY, s TEXT, b BLOB);",
            f"INSERT INTO t VALUES(1, {_sql_str(doc)}, CASE WHEN json_valid({_sql_str(doc)}, 2) THEN jsonb({_sql_str(doc)}) ELSE NULL END);",
            f"SELECT json_valid(s, 1), json_valid(s, 2), json_valid(s, 6), json_error_position(s), json_type(s) FROM t;",
            f"SELECT json(s), json(b), hex(b), s -> '$.sub', s ->> '$.sub', b -> '$.sub', b ->> '$.sub' FROM t;",
            f"SELECT key, value, type, atom, id, parent, fullkey, path FROM json_tree(s) ORDER BY id;",
            f"SELECT key, value, type, atom, id, parent, fullkey, path FROM jsonb_tree(b) ORDER BY id;",
        ]
        cases.append((f"json5_combo_{i:02d}", "\n".join(stmts)))

    # ------------------------------------------------------------------
    # 4. json_valid bitmask 0..16 & json_error_position UTF-8 (18 cases)
    # ------------------------------------------------------------------
    valid_inputs = [
        '{"a":1}',
        '{a:1,}',
        '{"a":1}/*c*/',
        '123',
        '"hello"',
        'NaN',
        '0x10',
        '',
        '{"a":',
        '{"a": "éé" + }',
        '{"a": "😀😀", "b": bad}',
        '{"é": [1, 2, bad]}',
    ]
    for idx, s in enumerate(valid_inputs):
        flags_expr = ", ".join(f"json_valid({_sql_str(s)}, {fl})" for fl in range(0, 17))
        stmts = [
            HEADER,
            f"SELECT {flags_expr};",
            f"SELECT json_valid({_sql_str(s)}, NULL), json_valid({_sql_str(s)}, -1), json_valid({_sql_str(s)}, 255), json_error_position({_sql_str(s)});",
        ]
        cases.append((f"json_valid_flags_{idx:02d}", "\n".join(stmts)))

    # Corrupted / truncated / crafted JSONB blobs for json_valid & json_error_position
    blob_hexes = [
        "", "00", "01", "02", "07", "0b", "0c", "1c", "2c", "3c", "4c", "5c",
        "6c", "7c", "8c", "9c", "ac", "bc", "cc", "dc", "ec", "fc",
        "0b00", "1b00", "fc00", "fc01", "fcff",
        "1731", "273132", "f70131", "f700",
        "1a80", "1aff",  # invalid UTF-8 in text JSONB?
        "1980",          # raw text JSONB element
    ]
    for bidx in range(0, len(blob_hexes), 6):
        chunk = blob_hexes[bidx:bidx + 6]
        stmts = [HEADER, "CREATE TABLE jb_bad(id INT PRIMARY KEY, b BLOB);"]
        for k, hx in enumerate(chunk, 1):
            stmts.append(f"INSERT INTO jb_bad VALUES({k}, X'{hx}');")
        stmts.append(
            "SELECT id, hex(b), json_valid(b, 1), json_valid(b, 2), json_valid(b, 4), "
            "json_valid(b, 8), json_valid(b, 12), json_valid(b, 15), json_error_position(b) "
            "FROM jb_bad ORDER BY id;"
        )
        for k in range(1, len(chunk) + 1):
            stmts.append(f"SELECT json(b) FROM jb_bad WHERE id={k};")
            stmts.append(f"SELECT json_type(b) FROM jb_bad WHERE id={k};")
        cases.append((f"jsonb_corrupt_blobs_{bidx // 6:02d}", "\n".join(stmts)))

    # ------------------------------------------------------------------
    # 5. jsonb_insert, jsonb_replace, jsonb_set, jsonb_remove, jsonb_patch (30 cases)
    # ------------------------------------------------------------------
    mutator_docs = [
        '{"a":1,"b":[10,20,30],"c":{"x":"hi","y":true}}',
        '[1,[2,[3,4]],{"k":"v"}]',
        '{"a":null,"b":[],"c":{},"d":"str"}',
        '{a: 0x10, b: [1, .5,], c: /*c*/ "ok"}',
    ]
    for idx, doc in enumerate(mutator_docs):
        stmts = [
            HEADER,
            f"CREATE TABLE m(id INT PRIMARY KEY, j TEXT, b BLOB);",
            f"INSERT INTO m VALUES(1, {_sql_str(doc)}, jsonb({_sql_str(doc)}));",
            # jsonb_set vs json_set
            "SELECT json(jsonb_set(b, '$.a', 99, '$.new', jsonb('[1,2]'), '$.b[1]', NULL, '$.b[#]', 'tail')) = json_set(j, '$.a', 99, '$.new', json('[1,2]'), '$.b[1]', NULL, '$.b[#]', 'tail') FROM m;",
            "SELECT hex(jsonb_set(b, '$.a', 99, '$.new', jsonb('[1,2]'))), hex(jsonb(json_set(j, '$.a', 99, '$.new', json('[1,2]')))) FROM m;",
            # jsonb_insert
            "SELECT json(jsonb_insert(b, '$.a', 777, '$.ins', 888, '$.b[0]', 5, '$.b[#]', 6)), json_insert(j, '$.a', 777, '$.ins', 888, '$.b[0]', 5, '$.b[#]', 6) FROM m;",
            # jsonb_replace
            "SELECT json(jsonb_replace(b, '$.a', 555, '$.missing', 666, '$.b[#-1]', 'last')), json_replace(j, '$.a', 555, '$.missing', 666, '$.b[#-1]', 'last') FROM m;",
            # jsonb_remove
            "SELECT json(jsonb_remove(b, '$.a', '$.b[0]', '$.b[0]', '$.missing')), json_remove(j, '$.a', '$.b[0]', '$.b[0]', '$.missing') FROM m;",
            "SELECT jsonb_remove(b, '$'), json_remove(j, '$') FROM m;",
            # jsonb_patch RFC 7396
            "SELECT json(jsonb_patch(b, jsonb('{\"a\":null,\"c\":{\"x\":null,\"z\":123},\"b\":[9]}'))), json_patch(j, '{\"a\":null,\"c\":{\"x\":null,\"z\":123},\"b\":[9]}') FROM m;",
            "SELECT json(jsonb_patch(b, 'null')), json(jsonb_patch(b, '[1,2]')), json(jsonb_patch(b, '{}')) FROM m;",
            # root replacement
            "SELECT json(jsonb_set(b, '$', jsonb('{\"replaced\":true}'))), json(jsonb_replace(b, '$', 42)), json(jsonb_insert(b, '$', 42)) FROM m;",
        ]
        cases.append((f"jsonb_mutators_core_{idx:02d}", "\n".join(stmts)))

    # Randomized mutator chains (26 cases)
    paths_pool = [
        "$.a", "$.b", "$.c.x", "$.c.y", "$.arr[0]", "$.arr[#]", "$.arr[#-1]",
        "$.arr[#-2]", "$.arr[1].k", "$.deep.p.q", "$.\"dot.key\"", "$[0]", "$[#]",
    ]
    vals_pool = [
        "0", "-1", "9223372036854775807", "3.14159", "NULL", "'text'",
        "jsonb('[1,2]')", "jsonb('{\"x\":null,\"y\":1}')", "json('[true,false]')",
        "X'00'",  # note: BLOB in jsonb_set if non-JSONB raises error, handled per statement!
    ]
    for seed_i in range(26):
        r = random.Random(7000 + seed_i)
        stmts = [
            HEADER,
            "CREATE TABLE docs(id INT PRIMARY KEY, t TEXT, b BLOB);",
            """INSERT INTO docs VALUES
               (1, '{"a":1,"b":"hi","arr":[10,{"k":2},30],"c":{"x":true}}', jsonb('{"a":1,"b":"hi","arr":[10,{"k":2},30],"c":{"x":true}}')),
               (2, '[1,2,3,{"k":"v"}]', jsonb('[1,2,3,{"k":"v"}]')),
               (3, '{a: 0x10, arr: [.5, 2.,], c: {x: Infinity}}', jsonb('{a: 0x10, arr: [.5, 2.,], c: {x: Infinity}}'));""",
        ]
        for step in range(45):
            op = r.choice(["set", "insert", "replace", "remove", "patch"])
            if op in ("set", "insert", "replace"):
                p1, p2 = r.sample(paths_pool, 2)
                v1 = r.choice(vals_pool[:-1])  # avoid intentional BLOB error mid-update
                v2 = r.choice(vals_pool[:-1])
                stmts.append(f"UPDATE docs SET b = jsonb_{op}(b, '{p1}', {v1}, '{p2}', {v2}), t = json_{op}(t, '{p1}', {v1.replace('jsonb(', 'json(')}, '{p2}', {v2.replace('jsonb(', 'json(')});")
            elif op == "remove":
                p1, p2 = r.sample(paths_pool, 2)
                stmts.append(f"UPDATE docs SET b = jsonb_remove(b, '{p1}', '{p2}'), t = json_remove(t, '{p1}', '{p2}');")
            else:
                patch = r.choice([
                    '{"a":null,"c":{"x":null,"z":[1,2]}}',
                    '{"arr":[99],"extra":{"k":true}}',
                    '{"b":null,"deep":{"p":{"q":42}}}',
                    '[7,8]',
                ])
                stmts.append(f"UPDATE docs SET b = jsonb_patch(b, jsonb({_sql_str(patch)})), t = json_patch(t, {_sql_str(patch)});")
            stmts.append("SELECT id, json(b) = t, json_valid(b, 8), hex(b) = hex(jsonb(t)) FROM docs ORDER BY id;")
            if step % 5 == 0:
                stmts.append("SELECT d.id, jt.fullkey, jt.type, quote(jt.atom) FROM docs d, jsonb_tree(d.b) jt ORDER BY d.id, jt.id LIMIT 30;")
                stmts.append("SELECT json_group_array(b -> '$.a' ORDER BY id), hex(jsonb_group_object('d'||id, b)) FROM docs;")
        # Test non-JSONB raw blob error handling in jsonb_set/json_extract
        stmts.append("SELECT jsonb_set(b, '$.blob', X'deadbeef') FROM docs WHERE id=1;")
        stmts.append("SELECT jsonb_extract(X'deadbeef', '$');")
        stmts.append("PRAGMA integrity_check;")
        cases.append((f"jsonb_mutator_chain_{seed_i:02d}", "\n".join(stmts)))

    # ------------------------------------------------------------------
    # 6. json_pretty, json_quote, -> / ->>, path edge cases (16 cases)
    # ------------------------------------------------------------------
    pretty_docs = [
        '{}', '[]', '{"a":[],"b":{},"c":[1,{},[]]}',
        '{"k1":[1,2,{"nested":"val"}],"k2":true,"k3":null}',
        '{a: 0x10, b: [Infinity, -Infinity, NaN, .5, 5.], /*c*/ c: \'hi\'}',
    ]
    indents = ["NULL", "''", "' '", "'\\t'", "'    '", "'->'", "'··'", "123"]
    for idx, doc in enumerate(pretty_docs):
        stmts = [HEADER]
        for ind in indents:
            stmts.append(f"SELECT json_pretty({_sql_str(doc)}, {ind}), json_pretty(jsonb({_sql_str(doc)}), {ind});")
        stmts.append(f"SELECT json_pretty({_sql_str(doc)}), json_pretty(jsonb({_sql_str(doc)}));")
        cases.append((f"json_pretty_{idx:02d}", "\n".join(stmts)))

    # Operators -> and ->> and path quoting edge cases
    path_tests = [
        ('{"a.b":1,"a":{"b":2},"":3,"a\\"b":4,"[0]":5,"#":6}', [
            "$", "$.a.b", '$."a.b"', '$.""', '$."a\\"b"', '$."[0]"', '$."#"', "$.missing",
        ]),
        ('[[10,20],[30,{"x":"hello","n":42,"f":1.5,"b":true,"z":null}]]', [
            "$[0]", "$[0][1]", "$[#-1][#-1].x", "$[#-1][#-1].n", "$[#-1][#-1].f",
            "$[#-1][#-1].b", "$[#-1][#-1].z", "$[#-10]", "$[99]",
        ]),
        ('{"dup":1,"dup":2,"dup":3}', ["$.dup", "$"]),
    ]
    for idx, (doc, paths) in enumerate(path_tests):
        stmts = [HEADER, f"CREATE TABLE p(j TEXT, b BLOB);", f"INSERT INTO p VALUES({_sql_str(doc)}, jsonb({_sql_str(doc)}));"]
        for p in paths:
            sp = _sql_str(p)
            stmts.append(
                f"SELECT {sp}, typeof(j -> {sp}), j -> {sp}, typeof(j ->> {sp}), quote(j ->> {sp}), "
                f"typeof(b -> {sp}), b -> {sp}, typeof(b ->> {sp}), quote(b ->> {sp}), "
                f"json_type(b, {sp}), json_array_length(b, {sp}), hex(jsonb_extract(b, {sp})) FROM p;"
            )
        # multi-path extract
        if len(paths) >= 3:
            plist = ", ".join(_sql_str(p) for p in paths[:4])
            stmts.append(f"SELECT json_extract(j, {plist}), json_extract(b, {plist}), json(jsonb_extract(b, {plist})), hex(jsonb_extract(b, {plist})) FROM p;")
        cases.append((f"json_paths_ops_{idx:02d}", "\n".join(stmts)))

    # json_quote edge cases
    stmts_quote = [
        HEADER,
        "CREATE TABLE q(id INT PRIMARY KEY, v ANY);",
        "INSERT INTO q VALUES(1, NULL),(2, 0),(3, -9223372036854775808),(4, 9223372036854775807),(5, 0.0),(6, -0.0),(7, 1e20),(8, 1e-20),(9, 9e999),(10, -9e999),(11, ''),(12, 'a\"b\\c\nd\te'),(13, jsonb('{\"a\":1}')),(14, X'000102');",
        "SELECT id, typeof(v), json_quote(v) FROM q ORDER BY id;",
    ]
    cases.append(("json_quote_types", "\n".join(stmts_quote)))

    # Invalid path expressions error parity
    bad_paths = ["", "a", "$.", "$[", "$[-1]", "$[abc]", "$.a[", "$[#-a]", "$..a", "$[*]"]
    stmts_bp = [HEADER]
    for bp in bad_paths:
        stmts_bp.append(f"SELECT json_extract('{{\"a\":[1]}}', {_sql_str(bp)});")
        stmts_bp.append(f"SELECT jsonb_extract(jsonb('{{\"a\":[1]}}'), {_sql_str(bp)});")
        stmts_bp.append(f"SELECT '{{\"a\":[1]}}' -> {_sql_str(bp)};")
        stmts_bp.append(f"SELECT '{{\"a\":[1]}}' ->> {_sql_str(bp)};")
    cases.append(("json_bad_paths", "\n".join(stmts_bp)))

    # ------------------------------------------------------------------
    # 7. json_each / json_tree / jsonb_each / jsonb_tree + Expression Indexes (22 cases)
    # ------------------------------------------------------------------
    tvf_docs = [
        '{"a":1,"b":[10,20,{"c":"hi","d":null,"e":true,"f":false}],"g":{},"h":[]}',
        '[null,true,false,0,-1,3.5,"str",{"nested":[1,2]}]',
        '42',
        '"scalar_str"',
        '{x: 0x10, y: [.5, 2., Infinity, -Infinity, NaN], z: /*c*/ \'q\'}',
    ]
    for idx, doc in enumerate(tvf_docs):
        stmts = [
            HEADER,
            f"CREATE TABLE td(id INT PRIMARY KEY, t TEXT, b BLOB);",
            f"INSERT INTO td VALUES(1, {_sql_str(doc)}, jsonb({_sql_str(doc)}));",
            "SELECT 'je', key, quote(value), type, quote(atom), id, parent, fullkey, path FROM td, json_each(td.t) ORDER BY id;",
            "SELECT 'jbe', key, quote(value), type, quote(atom), id, parent, fullkey, path FROM td, jsonb_each(td.b) ORDER BY id;",
            "SELECT 'jt', key, quote(value), type, quote(atom), id, parent, fullkey, path FROM td, json_tree(td.t) ORDER BY id;",
            "SELECT 'jbt', key, quote(value), type, quote(atom), id, parent, fullkey, path FROM td, jsonb_tree(td.b) ORDER BY id;",
            # Cross: jsonb_tree on text and json_tree on jsonb blob!
            "SELECT 'xt1', key, typeof(value), type, fullkey FROM td, json_tree(td.b) ORDER BY id;",
            "SELECT 'xt2', key, typeof(value), hex(CASE WHEN typeof(value)='blob' THEN value END), type, fullkey FROM td, jsonb_tree(td.t) ORDER BY id;",
        ]
        cases.append((f"jsonb_tvf_{idx:02d}", "\n".join(stmts)))

    # TVF with root path, joins, LEFT JOIN, and expression indexes
    for idx in range(17):
        stmts = [
            HEADER,
            "CREATE TABLE items(id INTEGER PRIMARY KEY, cat TEXT, doc TEXT, bdoc BLOB);",
            "CREATE INDEX idx_je_cat ON items(json_extract(doc, '$.cat'), json_extract(doc, '$.score'));",
            "CREATE INDEX idx_jbe_cat ON items(jsonb_extract(bdoc, '$.cat'), bdoc ->> '$.score');",
            "CREATE INDEX idx_jvalid ON items(doc ->> '$.tag') WHERE json_valid(doc, 2);",
        ]
        for row_i in range(1, 35):
            cat = rng.choice(["alpha", "beta", "gamma", "delta"])
            score = rng.choice([1, 2, 5, 10, 25, 100, -5, 1.5])
            tags = "[" + ",".join(f'"{rng.choice(["t1", "t2", "t3", "t4"])}"' for _ in range(rng.randint(0, 4))) + "]"
            sub = f'{{"cat":"{cat}","score":{score},"tag":"{cat}_{row_i % 5}","tags":{tags},"meta":{{"k":{row_i % 7}}}}}'
            stmts.append(f"INSERT INTO items VALUES({row_i}, '{cat}', {_sql_str(sub)}, jsonb({_sql_str(sub)}));")
        stmts.extend([
            "ANALYZE;",
            "SELECT id, cat, bdoc ->> '$.score' FROM items WHERE json_extract(doc, '$.cat') = 'beta' AND json_extract(doc, '$.score') >= 5 ORDER BY id;",
            "SELECT id, json(bdoc) FROM items WHERE jsonb_extract(bdoc, '$.cat') = 'alpha' AND bdoc ->> '$.score' = 10 ORDER BY id;",
            "SELECT i.id, jt.fullkey, jt.type, quote(jt.atom) FROM items i JOIN jsonb_tree(i.bdoc, '$.tags') jt ON jt.type = 'text' WHERE i.id <= 15 ORDER BY i.id, jt.id;",
            "SELECT i.id, je.key, je.value FROM items i LEFT JOIN json_each(i.bdoc, '$.tags') je ON je.atom = 't2' WHERE i.id <= 20 ORDER BY i.id, je.id;",
            f"DELETE FROM items WHERE id % 3 = {idx % 3};",
            f"UPDATE items SET bdoc = jsonb_set(bdoc, '$.score', (bdoc ->> '$.score') + 10) WHERE id % 5 = {idx % 5};",
            "SELECT count(*), sum(jsonb_extract(bdoc, '$.score')) FROM items;",
            "PRAGMA integrity_check;",
        ])
        cases.append((f"jsonb_tvf_index_{idx:02d}", "\n".join(stmts)))

    # ------------------------------------------------------------------
    # 8. Sliding-window JSON/JSONB aggregates & xInverse (24 cases)
    # ------------------------------------------------------------------
    frame_specs = [
        "ROWS BETWEEN 2 PRECEDING AND 1 FOLLOWING",
        "ROWS BETWEEN 1 FOLLOWING AND 3 FOLLOWING",
        "ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW",
        "ROWS BETWEEN CURRENT ROW AND UNBOUNDED FOLLOWING",
        "RANGE BETWEEN 2 PRECEDING AND 2 FOLLOWING",
        "RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW EXCLUDE CURRENT ROW",
        "RANGE BETWEEN 1 PRECEDING AND 1 FOLLOWING EXCLUDE GROUP",
        "RANGE BETWEEN 1 PRECEDING AND 1 FOLLOWING EXCLUDE TIES",
        "GROUPS BETWEEN 1 PRECEDING AND 1 FOLLOWING",
        "GROUPS BETWEEN 1 PRECEDING AND 1 FOLLOWING EXCLUDE CURRENT ROW",
        "GROUPS BETWEEN 1 PRECEDING AND 1 FOLLOWING EXCLUDE GROUP",
        "GROUPS BETWEEN 1 PRECEDING AND 1 FOLLOWING EXCLUDE TIES",
    ]
    for fidx, frame in enumerate(frame_specs):
        stmts = [
            HEADER,
            "CREATE TABLE w(id INT PRIMARY KEY, grp INT, ord INT, k TEXT, v ANY);",
            """INSERT INTO w VALUES
               (1, 1, 10, 'a', 100),
               (2, 1, 10, 'b', 'hello'),
               (3, 1, 12, 'c', NULL),
               (4, 1, 14, 'd', 3.5),
               (5, 1, 15, 'e', json('{"nested":[1,2]}')),
               (6, 1, 15, 'f', jsonb('{"jb":true}')),
               (7, 1, 20, 'g', 0),
               (8, 2, NULL, 'h', 'n1'),
               (9, 2, NULL, 'i', 'n2'),
               (10, 2, 1, 'j', 10),
               (11, 2, 2, 'k', NULL),
               (12, 2, 5, 'l', 50);""",
            f"SELECT id, "
            f"json_group_array(v) OVER (PARTITION BY grp ORDER BY ord {frame}), "
            f"json(jsonb_group_array(v) OVER (PARTITION BY grp ORDER BY ord {frame})), "
            f"hex(jsonb_group_array(v) OVER (PARTITION BY grp ORDER BY ord {frame})), "
            f"json_group_object(k, v) OVER (PARTITION BY grp ORDER BY ord {frame}), "
            f"json(jsonb_group_object(k, v) OVER (PARTITION BY grp ORDER BY ord {frame})), "
            f"hex(jsonb_group_object(k, v) OVER (PARTITION BY grp ORDER BY ord {frame})) "
            f"FROM w ORDER BY id;",
            # With FILTER (WHERE ...)
            f"SELECT id, "
            f"json_group_array(v) FILTER (WHERE v IS NOT NULL) OVER (PARTITION BY grp ORDER BY ord {frame}), "
            f"hex(jsonb_group_array(v) FILTER (WHERE id % 2 = 1) OVER (PARTITION BY grp ORDER BY ord {frame})), "
            f"json_group_object(k, v) FILTER (WHERE v IS NOT NULL) OVER (PARTITION BY grp ORDER BY ord {frame}), "
            f"hex(jsonb_group_object(k, v) FILTER (WHERE id % 2 = 0) OVER (PARTITION BY grp ORDER BY ord {frame})) "
            f"FROM w ORDER BY id;",
        ]
        cases.append((f"jsonb_window_frame_{fidx:02d}", "\n".join(stmts)))

    # More sliding window stress: DESC order, NULLS FIRST/LAST, ORDER BY inside aggregate, duplicate keys
    for idx in range(12):
        order_dir = "DESC" if idx % 2 else "ASC"
        nulls_pos = "NULLS FIRST" if (idx // 2) % 2 else "NULLS LAST"
        frame = frame_specs[idx % len(frame_specs)]
        stmts = [
            HEADER,
            "CREATE TABLE ws(id INT PRIMARY KEY, p INT, o INT, k TEXT, v ANY);",
        ]
        for r_i in range(1, 31):
            p = r_i % 3
            o = "NULL" if r_i % 7 == 0 else str((r_i * 3) % 11)
            k = _sql_str(f"k{r_i % 5}")  # duplicate keys inside object!
            val_choice = rng.choice(["NULL", str(r_i), str(r_i * 0.5), _sql_str(f"s{r_i}"), f"jsonb('[{r_i},{r_i+1}]')", "json('{\"z\":null}')"])
            stmts.append(f"INSERT INTO ws VALUES({r_i}, {p}, {o}, {k}, {val_choice});")
        stmts.extend([
            "SELECT p, json_group_array(v ORDER BY id DESC), hex(jsonb_group_array(v ORDER BY id DESC)), "
            "json_group_object(k, v ORDER BY id), hex(jsonb_group_object(k, v ORDER BY id)) "
            "FROM ws GROUP BY p ORDER BY p;",
            f"SELECT id, "
            f"json_group_array(v) OVER (PARTITION BY p ORDER BY o {order_dir} {nulls_pos} {frame}), "
            f"hex(jsonb_group_array(v) OVER (PARTITION BY p ORDER BY o {order_dir} {nulls_pos} {frame})), "
            f"json_group_object(k, v) OVER (PARTITION BY p ORDER BY o {order_dir} {nulls_pos} {frame}), "
            f"hex(jsonb_group_object(k, v) OVER (PARTITION BY p ORDER BY o {order_dir} {nulls_pos} {frame})) "
            f"FROM ws ORDER BY id;",
        ])
        cases.append((f"jsonb_window_stress_{idx:02d}", "\n".join(stmts)))

    # Seeded JSONB expression + index + TVF + window stress (14 cases)
    for idx in range(14):
        r = random.Random(8800 + idx)
        stmts = [
            HEADER,
            "CREATE TABLE jf(id INT PRIMARY KEY, grp INT, b BLOB, j TEXT);",
            "CREATE INDEX idx_jf_k ON jf(jsonb_extract(b, '$.k'), b ->> '$.v');",
        ]
        for row_i in range(1, 25):
            k = r.choice(["a", "b", "c", "d"])
            v = r.randint(-50, 50)
            arr = [r.randint(0, 9) for _ in range(r.randint(1, 5))]
            doc = f'{{"k":"{k}","v":{v},"arr":{arr},"nested":{{"ok":{r.choice(["true", "false", "null"])}}}}}'
            stmts.append(f"INSERT INTO jf VALUES({row_i}, {row_i % 4}, jsonb({_sql_str(doc)}), {_sql_str(doc)});")
        for step in range(25):
            tid = r.randint(1, 24)
            nv = r.randint(-100, 100)
            op = r.choice(["set", "replace", "insert"])
            stmts.append(f"UPDATE jf SET b = jsonb_{op}(b, '$.v', {nv}, '$.arr[#]', {step}), j = json_{op}(j, '$.v', {nv}, '$.arr[#]', {step}) WHERE id = {tid};")
            if step % 3 == 0:
                stmts.append("SELECT id, b ->> '$.k', b ->> '$.v', json_array_length(b, '$.arr') FROM jf WHERE jsonb_extract(b, '$.k') IN ('a', 'c') AND (b ->> '$.v') >= -20 ORDER BY id;")
                stmts.append("SELECT grp, json_group_array(b -> '$.v' ORDER BY id), hex(jsonb_group_object('r'||id, b -> '$.nested' ORDER BY id)) FROM jf GROUP BY grp ORDER BY grp;")
        stmts.extend([
            "SELECT id, json_group_array(b ->> '$.v') OVER (PARTITION BY grp ORDER BY id ROWS BETWEEN 1 PRECEDING AND 1 FOLLOWING EXCLUDE CURRENT ROW), hex(jsonb_group_array(b) OVER (PARTITION BY grp ORDER BY id ROWS BETWEEN 1 PRECEDING AND 1 FOLLOWING)) FROM jf ORDER BY id;",
            "SELECT f.id, jt.fullkey, jt.type, quote(jt.atom) FROM jf f, jsonb_tree(f.b) jt WHERE f.id <= 10 ORDER BY f.id, jt.id;",
            "PRAGMA integrity_check;",
        ])
        cases.append((f"jsonb_agg_fuzz_{idx:02d}", "\n".join(stmts)))

    # Wave 2: non-canonical JSONB blobs, array index extremes, GENERATED jsonb cols, nested group aggs (24 cases)
    for idx in range(10):
        # Crafted JSONB headers: non-canonical varints, invalid element types, truncated containers
        blobs = [
            "1731",           # 1-byte string "1"
            "c70131",         # 1-byte length payload (non-canonical for len 1)
            "d7000131",       # 2-byte length payload
            "e70000000131",   # 4-byte length payload
            "0c",             # empty object
            "0b",             # empty array
            "1c073103",       # object {"1": 1}
            "1b03",           # array [1]
            "0d", "0e", "0f", # reserved/invalid element types
            "3c0761030761",   # truncated object
        ]
        bhex = blobs[idx]
        other = blobs[(idx + 3) % len(blobs)]
        stmts = [
            HEADER,
            f"CREATE TABLE jb_edge(id INT PRIMARY KEY, b BLOB);",
            f"INSERT INTO jb_edge VALUES(1, X'{bhex}'), (2, X'{other}');",
            "SELECT id, hex(b), json_valid(b, 1), json_valid(b, 2), json_valid(b, 4), json_valid(b, 8), json_valid(b, 12), json_valid(b, 15), json_error_position(b) FROM jb_edge ORDER BY id;",
            "SELECT id, json(b) FROM jb_edge WHERE json_valid(b, 4) ORDER BY id;",
            "SELECT json_type(b), json_array_length(b) FROM jb_edge WHERE json_valid(b, 4) ORDER BY id;",
            "SELECT json(b) FROM jb_edge WHERE id = 1;",
        ]
        cases.append((f"jsonb_wire_edge_{idx:02d}", "\n".join(stmts)))

    for idx in range(14):
        r = random.Random(18800 + idx)
        stmts = [
            HEADER,
            """CREATE TABLE jgen(
                 id INT PRIMARY KEY,
                 grp INT,
                 raw TEXT,
                 jb BLOB GENERATED ALWAYS AS (jsonb(raw)) STORED,
                 k TEXT GENERATED ALWAYS AS (jb ->> '$.k') VIRTUAL,
                 v INT GENERATED ALWAYS AS (jsonb_extract(jb, '$.v')) STORED
               );""",
            "CREATE INDEX idx_jgen_kv ON jgen(k, v DESC);",
        ]
        for row_i in range(1, 31):
            k = f"k_{row_i % 5}"
            v = r.randint(-50, 50)
            doc = f'{{"k":"{k}","v":{v},"arr":[{row_i},{row_i*2}],"sub":{{"flag":{r.choice(["true","false","null"])}}}}}'
            stmts.append(f"INSERT INTO jgen(id, grp, raw) VALUES({row_i}, {row_i % 3}, {_sql_str(doc)});")
        # Array index edge bounds & nested JSONB group aggregates
        stmts.extend([
            "SELECT json(jsonb_set(jb, '$.arr[2147483647]', 9)) FROM jgen WHERE id = 1;",
            "SELECT json(jsonb_set(jb, '$.arr[#-0]', 9)) FROM jgen WHERE id = 1;",
            "SELECT json(jsonb_set(jb, '$.arr[100]', 9)) FROM jgen WHERE id = 1;",
            "SELECT json_group_array(DISTINCT k), hex(jsonb_group_array(DISTINCT k)) FROM jgen;",
            "SELECT grp, json(jsonb_group_object(k || '_' || id, jsonb_object('v', v, 'sub', jb -> '$.sub') ORDER BY id)) FROM jgen GROUP BY grp ORDER BY grp;",
            "SELECT id, k, v, json(jsonb_group_array(jb -> '$.v') OVER (PARTITION BY grp ORDER BY v, id ROWS BETWEEN 2 PRECEDING AND 1 FOLLOWING EXCLUDE TIES)) FROM jgen ORDER BY id;",
            "UPDATE jgen SET raw = json_set(raw, '$.v', v + 100) WHERE id % 4 = 0;",
            "SELECT count(*), sum(v) FROM jgen WHERE k IN ('k_1', 'k_3') AND v > 0;",
            "PRAGMA integrity_check;",
        ])
        cases.append((f"jsonb_generated_agg_{idx:02d}", "\n".join(stmts)))

    return cases
