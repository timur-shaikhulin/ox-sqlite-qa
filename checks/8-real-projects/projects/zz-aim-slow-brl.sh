# scratch: the slow tests of ai-memory-consolidate, release
BASE=ai-memory
. "$here/projects/ai-memory.sh"
ARGS=(-p ai-memory-consolidate --ignore-default-filter --cargo-profile release)
FILTER='test(/::slow::/)'
TIMEOUT=300
OX_FEATURES=byte_range_locks
