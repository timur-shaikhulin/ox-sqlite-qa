"""old_api.py FOLDER...   rewrites Rust code for rusqlite 0.43 and older so that it compiles with 0.44

Three things changed in 0.44 that many projects use:
  - ToSql::to_sql returned a ToSqlOutput; now it is given an Assign to put the
    value into. An implementation keeps its body, which still makes a
    ToSqlOutput (the stand-in has that type, see standin.py), and that is assigned.
  - x.to_sql() without an argument becomes x.to_sql_late(), of a trait of the
    stand-in, which gives a ToSqlOutput that asks x when it is bound.
  - ffi::Error::extended_code is a NonZeroI32: reading it becomes .extended_code.get(),
    and a constant given to it NonZeroI32::new(..).unwrap().
Both engines get the same code. Prints what was changed.
"""
import pathlib, re, sys

HEAD = re.compile(r"fn\s+to_sql\s*(<[^>]*>)?\s*\(\s*&\s*('\w+\s+)?self\s*,?\s*\)\s*->\s*((?:[^{};]|::)*?ToSqlOutput\b[^{};]*?)\s*\{")
CALL = re.compile(r"\.to_sql\(\s*\)")
LITERAL = re.compile(r"(\bextended_code:\s*)((?:\w+::)*SQLITE_\w+|\d+)(\s*,)(?!\s*\.\.)")
CODE = re.compile(r"\.extended_code\b(?!\s*(?:=[^=>]|\(|\.get\(\)))")


def tokens(s):
    """(position, brace) of each { and } that is code: not in a comment, a text or a character"""
    skip = re.compile(r'//[^\n]*|/\*.*?\*/|r(#*)".*?"\1|"(?:\\.|[^"\\])*"|\'(?:\\.[^\']*|[^\\\'])\'|[{}]', re.S)
    return [(m.start(), m[0]) for m in skip.finditer(s) if m[0] in "{}"]


def closing(braces, start):
    depth = 0
    for at, b in braces:
        if at < start:
            continue
        depth += 1 if b == "{" else -1
        if depth == 0:
            return at
    raise SystemExit("no closing brace")


def body_of(s, braces, at):
    """Where the body of the innermost function around `at` begins (after its brace)"""
    depth = 0
    for p, b in reversed([x for x in braces if x[0] < at]):
        if b == "}":
            depth += 1
        elif depth:
            depth -= 1
        else:
            # (what stands between the brace before this one, or a statement's end, and it)
            before = s[max(0, *(x for x, _ in braces if x < p), s.rfind(";\n", 0, p)):p]
            if re.search(r"\bfn\s+\w+", before):
                return p + 1
    return None


def rewrite(s):
    n = [0, 0, 0]
    # The calls first: their scope needs a `use`, in the function around them
    places, braces = set(), tokens(s)
    # (a file without the name ToSql calls a to_sql of its own)
    calls = [m for m in CALL.finditer(s) if re.search(r"\bToSql\b", s)]
    for m in calls:
        p = body_of(s, braces, m.start())
        if p is not None:
            places.add(p)
            n[1] += 1
    if places:
        edits = [(p, p, " #[allow(unused_imports)] use rusqlite::types::ToSqlLate as _; ") for p in places]
        edits += [(m.start(), m.end(), ".to_sql_late()") for m in calls if body_of(s, braces, m.start()) is not None]
        for a, b, text in sorted(edits, reverse=True):
            s = s[:a] + text + s[b:]
    at = 0
    while m := HEAD.search(s, at):
        end = closing(tokens(s), m.end() - 1)
        body, output = s[m.end():end], m[3].strip()
        generic, life = m[1] or "", m[2] or ""
        new = (f"fn to_sql{generic}(&{life}self, to: rusqlite::types::Assign<'_>) -> rusqlite::Result<()> {{\n"
               f"    let old = || -> {output} {{{body}}};\n    old()?.assign(to)\n}}")
        s = s[:m.start()] + new + s[end + 1:]
        at = m.start() + len(new)
        n[0] += 1
    s, n[2] = CODE.subn(".extended_code.get()", s)
    s, literals = LITERAL.subn(r"\1std::num::NonZeroI32::new(\2).unwrap()\3", s)
    n[2] += literals
    return s, n


for folder in sys.argv[1:]:
    for f in sorted(pathlib.Path(folder).rglob("*.rs")):
        if "target" in f.relative_to(folder).parts or not f.is_file():
            continue
        try:
            old = f.read_text()
        except UnicodeDecodeError:
            continue
        if "to_sql" not in old and "extended_code" not in old:
            continue
        if "rusqlite" not in old and "ToSqlOutput" not in old:
            continue
        new, n = rewrite(old)
        if new != old:
            f.chmod(0o644)
            f.write_text(new)
            print(f"rusqlite 0.44: {f.relative_to(folder)}: {n[0]} of ToSql, {n[1]} calls, {n[2]} error codes")
