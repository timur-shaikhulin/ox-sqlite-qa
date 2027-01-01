"""rename.py PROJECT CRATE: each Cargo.toml's rusqlite becomes ox-rusqlite in the folder CRATE,
under the name rusqlite. Features and the rest stay. Exit 1 if there was none."""
import pathlib, re, sys

crate = f'package = "ox-rusqlite"{{0}}path = "{sys.argv[2]}"'
changed = 0
for path in sorted(pathlib.Path(sys.argv[1]).rglob("Cargo.toml")):
    old = text = path.read_text(encoding="utf-8")
    text = re.sub(r'(?m)^(\s*rusqlite\s*=\s*)"[^"]*"', lambda m: m[1] + "{ " + crate.format(", ") + " }", text)
    text = re.sub(r'(?m)^(\s*rusqlite\s*=\s*\{[^}]*?)\bversion\s*=\s*"[^"]*"', lambda m: m[1] + crate.format(", "), text)
    text = re.sub(r'(?m)^(\s*\[[\w.-]*dependencies\.rusqlite\][ \t]*\n(?:[^\[\n]*\n)*?\s*)version\s*=\s*"[^"]*"', lambda m: m[1] + crate.format("\n"), text)
    if text != old:
        path.write_text(text, encoding="utf-8")
        changed += 1
        print("renamed in", path.relative_to(sys.argv[1]))
sys.exit(0 if changed else 1)
