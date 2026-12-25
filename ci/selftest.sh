#!/usr/bin/env bash
# Tests the QA harness itself, with the system sqlite3 as "the original" and small fake
# engines that misbehave on purpose. Needs no secrets. A harness that cannot see a
# planted difference must never reach the real checks.
set -u
cd "$(dirname "$0")/.."
root=$PWD
S=$root/.agents/skills/ox-sqlite-qa/scripts
[ "$(uname -s)-$(uname -m)" = "Linux-x86_64" ] || { echo "QA runs on Linux x64 only, this is $(uname -s)-$(uname -m)"; exit 1; }
real=$(command -v sqlite3) || { echo "sqlite3 not installed"; exit 1; }
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
fails=0
expect() { # NAME WANT GOT
  if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: want exit $2, got $3"; fails=$((fails + 1)); fi
}
mkdir -p "$T/c"
printf "create table t(a integer primary key, b text);\ninsert into t(b) values ('x'),('y'),(null);\nselect a,b from t order by a;\nselect printf('%%.3f',1.0/3);\nselect 42;\n" >"$T/c/ok.sql"
echo "select random();" >"$T/c/flaky.sql"
echo "create table u(x); insert into u values(1),(2); select sum(x) from u;" >"$T/c/two.sql"
printf '#!/bin/sh\n%s "$@" | sed "s/0.333/0.334/"\n' "$real" >"$T/wrong_output.sh"
cat >"$T/loses_row.sh" <<EOS
#!/bin/sh
$real "\$@"; rc=\$?
case "\$*" in *integrity_check*|*.dump*) ;; *) $real "\$2" "delete from u where x=2;" 2>/dev/null ;; esac
exit \$rc
EOS
printf '#!/bin/sh\necho "thread main panicked at src/btree.rs" >&2\nexit 101\n' >"$T/panics.sh"
chmod +x "$T"/*.sh
export ORIG_SQLITE3=$real

OX_SQLITE3=$real "$S/diff_run.sh" "$T/c/ok.sql" >/dev/null 2>&1;            expect "diff_run: same engines"            0 $?
OX_SQLITE3=$T/wrong_output.sh "$S/diff_run.sh" "$T/c/ok.sql" >/dev/null 2>&1; expect "diff_run: wrong output is seen"     1 $?
OX_SQLITE3=$T/loses_row.sh "$S/diff_run.sh" "$T/c/two.sql" >/dev/null 2>&1;  expect "diff_run: differing file is seen"   1 $?
OX_SQLITE3=$T/panics.sh "$S/diff_run.sh" "$T/c/ok.sql" >/dev/null 2>&1;      expect "diff_run: panic is seen"            1 $?
OX_SQLITE3=$real "$S/diff_run.sh" "$T/c/flaky.sql" >/dev/null 2>&1;          expect "diff_run: flaky scenario"           3 $?
OX_SQLITE3=/nonexistent "$S/diff_run.sh" "$T/c/ok.sql" >/dev/null 2>&1;      expect "diff_run: missing engine"           2 $?
OX_SQLITE3=$real "$S/cross_check.sh" "$T/c/two.sql" >/dev/null 2>&1;         expect "cross_check: same engines"          0 $?
OX_SQLITE3=$T/loses_row.sh "$S/cross_check.sh" "$T/c/two.sql" >/dev/null 2>&1; expect "cross_check: lost row is seen"    1 $?
OX_SQLITE3=$T/wrong_output.sh "$S/run_corpus.sh" "$T/c" "$T/o" >/dev/null 2>&1; expect "run_corpus: reports DIFF"        1 $?
# slow in its first run only (a busy machine), in every run, and slow at first with a wrong answer later
mkdir -p "$T/p"; echo "select 1;" >"$T/p/one.sql"
printf '#!/bin/sh\n[ -e "%s/ran" ] || { : >"%s/ran"; sleep 1; }\nexec %s "$@"\n' "$T" "$T" "$real" >"$T/slow_once.sh"
printf '#!/bin/sh\nsleep 1\nexec %s "$@"\n' "$real" >"$T/slow.sh"
# (the second run is wrong, the first is slow, later ones are right and fast)
cat >"$T/slow_then_wrong.sh" <<EOS
#!/bin/sh
if [ ! -e "$T/ran" ]; then : >"$T/ran"; sleep 1
elif [ ! -e "$T/ran2" ]; then : >"$T/ran2"; echo 2; exit 0; fi
exec $real "\$@"
EOS
printf '#!/bin/sh\nsleep 0.1\nexec %s "$@"\n' "$real" >"$T/orig.sh"
chmod +x "$T"/*.sh
corpus_p() { rm -rf "$T/ran" "$T/ran2" "$T/po"; ORIG_SQLITE3=$T/orig.sh OX_SQLITE3=$T/$1 "$S/run_corpus.sh" "$T/p" "$T/po" >"$T/po.txt" 2>&1; }
corpus_p slow_once.sh;       expect "run_corpus: slow only once is not a difference" 0 $?
grep -q "^not slow alone" "$T"/po/logs/*.log; expect "run_corpus: slow only once is logged" 0 $?
corpus_p slow.sh;            expect "run_corpus: slow every time is seen"            1 $?
corpus_p slow_then_wrong.sh; expect "run_corpus: a difference in the rerun is seen"  1 $?
OX_SQLITE3=$T/wrong_output.sh "$S/reduce.sh" "$T/c/ok.sql" "$T/red.sql" >/dev/null 2>&1; expect "reduce: runs"           0 $?
[ "$(cat "$T/red.sql" 2>/dev/null)" = "select printf('%.3f',1.0/3);" ]; expect "reduce: one line is left" 0 $?

printf '## Minimal reproduction\nx\n## Expected (original SQLite)\na\n## Actual (ox-sqlite)\nb\n' >"$T/body.md"
OX_SQLITE3=$real DRY_RUN=1 "$S/file_issue.sh" --title t --body "$T/body.md" --repro "$T/c/ok.sql" --label likelihood:high >/dev/null 2>&1
expect "file_issue: refuses when nothing differs" 1 $?
OX_SQLITE3=$real DRY_RUN=1 "$S/file_issue.sh" --title t --body "$T/body.md" --repro "$T/c/flaky.sql" --label likelihood:high >/dev/null 2>&1
expect "file_issue: refuses a flaky scenario" 1 $?
OX_SQLITE3=$T/wrong_output.sh DRY_RUN=1 "$S/file_issue.sh" --title t --body "$T/body.md" --repro "$T/c/ok.sql" --label likelihood:high >/dev/null 2>&1
expect "file_issue: accepts a confirmed difference" 0 $?
OX_SQLITE3=$T/wrong_output.sh GITHUB_ACTIONS= "$S/file_issue.sh" --title t --body "$T/body.md" --repro "$T/c/ok.sql" --label likelihood:high >/dev/null 2>&1
expect "file_issue: refuses to create outside CI" 2 $?

# merge gate, with a stand-in for gh
cat >"$T/gh" <<'EOS'
#!/bin/sh
# usage: gh api repos/O/R/issues/N --jq ...   |   gh api repos/O/R/pulls/N --jq ...
case "$2" in
  */issues/7) echo "open bug issue" ;;
  */issues/8) echo "closed bug issue" ;;
  */issues/9) echo "open nobug pr" ;;
  */pulls/*) cat "$GATE_BODY" ;;
  *) exit 1 ;;
esac
EOS
chmod +x "$T/gh"
gate() { # BODY_TEXT ALL_TSV_TEXT -> exit code
  rm -rf "$T/g"; mkdir -p "$T/g/ci" "$T/g/results"; cp ci/merge_gate.sh "$T/g/ci/"
  printf '%b' "$1" >"$T/g/body"; printf '%b' "$2" >"$T/g/results/all.tsv"
  ( cd "$T/g" && git init -q . 2>/dev/null; GH="$T/gh" GATE_BODY="$T/g/body" GH_REPO=o/r PR_NUMBER=1 ci/merge_gate.sh >/dev/null 2>&1 )
}
good='Goal: find bugs in JSON\nGoal reached: yes\nIssues: #7\n'
gate "$good" 'SAME\tcorpus/a.sql\nDIFF\tregressions/7.sql\n';                      expect "gate: triaged open bug passes"             0 $?
gate "$good" 'DIFF\tcandidates/a.sql\n';                                           expect "gate: untriaged difference blocks"         1 $?
gate "$good" 'XDIFF\tcorpus/kept/a.sql\n';                                         expect "gate: untriaged cross difference blocks"   1 $?
gate "$good" 'DIFF\tregressions/8.sql\n';                                          expect "gate: closed issue that still differs blocks" 1 $?
gate "$good" 'DIFF\tregressions/55.sql\n';                                         expect "gate: unknown issue blocks"                1 $?
gate "$good" 'FLAKY\tcorpus/a.sql\n';                                              expect "gate: flaky scenario blocks"               1 $?
gate 'Goal: x\nGoal reached: no\nIssues: #7\n' 'SAME\tcorpus/a.sql\n';             expect "gate: goal not reached blocks"             1 $?
gate 'Goal: x\nGoal reached: yes\n' 'SAME\tcorpus/a.sql\n';                        expect "gate: missing Issues line blocks"          1 $?
gate 'Goal: x\nGoal reached: yes\nIssues: #9\n' 'SAME\tcorpus/a.sql\n';            expect "gate: a pull request is not an issue"      1 $?
gate 'Goal: x\nGoal reached: yes\nIssues: none found\n' 'SAME\tcorpus/a.sql\n';    expect "gate: explicit none found passes"          0 $?

# the verdict outside pull requests, with a stand-in for gh that records what it is asked to change
cat >"$T/ghv" <<'EOS'
#!/bin/sh
case "$1 $2" in
  "api "*/issues/7) echo "open bug issue" ;;
  "api "*/issues/8) echo "closed bug issue" ;;
  "api "*/issues/9) echo "closed limitation issue" ;;
  "api "*/issues/10) echo "open performance issue" ;;
  "api "*) exit 1 ;;
  *) echo "$1 $2 $3" >>"$GHV_LOG" ;;
