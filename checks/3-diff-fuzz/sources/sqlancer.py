#!/usr/bin/env python3
"""Source of cases: SQLancer's SQLite generators.

    python3 sources/sqlancer.py --seed N --count K --out DIR

Downloads the SQLancer 2.0.0 release and its libraries from Maven Central
(checksums pinned below), runs its sqlite3 provider with one thread and a fixed
--random-seed against the SQLite inside its JDBC driver, and turns the statement
logs into cases: one database that SQLancer built and queried is one case.
SQLancer's verdicts are not used.

Needs Java 11 or later on PATH and access to repo1.maven.org or its Google mirror. SQLANCER_CACHE, if
set, is a folder where the downloaded jars are kept between calls.

The oracles other than FUZZER do not say which of their SELECTs worked, and many
of their random expressions fail (SQLancer expects that). Failing SELECTs stay in
the case: errors are compared too, and one engine may accept what the other
rejects. Each case written is run once on the original shell (ORIG_SQLITE3;
without it, this step is left out), to correct the ORDER BY term counts and to
count on stderr what failed.

What is changed between SQLancer's log and a case:
  * a newline inside a string literal is written as ('..'||char(10)||'..'), so
    that a statement fits on one line, and a NUL byte likewise as char(0): the
    shell would take no statement after it;
  * statements whose result depends on the time or on chance are dropped;
  * every SELECT gets its result columns appended to ORDER BY (before LIMIT);
    where the original says they were counted too high, its number is used;
  * SQLancer picks the index name of its sqlite_stat1 rows with ORDER BY
    RANDOM(); the name is replaced by one that depends only on the seed;
  * statements that already failed during generation are thinned out so that
    they stay under MAX_FAILED of a case;
  * in a case that sets journal_mode=persist or locking_mode=exclusive, the
    journal size limit is 28 bytes: what stays of a journal is then its zeroed
    header, not checksums salted with a random number;
  * in a case with a virtual table, EXPLAIN becomes EXPLAIN QUERY PLAN, because
    the listing prints a memory address.
"""

import argparse
import collections
import concurrent.futures
import hashlib
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import urllib.request
import zlib

# Maven Central and Google's mirror of it; every jar is checked against its hash.
MAVEN = ("https://repo1.maven.org/maven2/",
         "https://maven-central.storage-download.googleapis.com/maven2/")
