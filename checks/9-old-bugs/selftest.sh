#!/usr/bin/env bash
# Does run.sh judge rightly? Fake reproductions stand in for real ones; no engine is needed.
set -u
here=$(cd "$(dirname "$0")" && pwd); T=$(mktemp -d); trap 'rm -rf "$T"' EXIT; bad=0
mkdir -p "$T/checks/9-old-bugs" "$T/checks/x/repro"; cp "$here/run.sh" "$T/checks/9-old-bugs/"
fake() { printf '%s\n' "$2" >"$T/checks/x/repro/$1.sh"; }
fake same 'echo "no difference"'
fake differs 'printf "DIFF\tcase_a\t1\t2\n"; exit 1'
fake two 'printf "DIFF\tcase_a\t1\t2\nDIFF\tcase_b\t1\t2\n"; exit 1'
fake other 'echo "== case_b: DIFF"; exit 1'
fake silent 'exit 1'
fake broken 'echo "harness failed, nothing is confirmed:"; exit 0'
fake flaky 'echo "== case_a: FLAKY"; exit 0'
fake crash 'exit 127'
fake once '[ -e "$0.ran" ] && exit 0; touch "$0.ran"; printf "DIFF\tcase_a\t1\t2\n"; exit 1'
fake broken-once '[ -e "$0.ran" ] && exit 0; touch "$0.ran"; echo "harness failed, nothing is confirmed:"'
expect() { # SCRIPT STATE ACCEPTED -> RESULT EXIT
  local rc got; rm -f "$T"/checks/x/repro/*.ran; rm -rf "$T/r"
  printf 'a\tchecks/x/repro/%s.sh\t7\t%s\t%s\n' "$1" "$2" "$3" >"$T/checks/9-old-bugs/list.tsv"
  GITHUB_STEP_SUMMARY=/dev/null SHARD=a RESULTS_DIR="$T/r" bash "$T/checks/9-old-bugs/run.sh" >"$T/out" 2>&1; rc=$?
  got=$(sed -nE '3s/^\| ([^|]*) \|.*/\1/p' "$T/r/summary.md")
  if [ "$got:$rc" = "$4:$5" ]; then echo "ok   $1, $2: $got"; else echo "BAD  $1, $2: $got, exit $rc; expected $4, exit $5"; bad=1; fi
}
expect same fixed "" ok 0
expect differs fixed "" "IS BACK" 1
expect once fixed "" "IS BACK" 1
expect once fixed-slow "" ok 0
expect differs fixed-slow "" "IS BACK" 1
expect differs open "" known 0
expect same open "" "MAY BE FIXED" 0
expect differs accepted 'case_a\t' accepted 0
expect two accepted 'case_a\t' "IS BACK" 1
expect other accepted 'case_a' "IS BACK" 1
expect silent accepted 'case_a' BROKEN 1
expect same accepted 'case_a' "MAY BE FIXED" 0
for f in broken flaky crash; do for s in fixed fixed-slow open; do expect $f $s "" BROKEN 1; done; done
expect broken-once fixed "" ok 0
expect same misspelt "" BROKEN 1
# the shard "new": what is not on the list runs without deciding anything; a wrong list fails
new() { # LIST SHARDS EXIT TEXT
  local rc; rm -rf "$T/r"; printf "$1" >"$T/checks/9-old-bugs/list.tsv"; printf "$2" >"$T/checks/9-old-bugs/SHARDS"
  SHARD=new RESULTS_DIR="$T/r" GITHUB_STEP_SUMMARY=/dev/null bash "$T/checks/9-old-bugs/run.sh" >"$T/out" 2>&1; rc=$?
  if [ $rc = "$3" ] && grep -qF -- "$4" "$T/out" "$T/r/summary.md"; then echo "ok   new: $4"; else echo "BAD  new, exit $rc: $4"; bad=1; fi
}
rm "$T"/checks/x/repro/{two,other,silent,broken,flaky,crash,once,broken-once}.sh; rm -f "$T"/checks/x/repro/*.ran
new 'a\tchecks/x/repro/same.sh\t7\tfixed\n' 'a\nnew\n' 0 'not on the list: differs'
new 'a\tchecks/x/repro/gone.sh\t7\tfixed\n' 'a\nnew\n' 1 'does not exist'
new 'a\tchecks/x/repro/same.sh\t7\tfixed\n' 'b\nnew\n' 1 'do not name the same shards'
[ $bad = 0 ] && echo "SELFTEST: PASS" || echo "SELFTEST: FAILED"
exit $bad
