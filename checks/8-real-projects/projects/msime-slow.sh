# msime: five tests, alone and one after another, in a release build
. "$here/projects/msime.sh"
BASE=msime
ARGS+=(--cargo-profile release)
THREADS=1 ROUNDS=6
FILTER='package(msime-engine) and test(/(online_words_are_learned_only_under_a_reading_they_can_have|a_deleted_cantonese_word_stays_deleted_when_it_is_picked_again|a_host_finish_ends_the_uppercase_run|a_release_with_the_table_prepares_and_reads_like_any_other|cached_online_update_avoids_page_clones)$/)'