# sqlancer-2.0.0.jar and the Class-Path of its manifest.
JARS = """
com/sqlancer/sqlancer/2.0.0/sqlancer-2.0.0.jar 777713c91d043dbbb5a339f8d3a55dc07fd2be7a3fc1b36432829de1595ddec9
com/beust/jcommander/1.82/jcommander-1.82.jar deeac157c8de6822878d85d0c7bc8467a19cc8484d37788f7804f039dde280b1
org/postgresql/postgresql/42.3.1/postgresql-42.3.1.jar 8370570857da86eb4a76dd3d8505d34bac0c18186741fa83a6820a10fa441cb4
org/checkerframework/checker-qual/3.5.0/checker-qual-3.5.0.jar 729990b3f18a95606fc2573836b6958bcdb44cb52bfbd1b7aa9c339cff35a5a4
org/xerial/sqlite-jdbc/3.36.0.3/sqlite-jdbc-3.36.0.3.jar af3a3376391e186a0fed63ecd414b72a882bf452667b490a0be3abf85b637d3f
mysql/mysql-connector-java/8.0.27/mysql-connector-java-8.0.27.jar d670e85fa1075a80d91b8f17dbd620d76717bc20c74ab4aea8356e37a8545ffe
com/google/protobuf/protobuf-java/3.11.4/protobuf-java-3.11.4.jar 42e98f58f53d1a49fd734c2dd193880f2dfec3436a2993a00d06b8800a22a3f2
org/mariadb/jdbc/mariadb-java-client/2.7.4/mariadb-java-client-2.7.4.jar f06577b19e89b33028b96cd4f031248e761de7ebc712f4ef535e268df76edb2a
org/duckdb/duckdb_jdbc/0.2.5/duckdb_jdbc-0.2.5.jar e79bd20bc20b9a618b0ea071065b382e3ffe1e291ed452a742144eb65c48a758
org/slf4j/slf4j-simple/1.7.32/slf4j-simple-1.7.32.jar d2fdd7b73ca2019a2062d145a0d86179a58f98c8c3e35ca7c735a27b3b5621c3
org/slf4j/slf4j-api/1.7.32/slf4j-api-1.7.32.jar 3624f8474c1af46d75f98bc097d7864a323c81b3808aa43689a6e1c601c027be
ru/yandex/clickhouse/clickhouse-jdbc/0.3.2/clickhouse-jdbc-0.3.2.jar 3bf56a7a41f31e4339a9c589a9c06e9b5c19aebc29448851dee0750808d8f314
com/clickhouse/clickhouse-http-client/0.3.2/clickhouse-http-client-0.3.2.jar e88ca8d442236ad0e0a15970784d9ea68ff1e66f5bf1c198b3fc31015d6ae43e
com/clickhouse/clickhouse-client/0.3.2/clickhouse-client-0.3.2.jar 54534d5002b85c8404769d4a6f7b04a69f53bd8fafb9acadd8cf9783ef3a2fc4
com/google/code/gson/gson/2.8.8/gson-2.8.8.jar c6f3152b0c39c1b7ebe267e99604a750e9d5585b2f3f2e19d6fbd7ec9080d0fb
org/apache/httpcomponents/httpclient/4.5.13/httpclient-4.5.13.jar 6fe9026a566c6a5001608cf3fc32196641f6c1e5e1986d1037ccdbd5f31ef743
org/apache/httpcomponents/httpcore/4.4.13/httpcore-4.4.13.jar e06e89d40943245fcfa39ec537cdbfce3762aecde8f9c597780d2b00c2b43424
commons-logging/commons-logging/1.2/commons-logging-1.2.jar daddea1ea0be0f56978ab3006b8ac92834afeefbd9b7e4e6316fca57df0fa636
commons-codec/commons-codec/1.11/commons-codec-1.11.jar e599d5318e97aa48f42136a2927e6dfa4e8881dff0e6c8e3109ddbbff51d7b7d
org/apache/httpcomponents/httpmime/4.5.13/httpmime-4.5.13.jar 06e754d99245b98dcc2860dcb43d20e737d650da2bf2077a105f68accbd5c5cc
org/lz4/lz4-java/1.8.0/lz4-java-1.8.0.jar d74a3334fb35195009b338a951f918203d6bbca3d1d359033dc33edd1cadc9ef
com/h2database/h2/2.0.206/h2-2.0.206.jar 3b9607c5673fd8b87e49e3ac46bd88fd3561e863dce673a35234e8b5708f3deb
org/mongodb/mongodb-driver-sync/4.1.1/mongodb-driver-sync-4.1.1.jar 5034b08c6f125ec466de26e8f49bebb2d5e1148324132cc8a8f71912570e266e
org/mongodb/bson/4.1.1/bson-4.1.1.jar 83a8031cfad96ba44ac2719d1a60cae4ee69a2319e66c0a05d268f82ebbe63d8
org/mongodb/mongodb-driver-core/4.1.1/mongodb-driver-core-4.1.1.jar 1c795bf5cb49443f9452d2494b616d5896aa2bcb3431b29c13c4bc4b7a52113f
com/arangodb/arangodb-java-driver/6.9.0/arangodb-java-driver-6.9.0.jar f54d7eb6933f95b3e4c7f7ec2f4243bfdc5fd936ff23752634cbd77d933f8db4
com/arangodb/velocypack/2.5.1/velocypack-2.5.1.jar 5f71cfdc3d364dfac4420a1f1ca41d8b5081bc47963f0e52495bdc6ebe39371b
""".split()

# FUZZER logs random SELECTs (aggregates, window functions, joins, compounds);
# the other two log queries with WHERE clauses over columns. Cases alternate.
ORACLES = ("FUZZER", "NoREC", "QUERY_PARTITIONING")
DATABASES = 20            # databases per JVM
SEED_STRIDE = 1000000     # SQLancer seeds that belong to one --seed
JVM_TIMEOUT = 300         # seconds
QUERIES = 30
INSERTS = 10
RETRIES = 3               # SQLancer retries a failing statement kind this often (its default: 1000)
MIN_STATEMENTS = 8
MAX_LOG_BYTES = 1000000
MAX_FAILED = 0.18
PROBE_TIMEOUT = 30        # seconds for the original to run one case
# No collection, so no finalizer closes a JDBC statement at a moment that varies
# from run to run (SQLancer leaves statements open, and that changes what fails).
NO_GC = ["-XX:+UnlockExperimentalVMOptions", "-XX:+UseEpsilonGC", "-Xms256m", "-Xmx3g"]
SERIAL_GC = ["-XX:+UseSerialGC", "-Xmx3g"]


class SourceError(Exception):
    pass


# --- download -------------------------------------------------------------

