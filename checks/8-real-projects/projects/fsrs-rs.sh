# The scheduler of Anki's spaced repetition; its tests read the reviews of a whole Anki collection (24,394 of them) from SQLite and compare what they compute from them
REPO=open-spaced-repetition/fsrs-rs
COMMIT=e289a7a17085c8ca4c5a36b58a0c68e6d9784f88
# (as in the project's CI: the arithmetic is slow without optimization)
ARGS=(--lib --release)
# The tests that read the collection; the others open no database.
FILTER='test(test_conversion_works) or test(fsrs7_small_train_set_returns_default_parameters) or test(time_series_splits_preserve_training_options) or test(evaluate_is_deterministic) or test(universal_metrics_is_deterministic) or test(evaluate_with_card_ids_matches_evaluate_exactly) or test(test_extract_simulator_config_from_revlog) or test(test_initialize_stability_parameters)'
# The collection is not in the repository; its CI fetches it the same way (check.sh).
prepare() {
  mkdir -p tests/data
  curl -fsSL --retry 5 -A generic-client -o tests/data/collection.zip \
    https://github.com/open-spaced-repetition/fsrs-optimizer-burn/files/12394182/collection.anki21.zip
  python3 -I -m zipfile -e tests/data/collection.zip tests/data
}
