# An HTTP load generator that can write its results to SQLite (one test does)
REPO=hatoo/oha
COMMIT=a1b7ba528da508a146a6dc21dc54e6c15798e4aa
# (the integration tests under tests/ never open a database)
ARGS=(--bins)
