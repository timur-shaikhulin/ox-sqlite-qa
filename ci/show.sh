# Sourced. show FILE head|tail LINES: a file's content in the job log, for a reader who cannot
# download the artifact. Workflow commands are switched off around it, so that nothing a
# scenario or an engine printed is taken as a command by the runner.
show() {
  [ -s "$1" ] || return 0
  local stop="qa-$$-$RANDOM$RANDOM"
  echo "::group::${1#results/} ($(wc -l <"$1") lines)"
  echo "::stop-commands::$stop"
  "$2" -n "$3" "$1" | cut -c1-2000
  echo "::$stop::"
  echo "::endgroup::"
}
show_check() { # FOLDER: the log and the reports of a check script
  local f
  show "$1/log.txt" tail 1500
  for f in "$1"/*.md "$1"/*.tsv; do show "$f" head 1000; done
}
