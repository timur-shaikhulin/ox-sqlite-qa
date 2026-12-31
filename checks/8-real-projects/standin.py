"""standin.py orig|ox version:V|path:DIR OUT CONFIG [sys=V] [array=by-reference] [FEATURE...]   (in the folder of the project's Cargo.lock)

Makes OUT/VERSION/, a crate named rusqlite that passes on every item of the
inner crate, for each version of rusqlite in the project's Cargo.lock, and
the file CONFIG for cargo, which puts them in rusqlite's place. A stand-in's
version is MAJOR.MINOR.99, or the locked one where the project allows no
other. The inner crate is a folder (for version:V the published crate,
unpacked into OUT), since cargo refuses two such near versions from crates.io.

Its features are those of the project's rusqlite. Each turns on the inner
crate's feature of the same name. "bundled" is "modern_sqlite", since the
engine is not built by the crate, and what the inner crate does not have is
accepted and named in the output. FEATURE: one of ox-rusqlite's own to turn
on (the original's side has none of them).

sys=V: the original's libsqlite3-sys gets the number V, for a project with
another crate that needs an older one (only one can be linked), and loses what
it needs for WebAssembly. The SQLite linked is the same.

array=by-reference: rusqlite 0.44.0 refuses the list of its rarray() as a
parameter given by reference (PointerMustBePassedByValue), as params! gives
it; 0.43 and ox-rusqlite take it. The original's side takes it too then, so
that the tests get as far as the engine.

With old_api.rs beside this script the stand-in also has what rusqlite dropped in 0.44.
"""
import json, os, pathlib, re, subprocess, sys, tomllib, urllib.request, io, tarfile

engine, inner, out, config_file = sys.argv[1], sys.argv[2], pathlib.Path(sys.argv[3]), pathlib.Path(sys.argv[4])
extra = sys.argv[5:]
sys_version = next((x[4:] for x in extra if x.startswith("sys=")), None) if engine == "orig" else None
own_features = [x for x in extra if "=" not in x] if engine == "ox" else []
old_api = pathlib.Path(__file__).with_name("old_api.rs")
kind, _, where = inner.partition(":")


def published(version, unpack=None, crate="rusqlite"):
    """The Cargo.toml of a published rusqlite; unpack: also put the crate there."""
    url = f"https://static.crates.io/crates/{crate}/{crate}-{version}.crate"
    request = urllib.request.Request(url, headers={"User-Agent": "generic-client"})
    for attempt in range(5):
        try:
            data = urllib.request.urlopen(request, timeout=60).read()
            break
        except OSError as e:
            if attempt == 4:
                raise SystemExit(f"cannot fetch {url}: {e}")
    with tarfile.open(fileobj=io.BytesIO(data)) as tar:
        if unpack:
            tar.extractall(unpack, filter="data")
        return tomllib.loads(tar.extractfile(f"{crate}-{version}/Cargo.toml").read().decode())


def features(manifest):
    f = set(manifest.get("features", {}))
    named = {x[4:] for v in manifest.get("features", {}).values() for x in v if x.startswith("dep:")}
    tables = [manifest] + list(manifest.get("target", {}).values())
    for table in tables:
        for name, d in table.get("dependencies", {}).items():
            if isinstance(d, dict) and d.get("optional") and name not in named:
                f.add(name)
    return f


if kind == "path":
    inner_features = features(tomllib.loads(pathlib.Path(where, "Cargo.toml").read_text()))
    dependency = f'package = "ox-rusqlite", path = "{where}"'
else:
    inner_features = features(published(where, unpack=out / "published"))
    dependency = f'package = "rusqlite", path = "{out}/published/rusqlite-{where}"'

# how the engine is built or found is not the crate's business here
ENGINE = {"bundled-windows", "bundled-sqlcipher", "bundled-sqlcipher-vendored-openssl", "sqlcipher",
          "buildtime_bindgen", "in_gecko", "with-asan", "wasm32-wasi-vfs", "loadable_extension", "winsqlite3",
          "bundled_bindings", "libsqlite3-sys", "openssl-sys", "ffi-pkgs", "min_sqlite_version_3_14_0"}
