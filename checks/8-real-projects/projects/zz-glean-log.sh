# scratch: glean's unsteady test with slower database calls on both sides
BASE=glean
. "$here/projects/glean.sh"
ROUNDS=400
FILTER='test(nofollows_contains_client_info_when_collection_disabled)'
ENVIRONMENT=(RUST_LOG=trace RUST_TEST_NOCAPTURE=1)
