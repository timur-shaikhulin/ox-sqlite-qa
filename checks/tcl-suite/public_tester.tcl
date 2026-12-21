# Dual-engine public-interface replacement for SQLite's test/tester.tcl.
# Runs identically for QA_ENGINE=orig and QA_ENGINE=ox via QA_WORKER.
if {[info exists ::QA_TESTER_LOADED]} {
  return
}
set ::QA_TESTER_LOADED 1

# ---------- Logging & hex helpers ----------

proc _qa_hex_str {s} {
  set b [encoding convertto utf-8 $s]
  if {[string length $b] == 0} {
    return "H:"
  }
  return "H:[binary encode hex $b]"
}

proc _qa_hex_bin {b} {
  if {[string length $b] == 0} {
    return "H:"
  }
  return "H:[binary encode hex $b]"
}

proc _qa_unhex_str {tok} {
  if {[string range $tok 0 1] eq "H:"} {
    set h [string range $tok 2 end]
  } else {
    set h $tok
  }
  if {$h eq ""} {
    return ""
  }
  return [encoding convertfrom utf-8 [binary decode hex $h]]
}

proc _qa_unhex_bin {tok} {
  if {[string range $tok 0 1] eq "H:"} {
    set h [string range $tok 2 end]
  } else {
    set h $tok
  }
  if {$h eq ""} {
    return ""
  }
  return [binary decode hex $h]
}

proc _qa_log {line} {
  if {[info exists ::QA_LOG_FH]} {
    puts $::QA_LOG_FH $line
    flush $::QA_LOG_FH
  }
}

if {[info exists ::env(QA_LOG_FILE)] && $::env(QA_LOG_FILE) ne ""} {
  set ::QA_LOG_FH [open $::env(QA_LOG_FILE) w]
  fconfigure $::QA_LOG_FH -buffering line -translation lf -encoding utf-8
}

# ---------- Worker lifecycle ----------

set ::QA_CHAN ""
set ::QA_NEXT_DB_ID 1
set ::QA_NEXT_CB_ID 1
set ::QA_IN_CALLBACK 0
set ::QA_CUR_TEST ""
set ::QA_TEST_PREFIX ""
set ::QA_PANICKED 0
set ::QA_CB_MAP [dict create]
set ::QA_DB_ID [dict create]
set ::QA_DB_NULL [dict create]
set ::QA_DB_FILE [dict create]
set ::QA_DB_OPEN_OPTS [dict create]

proc _qa_start_worker {} {
  if {$::QA_CHAN ne ""} {
    return
  }
  set worker $::env(QA_WORKER)
  set engine $::env(QA_ENGINE)
  set ::QA_CHAN [open |[list $worker --engine $engine] r+]
  fconfigure $::QA_CHAN -buffering line -translation lf -encoding binary
}

proc _qa_send {line} {
  puts $::QA_CHAN $line
  flush $::QA_CHAN
}

proc _qa_recv {} {
  if {[gets $::QA_CHAN line] < 0} {
    error "worker EOF"
  }
  return $line
}

proc _qa_handle_panic {msg} {
  set ::QA_PANICKED 1
  _qa_log "PANIC\t${::QA_CUR_TEST}\t[_qa_hex_str $msg]"
  catch {close $::QA_CHAN}
  set ::QA_CHAN ""
  exit 99
}

proc _qa_quit_worker {} {
  if {$::QA_CHAN ne ""} {
    catch {_qa_send "QUIT"}
    catch {gets $::QA_CHAN _}
    catch {close $::QA_CHAN}
    set ::QA_CHAN ""
  }
}

proc _qa_encode_typed {v {force_blob 0}} {
  if {$force_blob} {
    return [list B [_qa_hex_bin [encoding convertto iso8859-1 $v]]]
  }
  if {[regexp {^-?(0|[1-9][0-9]*)$} $v]} {
    if {![catch {expr {wide($v)}} iv] && $iv >= -9223372036854775808 && $iv <= 9223372036854775807} {
      return [list I [_qa_hex_str $iv]]
    }
  }
  if {[regexp {^-?(0|[1-9][0-9]*)(\.[0-9]+|[eE][+-]?[0-9]+|\.[0-9]+[eE][+-]?[0-9]+)$} $v]} {
    if {![catch {expr {double($v)}} _]} {
      return [list F [_qa_hex_str $v]]
    }
  }
  return [list T [_qa_hex_str $v]]
}

proc _qa_guard_not_in_cb {} {
  if {$::QA_IN_CALLBACK} {
    error "nested db call inside callback unsupported"
  }
}