def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def fetch_jars(folder):
    os.makedirs(folder, exist_ok=True)
    paths = []
    for name, want in zip(JARS[::2], JARS[1::2]):
        path = os.path.join(folder, name.rsplit("/", 1)[1])
        paths.append(path)
        if os.path.isfile(path) and sha256(path) == want:
            continue
        error = None
        for attempt in range(8):  # (Maven Central answers 429 when it is asked too often)
            if attempt > 1:
                time.sleep(min(60, 5 * attempt))
            base = MAVEN[attempt % len(MAVEN)]
            try:
                request = urllib.request.Request(base + name, headers={"User-Agent": "diff-fuzz"})
                part = "%s.%d" % (path, os.getpid())
                with urllib.request.urlopen(request, timeout=120) as r, open(part, "wb") as f:
                    shutil.copyfileobj(r, f)
                got = sha256(part)
                if got != want:
                    os.remove(part)
                    error = "checksum mismatch: got %s" % got
                    continue
                os.replace(part, path)
                error = None
                break
            except OSError as e:
                error = str(e)
        if error:
            raise SourceError("cannot download %s%s: %s" % (base, name, error))
    return paths


# --- SQL text -------------------------------------------------------------

TOKEN = re.compile(r"""
    (?P<ws>[ \t\n\r\f]+)
  | (?P<line>--[^\n]*)
  | (?P<block>/\*.*?\*/)
  | (?P<blob>[xX]'[^']*')
  | (?P<str>'[^']*(?:''[^']*)*')
  | (?P<dq>"[^"]*(?:""[^"]*)*"|`[^`]*(?:``[^`]*)*`|\[[^\]]*\])
  | (?P<word>[A-Za-z_\u0080-\U0010ffff][\w$\u0080-\U0010ffff]*)
  | (?P<num>\d[\w.]*)
  | (?P<unterminated>['"`\[]|/\*)
  | (?P<punct>.)
""", re.X | re.S)


def is_trigger(words):
    if words[:1] == ["explain"]:
        words = words[3:] if words[1:3] == ["query", "plan"] else words[1:]
    if words[:1] != ["create"]:
        return False
    words = words[2:] if words[1:2] in (["temp"], ["temporary"]) else words[1:]
    return words[:1] == ["trigger"]


def split_statements(text):
    """Cut a log into statements, as sqlite3_complete would. Returns for each its
    tokens and its text as it stands in the log."""
    statements, tokens, sig, begin = [], [], [], 0
    for m in TOKEN.finditer(text):
        kind, value = m.lastgroup, m.group()
        if kind == "unterminated":
            break
        if not sig:
            begin = m.start()
        if kind in ("line", "block"):
            # The logger appends ';' even after a comment: keep it as the end.
            if kind == "line" and value.rstrip().endswith(";"):
                kind, value = "punct", ";"
            else:
                kind, value = "ws", " "
        tokens.append((kind, value))
        if kind == "ws":
            continue
        sig.append(value.lower())
        if value != ";":
            continue
        if is_trigger(sig[:6]) and sig[-3:] != [";", "end", ";"]:
            continue
        if len(sig) > 1:
            statements.append((tokens, text[begin:m.end()]))
        tokens, sig = [], []
    return statements


def render_token(kind, value):
    if "\n" not in value and "\r" not in value and "\0" not in value:
        return value
    if kind == "str":
        parts = []
        for part in re.split("([\r\n\0])", value[1:-1]):
            if part in ("\n", "\r", "\0"):
                parts.append("char(%d)" % ord(part))
            elif part:
                parts.append("'%s'" % part)
        return "(%s)" % "||".join(parts)
    return value.replace("\r", " ").replace("\n", " ").replace("\0", " ")


def render(tokens):
    return "".join(render_token(k, v) for k, v in tokens).strip(" \t\n\r\f")


def significant(tokens):
    """[(index in tokens, kind, lower-case text, parenthesis depth)] without white space."""
    out, depth = [], 0
    for i, (kind, value) in enumerate(tokens):
        if kind == "ws":
            continue
        if value == ")":
            depth -= 1
        out.append((i, kind, value.lower(), depth))
        if value == "(":
            depth += 1
    return out


def call_arguments(sig, at):
    """The arguments of the call whose '(' is sig[at]."""
    depth, args, current = sig[at][3], [], []
    for item in sig[at + 1:]:
        if item[3] == depth and item[2] == ")":
            break
        if item[3] == depth + 1 and item[2] == ",":
            args.append(current)
            current = []
        else:
            current.append(item)
    if current or args:
        args.append(current)
    return args


