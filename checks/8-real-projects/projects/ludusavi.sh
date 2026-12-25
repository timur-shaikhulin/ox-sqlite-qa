# A backup tool for game saves; it reads the SQLite library of the game launcher Lutris
REPO=mtkennerly/ludusavi
COMMIT=13c0b1ef64132a0778dd005df4e9b831d2007f7d
# The library without the feature "app", which is the GUI (iced, wgpu) and the
# command line; all code that uses SQLite is in the library.
ARGS=(--no-default-features --lib)
# (as the project's own CI does before its tests)
prepare() { ln -s data tests/root3/game5/data-symlink; }
