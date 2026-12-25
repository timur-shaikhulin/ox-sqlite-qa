"""Shard 2: FTS3, FTS4, and FTS5 deep internals differential tests."""
import random

HEADER = ".nullvalue NULL\n"


def _q(s: str) -> str:
    return "'" + s.replace("'", "''") + "'"


def generate():
    cases = []
    rng = random.Random(2026122502)

    # ------------------------------------------------------------------
    # 1. FTS3 & FTS4 tokenizers, prefixes, order, languageid, notindexed (30 cases)
    # ------------------------------------------------------------------
    fts34_configs = [
        ("fts3_simple", "fts3", "a, b", "tokenize=simple"),
        ("fts3_porter", "fts3", "a, b", "tokenize=porter"),
        ("fts3_unicode61_d0", "fts3", "a, b", 'tokenize=unicode61 "remove_diacritics=0" "tokenchars=-_"'),
        ("fts3_unicode61_d2", "fts3", "a, b", 'tokenize=unicode61 "remove_diacritics=2" "tokenchars=-_" "separators=/"'),
        ("fts4_simple_prefix", "fts4", "a, b", 'tokenize=simple, prefix="1,2,4"'),
        ("fts4_porter_desc", "fts4", "a, b", 'tokenize=porter, prefix="2,3", order=DESC'),
        ("fts4_unicode_desc", "fts4", "a, b", 'tokenize=unicode61 "remove_diacritics=1", order=DESC'),
        ("fts4_notindexed", "fts4", "a, b, c", 'notindexed=b, prefix="2"'),
        ("fts4_languageid", "fts4", "a, b", 'languageid="lid", prefix="2,3", order=ASC'),
        ("fts4_languageid_desc", "fts4", "a, b", 'languageid="lid", order=DESC'),
    ]
    sample_docs = [
        ("alpha beta gamma alpha-1", "delta epsilon_2 zeta"),
        ("running runner runs easily", "café naïve résumé coöperate"),
        ("foo/bar baz-qux alpha_beta", "gamma delta NEAR test"),
        ("one two three four five six", "seven eight nine ten"),
        ("", "only_b_col alpha"),
        ("alpha beta", None),
        ("ÜBER café A\u0301 e\u0301", "x-y_z a/b/c"),
        ("repeat repeat alpha repeat", "beta repeat"),
    ]
    queries = [
        "alpha", "al*", "run*", "cafe", "naive", "a:alpha", "b:delta",
        "(alpha OR delta) AND NOT beta", "(alpha NEAR/1 gamma)", "alpha NEAR/0 beta",
        "\"alpha beta\"", "\"one two\" NEAR/2 five", "b:(delta OR epsilon_2)",
        "((alpha OR running) AND (gamma OR easily))", "alpha_beta", "foo",
    ]
    for name, mod, cols, opts in fts34_configs:
        is_3col = "c" in cols.split(", ")
        has_lid = "languageid" in opts
        stmts = [HEADER, f"CREATE VIRTUAL TABLE ft USING {mod}({cols}, {opts});"]
        for idx, (da, db) in enumerate(sample_docs, 1):
            lid = (idx % 3)
            vals = [_q(da), "NULL" if db is None else _q(db)]
            if is_3col:
                vals.append(_q(f"colc_{idx} alpha"))
            if has_lid:
                vals.append(str(lid))
            col_names = cols + (", lid" if has_lid else "")
            stmts.append(f"INSERT INTO ft(docid, {col_names}) VALUES({idx}, {', '.join(vals)});")
        # Query across all docs (and per languageid if applicable)
        lid_preds = ["", " AND lid=0", " AND lid=1"] if has_lid else [""]
        for lp in lid_preds:
            for q in queries:
                stmts.append(
                    f"SELECT docid, offsets(ft), snippet(ft, '[', ']', '...', -1, 6), "
                    f"{'hex(matchinfo(ft, ''pcxnalbhys''))' if mod == 'fts4' else 'hex(matchinfo(ft, ''pcx''))'} "
                    f"FROM ft WHERE ft MATCH {_q(q)}{lp} ORDER BY docid;"
                )
        if mod == "fts4":
            stmts.append("CREATE VIRTUAL TABLE aux USING fts4aux(ft);")
            if has_lid:
                stmts.append("SELECT term, col, documents, occurrences FROM aux WHERE lid=1 ORDER BY term, col LIMIT 40;")
            else:
                stmts.append("SELECT term, col, documents, occurrences FROM aux ORDER BY term, col LIMIT 60;")
            stmts.append("INSERT INTO ft(ft) VALUES('integrity-check');")
            stmts.append("INSERT INTO ft(ft) VALUES('optimize');")
            stmts.append("INSERT INTO ft(ft) VALUES('integrity-check');")
            stmts.append("INSERT INTO ft(ft) VALUES('rebuild');")
            stmts.append("INSERT INTO ft(ft) VALUES('integrity-check');")
        cases.append((f"{name}_core", "\n".join(stmts)))

    # FTS4 matchinfo format flags permutation & edge cases (10 cases)
    mi_formats = ["p", "c", "x", "n", "a", "l", "b", "h", "y", "s", "pcx", "pcxnalbhys", "syhblanxcp", "xxppyy"]
    for i in range(0, len(mi_formats), 2):
        fmts = mi_formats[i:i + 2]
        stmts = [
            HEADER,
            "CREATE VIRTUAL TABLE m USING fts4(c0, c1, c2, notindexed=c1, prefix='1,2');",
            "INSERT INTO m(docid, c0, c1, c2) VALUES(1, 'a b c a d', 'ignored a', 'c d e');",
            "INSERT INTO m(docid, c0, c1, c2) VALUES(2, 'a a a b', '', 'a b c d e f');",
            "INSERT INTO m(docid, c0, c1, c2) VALUES(3, 'x y z', 'z', NULL);",
            "INSERT INTO m(docid, c0, c1, c2) VALUES(4, 'a b c d e f g a b', 'x', 'b c d');",
        ]
        for q in ["a", "a b", "\"a b\" OR \"c d\"", "a NEAR/2 d", "a* AND c", "c2:c"]:
            for fmt in fmts:
                stmts.append(f"SELECT docid, hex(matchinfo(m, {_q(fmt)})), offsets(m), snippet(m, '<', '>', '~', -1, 4) FROM m WHERE m MATCH {_q(q)} ORDER BY docid;")
        # Invalid matchinfo format letter error parity
        stmts.append("SELECT hex(matchinfo(m, 'z')) FROM m WHERE m MATCH 'a';")
        cases.append((f"fts4_matchinfo_{i // 2:02d}", "\n".join(stmts)))

    # FTS4 external content, contentless, compress/uncompress (6 cases)
    stmts_ext = [
        HEADER,
        "CREATE TABLE base(id INTEGER PRIMARY KEY, title TEXT, body TEXT);",
        "INSERT INTO base VALUES(10, 'hello world', 'sqlite fts4 external content'), (20, 'world peace', 'another document here'), (30, 'rust sqlite', 'hello rust world');",
        "CREATE VIRTUAL TABLE fe USING fts4(content='base', title, body, prefix='2');",
        "INSERT INTO fe(fe) VALUES('rebuild');",
        "SELECT docid, offsets(fe), hex(matchinfo(fe, 'pcxnal')) FROM fe WHERE fe MATCH 'world' ORDER BY docid;",
        "DELETE FROM base WHERE id = 20;",
        "UPDATE base SET title = 'goodbye world' WHERE id = 10;",
        "INSERT INTO fe(fe) VALUES('rebuild');",
        "SELECT docid, title, body FROM fe WHERE fe MATCH 'world' ORDER BY docid;",
        "INSERT INTO fe(fe) VALUES('integrity-check');",
    ]
    cases.append(("fts4_external_content", "\n".join(stmts_ext)))

    stmts_cl = [
        HEADER,
        "CREATE VIRTUAL TABLE fc USING fts4(content='', a, b, prefix='2');",
        "INSERT INTO fc(docid, a, b) VALUES(1, 'alpha beta', 'gamma'), (2, 'beta delta', 'alpha epsilon'), (5, 'alpha alpha', 'zeta');",
        "SELECT docid, hex(matchinfo(fc, 'pcxna')) FROM fc WHERE fc MATCH 'alpha' ORDER BY docid;",
        "SELECT docid FROM fc WHERE fc MATCH 'al* AND (gamma OR zeta)' ORDER BY docid;",
        "INSERT INTO fc(fc) VALUES('optimize');",
        "SELECT docid FROM fc WHERE fc MATCH 'beta' ORDER BY docid;",
    ]
    cases.append(("fts4_contentless", "\n".join(stmts_cl)))

    stmts_comp_ul = [
        HEADER,
        "CREATE VIRTUAL TABLE fcomp USING fts4(a, b, compress=upper, uncompress=lower);",
        "INSERT INTO fcomp(docid, a, b) VALUES(1, 'hello world', 'foo bar'), (2, 'world hello', 'baz qux');",
        "SELECT docid, a, b, offsets(fcomp), snippet(fcomp, '[', ']', '...', -1, 5) FROM fcomp WHERE fcomp MATCH 'hello' ORDER BY docid;",
        "SELECT c0a, c1b FROM fcomp_content ORDER BY docid;",
        "INSERT INTO fcomp(fcomp) VALUES('integrity-check');",
    ]
    cases.append(("fts4_compress_upper_lower", "\n".join(stmts_comp_ul)))

    stmts_comp_hex = [
        HEADER,
        "CREATE VIRTUAL TABLE fhex USING fts4(a, compress=hex, uncompress=unhex);",
        "INSERT INTO fhex(docid, a) VALUES(1, 'alpha beta gamma'), (2, 'beta delta');",
        "SELECT docid, typeof(a), quote(a), offsets(fhex) FROM fhex WHERE fhex MATCH 'beta' ORDER BY docid;",
        "INSERT INTO fhex(fhex) VALUES('integrity-check');",
    ]
    cases.append(("fts4_compress_hex_unhex", "\n".join(stmts_comp_hex)))

    # FTS4 merge / automerge / savepoints / malformed queries (14 cases)
    for idx in range(10):
        order_opt = "DESC" if idx % 2 else "ASC"
        stmts = [
            HEADER,
            f"CREATE VIRTUAL TABLE fm USING fts4(a, b, prefix='2,3', order={order_opt});",
            f"INSERT INTO fm(fm) VALUES('automerge={(idx % 4) + 1}');",
        ]
        for batch in range(6):
            stmts.append("SAVEPOINT sp1;")
            for row in range(1, 25):
                docid = batch * 25 + row
                w1 = " ".join(rng.choice(["t0", "t1", "t2", "t3", "alpha", "beta", "gamma", "delta", "pre_a", "pre_b"]) for _ in range(4))
                w2 = " ".join(rng.choice(["x0", "x1", "y0", "z0", "omega", "theta"]) for _ in range(3))
                stmts.append(f"INSERT INTO fm(docid, a, b) VALUES({docid}, {_q(w1)}, {_q(w2)});")
            if batch % 2 == 1:
                stmts.append(f"DELETE FROM fm WHERE docid % 5 = {batch};")
                stmts.append(f"UPDATE fm SET a = 'updated alpha beta' WHERE docid % 7 = {batch};")
            if batch == 3:
                stmts.append("ROLLBACK TO sp1;")
            stmts.append("RELEASE sp1;")
            stmts.append(f"INSERT INTO fm(fm) VALUES('merge={4 + idx % 5},2');")
            stmts.append("INSERT INTO fm(fm) VALUES('integrity-check');")
        stmts.extend([
            "SELECT count(*), sum(docid) FROM fm WHERE fm MATCH 'alpha OR updated';",
            "SELECT docid, offsets(fm), hex(matchinfo(fm, 'pcxnalbhys')) FROM fm WHERE fm MATCH '(alpha OR beta) AND NOT delta' ORDER BY docid LIMIT 15;",
            "INSERT INTO fm(fm) VALUES('optimize');",
            "INSERT INTO fm(fm) VALUES('integrity-check');",
            "PRAGMA integrity_check;",
        ])
        cases.append((f"fts4_txn_merge_{idx:02d}", "\n".join(stmts)))

    bad_fts3_queries = [
        "", "()", "AND", "OR", "NOT", "a AND", "OR b", "(a", "a)", "a NEAR/", "a NEAR/abc",
        "\"unterminated", "col_missing:a", "a NOT",
    ]
    stmts_bad3 = [
        HEADER,
        "CREATE VIRTUAL TABLE fb3 USING fts4(a, b);",
        "INSERT INTO fb3 VALUES('hello world', 'foo bar');",
    ]
    for bq in bad_fts3_queries:
        stmts_bad3.append(f"SELECT docid FROM fb3 WHERE fb3 MATCH {_q(bq)};")
    cases.append(("fts4_bad_queries", "\n".join(stmts_bad3)))

    # ------------------------------------------------------------------
    # 2. FTS5 tokenizers, options, detail modes, contentless_delete, locale (40 cases)
    # ------------------------------------------------------------------
    fts5_specs = [
        ("fts5_unicode61_def", "a, b", "tokenize='unicode61'"),
        ("fts5_unicode61_d0", "a, b", "tokenize='unicode61 remove_diacritics 0'"),
        ("fts5_unicode61_d2_cat", "a, b", 'tokenize=\'unicode61 remove_diacritics 2 categories "L* N* Co" tokenchars "-_"\''),
        ("fts5_porter_u61", "a, b", "tokenize='porter unicode61 remove_diacritics 2'"),
        ("fts5_ascii", "a, b", 'tokenize=\'ascii tokenchars "-_" separators "/"\''),
        ("fts5_trigram_ci", "a, b", "tokenize='trigram'"),
        ("fts5_trigram_cs", "a, b", "tokenize='trigram case_sensitive 1'"),
        ("fts5_trigram_d1", "a, b", "tokenize='trigram remove_diacritics 1'"),
        ("fts5_detail_col", "a, b", "detail=col, prefix='2 3'"),
        ("fts5_detail_none", "a, b", "detail=none, prefix='2'"),
        ("fts5_colsize_0", "a, b", "columnsize=0, detail=full"),
        ("fts5_colsize_0_col", "a, b", "columnsize=0, detail=col"),
        ("fts5_unindexed_pref", "a, b UNINDEXED, c", "prefix='1 2 4'"),
        ("fts5_insttoken", "a, b", "insttoken=1, detail=full"),
    ]
    fts5_docs = [
        ("Alpha Beta Gamma alpha-1", "Delta Epsilon_2 Zeta"),
        ("Running Runner Runs Easily", "Café Naïve Résumé Coöperate"),
        ("foo/bar baz-qux alpha_beta", "Gamma Delta NEAR Test"),
        ("abcdefg hijklmn opqrst", "AbCdEfG 123456"),
        ("Ünïcödé café A\u0301 e\u0301", "日本語 テスト 東京"),
        ("", "only_b alpha"),
        ("alpha beta", None),
        ("aa ab abc abcd", "xyz123 abcdef"),
    ]
    fts5_queries = [
        "alpha", "al*", "^alpha", "run*", "cafe", "a : alpha", "{a b} : (alpha OR delta)",
        "-b : alpha", "NEAR(alpha gamma, 2)", "a + b", "\"alpha beta\"", "abc",
    ]
    for name, cols, opts in fts5_specs:
        has_c = ", c" in cols
        stmts = [HEADER, f"CREATE VIRTUAL TABLE f5 USING fts5({cols}, {opts});"]
        for idx, (da, db) in enumerate(fts5_docs, 1):
            if has_c:
                stmts.append(f"INSERT INTO f5(rowid, a, b, c) VALUES({idx}, {_q(da)}, {'NULL' if db is None else _q(db)}, {_q(f'c_{idx} alpha')});")
            else:
                stmts.append(f"INSERT INTO f5(rowid, a, b) VALUES({idx}, {_q(da)}, {'NULL' if db is None else _q(db)});")
        for q in fts5_queries:
            stmts.append(
                f"SELECT rowid, highlight(f5, 0, '[', ']'), snippet(f5, -1, '<', '>', '...', 4), "
                f"bm25(f5), bm25(f5, 10.0, 0.5{', 1.0' if has_c else ''}) "
                f"FROM f5 WHERE f5 MATCH {_q(q)} ORDER BY rank, rowid;"
            )
        if "trigram" in opts:
            stmts.append("SELECT rowid, a FROM f5 WHERE a LIKE '%def%' ORDER BY rowid;")
            stmts.append("SELECT rowid, a FROM f5 WHERE a GLOB '*[Dd]ef*' ORDER BY rowid;")
            stmts.append("SELECT rowid, a FROM f5 WHERE a LIKE '%日本語%' ORDER BY rowid;")
        if "detail=full" in opts or opts.startswith("tokenize="):
            stmts.append("CREATE VIRTUAL TABLE v_row USING fts5vocab(f5, row);")
            stmts.append("CREATE VIRTUAL TABLE v_col USING fts5vocab(f5, col);")
            stmts.append("SELECT term, doc, cnt FROM v_row ORDER BY term;")
            stmts.append("SELECT term, col, doc, cnt FROM v_col ORDER BY term, col;")
            if "detail=none" not in opts and "detail=col" not in opts:
                stmts.append("CREATE VIRTUAL TABLE v_inst USING fts5vocab(f5, instance);")
                stmts.append("SELECT term, doc, col, offset FROM v_inst ORDER BY term, doc, col, offset LIMIT 80;")
        stmts.append("INSERT INTO f5(f5) VALUES('integrity-check');")
        stmts.append("INSERT INTO f5(f5) VALUES('optimize');")
        stmts.append("INSERT INTO f5(f5) VALUES('integrity-check');")
        cases.append((name, "\n".join(stmts)))

    # FTS5 contentless_delete=1 & contentless_unindexed=1 (8 cases)
    for idx in range(8):
        tok = "porter unicode61" if idx >= 4 else "unicode61"
        csz = ", columnsize=0" if (idx // 2) % 2 == 1 and idx >= 4 else ""
        opts = f"content='', contentless_delete=1, tokenize='{tok}'{csz}" + (", contentless_unindexed=1" if idx % 2 else "") + (", detail=col" if (idx // 2) % 2 else ", detail=full")
        unidx = ", u UNINDEXED" if idx % 2 else ""
        stmts = [
            HEADER,
            f"CREATE VIRTUAL TABLE cd USING fts5(a, b{unidx}, {opts});",
        ]
        for r_i in range(1, 41):
            u_col = f", 'meta_{r_i}'" if idx % 2 else ""
            cols_ins = "rowid, a, b, u" if idx % 2 else "rowid, a, b"
            stmts.append(f"INSERT INTO cd({cols_ins}) VALUES({r_i}, {_q(f'term{r_i%7} shared_{r_i%3} w{r_i}')}, {_q(f'bval{r_i%5}')}{u_col});")
        stmts.extend([
            "INSERT INTO cd(cd) VALUES('integrity-check');",
            "SELECT rowid, bm25(cd) FROM cd WHERE cd MATCH 'shared_1' ORDER BY rowid;",
            "DELETE FROM cd WHERE rowid IN (1, 4, 7, 10, 13, 16, 19);",
            "UPDATE cd SET a = 'updated_term shared_1' WHERE rowid IN (2, 5, 8);",
            "INSERT INTO cd(cd) VALUES('integrity-check');",
            "SELECT rowid, bm25(cd) FROM cd WHERE cd MATCH 'shared_1' ORDER BY rowid;",
            "SELECT rowid FROM cd WHERE cd MATCH 'updated_term' ORDER BY rowid;",
            "SELECT rowid FROM cd WHERE cd MATCH 'w1' ORDER BY rowid;",
            "INSERT INTO cd(cd) VALUES('merge', 2);",
            "INSERT INTO cd(cd) VALUES('integrity-check');",
            "INSERT INTO cd(cd) VALUES('optimize');",
            "INSERT INTO cd(cd) VALUES('integrity-check');",
            "INSERT INTO cd(cd) VALUES('delete-all');",
            "INSERT INTO cd(cd) VALUES('integrity-check');",
            "SELECT count(*) FROM cd WHERE cd MATCH 'shared_1';",
        ])
        if idx % 2:
            stmts.append("INSERT INTO cd(rowid, a, b, u) VALUES(100, 'reborn', 'ok', 'kept_unindexed');")
            stmts.append("SELECT rowid, u FROM cd WHERE cd MATCH 'reborn';")
        cases.append((f"fts5_contentless_delete_{idx:02d}", "\n".join(stmts)))

    # FTS5 external content + triggers + rebuild + delete command (6 cases)
    ec_toks = ["unicode61", "porter unicode61", "ascii", "unicode61 remove_diacritics 2", "trigram", "porter"]
    for idx in range(6):
        stmts = [
            HEADER,
            "CREATE TABLE src(id INTEGER PRIMARY KEY, title TEXT, body TEXT);",
            f"CREATE VIRTUAL TABLE ec USING fts5(title, body, content='src', content_rowid='id', prefix='2', tokenize='{ec_toks[idx]}', {'detail=col' if idx % 2 else 'detail=full'});",
            """CREATE TRIGGER src_ai AFTER INSERT ON src BEGIN
                 INSERT INTO ec(rowid, title, body) VALUES (new.id, new.title, new.body);
               END;
               CREATE TRIGGER src_ad AFTER DELETE ON src BEGIN
                 INSERT INTO ec(ec, rowid, title, body) VALUES('delete', old.id, old.title, old.body);
               END;
               CREATE TRIGGER src_au AFTER UPDATE ON src BEGIN
                 INSERT INTO ec(ec, rowid, title, body) VALUES('delete', old.id, old.title, old.body);
                 INSERT INTO ec(rowid, title, body) VALUES (new.id, new.title, new.body);
               END;""",
        ]
        for r_i in range(1, 31):
            stmts.append(f"INSERT INTO src VALUES({r_i * 10}, {_q(f'title_{r_i%6} common')}, {_q(f'body_{r_i%4} word_{r_i}')});")
        stmts.extend([
            "INSERT INTO ec(ec) VALUES('integrity-check');",
            "UPDATE src SET title = 'changed_title' WHERE id % 30 = 0;",
            "DELETE FROM src WHERE id % 40 = 0;",
            "INSERT INTO ec(ec) VALUES('integrity-check');",
            "SELECT rowid, highlight(ec, 0, '[', ']') FROM ec WHERE ec MATCH 'common OR changed_title' ORDER BY rowid;",
            "INSERT INTO ec(ec) VALUES('rebuild');",
            "INSERT INTO ec(ec) VALUES('integrity-check');",
            "PRAGMA integrity_check;",
        ])
        cases.append((f"fts5_external_content_{idx:02d}", "\n".join(stmts)))

    # FTS5 locale=1 + fts5_locale + fts5_get_locale (6 cases)
    loc_opts = [
        "tokenize='unicode61'",
        "tokenize='unicode61', detail=col",
        "tokenize='porter unicode61'",
        "tokenize='ascii', prefix='2'",
        "tokenize='trigram'",
        "tokenize='unicode61 remove_diacritics 2', columnsize=0",
    ]
    for idx in range(6):
        stmts = [
            HEADER,
            f"CREATE VIRTUAL TABLE fl USING fts5(a, b, locale=1, {loc_opts[idx]});",
            "INSERT INTO fl(rowid, a, b) VALUES(1, fts5_locale('en_US', 'hello world'), fts5_locale('fr_FR', 'bonjour monde'));",
            "INSERT INTO fl(rowid, a, b) VALUES(2, 'plain text world', fts5_locale('de_DE', 'hallo welt'));",
            "INSERT INTO fl(rowid, a, b) VALUES(3, fts5_locale('', 'empty locale'), NULL);",
            "SELECT rowid, a, b, fts5_get_locale(fl, 0), fts5_get_locale(fl, 1), typeof(fts5_get_locale(fl, 0)), typeof(fts5_get_locale(fl, 1)) FROM fl ORDER BY rowid;",
            "SELECT rowid, highlight(fl, 0, '[', ']'), snippet(fl, 1, '<', '>', '...', 4), fts5_get_locale(fl, 0) FROM fl WHERE fl MATCH 'world OR monde' ORDER BY rowid;",
            "INSERT INTO fl(fl) VALUES('integrity-check');",
        ]
        if idx % 2:
            stmts.append("CREATE VIRTUAL TABLE fl_bad USING fts5(a, locale=0);")
            stmts.append("INSERT INTO fl_bad VALUES(fts5_locale('en_US', 'should fail'));")
        cases.append((f"fts5_locale_{idx:02d}", "\n".join(stmts)))

    # FTS5 config commands: pgsz, crisismerge, automerge, usermerge, rank, secure-delete, savepoints (20 cases)
    for idx in range(20):
        pgsz = [64, 128, 256, 1024][idx % 4]
        cm = [2, 3, 4, 8][idx % 4]
        um = [2, 3, 4][idx % 3]
        stmts = [
            HEADER,
            "CREATE VIRTUAL TABLE fcfg USING fts5(a, b, prefix='2 3');",
            f"INSERT INTO fcfg(fcfg, rank) VALUES('pgsz', {pgsz});",
            f"INSERT INTO fcfg(fcfg, rank) VALUES('crisismerge', {cm});",
            f"INSERT INTO fcfg(fcfg, rank) VALUES('usermerge', {um});",
            f"INSERT INTO fcfg(fcfg, rank) VALUES('automerge', {(idx % 5)});",
            f"INSERT INTO fcfg(fcfg, rank) VALUES('secure-delete', {idx % 2});",
            "INSERT INTO fcfg(fcfg, rank) VALUES('rank', 'bm25(5.0, 1.0)');",
        ]
        vocab = ["apple", "apricot", "banana", "berry", "cherry", "citrus", "date", "fig", "grape", "melon"]
        for batch in range(5):
            stmts.append("SAVEPOINT s1;")
            for r in range(1, 35):
                rid = batch * 40 + r
                ta = " ".join(rng.choice(vocab) for _ in range(6))
                tb = " ".join(rng.choice(vocab) for _ in range(4))
                stmts.append(f"INSERT INTO fcfg(rowid, a, b) VALUES({rid}, {_q(ta)}, {_q(tb)});")
            if batch % 2 == 1:
                stmts.append(f"DELETE FROM fcfg WHERE rowid % 4 = {batch};")
                stmts.append(f"UPDATE fcfg SET b = 'melon fig' WHERE rowid % 6 = {batch};")
            if batch == 2:
                stmts.append("ROLLBACK TO s1;")
            stmts.append("RELEASE s1;")
            stmts.append("INSERT INTO fcfg(fcfg) VALUES('integrity-check');")
        stmts.extend([
            "SELECT rowid, bm25(fcfg), rank, snippet(fcfg, -1, '[', ']', '...', 5) FROM fcfg WHERE fcfg MATCH 'ap* AND (berry OR melon)' ORDER BY rank, rowid LIMIT 15;",
            "SELECT rowid, highlight(fcfg, 0, '<', '>') FROM fcfg WHERE fcfg MATCH 'NEAR(apple banana, 3)' ORDER BY rowid LIMIT 15;",
            "INSERT INTO fcfg(fcfg, rank) VALUES('merge', 2);",
            "INSERT INTO fcfg(fcfg) VALUES('integrity-check');",
            "INSERT INTO fcfg(fcfg) VALUES('optimize');",
            "INSERT INTO fcfg(fcfg) VALUES('integrity-check');",
            "PRAGMA integrity_check;",
        ])
        cases.append((f"fts5_cfg_savepoint_{idx:02d}", "\n".join(stmts)))

    # FTS5 query syntax & error parity (10 cases)
    fts5_complex_queries = [
        "apple + banana",
        "^apple",
        "^{a} : apple",
        "a : (apple OR banana) NOT cherry",
        "{a b} : \"apple banana\"",
        "NEAR(\"apple banana\" cherry, 2)",
        "ap* + ba*",
        "NOT apple",  # invalid in FTS5!
        "apple AND OR banana",
        "NEAR(apple, 1, 2)",
    ]
    fts5_edge_opts = [
        "detail=full",
        "detail=col",
        "detail=none",
        "prefix='1 2 3'",
        "tokenize='trigram'",
    ]
    for idx in range(5):
        stmts = [
            HEADER,
            f"CREATE VIRTUAL TABLE fq USING fts5(a, b, {fts5_edge_opts[idx]});",
            "INSERT INTO fq VALUES('apple banana cherry', 'date fig'), ('banana apple', 'apple cherry'), ('apricot berry', 'apple banana');",
        ]
        for q in fts5_complex_queries:
            stmts.append(f"SELECT rowid, highlight(fq, 0, '[', ']') FROM fq WHERE fq MATCH {_q(q)} ORDER BY rowid;")
        cases.append((f"fts5_query_edge_{idx:02d}", "\n".join(stmts)))

    # FTS5 trigram UTF-8, case sensitivity, and LIKE/GLOB stress (12 cases)
    for idx in range(12):
        cs = idx % 2
        rd = (idx // 2) % 2
        dt = ["full", "col", "none"][idx // 4]
        stmts = [
            HEADER,
            f"CREATE VIRTUAL TABLE ftg USING fts5(txt, tokenize='trigram case_sensitive {cs} remove_diacritics {rd}', detail={dt});",
            """INSERT INTO ftg(rowid, txt) VALUES
               (1, 'AlphaBetaGamma'), (2, 'alphabetagamma'), (3, 'CaféCrème'),
               (4, 'cafecreme'), (5, '日本語テスト文字列'), (6, 'emoji😀😃😄test'),
               (7, 'ab'), (8, 'a'), (9, ''), (10, 'sub_string_match_here');""",
        ]
        for pat in ["'%Bet%'", "'%bet%'", "'%féC%'", "'%feC%'", "'%本語テ%'", "'%😀😃%'", "'%a%'", "'%ab%'", "'%string_m%'"]:
            stmts.append(f"SELECT rowid, txt FROM ftg WHERE txt LIKE {pat} ORDER BY rowid;")
        for gpat in ["'*Beta*'", "'*beta*'", "'*😀*'", "'*文字列*'"]:
            stmts.append(f"SELECT rowid, txt FROM ftg WHERE txt GLOB {gpat} ORDER BY rowid;")
        for mq in ["Bet", "bet", "本語テ", "😀😃", "string_m"]:
            stmts.append(f"SELECT rowid, highlight(ftg, 0, '[', ']'), snippet(ftg, 0, '<', '>', '..', 3) FROM ftg WHERE ftg MATCH {_q(mq)} ORDER BY rowid;")
        stmts.append("DELETE FROM ftg WHERE rowid IN (2, 4, 6);")
        stmts.append("UPDATE ftg SET txt = 'UpdatedTrigramText' WHERE rowid = 1;")
        stmts.append("INSERT INTO ftg(ftg) VALUES('integrity-check');")
        stmts.append("SELECT rowid, txt FROM ftg WHERE txt LIKE '%Tri%' ORDER BY rowid;")
        cases.append((f"fts5_trigram_utf8_{idx:02d}", "\n".join(stmts)))

    # FTS4 + FTS5 vocab / segment churn / savepoints (18 cases)
    for idx in range(18):
        stmts = [
            HEADER,
            f"CREATE VIRTUAL TABLE fv4 USING fts4(a, b, prefix='1,2', order={'DESC' if idx % 2 else 'ASC'}, languageid='lid');",
            f"CREATE VIRTUAL TABLE fv5 USING fts5(a, b, prefix='1 2', detail={'col' if idx % 3 == 0 else 'full'});",
            "CREATE VIRTUAL TABLE v4aux USING fts4aux(fv4);",
            "CREATE VIRTUAL TABLE v5row USING fts5vocab(fv5, row);",
            "CREATE VIRTUAL TABLE v5col USING fts5vocab(fv5, col);",
        ]
        terms = ["t" + str(k) for k in range(12)]
        for r_i in range(1, 35):
            ta = " ".join(rng.choice(terms) for _ in range(4))
            tb = " ".join(rng.choice(terms) for _ in range(3))
            lid = r_i % 3
            stmts.append(f"INSERT INTO fv4(docid, a, b, lid) VALUES({r_i}, {_q(ta)}, {_q(tb)}, {lid});")
            stmts.append(f"INSERT INTO fv5(rowid, a, b) VALUES({r_i}, {_q(ta)}, {_q(tb)});")
        stmts.extend([
            "SAVEPOINT sp_v;",
            "DELETE FROM fv4 WHERE docid % 3 = 0;",
            "DELETE FROM fv5 WHERE rowid % 3 = 0;",
            "UPDATE fv4 SET a = 't0 t1 t99' WHERE docid % 5 = 1;",
            "UPDATE fv5 SET a = 't0 t1 t99' WHERE rowid % 5 = 1;",
            f"{'ROLLBACK TO sp_v;' if idx % 2 else ''}",
            "RELEASE sp_v;",
            "SELECT term, col, documents, occurrences FROM v4aux WHERE lid = 1 ORDER BY term, col LIMIT 50;",
            "SELECT term, doc, cnt FROM v5row ORDER BY term LIMIT 50;",
            "SELECT term, col, doc, cnt FROM v5col ORDER BY term, col LIMIT 50;",
            "INSERT INTO fv4(fv4) VALUES('integrity-check');",
            "INSERT INTO fv5(fv5) VALUES('integrity-check');",
        ])
        cases.append((f"fts_vocab_churn_{idx:02d}", "\n".join(stmts)))

    # FTS5 + FTS4 cross-queries, joins, CTEs, subqueries, and large token docs (15 cases)
    for idx in range(15):
        stmts = [
            HEADER,
            "CREATE VIRTUAL TABLE t3 USING fts3(x, tokenize=porter);",
            "CREATE VIRTUAL TABLE t4 USING fts4(x, y, prefix='2,3', order=DESC);",
            "CREATE VIRTUAL TABLE t5 USING fts5(x, y, detail=full, prefix='2 3');",
        ]
        words = ["connect", "connected", "connecting", "connection", "run", "running", "runner", "alpha", "alpine", "beta", "better"]
        for r_i in range(1, 25):
            dx = " ".join(rng.choice(words) for _ in range(5))
            dy = " ".join(rng.choice(words) for _ in range(4))
            stmts.append(f"INSERT INTO t3(docid, x) VALUES({r_i}, {_q(dx)});")
            stmts.append(f"INSERT INTO t4(docid, x, y) VALUES({r_i}, {_q(dx)}, {_q(dy)});")
            stmts.append(f"INSERT INTO t5(rowid, x, y) VALUES({r_i}, {_q(dx)}, {_q(dy)});")
        stmts.extend([
            "SELECT t3.docid, t4.docid, t5.rowid FROM t3 JOIN t4 ON t3.docid = t4.docid JOIN t5 ON t5.rowid = t4.docid WHERE t3 MATCH 'connect' AND t4 MATCH 'al*' AND t5 MATCH 'bet*' ORDER BY t3.docid;",
            "SELECT t4.docid, hex(matchinfo(t4, 'pcxnalbhys')), bm25(t5) FROM t4 JOIN t5 ON t4.docid = t5.rowid WHERE t4 MATCH 'run*' AND t5 MATCH 'run*' ORDER BY t4.docid;",
            "INSERT INTO t4(t4) VALUES('integrity-check');",
            "INSERT INTO t5(t5) VALUES('integrity-check');",
        ])
        cases.append((f"fts_cross_join_{idx:02d}", "\n".join(stmts)))

    # Wave 2: FTS4 33+ and 65 columns (matchinfo 'b' bitvec multi-word!), docid i64 extremes, UPDATE docid (16 cases)
    for ncol in (33, 65):
        for order in ("ASC", "DESC"):
            col_names = [f"c{i}" for i in range(ncol)]
            stmts = [
                HEADER,
                f"CREATE VIRTUAL TABLE wide4 USING fts4({', '.join(col_names)}, order={order}, prefix='2');",
            ]
            for r_i in range(1, 12):
                vals = [_q(f"tok{r_i%3} c{c} shared" if (c + r_i) % 7 == 0 else f"w{c}_{r_i}") for c in range(ncol)]
                stmts.append(f"INSERT INTO wide4(docid, {', '.join(col_names)}) VALUES({r_i * 100}, {', '.join(vals)});")
            stmts.extend([
                "SELECT docid, hex(matchinfo(wide4, 'pcxnalbhys')), offsets(wide4) FROM wide4 WHERE wide4 MATCH 'shared AND tok1' ORDER BY docid;",
                "SELECT docid, hex(matchinfo(wide4, 'b')) FROM wide4 WHERE wide4 MATCH '\"tok0 c0\" OR shared' ORDER BY docid;",
                "INSERT INTO wide4(wide4) VALUES('integrity-check');",
            ])
            cases.append((f"fts4_wide_{ncol}_{order.lower()}", "\n".join(stmts)))

    for idx in range(12):
        r = random.Random(12000 + idx)
        stmts = [
            HEADER,
            f"CREATE VIRTUAL TABLE ext4 USING fts4(a, b, order={'DESC' if idx % 2 else 'ASC'}, prefix='1,2');",
            "INSERT INTO ext4(docid, a, b) VALUES(-9223372036854775808, 'mindoc alpha', 'beta'), (0, 'zerodoc alpha', 'gamma'), (9223372036854775807, 'maxdoc alpha', 'delta');",
            "UPDATE ext4 SET docid = 42 WHERE docid = 0;",
            "INSERT OR REPLACE INTO ext4(docid, a, b) VALUES(42, 'replaced alpha', 'epsilon');",
            "SELECT docid, offsets(ext4), hex(matchinfo(ext4, 'pcxnalbhys')) FROM ext4 WHERE ext4 MATCH 'alpha' ORDER BY docid;",
            "INSERT INTO ext4(ext4) VALUES('integrity-check');",
            # FTS5 i64 extremes + tokendata=1 + crisismerge tiny transactions
            f"CREATE VIRTUAL TABLE ext5 USING fts5(a, b, tokendata={idx % 2}, prefix='1 2');",
            "INSERT INTO ext5(ext5, rank) VALUES('crisismerge', 2);",
            "INSERT INTO ext5(ext5, rank) VALUES('pgsz', 64);",
            "INSERT INTO ext5(rowid, a, b) VALUES(-9223372036854775808, 'minrow alpha', 'beta'), (0, 'zerorow alpha', 'gamma'), (9223372036854775807, 'maxrow alpha', 'delta');",
        ]
        for k in range(1, 35):
            stmts.append(f"INSERT INTO ext5(rowid, a, b) VALUES({k}, {_q('w' + str(k % 7) + ' alpha ' + r.choice(['foo', 'bar', 'baz']))}, {_q('colb_' + str(k % 5))});")
        stmts.extend([
            "UPDATE ext5 SET rowid = 1000 WHERE rowid = 0;",
            "DELETE FROM ext5 WHERE rowid IN (1, 5, 10, 15);",
            "INSERT INTO ext5(ext5, rank) VALUES('merge', -20);",
            "INSERT INTO ext5(ext5) VALUES('integrity-check');",
            "SELECT rowid, bm25(ext5), highlight(ext5, 0, '[', ']') FROM ext5 WHERE ext5 MATCH 'alpha' ORDER BY rowid;",
            "PRAGMA integrity_check;",
        ])
        cases.append((f"fts_i64_crisismerge_{idx:02d}", "\n".join(stmts)))

    # FTS5 wide >32 cols + empty/NULL bm25 edge cases (10 cases)
    for idx in range(10):
        ncol = [35, 5, 33, 65, 16, 35, 5, 33, 65, 16][idx]
        cols = [f"c{i}" for i in range(ncol)]
        csz = idx % 2
        dt = ["full", "col", "none"][idx % 3]
        stmts = [
            HEADER,
            f"CREATE VIRTUAL TABLE f5w USING fts5({', '.join(cols)}, columnsize={csz}, detail={dt});",
            f"INSERT INTO f5w(rowid, {', '.join(cols)}) VALUES(1, {', '.join(_q('hit' if i == (idx % ncol) else '') for i in range(ncol))});",
            f"INSERT INTO f5w(rowid, {', '.join(cols)}) VALUES(2, {', '.join('NULL' if i != ncol - 1 else _q('hit') for i in range(ncol))});",
            f"INSERT INTO f5w(rowid, {', '.join(cols)}) VALUES(3, {', '.join(_q('other') for i in range(ncol))});",
            f"SELECT rowid, bm25(f5w), bm25(f5w, {', '.join(str(float((i % 5) + 1)) for i in range(ncol))}), rank FROM f5w WHERE f5w MATCH 'hit' ORDER BY rank, rowid;",
            "INSERT INTO f5w(f5w) VALUES('integrity-check');",
        ]
        cases.append((f"fts5_wide_bm25_{idx:02d}", "\n".join(stmts)))

    return cases