def literal_text(kind, value):
    if kind == "str":
        return value[1:-1].lower()
    if kind == "blob":
        try:
            return bytes.fromhex(value[2:-1]).decode("latin-1").lower()
        except ValueError:
            return ""
    return ""


def mentions_now(sig):
    return any("now" in literal_text(k, v) for _, k, v, _ in sig)


# name -> positions of the time values among the arguments
DATE_FUNCTIONS = {"date": (0,), "time": (0,), "datetime": (0,), "julianday": (0,),
                  "unixepoch": (0,), "strftime": (1,), "timediff": (0, 1)}


def nondeterministic(sig, case_has_now):
    words = [v for _, k, v, _ in sig if k == "word"]
    if any(w in ("current_time", "current_date", "current_timestamp") for w in words):
        return True
    # In CHECK, DEFAULT, generated columns and indexes SQLite rejects 'now' with
    # an error, the same one on every run.
    schema = words[:1] == ["alter"] or (words[:1] == ["create"] and any(
        w in ("table", "index") for w in words[1:4]))
    for n in range(len(sig) - 1):
        kind, name = sig[n][1], sig[n][2]
        if kind != "word" or sig[n + 1][2] != "(":
            continue
        # (sqlite_compileoption_get: one option is the C compiler, and the two builds use two)
        if name in ("random", "randomblob", "sqlite_compileoption_get"):
            return True
        if name not in DATE_FUNCTIONS or schema:
            continue
        args = call_arguments(sig, n + 1)
        for position in DATE_FUNCTIONS[name]:
            if position >= len(args):
                return True
            arg = [a for a in args[position] if a[2] not in ("(", ")", "-", "+")]
            if len(arg) == 1 and (arg[0][1] in ("str", "blob", "num") or arg[0][2] == "null"):
                if literal_text(arg[0][1], arg[0][2]) == "now":
                    return True
            elif case_has_now:
                return True
    return False


# --- what a case knows about its schema ------------------------------------

class Schema:
    """Lower bounds of the column counts, and the index names, from statements
    that succeeded."""

    def __init__(self):
        self.columns = {}
        self.indexes = set()

    def learn(self, sig):
        v = [s[2] for s in sig]
        if v[:2] == ["alter", "table"] and len(v) > 4:
            name = v[2]
            if v[3] == "add" and name in self.columns:
                self.columns[name] += 1
            elif v[3:5] == ["rename", "to"] and len(v) > 5 and name in self.columns:
                self.columns[v[5]] = self.columns.pop(name)
            return
        if v[:1] != ["create"]:
            return
        i = 1
        while i < len(v) and v[i] in ("temp", "temporary", "virtual", "unique"):
            i += 1
        if i >= len(v) or v[i] not in ("table", "view", "index"):
            return
        what = v[i]
        i += 1
        if_not_exists = v[i:i + 3] == ["if", "not", "exists"]
        if if_not_exists:
            i += 3
        if i >= len(v):
            return
        name = v[i]
        if what == "index":
            self.indexes.add(name)
            return
        opening = next((n for n in range(i + 1, len(sig)) if v[n] == "("), None)
        if opening is None:
            return
        count = 0
        for arg in call_arguments(sig, opening):
            words = [a[2] for a in arg if a[2] != "+"]
            if words and re.match(r"c\d+$", words[0]):
                count += 1
        if what == "table" and ("unique" in v or "primary" in v) and "virtual" not in v[:i]:
            self.indexes.add("sqlite_autoindex_%s_1" % name)
        if if_not_exists and name in self.columns:
            count = min(count, self.columns[name])
        self.columns[name] = count


def order_clause(count, ordered):
    terms = ", ".join("%d COLLATE BINARY" % (i + 1) for i in range(count))
    return (", " if ordered else " ORDER BY ") + terms


