"""standin.py orig|ox version:V|path:DIR OUT   (in the folder of the project's Cargo.lock)

Makes OUT/VERSION/, a crate named rusqlite that passes on every item of the
inner crate, for each version of rusqlite in the project's Cargo.lock, and
OUT/config.toml, which puts them in rusqlite's place. The version is the
locked one, or MAJOR.MINOR.99 where the project's requirement allows it, so
that the inner crate can be the published one of the same version.

Its features are those of the project's rusqlite. Each turns on the inner
crate's feature of the same name. "bundled" is "modern_sqlite", since the
engine is not built by the crate, and what the inner crate does not have is
accepted and named in the output.
"""
import json, os, pathlib, re, subprocess, sys, tomllib, urllib.request, io, tarfile

engine, inner, out = sys.argv[1], sys.argv[2], pathlib.Path(sys.argv[3])
kind, _, where = inner.partition(":")


def published(version):
    """The Cargo.toml of a published rusqlite."""
    url = f"https://static.crates.io/crates/rusqlite/rusqlite-{version}.crate"
    request = urllib.request.Request(url, headers={"User-Agent": "generic-client"})
    for attempt in range(5):
        try:
            data = urllib.request.urlopen(request, timeout=60).read()
            break
        except OSError as e:
            if attempt == 4:
                raise SystemExit(f"cannot fetch {url}: {e}")
    with tarfile.open(fileobj=io.BytesIO(data)) as tar:
        return tomllib.loads(tar.extractfile(f"rusqlite-{version}/Cargo.toml").read().decode())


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
    inner_features = features(published(where))
    dependency = f'package = "rusqlite", version = "={where}"'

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
    (folder / "src/lib.rs").write_text("pub use inner::*;\n")
    def write(v):
        (folder / "Cargo.toml").write_text(
            f'[package]\nname = "rusqlite"\nversion = "{v}"\nedition = "2021"\n\n[workspace]\n\n[lib]\ndoctest = false\n\n'
            f"[dependencies]\ninner = {{ {dependency}, default-features = false }}\n\n[features]\n" + "\n".join(lines) + "\n")
    write(wide)
    wanted.append((version, wide, write))
    config.append(f'rusqlite-{version.replace(".", "-")} = {{ package = "rusqlite", path = "{folder}" }}')
    print(f"{engine}: rusqlite {version} -> {inner.replace(where, os.path.basename(where))}"
          + (f"; features without an effect: {', '.join(unknown)}" if unknown else ""))
# A debug build of a project is what its developers run. The engine in it is
# built as README.md of ox-sqlite says, since the C code is optimized too.
config += ["[profile.dev.package.ox-sqlite]", "opt-level = 2", "[profile.dev.package.ox-rusqlite]", "opt-level = 2"] if engine == "ox" else []
(out / "config.toml").write_text("\n".join(config) + "\n")



def still_there(version):
    lock = tomllib.loads(pathlib.Path("Cargo.lock").read_text())
    return any(p["name"] == "rusqlite" and p["version"] == version and "source" in p for p in lock["package"])


for version, wide, write in wanted:
    before = pathlib.Path("Cargo.lock").read_bytes()
    cargo = ["cargo", "--config", str(out / "config.toml"), "update", "-p", f"rusqlite@{version}"]
    r = subprocess.run(cargo, capture_output=True, text=True)
    if r.returncode != 0 or (still_there(version) and version != where):  # a requirement like "=0.41.1"
        print(r.stderr.strip()[-1500:])
        pathlib.Path("Cargo.lock").write_bytes(before)
        write(version)
        r = subprocess.run(cargo, capture_output=True, text=True)
    print(r.stderr.strip()[-3000:])
    if r.returncode != 0:
        raise SystemExit("cargo did not take the stand-in")
lock = tomllib.loads(pathlib.Path("Cargo.lock").read_text())
left = [p["version"] for p in lock["package"] if p["name"] == "rusqlite" and "source" in p and p["version"] != where]
if left:
    raise SystemExit(f"not replaced: rusqlite {left}")
