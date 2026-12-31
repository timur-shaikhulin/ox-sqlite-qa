# A shell with structured data; it opens, queries and writes SQLite files (open, query db, into sqlite), has an in-memory store (stor) and a history in SQLite
REPO=nushell/nushell
COMMIT=a0749b4abb33e2fca4775e89bc373c6fb9179eae
TOOLCHAIN=1.98.1
# (nu itself for its default features, and because a test of "into sqlite" starts it)
ARGS=(-p nu -p nu-command -p nu-cli)
# Of several thousand tests, those of the commands that use SQLite, and the history's
FILTER='(package(nu-command) and test(/sqlite|database::|stor::|query::db|binary_operator_comparison|where_::contains_operator/)) or (package(nu-cli) and test(/history/))'
# (as in the project's CI: the tests do not call cargo to build nu once more)
ENVIRONMENT=(NU_TEST_SKIP_DEPS_BUILD=true)
OLD_API_DEPS=("registry/src/*/reedline-0.54.0")
OLD_API=1