def order_by(tokens, schema):
    """Append the result columns of a SELECT to its ORDER BY. Returns the tokens
    and the text appended, or None."""
    sig = significant(tokens)
    v = [s[2] for s in sig]
    if v[:1] != ["select"]:
        return tokens, None
    top = [n for n in range(len(sig)) if sig[n][3] == 0]
    start = 2 if v[1:2] in (["distinct"], ["all"]) else 1
    source = next((n for n in top if v[n] == "from" and v[n - 1] != "distinct"), None)
    end = source if source is not None else len(sig) - 1
    items, current = [], []
    for n in range(start, end):
        if sig[n][3] == 0 and v[n] == ",":
            items.append(current)
            current = []
        else:
            current.append(v[n])
    items.append(current)
    stars = [i for i in items if i and i[-1] == "*" and (len(i) == 1 or i[-2] == ".")]
    count = len(items)
    if stars and source is not None:
        tables = []
        for n in top:
            if n <= source:
                continue
            if v[n] in ("where", "group", "having", "order", "limit", "union", "intersect", "except", ";"):
                break
            if v[n - 1] in ("from", ",", "join"):
                tables.append(schema.columns.get(v[n], 0))
        if any(v[n] == "natural" for n in top):
            tables = tables[:1]
        count += len(stars) * (sum(tables) - 1)
    count = max(count, 1)
    compound = max([n for n in top if v[n] in ("union", "intersect", "except")], default=0)
    ordered = any(v[n] == "order" for n in top if n > compound)
    limit = next((n for n in top if n > compound and v[n] == "limit"), None)
    at = sig[limit][0] if limit is not None else sig[-1][0]
    clause = order_clause(count, ordered)
    head = tokens[:at]
    while head and head[-1][0] == "ws":
        head = head[:-1]
    space = [("ws", " ")] if limit is not None else []
    return head + [("word", clause)] + space + tokens[at:], clause


def fix_stat_index(tokens, schema, key):
    """The second value of SQLancer's sqlite_stat1 row is a randomly chosen index."""
    sig = significant(tokens)
    if [s[2] for s in sig[:5]] != ["insert", "or", "ignore", "into", "sqlite_stat1"]:
        return tokens
    values = [s for s in sig if s[1] == "str"]
    if len(values) < 2:
        return tokens
    old = values[1][2][1:-1]
    if re.match(r"(t|v|vt|rt)\d+$", old):     # SQLancer chose a table name, by its seed
        return tokens
    names = sorted(schema.indexes) or ["i0"]
    name = names[zlib.crc32(key.encode()) % len(names)]
    tokens = list(tokens)
    tokens[values[1][0]] = ("str", "'%s'" % name)
    return tokens


# --- what differs between two runs of one shell ------------------------------

def plain_words(tokens):
    return [v.strip("'\"`[]").lower() for k, v in tokens if k in ("word", "dq", "str")]


def steady(statements):
    """Token lists of a case, rewritten so that the original agrees with itself."""
    words = [plain_words(t) for t in statements]
    if any("virtual" in w or "dbstat" in w for w in words):
        for n, tokens in enumerate(statements):
            if words[n][:1] == ["explain"] and words[n][1:2] != ["query"]:
                at = next(i for i, (k, _) in enumerate(tokens) if k == "word")
                statements[n] = tokens[:at + 1] + [("word", " QUERY PLAN")] + tokens[at + 1:]
    if not any(("journal_mode" in w and "persist" in w) or
               ("locking_mode" in w and "exclusive" in w) for w in words):
        return statements
    for n, tokens in enumerate(statements):
        if words[n][:1] == ["pragma"] and "journal_size_limit" in words[n]:
            equals = next((i for i, (_, v) in enumerate(tokens) if v == "="), None)
            if equals is not None:
                statements[n] = tokens[:equals + 1] + [("num", "28"), ("punct", ";")]
    return [[("word", "PRAGMA journal_size_limit=28;")]] + statements


# --- from logs to a case ----------------------------------------------------

SEPARATOR = re.compile(r"[\s;]*")

def read_text(path):
    with open(path, "rb") as f:
        return f.read().decode("utf-8", "surrogateescape")