RENAMED = {"bundled": ["modern_sqlite"], "bundled-full": ["modern-full"]}
# (rusqlite's session and preupdate hook need the declarations made from the header)
WITH_BINDGEN = {"session", "preupdate_hook"} if engine == "orig" else set()

lock = tomllib.loads(pathlib.Path("Cargo.lock").read_text())
versions = [p["version"] for p in lock["package"]
            if p["name"] == "rusqlite" and p.get("source", "").startswith("registry+")]
other = [p for p in lock["package"] if p["name"] == "rusqlite" and p["version"] not in versions]
if other:
    raise SystemExit(f"rusqlite from elsewhere is not replaced: {other}")
if not versions:
    raise SystemExit("the project has no rusqlite in its Cargo.lock")

config, wanted = ["[patch.crates-io]"], []
for version in versions:
    wide = re.sub(r"\d+$", "99", version)
    folder = out / version
    (folder / "src").mkdir(parents=True)
    lines, unknown = [], []
    for f in sorted(features(published(version))):
        to = [f"inner/{x}" for x in RENAMED.get(f, [f]) if x in inner_features and f not in ENGINE]
        if f in WITH_BINDGEN:
            to.append("inner/buildtime_bindgen")
        if not to and f not in ENGINE and f != "default":
            unknown.append(f)
        lines.append(f"{json.dumps(f)} = {json.dumps(to)}")
    if not any(l.startswith('"default"') for l in lines):
        lines.append("default = []")
    (folder / "src/lib.rs").write_text(old_api.read_text() if old_api.exists() else "pub use inner::*;\n")
    # What older versions always had and 0.38 made optional
    always = [f for f in ("cache", "fallible_uint") if f in inner_features] if tuple(map(int, version.split(".")[:2])) < (0, 38) else []
    if missing := set(own_features) - inner_features:
        raise SystemExit(f"ox-rusqlite has no feature {missing}")
    always += own_features
    def write(v):
        (folder / "Cargo.toml").write_text(
            f'[package]\nname = "rusqlite"\nversion = "{v}"\nedition = "2021"\n\n[workspace]\n\n[lib]\ndoctest = false\n\n'
            f"[dependencies]\ninner = {{ {dependency}, default-features = false, features = {json.dumps(always)} }}\n\n[features]\n" + "\n".join(lines) + "\n")
    write(wide)
    wanted.append((version, wide, write))
    config.append(f'rusqlite-{version.replace(".", "-")} = {{ package = "rusqlite", path = "{folder}" }}')
    print(f"{engine}: rusqlite {version} -> {inner.replace(where, os.path.basename(where))}"
          + (f"; features without an effect: {', '.join(unknown)}" if unknown else ""))
if engine == "orig" and "array=by-reference" in extra:
    f = out / "published" / f"rusqlite-{where}" / "src/vtab/array.rs"
    s, n = re.subn(r"fn to_sql\(&self, _: Assign\) -> Result<\(\)> \{\s*Err\([^)]*PointerMustBePassedByValue\)\s*\}", "fn to_sql(&self, a: Assign) -> Result<()> { self.clone().into_sql(a) }", f.read_text())
    if n != 1:
        raise SystemExit("rusqlite's array is not as expected")
    f.write_text(s)
    print("orig: an array may be given by reference")
