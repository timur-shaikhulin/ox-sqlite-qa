#!/usr/bin/env bash
# The libraries on top of rusqlite: their own tests with rusqlite 0.44 and with ox-rusqlite.
#
# The tests themselves run as in check 8 (../8-real-projects/run.sh, with its
# projects, its stand-in for rusqlite and its comparison). Added here:
#   docs/     the examples in the documentation, which cargo-nextest does not run
#   renamed/  the tests once more with ox-rusqlite itself, without the stand-in:
#             `rusqlite = { package = "ox-rusqlite", ... }`, as a program switches.
#             The stand-in accepts every feature of rusqlite, so it would hide one
#             that is missing. Those that ox-rusqlite refuses by its document are
#             taken out of the project first (rename.py).
# Both are compared with rusqlite's results in the same way.
#
# What a project's file here may set besides: DOC_ARGS, NO_DOCS, NO_RENAME.
DOC_ARGS=() NO_DOCS=0 NO_RENAME=0
# Unlike check 8, no test here may differ: one that does, or runs on one side only, fails
# the check, also if check 8's script ends early because ox-rusqlite does not build.
differences() {
  local rc=$?
  if grep -E '^(DIFF|ONLY)' "$RESULTS_DIR/$SHARD"*.tsv; then echo "== there are differences"; [ "$rc" != 0 ] || rc=1; fi
  exit "$rc"
}
trap differences EXIT
. "$(dirname "$0")/../8-real-projects/run.sh" # (it uses $0: this folder's projects)

failed=0
compare() { # PART: the xml files of PART against each other, added to the shard's results
  python3 -I "$here/compare.py" "$SHARD-$1" "$RESULTS_DIR/$1" "$ROUNDS" "$RESULTS_DIR/$1"
  { echo; cat "$RESULTS_DIR/$1/summary.md"; } >>"$RESULTS_DIR/summary.md"
  cp "$RESULTS_DIR/$1/$SHARD-$1.tsv" "$RESULTS_DIR/"
}

only_engine() { # BUILD ENGINE: was BUILD made with that engine, and with no other?
  local deps; deps=$({ grep -oE 'Compiling (ox-rusqlite|ox-sqlite|libsqlite3-sys) ' "$RESULTS_DIR/build-$1.log" || true; } | cut -d' ' -f2 | sort -u | tr '\n' ' ')
  echo "$1 was built with: $deps"
  case "$2:$deps" in "orig:libsqlite3-sys "|"ox:ox-rusqlite ox-sqlite ") ;; *) echo "that is not $2 alone"; failed=1 ;; esac
}
if [ -f "$RESULTS_DIR/ox-1.xml" ]; then only_engine orig orig; only_engine ox ox; fi

if [ "$NO_DOCS" = 0 ]; then
  echo "== the examples in the documentation"
  mkdir -p "$RESULTS_DIR/docs/all"
  for round in $(seq "$ROUNDS"); do
    for e in orig ox; do
      log="$RESULTS_DIR/docs/$e-$round.log"
      cargo_in $e 1800 test --doc --no-fail-fast ${DOC_ARGS[@]+"${DOC_ARGS[@]}"} >"$log" 2>&1 || true
      grep -E '^test ' "$log" | grep -v '^test result' || true
      python3 -I "$here/doc_xml.py" "$log" "$RESULTS_DIR/docs/$e-$round.xml" || { tail -60 "$log"; failed=1; }
    done
  done
  [ ! -f "$RESULTS_DIR/docs/ox-$ROUNDS.xml" ] || compare docs
fi

if [ "$NO_RENAME" = 0 ]; then
  echo "== ox-rusqlite by its own name, without the stand-in"
  mkdir -p "$RESULTS_DIR/renamed/all"
  as tee "$work/tools/rename.py" <"$here/rename.py" >/dev/null # ($work is that user's now)
  as mkdir "$work/renamed"
  as cp -r "$work/src" "$work/renamed/project"
  as python3 -I "$work/tools/rename.py" "$work/renamed/project" "$work/ox-crates/ox-rusqlite"
  log="$RESULTS_DIR/build-renamed.log"
  if cargo_in renamed 7200 nextest run ${ARGS[@]+"${ARGS[@]}"} --no-run >"$log" 2>&1; then
    tail -3 "$log"
    only_engine renamed ox
    for round in $(seq "$ROUNDS"); do
      as rm -f "$work/junit.xml"
      cargo_in renamed 5400 nextest run ${ARGS[@]+"${ARGS[@]}"} "${run[@]}" >"$RESULTS_DIR/run-renamed-$round.log" 2>&1 || true
      grep -E '^ +Summary|^error' "$RESULTS_DIR/run-renamed-$round.log" | head -5 || true
      cp "$RESULTS_DIR/orig-$round.xml" "$RESULTS_DIR/renamed/"
      cp "$work/junit.xml" "$RESULTS_DIR/renamed/ox-$round.xml" || { tail -40 "$RESULTS_DIR/run-renamed-$round.log"; failed=1; }
    done
    [ ! -f "$RESULTS_DIR/renamed/ox-$ROUNDS.xml" ] || compare renamed
  else
    echo "== does not build with ox-rusqlite by its own name:"
    grep -A 14 -E '^error' "$log" | head -200 || true
    tail -20 "$log"
    printf 'DIFF\tbuild, renamed\tbuilds\tdoes not build\n' >"$RESULTS_DIR/$SHARD-renamed.tsv"
    printf '\n# %s-renamed\n\nDoes not build with ox-rusqlite by its own name.\n' "$SHARD" >>"$RESULTS_DIR/summary.md"
  fi
fi
echo "== all parts of $SHARD"
cat "$RESULTS_DIR/summary.md"
exit "$failed"
