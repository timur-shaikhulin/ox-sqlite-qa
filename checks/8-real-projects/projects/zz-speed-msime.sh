BASE=msime
. "$here/projects/msime.sh"
ARGS+=(--cargo-profile release)
THREADS=1
FILTER='test(/batch_readings_match_scalar|english_page_append_matches|cached_keypad_rows_match|grid_annotations_follow|mobile_english_word_cache|multilingual::dictionaries::tests::|initial_row_|cached_online_update|session::tests::|user_dictionary::/)'