def build_case(log, succeeded, cursor, oracle, seed, stats):
    """succeeded is SQLancer's stdout: every statement that worked, in the order
    of the logs. Returns (case or None, new position in it). A case is its lines
    and, for each line with an appended ORDER BY, (the line without, the text)."""
    statements, ok = [], []
    for tokens, raw in split_statements(log):
        cursor = SEPARATOR.match(succeeded, cursor).end()
        found = False
        # stdout has the statement as SQLancer sent it; the log may add a ';'.
        for sent in (raw, raw[:-1]):
            if succeeded.startswith(sent + "\n", cursor):
                cursor += len(sent) + 1
                found = True
                break
        statements.append(tokens)
        # The oracles other than FUZZER do not report their SELECTs as succeeded.
        ok.append(found or (oracle != "FUZZER" and raw[:6].lower() == "select"))
    if sum(ok) < 0.3 * len(ok):        # the report of successes is unusable
        ok = [True] * len(ok)

    sigs = [significant(t) for t in statements]
    has_now = any(mentions_now(s) for s in sigs)
    keep = [not nondeterministic(s, has_now) for s in sigs]
    stats["dropped"] += keep.count(False)

    failed = [n for n in range(len(statements)) if keep[n] and not ok[n]]
    good = sum(1 for n in range(len(statements)) if keep[n] and ok[n])
    room = int(good * MAX_FAILED / (1 - MAX_FAILED))
    if len(failed) > room:
        chosen = {failed[i * len(failed) // room] for i in range(room)}
        for n in failed:
            keep[n] = n in chosen

    schema, kept, appended = Schema(), [], {}
    for n, tokens in enumerate(statements):
        if not keep[n]:
            continue
        stats["nul"] += any("\0" in value for _, value in tokens)
        tokens = fix_stat_index(tokens, schema, "%d:%d" % (seed, n))
        ordered, clause = order_by(tokens, schema)
        if clause:
            appended[render(ordered)] = (render(tokens), clause)
        kept.append(ordered)
        if ok[n]:
            schema.learn(sigs[n])
    if len(kept) < MIN_STATEMENTS:
        return None, cursor
    lines = [render(tokens) for tokens in steady(kept)]
    stats["statements"] += len(lines)
    stats["failed"] += sum(1 for n in range(len(statements)) if keep[n] and not ok[n])
    return (lines, appended), cursor


# --- what fails on the original ----------------------------------------------

ERROR_LINE = re.compile(r"^(?:Parse |Runtime )?[Ee]rror near line (\d+): ([^\n]*)", re.M)
TERM_RANGE = re.compile(r"ORDER BY term out of range - should be between 1 and (\d+)")


def run_original(orig, work, statements):
    """{index: message} of the statements that fail, or None if the shell was
    killed or ran too long."""
    folder = tempfile.mkdtemp(dir=work)
    script = "".join(s + "\n" for s in statements).encode("utf-8", "surrogateescape")
    try:
        done = subprocess.run([orig, "-batch", "test.db"], input=script, cwd=folder,
                              stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, timeout=PROBE_TIMEOUT)
    except subprocess.TimeoutExpired:
        return None
    except OSError as e:
        raise SourceError("cannot run the original shell: %s" % e)
    finally:
        shutil.rmtree(folder, ignore_errors=True)
    if done.returncode not in (0, 1):
        return None
    errors = {}
    for m in ERROR_LINE.finditer(done.stderr.decode("utf-8", "replace")):
        errors.setdefault(int(m.group(1)) - 1, re.sub(r" \(\d+\)\r?$", "", m.group(2)))
    return errors


def probe(orig, work, lines, appended):
    """(errors of the lines, errors of them without the appended ORDER BY), both
    by line index, or None. The SELECT without it runs right after the one with."""
    script, where = [], []
    for i, line in enumerate(lines):
        script.append(line)
        where.append((i, False))
        if line in appended:
            script.append(appended[line][0])
            where.append((i, True))
    found = run_original(orig, work, script)
    if found is None:
        return None
    errors, plain = {}, {}
    for n, message in found.items():
        if 0 <= n < len(where):
            i, without = where[n]
            (plain if without else errors)[i] = message
    return errors, plain


def error_kind(message):
    """A message without the names and numbers of one statement."""
    message = re.sub(r"'[^']*'|\"[^\"]*\"", "X", message)
    message = re.sub(r"\d+(st|nd|rd|th)?", "N", message)
    head = message.split(": ")[0]
    return (head if " " in head else message)[:60]


def settle(case, orig, work, key):
    """Correct the ORDER BY counts of a case and count what fails. Returns (lines,
    counts); counts is None if the case could not be run and stays as it is."""
    lines, appended = list(case[0]), dict(case[1])
    outcome = probe(orig, work, lines, appended)
    if outcome is None:
        return lines, None
    errors, plain = outcome
    recounted = 0
    for i, message in errors.items():
        m = TERM_RANGE.search(message)
        if m and lines[i] in appended and plain.get(i) != message:
            without, clause = appended[lines[i]]
            new = order_clause(int(m.group(1)), not clause.startswith(" ORDER BY "))
            at = lines[i].rfind(clause)
            lines[i] = lines[i][:at] + new + lines[i][at + len(clause):]
            appended[lines[i]] = (without, new)
            recounted += 1
    if recounted:
        outcome = probe(orig, work, lines, appended)
        if outcome is None:
            return case[0], None
        errors, plain = outcome

    selects = {i for i in errors if lines[i][:6].lower() == "select"}
    counts = collections.Counter(run=len(lines), recounted=recounted)
    for i, message in errors.items():
        kind = error_kind(message)
        counts["failed"] += 1
        counts["select" if i in selects else "other", kind] += 1
        if lines[i] in appended and i not in plain:
            counts["ours"] += 1
            counts["ours", kind] += 1
    return lines, counts


def settle_all(cases, work, seed):
    """The lines of each case, and what to say about what failed."""
    orig = os.environ.get("ORIG_SQLITE3")
    if not orig:
        return [lines for lines, _ in cases], ["ORIG_SQLITE3 is not set: the ORDER BY counts were not checked"]
    orig = os.path.abspath(shutil.which(orig) or orig)
    with concurrent.futures.ThreadPoolExecutor(min(4, os.cpu_count() or 1)) as pool:
        done = list(pool.map(lambda n: settle(cases[n], orig, work, "%d:%d" % (seed, n)), range(len(cases))))
    total = collections.Counter()
    for _, counts in done:
        total.update(counts if counts is not None else {"not run": 1})
    said = ["cases written, on the original: %d statements, %d failed (%.1f%%), %d of them SELECTs; "
            "ORDER BY recounted in %d, %d fail only with it; %d cases not run, left whole"
            % (total["run"], total["failed"], 100.0 * total["failed"] / max(1, total["run"]), sum(n for k, n in total.items() if isinstance(k, tuple) and k[0] == "select"),
               total["recounted"], total["ours"], total["not run"])]
    # drive.py shows 8 lines of at most 300 characters: the summary and these
    for group, title, most in (("ours", "fail only with the appended ORDER BY", 1),
                               ("other", "errors of other statements", 2),
                               ("select", "errors of SELECTs", 3)):
        found = sorted(((n, k[1]) for k, n in total.items() if isinstance(k, tuple) and k[0] == group),
                       key=lambda item: (-item[0], item[1]))
        rows = []
        for n, kind in found:
            item = "%d %s" % (n, kind)
            if rows and len(rows[-1]) + len(item) + 2 <= 290:
                rows[-1] += "; " + item
            elif len(rows) < most:
                rows.append("%s: %s" % (title, item))
            else:
                break
        said += rows
    return [lines for lines, _ in done], said


# --- running SQLancer -------------------------------------------------------

def run_jvm(jars, folder, oracle, seed, databases, gc):
    """One SQLancer process. Returns True if it ran out of time."""
    tmp = os.path.join(folder, "tmp")
    os.makedirs(tmp)
    command = ["java"] + gc + [
        "-Dfile.encoding=UTF-8", "-Dstdout.encoding=UTF-8", "-Dsun.stdout.encoding=UTF-8",
        "-Duser.language=en", "-Duser.country=US", "-Duser.timezone=UTC",
        "-Djava.io.tmpdir=" + tmp, "-Dorg.sqlite.tmpdir=" + tmp,
        "-cp", os.pathsep.join(jars), "sqlancer.Main",
        "--num-threads", "1",
        "--num-tries", str(databases),
        "--max-generated-databases", "1",
        "--random-seed", str(seed),
        "--num-queries", str(QUERIES),
        "--max-num-inserts", str(INSERTS),
        "--num-statement-kind-retries", str(RETRIES),
        "--log-each-select", "true",
        "--log-execution-time", "false",
        "--print-succeeding-statements", "true",
        "--print-progress-information", "false",
        "--use-connection-test", "false",
        "sqlite3", "--oracle", oracle,
        # In 2.0.0 "false" is what lets generated columns appear at all.
        "--test-generated-columns", "false",
    ]
    with open(os.path.join(folder, "stdout"), "wb") as out, open(os.path.join(folder, "stderr"), "wb") as err:
        try:
            process = subprocess.Popen(command, cwd=folder, stdin=subprocess.DEVNULL,
                                       stdout=out, stderr=err, start_new_session=True)
        except OSError as e:
            raise SourceError("cannot run java: %s" % e)
        try:
            process.wait(timeout=JVM_TIMEOUT)
        except subprocess.TimeoutExpired:
            os.killpg(process.pid, signal.SIGKILL)
            process.wait()
            return True
        except BaseException:
            os.killpg(process.pid, signal.SIGKILL)
            raise
    return False   # SQLancer's exit code is non-zero even after a normal run


def tail(path, work):
    try:
        with open(path, "rb") as f:
            f.seek(max(0, os.path.getsize(path) - 3000))
            return f.read().decode("utf-8", "replace").replace(work, ".")
    except OSError:
        return ""


def out_of_memory(path):
    with open(path, "rb") as f:
        return any(b"java.lang.OutOfMemoryError" in line for line in f)


def run_batch(jars, work, oracle, start, stats):
    """DATABASES cases (or None) for the seeds start, start+1, ..."""
    cases = [None] * DATABASES
    first = 0
    gc = NO_GC
    while first < DATABASES:
        folder = tempfile.mkdtemp(dir=work)
        timed_out = run_jvm(jars, folder, oracle, start + first, DATABASES - first, gc)
        errors = os.path.join(folder, "stderr")
        if gc is NO_GC and out_of_memory(errors):
            shutil.rmtree(folder)
            gc = SERIAL_GC
            stats["gc_fallbacks"] += 1
            continue
        logs = os.path.join(folder, "logs", "sqlite3")
        present = [i for i in range(DATABASES - first)
                   if os.path.isfile(os.path.join(logs, "database%d-cur.log" % i))]
        if not present:
            raise SourceError("SQLancer wrote no statement log (oracle %s, seed %d). Its stderr ends:\n%s"
                              % (oracle, start + first, tail(errors, work)))
        if timed_out:
            stats["timeouts"] += 1
            last = present.pop()          # still being written when killed
        succeeded = read_text(os.path.join(folder, "stdout"))
        cursor = 0
        for i in present:
            path = os.path.join(logs, "database%d-cur.log" % i)
            case, cursor = build_case(read_text(path), succeeded, cursor, oracle, start + first + i, stats)
            if os.path.getsize(path) > MAX_LOG_BYTES:
                stats["oversized"] += 1
            elif case:
                database = os.path.join(folder, "databases", "database%d.db" % i)
                def local(text):
                    return text.replace(database, "test.db").replace(folder, ".")
                lines, appended = case
                cases[first + i] = ([local(line) for line in lines],
                                    {local(k): (local(a), local(b)) for k, (a, b) in appended.items()})
        shutil.rmtree(folder)
        first = first + last + 1 if timed_out else DATABASES
    return cases


def generate(jars, work, seed, count, stats):
    cases = []
    turn = 0
    while len(cases) < count:
        batches = [run_batch(jars, work, oracle,
                             seed * SEED_STRIDE + (turn * len(ORACLES) + k) * DATABASES, stats)
                   for k, oracle in enumerate(ORACLES)]
        new = [case for row in zip(*batches) for case in row if case]
        if not new:
            raise SourceError("SQLancer produced no usable database in %d tries" % (DATABASES * len(ORACLES)))
        cases += new
        turn += 1
    return cases[:count]


def main():
    parser = argparse.ArgumentParser(description="SQLancer as a source of cases")
    parser.add_argument("--seed", type=int, required=True)
    parser.add_argument("--count", type=int, required=True)
    parser.add_argument("--out", required=True)
    args = parser.parse_args()
    if args.seed < 0 or not 0 <= args.count <= SEED_STRIDE // 4:
        parser.error("need --seed >= 0 and 0 <= --count <= %d" % (SEED_STRIDE // 4))
    out = os.path.abspath(args.out)
    os.makedirs(out, exist_ok=True)
    stats = dict.fromkeys(("statements", "failed", "dropped", "nul", "timeouts", "oversized", "gc_fallbacks"), 0)
    work = tempfile.mkdtemp(prefix=".sqlancer-work-", dir=out)
    try:
        jars = fetch_jars(os.environ.get("SQLANCER_CACHE") or os.path.join(work, "jars"))
        jars = [os.path.abspath(j) for j in jars]
        cases = generate(jars, work, args.seed, args.count, stats) if args.count else []
        written, said = settle_all(cases, work, args.seed)
        for n, lines in enumerate(written):
            path = os.path.join(out, "sqlancer-%d-%05d.sql" % (args.seed, n))
            with open(path, "wb") as f:
                f.write("".join(line + "\n" for line in lines).encode("utf-8", "surrogateescape"))
    except SourceError as e:
        print("sqlancer source: %s" % e, file=sys.stderr)
        return 1
    finally:
        shutil.rmtree(work, ignore_errors=True)
    print("sqlancer source: %d cases; over all databases generated: %d statements, "
          "%.1f%% had failed during generation, %d nondeterministic dropped, "
          "%d with a NUL byte, %d JVM timeouts, %d oversized logs, %d batches rerun with a collector"
          % (len(cases), stats["statements"], 100.0 * stats["failed"] / max(1, stats["statements"]),
             stats["dropped"], stats["nul"], stats["timeouts"], stats["oversized"], stats["gc_fallbacks"]),
          file=sys.stderr)
    for line in said:
        print(line, file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
