echo "shard $SHARD on $(nproc) cores, ox $(cat "$(dirname "$OX_SQLITE3")/COMMIT")"; "$OX_SQLITE3" :memory: "select sqlite_version();"
[ "$SHARD" = one ] || exit 1
