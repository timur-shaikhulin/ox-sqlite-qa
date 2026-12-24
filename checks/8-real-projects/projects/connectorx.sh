# ConnectorX, a loader of query results into data frames: its SQLite source, into Arrow
REPO=sfu-db/connector-x
COMMIT=c12e397b6eb152d8641753e8a29c5586549a2aa2
APT="pkg-config libssl-dev"
# (the unit tests only: those in connectorx/tests need other databases' servers.
# The other sources and destinations are left out to keep the build small.)
ARGS=(-p connectorx --lib --features src_sqlite,dst_arrow)