proc _qa_dispatch_cb {parts} {
  set kind [lindex $parts 0]
  set cb_id [lindex $parts 1]
  set prev $::QA_IN_CALLBACK
  set ::QA_IN_CALLBACK 1
  set err_occ 0
  set res ""
  switch -- $kind {
    CB_FUNC {
      set info [dict get $::QA_CB_MAP $cb_id]
      set cmd [dict get $info cmd]
      set nargs [lindex $parts 2]
      set fargs {}
      for {set i 0} {$i < $nargs} {incr i} {
        set tag [lindex $parts [expr {3 + $i * 2}]]
        set hex [lindex $parts [expr {4 + $i * 2}]]
        if {$tag eq "N"} {
          lappend fargs ""
        } elseif {$tag eq "B"} {
          lappend fargs [_qa_unhex_bin $hex]
        } else {
          lappend fargs [_qa_unhex_str $hex]
        }
      }
      set rc [catch {uplevel #0 [concat $cmd $fargs]} out]
      set ::QA_IN_CALLBACK $prev
      if {$rc != 0} {
        _qa_send "CB_RET E [_qa_hex_str $out]"
      } else {
        set ret_ty [dict get $info returntype]
        if {$ret_ty eq "blob"} {
          _qa_send "CB_RET B [_qa_hex_bin $out]"
        } elseif {$ret_ty eq "integer"} {
          if {[catch {expr {wide($out)}} iv]} {
            _qa_send "CB_RET N H:"
          } else {
            _qa_send "CB_RET I [_qa_hex_str $iv]"
          }
        } elseif {$ret_ty eq "real"} {
          if {[catch {expr {double($out)}} fv]} {
            _qa_send "CB_RET N H:"
          } else {
            _qa_send "CB_RET F [_qa_hex_str $fv]"
          }
        } elseif {$ret_ty eq "text"} {
          _qa_send "CB_RET T [_qa_hex_str $out]"
        } else {
          lassign [_qa_encode_typed $out 0] tg hx
          _qa_send "CB_RET $tg $hx"
        }
      }
    }
    CB_COLL {
      set cmd [dict get [dict get $::QA_CB_MAP $cb_id] cmd]
      set a [_qa_unhex_str [lindex $parts 2]]
      set b [_qa_unhex_str [lindex $parts 3]]
      set rc [catch {uplevel #0 [list {*}$cmd $a $b]} out]
      set ::QA_IN_CALLBACK $prev
      if {$rc != 0 || ![string is integer -strict $out]} {
        _qa_send "CB_RET 0"
      } else {
        _qa_send "CB_RET $out"
      }
    }
    CB_AUTH {
      set cmd [dict get [dict get $::QA_CB_MAP $cb_id] cmd]
      set code [lindex $parts 2]
      set a1 [_qa_unhex_str [lindex $parts 3]]
      set a2 [_qa_unhex_str [lindex $parts 4]]
      set a3 [_qa_unhex_str [lindex $parts 5]]
      set a4 [_qa_unhex_str [lindex $parts 6]]
      set opmap {
        1 SQLITE_CREATE_INDEX 2 SQLITE_CREATE_TABLE 3 SQLITE_CREATE_TEMP_INDEX
        4 SQLITE_CREATE_TEMP_TABLE 5 SQLITE_CREATE_TEMP_TRIGGER 6 SQLITE_CREATE_TEMP_VIEW
        7 SQLITE_CREATE_TRIGGER 8 SQLITE_CREATE_VIEW 9 SQLITE_DELETE 10 SQLITE_DROP_INDEX
        11 SQLITE_DROP_TABLE 12 SQLITE_DROP_TEMP_INDEX 13 SQLITE_DROP_TEMP_TABLE
        14 SQLITE_DROP_TEMP_TRIGGER 15 SQLITE_DROP_TEMP_VIEW 16 SQLITE_DROP_TRIGGER
        17 SQLITE_DROP_VIEW 18 SQLITE_INSERT 19 SQLITE_PRAGMA 20 SQLITE_READ
        21 SQLITE_SELECT 22 SQLITE_TRANSACTION 23 SQLITE_UPDATE 24 SQLITE_ATTACH
        25 SQLITE_DETACH 26 SQLITE_ALTER_TABLE 27 SQLITE_REINDEX 28 SQLITE_ANALYZE
        29 SQLITE_CREATE_VTABLE 30 SQLITE_DROP_VTABLE 31 SQLITE_FUNCTION
        32 SQLITE_SAVEPOINT 33 SQLITE_RECURSIVE
      }
      set opname [expr {[dict exists $opmap $code] ? [dict get $opmap $code] : $code}]
      set rc [catch {uplevel #0 [list {*}$cmd $opname $a1 $a2 $a3 $a4]} out]
      set ::QA_IN_CALLBACK $prev
      if {$rc != 0 || $out eq "SQLITE_OK" || $out eq "" || $out eq "0"} {
        _qa_send "CB_RET 0"
      } elseif {$out eq "SQLITE_DENY"} {
        _qa_send "CB_RET 1"
      } elseif {$out eq "SQLITE_IGNORE"} {
        _qa_send "CB_RET 2"
      } else {
        _qa_send "CB_RET 1"
      }
    }
    CB_INT {
      set cmd [dict get [dict get $::QA_CB_MAP $cb_id] cmd]
      set rc [catch {uplevel #0 $cmd} out]
      set ::QA_IN_CALLBACK $prev
      if {$rc != 0 || $out eq "" || $out eq "0"} {
        _qa_send "CB_RET 0"
      } else {
        _qa_send "CB_RET 1"
      }
    }
    CB_VOID {
      set cmd [dict get [dict get $::QA_CB_MAP $cb_id] cmd]
      catch {uplevel #0 $cmd}
      set ::QA_IN_CALLBACK $prev
      _qa_send "CB_RET"
    }
    CB_UPD {
      set cmd [dict get [dict get $::QA_CB_MAP $cb_id] cmd]
      set op [lindex $parts 2]
      set zdb [_qa_unhex_str [lindex $parts 3]]
      set ztbl [_qa_unhex_str [lindex $parts 4]]
      set rowid [lindex $parts 5]
      set opname [expr {$op == 9 ? "DELETE" : ($op == 18 ? "INSERT" : "UPDATE")}]
      catch {uplevel #0 [list {*}$cmd $opname $zdb $ztbl $rowid]}
      set ::QA_IN_CALLBACK $prev
      _qa_send "CB_RET"
    }
    CB_WAL {
      set cmd [dict get [dict get $::QA_CB_MAP $cb_id] cmd]
      set zdb [_qa_unhex_str [lindex $parts 2]]
      set pages [lindex $parts 3]
      set rc [catch {uplevel #0 [list {*}$cmd $zdb $pages]} out]
      set ::QA_IN_CALLBACK $prev
      if {$rc != 0 || ![string is integer -strict $out]} {
        _qa_send "CB_RET 0"
      } else {
        _qa_send "CB_RET $out"
      }
    }
    default {
      set ::QA_IN_CALLBACK $prev
      error "unknown callback message: $kind"
    }
  }
}

proc _qa_wait_ack {} {
  while {1} {
    set line [_qa_recv]
    set parts [split $line " "]
    set tag [lindex $parts 0]
    if {[string match "CB_*" $tag]} {
      _qa_dispatch_cb $parts
      continue
    }
    if {$tag eq "PANIC"} {
      _qa_handle_panic [_qa_unhex_str [lindex $parts 1]]
    }
    if {$tag eq "OK"} {
      return ""
    }
    if {$tag eq "VAL"} {
      return [lindex $parts 1]
    }
    if {$tag eq "ERR"} {
      set msg [_qa_unhex_str [lindex $parts 2]]
      error $msg
    }
    error "unexpected worker response: $line"
  }
}

# ---------- Database handle command ----------

proc _qa_eval {dbcmd sql args} {
  _qa_guard_not_in_cb
  set id [dict get $::QA_DB_ID $dbcmd]
  set nullv [dict get $::QA_DB_NULL $dbcmd]
  set arrname ""
  set body ""
  set has_body 0
  if {[llength $args] == 1} {
    set body [lindex $args 0]
    set has_body 1
  } elseif {[llength $args] == 2} {
    set arrname [lindex $args 0]
    set body [lindex $args 1]
    set has_body 1
  } elseif {[llength $args] > 2} {
    error "wrong # args: should be \"$dbcmd eval sql ?arrayName? ?script?\""
  }

  set caller_lvl [expr {[info level] - 1}]
  _qa_send "EVAL $id $has_body [_qa_hex_str $sql]"
  set results {}
  while {1} {
    set line [_qa_recv]
    set parts [split $line " "]
    set tag [lindex $parts 0]
    if {[string match "CB_*" $tag]} {
      _qa_dispatch_cb $parts
      continue
    }
    if {$tag eq "PANIC"} {
      _qa_handle_panic [_qa_unhex_str [lindex $parts 1]]
    }
    if {$tag eq "BIND"} {
      set nparams [lindex $parts 1]
      set resp "BOUND"
      for {set i 0} {$i < $nparams} {incr i} {
        set name [_qa_unhex_str [lindex $parts [expr {2 + $i}]]]
        if {$name eq ""} {
          append resp " N H:"
          continue
        }
        set prefix [string index $name 0]
        set vname [string range $name 1 end]
        set force_blob [expr {$prefix eq "@"}]
        if {[uplevel #$caller_lvl [list info exists $vname]]} {
          set val [uplevel #$caller_lvl [list set $vname]]
          lassign [_qa_encode_typed $val $force_blob] tg hx
          append resp " $tg $hx"
        } else {
          append resp " N H:"
        }
      }
      _qa_send $resp
      continue
    }
    if {$tag eq "ROW"} {
      set nc [lindex $parts 1]
      if {$has_body} {
        set colnames {}
        for {set c 0} {$c < $nc} {incr c} {
          set cname [_qa_unhex_str [lindex $parts [expr {2 + $c * 3}]]]
          set ctag [lindex $parts [expr {3 + $c * 3}]]
          set chex [lindex $parts [expr {4 + $c * 3}]]
          if {$ctag eq "N"} {
            set cval $nullv
          } elseif {$ctag eq "B"} {
            set cval [_qa_unhex_bin $chex]
          } else {
            set cval [_qa_unhex_str $chex]
          }
          lappend colnames $cname
          if {$arrname ne ""} {
            uplevel #$caller_lvl [list set "${arrname}($cname)" $cval]
          } else {
            uplevel #$caller_lvl [list set $cname $cval]
          }
        }
        if {$arrname ne ""} {
          uplevel #$caller_lvl [list set "${arrname}(*)" $colnames]
        }
        set code [catch {uplevel #$caller_lvl $body} bres bopts]
        if {$code == 3} {
          _qa_send "BREAK"
          # drain DONE
          while {1} {
            set dline [_qa_recv]
            set dparts [split $dline " "]
            set dtag [lindex $dparts 0]
            if {[string match "CB_*" $dtag]} { _qa_dispatch_cb $dparts; continue }
            if {$dtag eq "PANIC"} { _qa_handle_panic [_qa_unhex_str [lindex $dparts 1]] }
            break
          }
          return ""
        } elseif {$code == 1} {
          _qa_send "STOP_ERR"
          while {1} {
            set dline [_qa_recv]
            set dparts [split $dline " "]
            set dtag [lindex $dparts 0]
            if {[string match "CB_*" $dtag]} { _qa_dispatch_cb $dparts; continue }
            if {$dtag eq "PANIC"} { _qa_handle_panic [_qa_unhex_str [lindex $dparts 1]] }
            break
          }
          return -options $bopts $bres
        } elseif {$code == 2} {
          _qa_send "BREAK"
          while {1} {
            set dline [_qa_recv]
            set dparts [split $dline " "]
            set dtag [lindex $dparts 0]
            if {[string match "CB_*" $dtag]} { _qa_dispatch_cb $dparts; continue }
            if {$dtag eq "PANIC"} { _qa_handle_panic [_qa_unhex_str [lindex $dparts 1]] }
            break
          }
          return -options $bopts $bres
        }
        _qa_send "NEXT"
      } else {
        for {set c 0} {$c < $nc} {incr c} {
          set ctag [lindex $parts [expr {3 + $c * 3}]]
          set chex [lindex $parts [expr {4 + $c * 3}]]
          if {$ctag eq "N"} {
            lappend results $nullv
          } elseif {$ctag eq "B"} {
            lappend results [_qa_unhex_bin $chex]
          } else {
            lappend results [_qa_unhex_str $chex]
          }
        }
      }
      continue
    }
    if {$tag eq "DONE"} {
      return $results
    }
    if {$tag eq "ERR"} {
      set msg [_qa_unhex_str [lindex $parts 2]]
      error $msg
    }
    error "unexpected worker message in eval: $line"
  }
}

proc _qa_db_dispatch {dbcmd sub args} {
  set id [dict get $::QA_DB_ID $dbcmd]
  switch -- $sub {
    ev -
    eval {
      return [uplevel 1 [list _qa_eval $dbcmd {*}$args]]
    }
    one -
    onecolumn {
      set r [uplevel 1 [list _qa_eval $dbcmd [lindex $args 0]]]
      return [lindex $r 0]
    }
    exists {
      set r [uplevel 1 [list _qa_eval $dbcmd [lindex $args 0]]]
      return [expr {[llength $r] > 0}]
    }
    cl -
    close {
      _qa_guard_not_in_cb
      _qa_send "CLOSE $id"
      _qa_wait_ack
      catch {rename $dbcmd ""}
      dict unset ::QA_DB_ID $dbcmd
      dict unset ::QA_DB_NULL $dbcmd
      dict unset ::QA_DB_FILE $dbcmd
      return ""
    }
    ch -
    changes {
      _qa_guard_not_in_cb
      _qa_send "CHANGES $id"
      return [_qa_wait_ack]
    }
    tot -
    total_changes {
      _qa_guard_not_in_cb
      _qa_send "TOTAL_CHANGES $id"
      return [_qa_wait_ack]
    }
    last -
    last_insert_rowid {
      _qa_guard_not_in_cb
      _qa_send "LAST_ROWID $id"
      return [_qa_wait_ack]
    }
    errorcode {
      _qa_guard_not_in_cb
      _qa_send "ERRORCODE $id"
      return [_qa_wait_ack]
    }
    errmsg {
      _qa_guard_not_in_cb
      _qa_send "ERRMSG $id"
      return [_qa_unhex_str [_qa_wait_ack]]
    }
    comp -
    complete {
      _qa_guard_not_in_cb
      _qa_send "COMPLETE [_qa_hex_str [lindex $args 0]]"
      return [_qa_wait_ack]
    }
    ti -
    timeout {
      _qa_guard_not_in_cb
      _qa_send "TIMEOUT $id [lindex $args 0]"
      return [_qa_wait_ack]
    }
    version {
      _qa_guard_not_in_cb
      _qa_send "VERSION"
      return [_qa_unhex_str [_qa_wait_ack]]
    }
    null -
    nullvalue {
      if {[llength $args] == 0} {
        return [dict get $::QA_DB_NULL $dbcmd]
      }
      dict set ::QA_DB_NULL $dbcmd [lindex $args 0]
      return ""
    }
    enable_load_extension {
      _qa_guard_not_in_cb
      set on [expr {[lindex $args 0] ? 1 : 0}]
      _qa_send "ENABLE_LOAD_EXT $id $on"
      return [_qa_wait_ack]
    }
    cache {
      return ""
    }
    tr -
    transaction {
      set mode "deferred"
      if {[llength $args] == 2} {
        set mode [lindex $args 0]
        set script [lindex $args 1]
      } else {
        set script [lindex $args 0]
      }
      _qa_eval $dbcmd "BEGIN $mode"
      set code [catch {uplevel 1 $script} res opts]
      if {$code == 0} {
        if {[catch {_qa_eval $dbcmd "COMMIT"} cerr]} {
          catch {_qa_eval $dbcmd "ROLLBACK"}
          error $cerr
        }
        return $res
      } elseif {$code == 3 || $code == 4} {
        _qa_eval $dbcmd "COMMIT"
        return -options $opts $res
      } else {
        catch {_qa_eval $dbcmd "ROLLBACK"}
        return -options $opts $res
      }
    }
    func -
    function {
      _qa_guard_not_in_cb
      set narg -1
      set flags 1
      set returntype "any"
      set i 0
      while {$i < [llength $args]} {
        set a [lindex $args $i]
        switch -- $a {
          -argcount { incr i; set narg [lindex $args $i] }
          -deterministic { set flags [expr {$flags | 0x800}] }
          -directonly { set flags [expr {$flags | 0x80000}] }
          -innocuous { set flags [expr {$flags | 0x200000}] }
          -returntype { incr i; set returntype [lindex $args $i] }
          -- { incr i; break }
          default { break }
        }
        incr i
      }
      set fname [lindex $args $i]
      set fcmd [lindex $args [expr {$i + 1}]]
      set cb_id $::QA_NEXT_CB_ID
      incr ::QA_NEXT_CB_ID
      dict set ::QA_CB_MAP $cb_id [dict create cmd $fcmd returntype $returntype]
      _qa_send "REG_FUNC $id [_qa_hex_str $fname] $narg $flags $cb_id"
      return [_qa_wait_ack]
    }
    coll -
    collate {
      _qa_guard_not_in_cb
      set cname [lindex $args 0]
      set ccmd [lindex $args 1]
      set cb_id $::QA_NEXT_CB_ID
      incr ::QA_NEXT_CB_ID
      dict set ::QA_CB_MAP $cb_id [dict create cmd $ccmd]
      _qa_send "REG_COLLATE $id [_qa_hex_str $cname] $cb_id"
      return [_qa_wait_ack]
    }
    auth -
    authorizer {
      _qa_guard_not_in_cb
      set acmd [lindex $args 0]
      if {$acmd eq ""} {
        _qa_send "REG_AUTH $id 0"
      } else {
        set cb_id $::QA_NEXT_CB_ID
        incr ::QA_NEXT_CB_ID
        dict set ::QA_CB_MAP $cb_id [dict create cmd $acmd]
        _qa_send "REG_AUTH $id $cb_id"
      }
      return [_qa_wait_ack]
    }
    commit_hook {
      _qa_guard_not_in_cb
      set hcmd [lindex $args 0]
      if {$hcmd eq ""} {
        _qa_send "REG_COMMIT $id 0"
      } else {
        set cb_id $::QA_NEXT_CB_ID
        incr ::QA_NEXT_CB_ID
        dict set ::QA_CB_MAP $cb_id [dict create cmd $hcmd]
        _qa_send "REG_COMMIT $id $cb_id"
      }
      return [_qa_wait_ack]
    }
    rollback_hook {
      _qa_guard_not_in_cb
      set hcmd [lindex $args 0]
      if {$hcmd eq ""} {
        _qa_send "REG_ROLLBACK $id 0"
      } else {
        set cb_id $::QA_NEXT_CB_ID
        incr ::QA_NEXT_CB_ID
        dict set ::QA_CB_MAP $cb_id [dict create cmd $hcmd]
        _qa_send "REG_ROLLBACK $id $cb_id"
      }
      return [_qa_wait_ack]
    }
    update_hook {
      _qa_guard_not_in_cb
      set hcmd [lindex $args 0]
      if {$hcmd eq ""} {
        _qa_send "REG_UPDATE $id 0"
      } else {
        set cb_id $::QA_NEXT_CB_ID
        incr ::QA_NEXT_CB_ID
        dict set ::QA_CB_MAP $cb_id [dict create cmd $hcmd]
        _qa_send "REG_UPDATE $id $cb_id"
      }
      return [_qa_wait_ack]
    }
    wal_hook {
      _qa_guard_not_in_cb
      set hcmd [lindex $args 0]
      if {$hcmd eq ""} {
        _qa_send "REG_WAL $id 0"
      } else {
        set cb_id $::QA_NEXT_CB_ID
        incr ::QA_NEXT_CB_ID
        dict set ::QA_CB_MAP $cb_id [dict create cmd $hcmd]
        _qa_send "REG_WAL $id $cb_id"
      }
      return [_qa_wait_ack]
    }
    progress {
      _qa_guard_not_in_cb
      set nops [lindex $args 0]
      set hcmd [lindex $args 1]
      if {$hcmd eq "" || $nops <= 0} {
        _qa_send "REG_PROGRESS $id 0 0"
      } else {
        set cb_id $::QA_NEXT_CB_ID
        incr ::QA_NEXT_CB_ID
        dict set ::QA_CB_MAP $cb_id [dict create cmd $hcmd]
        _qa_send "REG_PROGRESS $id $nops $cb_id"
      }
      return [_qa_wait_ack]
    }
    backup {
      _qa_guard_not_in_cb
      if {[llength $args] == 1} {
        set srcdb "main"
        set fname [lindex $args 0]
      } else {
        set srcdb [lindex $args 0]
        set fname [lindex $args 1]
      }
      set tmpname "_qa_bk_dst_${::QA_NEXT_DB_ID}"
      sqlite3 $tmpname $fname
      set dst_id [dict get $::QA_DB_ID $tmpname]
      _qa_send "BACKUP $dst_id [_qa_hex_str main] $id [_qa_hex_str $srcdb]"
      set rc [catch {_qa_wait_ack} err]
      catch {$tmpname close}
      if {$rc != 0} { error $err }
      return ""
    }
    restore {
      _qa_guard_not_in_cb
      if {[llength $args] == 1} {
        set dstdb "main"
        set fname [lindex $args 0]
      } else {
        set dstdb [lindex $args 0]
        set fname [lindex $args 1]
      }
      set tmpname "_qa_bk_src_${::QA_NEXT_DB_ID}"
      sqlite3 $tmpname $fname -readonly 1
      set src_id [dict get $::QA_DB_ID $tmpname]
      _qa_send "BACKUP $id [_qa_hex_str $dstdb] $src_id [_qa_hex_str main]"
      set rc [catch {_qa_wait_ack} err]
      catch {$tmpname close}
      if {$rc != 0} { error $err }
      return ""
    }
    serialize {
      _qa_guard_not_in_cb
      if {[llength $args] > 1} {
        error "wrong # args: should be \"$dbcmd serialize ?DATABASE?\""
      }
      set zdb [expr {[llength $args] == 1 ? [lindex $args 0] : "main"}]
      _qa_send "SERIALIZE $id [_qa_hex_str $zdb]"
      return [_qa_unhex_bin [_qa_wait_ack]]
    }
    deserialize {
      _qa_guard_not_in_cb
      set n [llength $args]
      if {$n < 1} {
        error "wrong # args: should be \"$dbcmd deserialize ?DATABASE? VALUE\""
      }
      set zdb ""
      set readonly 0
      set maxsize 0
      for {set i 0} {$i < $n - 1} {incr i} {
        set a [lindex $args $i]
        if {$a eq "-maxsize" && $i < $n - 2} {
          incr i
          set v [lindex $args $i]
          if {![string is wideinteger -strict $v]} {
            error "expected integer but got \"$v\""
          }
          set maxsize $v
          continue
        }
        if {$a eq "-readonly" && $i < $n - 2} {
          incr i
          set v [lindex $args $i]
          if {![string is boolean -strict $v]} {
            error "expected boolean value but got \"$v\""
          }
          set readonly [expr {$v ? 1 : 0}]
          continue
        }
        if {$zdb eq "" && $i == $n - 2 && [string index $a 0] ne "-"} {
          set zdb $a
          continue
        }
        error "unknown option: $a"
      }
      if {$zdb eq ""} {
        set zdb "main"
      }
      set data [lindex $args end]
      set flags [expr {$readonly ? 5 : 3}]
      _qa_send "DESERIALIZE $id [_qa_hex_str $zdb] [_qa_hex_bin $data] $flags"
      return [_qa_wait_ack]
    }
    default {
      error "invalid command name \"$dbcmd $sub\""
    }
  }
}

proc sqlite3 {dbcmd {filename ""} args} {
  if {$dbcmd eq "-version"} {
    _qa_start_worker
    _qa_send "VERSION"
    return [_qa_unhex_str [_qa_wait_ack]]
  }
  _qa_guard_not_in_cb
  _qa_start_worker
  set ro 0
  set create 1
  set uri 0
  set i 0
  while {$i < [llength $args]} {
    set opt [lindex $args $i]
    switch -- $opt {
      -readonly { incr i; set ro [expr {[lindex $args $i] ? 1 : 0}] }
      -create { incr i; set create [expr {[lindex $args $i] ? 1 : 0}] }
      -uri { incr i; set uri [expr {[lindex $args $i] ? 1 : 0}] }
      -vfs - -nomutex - -fullmutex - -key - -hexkey { incr i }
      default {
        error "unknown sqlite3 option: $opt"
      }
    }
    incr i
  }
  set flags [expr {$ro ? 1 : ($create ? 6 : 2)}]
  if {$uri} {
    set flags [expr {$flags | 0x40}]
  }
  set id $::QA_NEXT_DB_ID
  incr ::QA_NEXT_DB_ID
  _qa_send "OPEN $id [_qa_hex_str $filename] $flags"
  _qa_wait_ack
  dict set ::QA_DB_ID $dbcmd $id
  dict set ::QA_DB_NULL $dbcmd ""
  dict set ::QA_DB_FILE $dbcmd $filename
  interp alias {} $dbcmd {} _qa_db_dispatch $dbcmd
  return $dbcmd
}

proc sqlite3_db_filename {db {zdb main}} {
  if {[dict exists $::QA_DB_FILE $db]} {
    return [dict get $::QA_DB_FILE $db]
  }
  return ""
}

# ---------- ::sqlite_options matching ci/sqlite-flags.txt ----------

array set ::sqlite_options {
  fts3 1 fts4 1 fts5 1 rtree 1 json1 1 stat4 1 soundex 1
  vtab 1 trigger 1 view 1 subquery 1 compound 1 altertable 1
  vacuum 1 wal 1 attach 1 tempdb 1 foreignkey 1 windowfunc 1
  cte 1 upsert 1 returning 1 generated_columns 1 strict 1 without_rowid 1
  session 1 preupdate 1 carray 1 math 1 load_ext 1 dbstat_vtab 1
  datetime 1 explain 1 pragma 1 schema_pragmas 1 analyze 1 autoincrement 1
  bloblit 1 cast 1 check 1 conflict 1 like_opt 1 or_opt 1 reindex 1
  savepoint 1 tclvar 1 utf16 1 auth 1 progress 1 trace 1 complete 1
  deprecated 1 incrblob 1 deserialize 1 columnmetadata 1 floatingpoint 1
  fts3_parenthesis 1 normalize 1 snapshot 1 unlock_notify 1 uri 1
  integrityck 1 quickbalance 0
  icu 0 memdebug 0 debug 0 testfixture 0 shared_cache 0 geopoly 0
  rbu 0 wasm 0 lookaside 0
  omit_altertable 0 omit_analyze 0 omit_attach 0 omit_authorization 0
  omit_autoincrement 0 omit_blob_literal 0 omit_cast 0 omit_check 0
  omit_complete 0 omit_compound_select 0 omit_conflict_resolution 0
  omit_cte 0 omit_datetime_funcs 0 omit_decltype 0 omit_deprecated 0
  omit_deserialize 0 omit_diskio 0 omit_explain 0 omit_floating_point 0
  omit_foreign_key 0 omit_generated_columns 0 omit_get_table 0
  omit_incrblob 0 omit_integrity_check 0 omit_json 0 omit_like_optimization 0
  omit_load_extension 0 omit_localtime 0 omit_memorydb 0 omit_or_optimization 0
  omit_pager_pragmas 0 omit_pragma 0 omit_progress_callback 0 omit_quickbalance 0
  omit_reindex 0 omit_schema_pragmas 0 omit_schema_version_pragmas 0
  omit_shared_cache 1 omit_subquery 0 omit_tcl_variable 0 omit_tempdb 0
  omit_trace 0 omit_trigger 0 omit_truncate_optimization 0 omit_utf16 0
  omit_vacuum 0 omit_view 0 omit_virtualtable 0 omit_wal 0 omit_windowfunc 0
  omit_wt_rowid 0
}
set ::sqlite_options(threads) 1
set ::sqlite_options(curdir) 1
set ::sqlite_options(fts3_unicode) 1
set ::sqlite_options(fts3_tokenizer) 1
set ::sqlite_options(fts5_parenthesis) 1
set ::sqlite_options(stat3) 0
set ::sqlite_options(dbpage_vtab) 0
set ::sqlite_options(stmt_vtab) 0
set ::sqlite_options(bytecode_vtab) 0
set ::sqlite_options(enable_dbpage_vtab) 0
set ::sqlite_options(enable_stmt_vtab) 0
set ::sqlite_options(enable_bytecode_vtab) 0
set ::sqlite_options(misuse) 0
set ::sqlite_options(oversize_cell_check) 1
set ::sqlite_options(max_attached) 10
set ::sqlite_options(max_variable_number) 32766
set ::sqlite_options(default_foreign_keys) 1
set ::sqlite_options(default_memstatus) 1
set ::sqlite_options(default_page_size) 4096
set ::sqlite_options(default_cache_size) -2000
set ::sqlite_options(default_temp_store) 0
set ::sqlite_options(default_synchronous) 2
set ::sqlite_options(default_wal_synchronous) 2
set ::sqlite_options(default_journal_size_limit) -1
set ::sqlite_options(default_automatic_index) 1
set ::sqlite_options(default_recursive_triggers) 0
set ::sqlite_options(default_secure_delete) 0
set ::sqlite_options(secure_delete) 0
set ::sqlite_options(lock_proxy_locks) 0
set ::sqlite_options(yytrackmaxstackdepth) 0
set ::sqlite_options(rtree_int_only) 0
set ::sqlite_options(system_malloc) 1
set ::sqlite_options(memsys3) 0
set ::sqlite_options(memsys5) 0
set ::sqlite_options(win32_malloc) 0
set ::sqlite_options(fts5_test) 0
set ::sqlite_options(codec) 0
set ::sqlite_options(update_delete_limit) 0
set ::sqlite_options(allow_rowid_in_view) 0
set ::sqlite_options(extra_ifnull_in_expr) 0

# ---------- Standard SQLite tester.tcl procs ----------

proc capable {expr} {
  set expr [string map {|| " || " && " && " ! " ! " ( " ( " ) " ) "} $expr]
  set out {}
  foreach tok $expr {
    if {$tok eq "||" || $tok eq "&&" || $tok eq "!" || $tok eq "(" || $tok eq ")"} {
      lappend out $tok
    } elseif {[info exists ::sqlite_options($tok)]} {
      lappend out $::sqlite_options($tok)
    } else {
      lappend out 0
    }
  }
  return [expr [join $out " "]]
}

proc ifcapable {expr body {elsekw ""} {elsebody ""}} {
  if {[capable $expr]} {
    uplevel 1 $body
  } elseif {$elsekw eq "else"} {
    uplevel 1 $elsebody
  }
}

proc forcedelete {args} {
  foreach f $args {
    catch {file delete -force -- $f}
  }
}

proc forcecopy {src dst} {
  forcedelete $dst
  file copy -force -- $src $dst
}

proc db_save {} {
  forcedelete sv_test.db sv_test.db-journal sv_test.db-wal
  if {[file exists test.db]} { file copy -force test.db sv_test.db }
  if {[file exists test.db-journal]} { file copy -force test.db-journal sv_test.db-journal }
  if {[file exists test.db-wal]} { file copy -force test.db-wal sv_test.db-wal }
}

proc db_restore {} {
  forcedelete test.db test.db-journal test.db-wal test.db-shm
  if {[file exists sv_test.db]} { file copy -force sv_test.db test.db }
  if {[file exists sv_test.db-journal]} { file copy -force sv_test.db-journal test.db-journal }
  if {[file exists sv_test.db-wal]} { file copy -force sv_test.db-wal test.db-wal }
}

proc db_save_and_close {} {
  catch {db close}
  db_save
}

proc db_restore_and_reopen {{fname test.db}} {
  catch {db close}
  db_restore
  sqlite3 db $fname
}

proc reset_db {} {
  catch {db close}
  forcedelete test.db test.db-journal test.db-wal test.db-shm
  sqlite3 db test.db
}

proc hexio_read {filename offset nbytes} {
  set fd [open $filename rb]
  seek $fd $offset start
  set data [read $fd $nbytes]
  close $fd
  return [string toupper [binary encode hex $data]]
}

proc hexio_write {filename offset hexdata} {
  set hexdata [regsub -all {[^0-9a-fA-F]} $hexdata ""]
  set fd [open $filename r+b]
  seek $fd $offset start
  puts -nonewline $fd [binary decode hex $hexdata]
  close $fd
}

proc hexio_get_int {hex} {
  set hex [regsub -all {[^0-9a-fA-F]} $hex ""]
  set val 0
  for {set i 0} {$i < [string length $hex]} {incr i 2} {
    scan [string range $hex $i [expr {$i + 1}]] %x b
    set val [expr {($val << 8) | $b}]
  }
  return $val
}

proc hexio_render_int32 {v} {
  return [format %08X [expr {$v & 0xffffffff}]]
}

proc execsql {sql {db db}} {
  return [uplevel 1 [list $db eval $sql]]
}

proc execsql2 {sql {db db}} {
  set out {}
  uplevel 1 [list $db eval $sql _qa_row {
    foreach c $_qa_row(*) {
      lappend out $c $_qa_row($c)
    }
  }]
  return $out
}

proc catchsql {sql {db db}} {
  set rc [catch {uplevel 1 [list $db eval $sql]} r]
  return [list $rc $r]
}

proc _qa_match_expected {actual expected} {
  if {$actual eq $expected} {
    return 1
  }
  if {[string length $expected] >= 2 && [string index $expected 0] eq "/" && [string index $expected end] eq "/"} {
    set pat [string range $expected 1 end-1]
    return [regexp -- $pat $actual]
  }
  if {[string length $expected] >= 2 && [string index $expected 0] eq "~" && [string index $expected 1] eq "/"} {
    set pat [string range $expected 2 end-1]
    return [expr {![regexp -- $pat $actual]}]
  }
  return 0
}

proc _qa_full_name {name} {
  if {$::QA_TEST_PREFIX ne ""} {
    return "${::QA_TEST_PREFIX}${name}"
  }
  if {[info exists ::testprefix] && $::testprefix ne ""} {
    if {[string match "${::testprefix}-*" $name]} {
      return $name
    }
    return "${::testprefix}-${name}"
  }
  return $name
}

proc do_test {name cmd expected} {
  set full [_qa_full_name $name]
  set ::QA_CUR_TEST $full
  set rc [catch {uplevel 1 $cmd} actual]
  if {$rc != 0} {
    _qa_log "CASE\t${full}\tERR\t[_qa_hex_str $actual]"
    return
  }
  if {[_qa_match_expected $actual $expected]} {
    _qa_log "CASE\t${full}\tPASS\t[_qa_hex_str $actual]"
  } else {
    _qa_log "CASE\t${full}\tFAIL\t[_qa_hex_str $actual]"
  }
}

proc do_execsql_test {args} {
  if {[llength $args] == 2} {
    lassign $args name sql
    set expected ""
  } elseif {[llength $args] == 3} {
    lassign $args name sql expected
  } else {
    set name [lindex $args 0]
    set sql [lindex $args 1]
    set expected [lindex $args 2]
  }
  set full [_qa_full_name $name]
  set ::QA_CUR_TEST $full
  set rc [catch {uplevel 1 [list execsql $sql]} actual]
  if {$rc != 0} {
    _qa_log "CASE\t${full}\tERR\t[_qa_hex_str $actual]"
    return
  }
  if {[_qa_match_expected $actual $expected]} {
    _qa_log "CASE\t${full}\tPASS\t[_qa_hex_str $actual]"
  } else {
    _qa_log "CASE\t${full}\tFAIL\t[_qa_hex_str $actual]"
  }
}

proc do_catchsql_test {name sql expected} {
  set full [_qa_full_name $name]
  set ::QA_CUR_TEST $full
  set actual [uplevel 1 [list catchsql $sql]]
  if {[_qa_match_expected $actual $expected]} {
    _qa_log "CASE\t${full}\tPASS\t[_qa_hex_str $actual]"
  } else {
    _qa_log "CASE\t${full}\tFAIL\t[_qa_hex_str $actual]"
  }
}

proc do_eqp_test {name sql expected {db db}} {
  set full [_qa_full_name $name]
  set ::QA_CUR_TEST $full
  set rc [catch {uplevel 1 [list $db eval "EXPLAIN QUERY PLAN $sql"]} actual]
  if {$rc != 0} {
    _qa_log "CASE\t${full}\tERR\t[_qa_hex_str $actual]"
    return
  }
  if {[_qa_match_expected $actual $expected]} {
    _qa_log "CASE\t${full}\tPASS\t[_qa_hex_str $actual]"
  } else {
    _qa_log "CASE\t${full}\tFAIL\t[_qa_hex_str $actual]"
  }
}

proc integrity_check {name {db db}} {
  do_test $name [list $db eval {PRAGMA integrity_check}] ok
}

proc quick_check {name {db db}} {
  do_test $name [list $db eval {PRAGMA quick_check}] ok
}

proc lshift {varName} {
  upvar 1 $varName list
  set v [lindex $list 0]
  set list [lrange $list 1 end]
  return $v
}

proc add_test_prefix {p} {
  set ::QA_TEST_PREFIX "${p}${::QA_TEST_PREFIX}"
}

proc omit_test {args} {}
proc breakpoint {args} {}
proc set_test_counter {args} {}
proc test_set_config {args} {}
proc finish_test {} {}
proc do_not_use_codec {} {}
proc permutation {} { return "" }
proc database_may_be_corrupt {} {}
proc nonzero_reserved_bytes {} { return 0 }
proc atomic_batch_write {args} { return 0 }
proc working_64bit_int {} { return 1 }
proc wal_is_capable {} { return 1 }
proc clang_sanitize_address {} { return 0 }
proc fix_testname {tn} { return $tn }
proc delete_file {args} { forcedelete {*}$args }
proc wal_set_journal_mode {{mode wal}} { execsql "PRAGMA journal_mode=$mode" }
proc do_realnum_test {name cmd expected} { uplevel 1 [list do_test $name $cmd $expected] }

proc drop_all_tables {{db db}} {
  $db eval {PRAGMA writable_schema=OFF}
  set items [$db eval {
    SELECT type, name FROM sqlite_master
    WHERE name NOT LIKE 'sqlite_%' AND type IN ('table', 'view')
  }]
  foreach {ty nm} $items {
    set qnm [string map {\" \"\"} $nm]
    if {$ty eq "view"} {
      catch {$db eval "DROP VIEW IF EXISTS \"$qnm\""}
    } else {
      catch {$db eval "DROP TABLE IF EXISTS \"$qnm\""}
    }
  }
}

proc do_select_tests {prefix args} {
  set i 0
  while {$i < [llength $args] - 1} {
    set opt [lindex $args $i]
    switch -- $opt {
      -errorformat - -query - -repair {
        incr i 2
      }
      default {
        break
      }
    }
  }
  set tests [lindex $args end]
  foreach {tn sql res} $tests {
    uplevel 1 [list do_execsql_test "${prefix}.${tn}" $sql $res]
  }
}

# Common globals expected by upstream .test scripts
set ::nErr 0
set ::nTest 0
set ::INTERACTIVE 0
if {![info exists ::G(isquick)]} { set ::G(isquick) 0 }
if {![info exists ::G(perm:no_open)]} { set ::G(perm:no_open) 0 }
set ::ISQUICK 0
set ::SQLITE_MAX_PAGE_SIZE 65536
set ::TEMP_STORE 1
set ::AUTOVACUUM 0
set ::bitmask_size 64
set ::sqlite_options(default_autovacuum) 0
set ::cmdlinearg(INFO_SCRIPT) ""
set ::SQLITE_MAX_LENGTH 1000000000
set ::SQLITE_MAX_SQL_LENGTH 1000000000
set ::SQLITE_MAX_COLUMN 2000
set ::SQLITE_MAX_EXPR_DEPTH 1000
set ::SQLITE_MAX_COMPOUND_SELECT 500
set ::SQLITE_MAX_ATTACHED 10
set ::SQLITE_MAX_VARIABLE_NUMBER 32766
set ::SQLITE_MAX_PAGE_COUNT 4294967294
set ::SQLITE_MAX_TRIGGER_DEPTH 1000
set ::SQLITE_DEFAULT_FOREIGN_KEYS 1
set ::SQLITE_DEFAULT_PAGE_SIZE 4096
set ::SQLITE_OPEN_READONLY 1
set ::SQLITE_OPEN_READWRITE 2
set ::SQLITE_OPEN_CREATE 4
set ::SQLITE_OPEN_URI 64
set ::SQLITE_OK 0
set ::SQLITE_ERROR 1
set ::SQLITE_BUSY 5
set ::SQLITE_NOMEM 7
set ::SQLITE_READONLY 8
set ::SQLITE_INTERRUPT 9
set ::SQLITE_IOERR 10
set ::SQLITE_CORRUPT 11
set ::SQLITE_FULL 13
set ::SQLITE_CANTOPEN 14
set ::SQLITE_CONSTRAINT 19
set ::SQLITE_MISMATCH 20
set ::SQLITE_MISUSE 21
set ::SQLITE_AUTH 23

# Open default `db` connection like tester.tcl
if {!$::G(perm:no_open)} {
  forcedelete test.db test.db-journal test.db-wal test.db-shm
  sqlite3 db test.db
}
