# scratch: one unsteady test of glean, many times
BASE=glean
. "$here/projects/glean.sh"
ROUNDS=600
FILTER='test(nofollows_contains_client_info_when_collection_disabled)'
OX_FEATURES=byte_range_locks
