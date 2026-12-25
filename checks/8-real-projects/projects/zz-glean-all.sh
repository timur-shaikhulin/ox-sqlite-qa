# scratch: glean's unsteady test with slower database calls on both sides
BASE=glean
. "$here/projects/glean.sh"
ROUNDS=400
FILTER='test(nofollows_contains_client_info_when_collection_disabled)'
ENVIRONMENT=(SLOW_OPEN=1000 SLOW_READ=100 SLOW_WRITE=200)
