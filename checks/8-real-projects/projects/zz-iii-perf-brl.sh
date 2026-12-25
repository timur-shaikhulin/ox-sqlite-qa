# scratch: a profile of iii's slow tests, release
BASE=iii
. "$here/projects/iii.sh"
ARGS+=(--cargo-profile release)
ROUNDS=1
FILTER='test(oversized_trace_is_dropped)'
ENVIRONMENT+=(CARGO_PROFILE_RELEASE_STRIP=false CARGO_PROFILE_RELEASE_DEBUG=line-tables-only)
PERF="long_backlog_is_progress_not_degradation retention_with_nothing_expired_keeps_freed_pages retention_returns_space_without_exceeding_limit_plus_tolerance oversized_trace_is_dropped_and_following_normal_spans_are_archived paged_root_reads_match_the_full_root_query"
OX_FEATURES=byte_range_locks
