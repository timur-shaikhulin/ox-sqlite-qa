# An IRC client; the message history is in SQLite, with a contentless FTS5 table for the search
REPO=squidowl/halloy
COMMIT=292529069f6130a4188d8689b91d7c867da4f5b6
APT="libdbus-1-dev libudev-dev libxkbcommon-dev libfontconfig1-dev libasound2-dev libx11-xcb-dev pkg-config"
# (the project's own profile for CI: its dev profile optimizes all dependencies)
ARGS=(-p data --lib --cargo-profile ci)
# The other tests open no database.
FILTER='test(/^history::/)'