esac
EOS
chmod +x "$T/ghv"
verdict() { # ALL_TSV_TEXT CHECKS_TSV_TEXT -> exit code; what it changed is in $T/changed
  rm -rf "$T/v"; mkdir -p "$T/v/ci" "$T/v/results"; cp ci/verdict.sh "$T/v/ci/"; : >"$T/changed"
  printf '%b' "$1" >"$T/v/results/all.tsv"; printf '%b' "$2" >"$T/v/results/checks.tsv"
  ( cd "$T/v" && GH="$T/ghv" GHV_LOG="$T/changed" CHANGE_ISSUES=1 BUG_REPO=o/r OX_COMMIT=abc ci/verdict.sh >/dev/null 2>&1 )
}
changed() { tr '\n' ',' <"$T/changed"; }
verdict 'SAME\tcorpus/a.sql\nDIFF\tregressions/7.sql\nSAME\tregressions/7_b.sql\n' '';  expect "verdict: an open bug passes" 0 $?
[ -z "$(changed)" ];                                                                    expect "verdict: a bug half fixed stays open" 0 $?
verdict 'SAME\tregressions/7.sql\nSAME\tregressions/7_b.sql\n' '';                       expect "verdict: a fixed bug passes" 0 $?
[ "$(changed)" = "issue close 7," ];                                                    expect "verdict: a fixed bug is closed" 0 $?
verdict 'SAME\tregressions/7.sql\nXDIFF\tregressions/7.sql\n' '';                        expect "verdict: a cross difference counts" 0 $?
[ -z "$(changed)" ];                                                                    expect "verdict: ... and keeps the bug open" 0 $?
verdict 'DIFF\tregressions/8.sql\n' '';                                                 expect "verdict: a closed bug that is back fails" 1 $?
[ "$(changed)" = "issue reopen 8,issue edit 8," ];                                      expect "verdict: ... and is reopened" 0 $?
verdict 'DIFF\tregressions/9.sql\n' '';                                                 expect "verdict: a known limitation passes" 0 $?
[ -z "$(changed)" ];                                                                    expect "verdict: ... and stays closed" 0 $?
verdict 'SAME\tregressions/10.sql\n' '';                                                expect "verdict: a slow one fast enough once passes" 0 $?
[ -z "$(changed)" ];                                                                    expect "verdict: ... and stays open" 0 $?
verdict 'DIFF\tregressions/10.sql\n' '';                                                expect "verdict: an open slow one passes" 0 $?
verdict 'DIFF\tcorpus/a.sql\n' '';                                                      expect "verdict: an unknown difference fails" 1 $?
verdict 'FLAKY\tregressions/7.sql\n' '';                                                expect "verdict: a flaky reproduction fails" 1 $?
verdict 'DIFF\tregressions/55.sql\n' '';                                                expect "verdict: an unknown issue fails" 1 $?
verdict 'SAME\tcorpus/a.sql\n' 'tcl\t1\n';                                              expect "verdict: a failed check script fails" 1 $?
gate 'Goal reached: yes\nIssues: none found\n' 'SAME\tcorpus/a.sql\n';             expect "gate: missing goal blocks"                 1 $?

