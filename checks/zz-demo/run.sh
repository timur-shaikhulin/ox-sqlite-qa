set -u
echo "shard $SHARD on $(uname -s)"; type -a timeout sort find python3 python cargo rustc jq curl unzip 2>&1; rustc -vV; ls ../../build/ox-src | head -5; grep '^url' ../../build/ox-src/oxlift.toml
printf 'a\nb\n' >"$RESULTS_DIR/summary.md"; file run.sh
[ "$SHARD" = one ]
