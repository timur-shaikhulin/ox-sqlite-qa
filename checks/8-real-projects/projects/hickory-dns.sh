# A DNS server, resolver and client; zones that take dynamic updates keep their journal in SQLite
# (its rusqlite is 0.44, but it uses nothing that 0.43 does not have)
REPO=hickory-dns/hickory-dns
COMMIT=e27d42289ee15501cab04fae0222cbf61d99b88f
APT="cmake pkg-config"
ARGS=(-p hickory-server -p hickory-dns -p hickory-integration --features "hickory-server/sqlite hickory-dns/dnssec-aws-lc-rs hickory-dns/prometheus-metrics hickory-integration/sqlite hickory-integration/dnssec-aws-lc-rs")
# The tests that open a journal: the zone store's own, and those that start the
# server with such a zone. The other thousand open no database, and some of
# them ask name servers on the Internet.
FILTER='test(/sqlite/) or test(/journal/) or test(=named_metrics_tests::test_updates)'
