# A scanner for secrets; it reads SQLite files with a parser of its own, whose tests let SQLite write the files (WAL, UTF-16, WITHOUT ROWID, page sizes)
REPO=mongodb/kingfisher
COMMIT=4377c08f1f8d89c0e5ea59b659131eae7313d539
TOOLCHAIN=1.99.0
APT="cmake pkg-config perl libboost-all-dev ragel"
ARGS=(-p kingfisher-scanner --all-features --lib)
# The other tests open no database, and some ask servers on the Internet.
FILTER='test(/extraction::sqlite/)'
