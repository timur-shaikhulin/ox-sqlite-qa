# scratch: stacks-core's slow tests, release
BASE=stacks-core
. "$here/projects/stacks-core.sh"
ARGS+=(--cargo-profile release)
FILTER='test(test_bulk_read_blob_headers_sorted_matches_sequential) or test(test_resquash_after_squash_succeeds) or test(test_burn_block_timestamps_are_limited_per_signer) or test(stacks_db_staging_block_load_store_accept) or test(test_mismatched_clarity_db_causes_data_read_failure) or test(chainstate_migration_v10_to_v11) or test(/^chainstate::stacks::db::unconfirmed::test::/) or test(test_edge_counting_runtime)'
ENVIRONMENT+=(CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16)
