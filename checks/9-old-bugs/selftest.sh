#!/usr/bin/env bash
# Does run.sh judge rightly? Fake programs stand in for the real ones; no engine is needed.
set -u
here=$(cd "$(dirname "$0")" && pwd); T=$(mktemp -d); trap 'rm -rf "$T"' EXIT; bad=0
mkdir -p "$T/checks/9-old-bugs" "$T/checks/x/repro" "$T/checks/x/prog" "$T/checks/y/repro"; cp "$here/run.sh" "$T/checks/9-old-bugs/"
# checks/x: scripts that name cases of the program prog, whose table the test sets; it counts its runs
cat >"$T/checks/x/prog/part.sh" <<'EOS'
echo run >>"$TABLES/runs"; n=$(wc -l <"$TABLES/runs"); f=$TABLES/$n; [ -e "$f" ] || f=$TABLES/1
[ -s "$f" ] || exit 1
echo "time_a: original 5 us, ox-sqlite 20 us"
cp "$f" "$RESULTS_DIR/prog.tsv"
EOS
script() { printf '#!/usr/bin/env bash\n# a comment\nexec bash "$(dirname "$0")/../repro.sh" %s\n' "$2" >"$T/checks/x/repro/$1.sh"; }
script a "prog 'case_a'"; script b "prog 'case_b|case_c'"; script gone "prog 'case_z'"; script text "prog 'case_a' 'None'"
export TABLES=$T/tables
run() { # LIST SHARD TABLE1 [TABLE2] -> $T/out, $T/r/summary.md, exit code
  rm -rf "$T/r" "$TABLES"; mkdir "$TABLES"; printf "$3" >"$TABLES/1"; [ $# -lt 4 ] || printf "$4" >"$TABLES/2"
  printf "$1" >"$T/checks/9-old-bugs/list.tsv"
  GITHUB_STEP_SUMMARY=/dev/null SHARD=$2 RESULTS_DIR="$T/r" bash "$T/checks/9-old-bugs/run.sh" >"$T/out" 2>&1
}
expect() { # NAME SCRIPT STATE ACCEPTED RESULT EXIT RUNS TABLE1 [TABLE2]
  local rc got want=$5:$6:$7 name=$1 l
  l="s1\tchecks/x/repro/$2.sh\t7\t$3\t${4//\\/\\\\}\n"; shift 7
  run "$l" s1 "$@"; rc=$?
  got=$(sed -nE '3s/^\| ([^|]*) \|.*/\1/p' "$T/r/summary.md"):$rc:$(wc -l <"$TABLES/runs")
  if [ "$got" = "$want" ]; then echo "ok   $name: $got"; else echo "BAD  $name: $got, expected $want"; bad=1; fi
}
same='SAME\tcase_a\t1\t1\nSAME\tcase_b\t1\t1\n'; diff='DIFF\tcase_a\t1\t2\nSAME\tcase_b\t1\t1\n'; flaky='FLAKY\tcase_a\t1\t2\n'
expect "repaired, same" a fixed "" ok 0 1 "$same"
expect "repaired, differs" a fixed "" "IS BACK" 1 1 "$diff" "$same"
expect "another case differs" b fixed "" ok 0 1 "$diff"
expect "slow twice" a fixed-slow "" "IS BACK" 1 2 "$diff" "$diff"
expect "slow once" a fixed-slow "" ok 0 2 "$diff" "$same"
# a limit of its own, 5 times: the time comes from the line or from the program's output
sp() { printf 'DIFF\\tcase_a\\tr %s; n=1; 1 ms, 1 ms\\tr 1; n=1; 4 ms, 3 ms; ratio %sx, 3.10x\\n' "$1" "$2"; }
expect "slow, below its limit" a fixed-slow 5 "SLOW: 3.80 times" 0 1 "$(sp 1 3.80)"
expect "slow, above its limit" a fixed-slow 5 "IS BACK" 1 2 "$(sp 1 5.10)"
expect "slow, another result too" a fixed-slow 5 "IS BACK" 1 2 "$(sp 2 3.80)"
# the same as the part tz of checks/6-variant-hunt-2 writes it, from a real run
tz() { printf 'DIFF\\tcase_a\\trc=0 400000|%s; rows=400000; 83.1 ms (best of 5), 82.2 ms (best of 5)\\trc=0 400000|68; rows=400000; 268.3 ms (best of 5), 267.1 ms (best of 5); ratio 3.23x, 3.25x\\n' "$1"; }
expect "slow, the part tz" a fixed-slow 5 "SLOW: 3.25 times" 0 1 "$(tz 68)"
expect "slow, the part tz, another result" a fixed-slow 5 "IS BACK" 1 2 "$(tz 69)"
script time "prog 'time_a'"; script time_b "prog 'time_b'"
t="the original's time\\tmore than 3 times the original's time\\n"
expect "slow by the output, below" time fixed-slow 5 "SLOW: 4.00 times" 0 1 "DIFF\\ttime_a\\t$t"
expect "slow by the output, above" time fixed-slow 3.9 "IS BACK" 1 2 "DIFF\\ttime_a\\t$t"
expect "slow, no time known" time_b fixed-slow 5 "IS BACK" 1 2 "DIFF\\ttime_b\\t$t"
expect "open, differs" a open "" known 0 1 "$diff"
expect "open, same" a open "" "MAY BE FIXED" 0 1 "$same"
expect "accepted as it is" a accepted 'case_a\t1\t2' accepted 0 1 "$diff"
expect "accepted, now otherwise" a accepted 'case_a\t1\t3' "IS BACK" 1 1 "$diff"
expect "accepted, one more case" b accepted 'case_b\t' "IS BACK" 1 1 'DIFF\tcase_b\t1\t2\nDIFF\tcase_c\t1\t2\n'
expect "accepted, same" a accepted 'case_a' "MAY BE FIXED" 0 1 "$same"
expect "no table, repaired" a fixed "" BROKEN 1 2 ""
expect "no table, open" a open "" BROKEN 1 2 ""
expect "no table once" a fixed "" ok 0 2 "" "$same"
expect "no such case" gone fixed "" "BROKEN: no such case" 1 1 "$same"
expect "no such case, open" gone open "" "BROKEN: no such case" 1 1 "$same"
expect "unsteady twice" a fixed "" UNSTEADY 1 2 "$flaky"
expect "unsteady once" a fixed "" ok 0 2 "$flaky" "$same"
expect "open, unsteady" a open "" "known (unsteady)" 0 1 "$flaky"
expect "with the text" text fixed "" "IS BACK" 1 1 'DIFF\tcase_a\t1\tNone\n'
expect "without the text" text fixed "" ok 0 1 "$diff"
expect "a misspelt state" a fxied "" BROKEN 1 2 "$diff"
# two scripts of one program: one run, two results; and scripts that are programs of their own
check() { # NAME EXIT TEXT...
  local rc=$? name=$1 want=$2 t ok=1; shift 2
  [ $rc = "$want" ] || ok=0; for t in "$@"; do grep -qF -- "$t" "$T/out" "$T/r/summary.md" || ok=0; done
  if [ $ok = 1 ]; then echo "ok   $name"; else echo "BAD  $name, exit $rc"; cat "$T/out"; bad=1; fi
}
run 's1\tchecks/x/repro/a.sh\t7\tfixed\ns1\tchecks/x/repro/b.sh\t8\tfixed\n' s1 "$diff"; check "two scripts, one program" 1 "| IS BACK | #7 |" "| ok | #8 |"
[ "$(wc -l <"$TABLES/runs")" = 1 ] || { echo "BAD  the program ran more than once"; bad=1; }
own() { printf '%s\n' "$2" >"$T/checks/y/repro/$1.sh"; }
own s 'exit 0'; own d 'echo DIFF; exit 1'; own h 'echo "harness failed, nothing is confirmed"; exit 0'; own c 'exit 127'
for x in s:fixed:0:ok d:fixed:1:"IS BACK" d:open:0:known d:accepted:0:accepted h:fixed:1:BROKEN h:open:1:BROKEN c:open:1:BROKEN; do
  IFS=: read -r n st rc r <<<"$x"; run "s1\tchecks/y/repro/$n.sh\t7\t$st\t.*\n" s1 ""; check "own program $n, $st" "$rc" "| $r | #7 |"
done
# a program that is told its cases (checks/6-file-locking)
mkdir -p "$T/checks/z/repro"; printf 'exec bash "$(dirname "$0")/../repro.sh" one two\n' >"$T/checks/z/repro/a.sh"; printf 'exec bash "$(dirname "$0")/../repro.sh" three\n' >"$T/checks/z/repro/b.sh"
echo 't=$1; shift; for c in "$@"; do if [ $c = two ]; then v=DIFF; else v=SAME; fi; printf "%s\t%s\t1\t2\n" $v $c; done >"$t"; echo "told: $*" >>"$TABLES/told"' >"$T/checks/z/cases.sh"
run 's1\tchecks/z/repro/a.sh\t7\tfixed\ns1\tchecks/z/repro/b.sh\t8\tfixed\n' s1 ""; check "told its cases" 1 "| IS BACK | #7 |" "| ok | #8 |"
[ "$(cat "$TABLES/told")" = "told: one three two" ] || { echo "BAD  told: $(cat "$TABLES/told")"; bad=1; }
# the shard "new": what is not on the list runs without deciding anything; a wrong list fails
rm -r "$T/checks/y" "$T/checks/z" "$T"/checks/x/repro/{b,gone,text,time,time_b}.sh; script new "prog 'case_b'"; echo 'exit 0' >"$T/checks/9-old-bugs/selftest.sh"
shards() { printf "$1" >"$T/checks/9-old-bugs/SHARDS"; }
shards 's1\nnew\n'; run 's1\tchecks/x/repro/a.sh\t7\tfixed\n' new 'DIFF\tcase_b\t1\t2\n'; check "not on the list" 0 "not on the list: differs"
run 's1\tchecks/x/repro/lost.sh\t7\tfixed\n' new "$same"; check "a listed script is missing" 1 "does not exist"
shards 's2\nnew\n'; run 's1\tchecks/x/repro/a.sh\t7\tfixed\n' new "$same"; check "list and SHARDS differ" 1 "do not name the same shards"
[ $bad = 0 ] && echo "SELFTEST: PASS" || echo "SELFTEST: FAILED"
exit $bad