# the suite end to end, in a scratch copy
rm -rf "$T/r"; mkdir -p "$T/r"; cp -r ci .agents "$T/r/"; mkdir -p "$T/r/candidates" "$T/r/corpus/kept" "$T/r/regressions"
cp "$T/c/ok.sql" "$T/r/candidates/printf.sql"; cp "$T/c/two.sql" "$T/r/corpus/kept/two.sql"
mkdir -p "$T/r/checks/demo"; printf 'echo "::error::demo-marker"; echo demo-report >"$RESULTS_DIR/report.md"\n' >"$T/r/checks/demo/run.sh"; : >"$T/r/checks/demo/NIGHTLY"
( cd "$T/r" && OX_SQLITE3=$T/wrong_output.sh GITHUB_STEP_SUMMARY= GITHUB_EVENT_NAME= ci/run_suite.sh >"$T/suite.out" 2>&1 ); expect "suite: runs" 0 $?
grep -q "demo-report" "$T/suite.out" && grep -q "demo-marker" "$T/suite.out"; expect "suite: check log and report are in the job log" 0 $?
grep -q "^::stop-commands::" "$T/suite.out"; expect "suite: printed content cannot issue workflow commands" 0 $?
grep -q "^DIFF"$'\t'"candidates/printf.sql$" "$T/r/results/all.tsv"; expect "suite: candidate is DIFF with a relative path" 0 $?
grep -q "^SAME"$'\t'"corpus/kept/two.sql$" "$T/r/results/all.tsv";   expect "suite: corpus scenario is SAME" 0 $?
[ "$(wc -l <"$T/r/results/reduced/printf.sql" 2>/dev/null)" = 1 ];  expect "suite: candidate was reduced" 0 $?

