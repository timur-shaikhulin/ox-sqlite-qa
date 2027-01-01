"""rename.py PROJECT CRATE: each Cargo.toml's rusqlite becomes ox-rusqlite in the folder CRATE,
under the name rusqlite. Exit 1 if there was none.

Of the features that a project passes on to rusqlite, those go that ox-rusqlite's document
says it refuses ("Cargo features" in docs/ox-rusqlite.md: no encryption, no C pointers, no
macros), as the document tells its readers to do. Each is printed. Any other name stays, so
that one that is missing without being in the document stops the build."""
import pathlib, re, sys

crate = f'package = "ox-rusqlite"{{0}}path = "{sys.argv[2]}"'
REFUSED = ("load_extension loadable_extension pointer sqlcipher bundled-sqlcipher "
           "bundled-sqlcipher-vendored-openssl codec rusqlite-macros").split()
changed = 0
for path in sorted(pathlib.Path(sys.argv[1]).rglob("Cargo.toml")):
    old = text = path.read_text(encoding="utf-8")
    text = re.sub(r'(?m)^(\s*rusqlite\s*=\s*)"[^"]*"', lambda m: m[1] + "{ " + crate.format(", ") + " }", text)
    text = re.sub(r'(?m)^(\s*rusqlite\s*=\s*\{[^}]*?)\bversion\s*=\s*"[^"]*"', lambda m: m[1] + crate.format(", "), text)
    text = re.sub(r'(?m)^(\s*\[[\w.-]*dependencies\.rusqlite\][ \t]*\n(?:[^\[\n]*\n)*?\s*)version\s*=\s*"[^"]*"', lambda m: m[1] + crate.format("\n"), text)
    if text != old:
        for name in REFUSED:
            text, n = re.subn(rf'"rusqlite\??/{name}"[ \t]*,?', "", text)
            if n:
                print("refused by ox-rusqlite, taken out:", name)
        path.write_text(text, encoding="utf-8")
        changed += 1
        print("renamed in", path.relative_to(sys.argv[1]))
sys.exit(0 if changed else 1)
