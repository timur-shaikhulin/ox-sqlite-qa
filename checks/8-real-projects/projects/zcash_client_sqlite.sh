# Zcash's light wallet library; the whole wallet (accounts, notes, transactions, commitment trees, sync queue) is in SQLite
REPO=zcash/librustzcash
COMMIT=bdc8af924dce0f31b6f05de8d34d649c186d0f99
# (all features as in the project's CI: one of them leaves the expensive proving simulations out)
ARGS=(-p zcash_client_sqlite --all-features)
ENVIRONMENT=(RAYON_NUM_THREADS=2)
TIMEOUT=120
OLD_API=1
ARRAY=by-reference