if sys_version:
    needed = re.search(r'\[dependencies\.libsqlite3-sys\]\nversion = "([^"]+)"', (out / f"published/rusqlite-{where}/Cargo.toml").read_text())[1]
    published(needed, unpack=out / "published", crate="libsqlite3-sys")
    for name, change in ((f"rusqlite-{where}", lambda s: s.replace(f'[dependencies.libsqlite3-sys]\nversion = "{needed}"', f'[dependencies.libsqlite3-sys]\nversion = "{sys_version}"')),
                         (f"libsqlite3-sys-{needed}", lambda s: re.sub(r'(?m)^version = "[^"]+"', f'version = "{sys_version}"', s, count=1))):
        f = out / "published" / name / "Cargo.toml"
        f.write_text(change(f.read_text()))
    f = out / "published" / f"libsqlite3-sys-{needed}" / "Cargo.toml"
    s = re.sub(r"(?ms)^\[[^\n]*sqlite-wasm-rs[^\n]*\]\n.*?(?=^\[|\Z)", "", f.read_text())
    f.write_text(re.sub(r'\s*"(?:dep:)?sqlite-wasm-rs[^"]*",?', "", s))
    config.append(f'libsqlite3-sys = {{ path = "{out}/published/libsqlite3-sys-{needed}" }}')
    print(f"orig: libsqlite3-sys {needed} is numbered {sys_version}")
# A debug build of a project is what its developers run. The engine in it is
# built as README.md of ox-sqlite says, since the C code is optimized too.
config += ["[profile.dev.package.ox-sqlite]", "opt-level = 2", "[profile.dev.package.ox-rusqlite]", "opt-level = 2"] if engine == "ox" else []
config_file.parent.mkdir(parents=True, exist_ok=True)
config_file.write_text("\n".join(config) + "\n")



def still_there(version):
    lock = tomllib.loads(pathlib.Path("Cargo.lock").read_text())
    # (the locked one, or the next one of its line, which cargo takes if the stand-in does not fit)
    line = version.rsplit(".", 1)[0] + "."
    return any(p["name"] == "rusqlite" and p["version"].startswith(line) and "source" in p for p in lock["package"])


# What ox-sqlite itself depends on
OWN = {"nix", "libc", "cfg_aliases", "cfg-if", "bitflags", "jiff", "jiff-tzdb", "jiff-tzdb-platform", "fallible-iterator", "fallible-streaming-iterator"}


def locked(names):
    return [(p["name"], p["version"]) for p in tomllib.loads(pathlib.Path("Cargo.lock").read_text())["package"]
            if p["name"] in names and "source" in p]


def update(version):
    """Puts the stand-in into Cargo.lock. The inner crate's own dependencies may
    need a newer version of a package than the locked one: that one is updated too."""
    packages, before = [f"rusqlite@{version}"] + (["libsqlite3-sys"] if sys_version else []), pathlib.Path("Cargo.lock").read_bytes()
    while True:
        r = subprocess.run(["cargo", "update"] + [x for p in packages for x in ("-p", p)], capture_output=True, text=True)
        old = re.findall(r"previously selected package `(\S+) v([^`\s]+)", r.stderr)
        if r.returncode == 0 and still_there(version):
            # cargo has taken another version of the real one and does not say why
            pathlib.Path("Cargo.lock").write_bytes(before)
            old = locked(OWN)
        more = [f"{n}@{v}" for n, v in old if n != "rusqlite" and f"{n}@{v}" not in packages]
        if (r.returncode == 0 and not still_there(version)) or not more or len(packages) > 20:
            if len(packages) > 1:
                print("updated too:", ", ".join(packages[1:]))
            return r
        packages += more


for version, wide, write in wanted:
    before = pathlib.Path("Cargo.lock").read_bytes()
    r = update(version)
    if r.returncode != 0 or still_there(version):  # a requirement like "=0.41.1"
        print(r.stderr.strip()[-1500:])
        pathlib.Path("Cargo.lock").write_bytes(before)
        write(version)
        r = update(version)
    print(r.stderr.strip()[-3000:])
    if r.returncode != 0:
        raise SystemExit("cargo did not take the stand-in")
lock = tomllib.loads(pathlib.Path("Cargo.lock").read_text())
left = [p["version"] for p in lock["package"] if p["name"] == "rusqlite" and "source" in p]
if left:
    raise SystemExit(f"not replaced: rusqlite {left}")
