# The PRQL compiler: runs the SQL it generates for SQLite on the Chinook sample data
REPO=PRQL/prql
COMMIT=941f61ee79dd059f77d8d2e4a33cbb1a6d2e40bd
ARGS=(-p prqlc --features test-dbs --test integration)
# Only the tests that run queries. Four of them are marked sqlite:skip by the
# project: they ran on DuckDB alone, which the patch takes out, and the test
# fails when no database is left to run a query.
FILTER='test(/^queries::results::/) and not test(/::(date_to_text|math_module|pipelines|read_csv)$/)'
