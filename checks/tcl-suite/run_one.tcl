# Runs a single upstream SQLite .test file under public_tester.tcl.
set test_file [lindex $argv 0]
set argv0 $test_file
set argv {}

set _qa_rc [catch {source $test_file} _qa_err _qa_opts]
if {$_qa_rc != 0} {
  if {[info exists ::QA_LOG_FH]} {
    puts $::QA_LOG_FH "TOPERR\t[_qa_hex_str $_qa_err]"
    flush $::QA_LOG_FH
  }
}

if {[info procs _qa_quit_worker] ne ""} {
  _qa_quit_worker
}
if {[info exists ::QA_LOG_FH]} {
  catch {close $::QA_LOG_FH}
}
exit 0
