# Mozilla's telemetry library; with the feature sqlite, metrics and submitted pings are in SQLite
REPO=mozilla/glean
COMMIT=5be320cc640cfd438166f6b72bdacc6e4346dd13
ARGS=(-p glean-core -p glean --features sqlite)
# Not the tests of the project's documentation, which rewrite its files.
FILTER='not binary(docs)'
OLD_API=1