# checks split over runners
printf 'a # first\n\nb-2\n' >"$T/r/checks/demo/SHARDS"; export GITHUB_EVENT_NAME=
[ "$("$T/r/ci/pick_checks.sh" shards | tr '\t\n' ':,')" = "demo:a:ubuntu-24.04,demo:b-2:ubuntu-24.04," ]; expect "shards: listed" 0 $?
[ -z "$("$T/r/ci/pick_checks.sh" whole)" ];                                       expect "shards: not in the suite as well" 0 $?
collect() { printf '' >"$T/r/results/checks.tsv"; EXPECTED=$'demo\ta\tubuntu-24.04\ndemo\tb-2\tubuntu-24.04' GITHUB_STEP_SUMMARY=/dev/null "$T/r/ci/collect_shards.sh" >/dev/null 2>&1; cut -f2 "$T/r/results/checks.tsv" | tr '\n' ' '; }
printf 'echo "ran $SHARD"; exit 3\n' >"$T/r/checks/demo/run.sh"
CHECK=demo SHARD=a OX_SQLITE3=$real "$T/r/ci/run_shard.sh" >"$T/shard.out" 2>&1; expect "shards: a failing one is recorded" 0 $?
grep -q "ran a" "$T/shard.out";                                                   expect "shards: its log is in the job log" 0 $?
[ "$(collect)" = "3 missing " ];                                                  expect "shards: a missing one counts as failed" 0 $?
echo 0 >"$T/r/results/shards/demo@a"; echo 0 >"$T/r/results/shards/demo@b-2"
[ "$(collect)" = "0 0 " ];                                                        expect "shards: all passed" 0 $?
printf 'a\na\n' >"$T/r/checks/demo/SHARDS"; "$T/r/ci/pick_checks.sh" shards >/dev/null 2>&1; expect "shards: a double name is refused" 2 $?
printf 'a b\n' >"$T/r/checks/demo/SHARDS"; "$T/r/ci/pick_checks.sh" shards >/dev/null 2>&1; expect "shards: two names on a line are refused" 2 $?
: >"$T/r/checks/demo/SHARDS"; "$T/r/ci/pick_checks.sh" shards >/dev/null 2>&1;     expect "shards: an empty list is refused" 2 $?

# a check on Windows, and one that pushes leave out
printf 'a\n' >"$T/r/checks/demo/SHARDS"; echo windows-2022 >"$T/r/checks/demo/RUNNER"
[ "$("$T/r/ci/pick_checks.sh" shards)" = $'demo\ta\twindows-2022' ];               expect "runner: Windows is named" 0 $?
echo macos-15 >"$T/r/checks/demo/RUNNER"; "$T/r/ci/pick_checks.sh" shards >/dev/null 2>&1; expect "runner: an unknown one is refused" 2 $?
echo windows-2022 >"$T/r/checks/demo/RUNNER"; rm "$T/r/checks/demo/SHARDS"
"$T/r/ci/pick_checks.sh" whole >/dev/null 2>&1;                                   expect "runner: Windows without shards is refused" 2 $?
rm "$T/r/checks/demo/RUNNER"; echo "not on push" >"$T/r/checks/demo/NIGHTLY"
[ -z "$(GITHUB_EVENT_NAME=push "$T/r/ci/pick_checks.sh" whole)" ];                expect "not on push: left out of a push" 0 $?
[ "$(GITHUB_EVENT_NAME=schedule "$T/r/ci/pick_checks.sh" whole)" = demo ];        expect "not on push: runs at night" 0 $?

echo; if [ $fails -eq 0 ]; then echo "SELFTEST: PASS"; else echo "SELFTEST: $fails FAILED"; fi
exit $((fails > 0))
