# scratch: one unsteady test of glean, many times
BASE=glean
. "$here/projects/glean.sh"
ROUNDS=40
FILTER='binary(collection_enabled)'
